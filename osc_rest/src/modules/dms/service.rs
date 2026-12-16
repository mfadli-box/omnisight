use std::{sync::Arc, time::Duration};

use aws_sdk_s3::{primitives::ByteStream, Client};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use crate::{
    config::DmsRustFsConfig,
    infrastructure::connectors::rustfs,
    modules::dms::model::{
        ApprovalDecisionRequest, CreateDocumentRequest, DmsError, DocumentDTO, DocumentHistoryDTO,
        DocumentListQuery, DocumentPage, UploadVersionRequest, VersionDTO,
    },
    modules::dms::repository::{DmsRepository, DownloadMetadata, NewVersion, SaveVersionError},
};

const BUCKET: &str = "dms";
pub(crate) const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;
const STORAGE_TIMEOUT: Duration = Duration::from_secs(60);

pub struct DmsService {
    repository: DmsRepository,
    rustfs: Option<Client>,
    uploads: Arc<Semaphore>,
}

pub(crate) struct UploadFile {
    pub name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

pub(crate) struct Download {
    pub metadata: DownloadMetadata,
    pub stream: ByteStream,
}

impl DmsService {
    pub fn new(repository: DmsRepository, config: Option<DmsRustFsConfig>) -> Self {
        let rustfs = config.map(|config| rustfs::client(config, "omnisight-dms"));
        Self {
            repository,
            rustfs,
            uploads: Arc::new(Semaphore::new(4)),
        }
    }

    pub(crate) async fn list(
        &self,
        company_id: Uuid,
        mut filter: DocumentListQuery,
    ) -> Result<DocumentPage, DmsError> {
        validate_page(filter.page, filter.page_size)?;
        filter.category = filter.category.as_deref().map(normalize_code).transpose()?;
        self.repository.list(company_id, &filter).await
    }

    pub(crate) async fn create(
        &self,
        company_id: Uuid,
        owner: Uuid,
        request: CreateDocumentRequest,
    ) -> Result<DocumentDTO, DmsError> {
        let title = request.title.trim();
        if title.is_empty() || title.chars().count() > 255 || title.chars().any(char::is_control) {
            return Err(DmsError::Invalid);
        }
        let category = normalize_code(&request.category)?;
        let dept_code = normalize_code(&request.dept_code)?;
        self.repository
            .create(company_id, owner, title, &category, &dept_code)
            .await
    }

    pub(crate) async fn prepare_upload(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
    ) -> Result<OwnedSemaphorePermit, DmsError> {
        self.repository.check_upload(company_id, doc_id).await?;
        self.storage()?;
        self.uploads
            .clone()
            .try_acquire_owned()
            .map_err(|_| DmsError::Unavailable)
    }

    pub(crate) async fn upload(
        self: Arc<Self>,
        company_id: Uuid,
        doc_id: Uuid,
        uploaded_by: Uuid,
        request: UploadVersionRequest,
        file: UploadFile,
        permit: OwnedSemaphorePermit,
    ) -> Result<VersionDTO, DmsError> {
        validate_note(request.change_log.as_deref())?;
        if file.bytes.is_empty() {
            return Err(DmsError::Invalid);
        }
        if file.bytes.len() > MAX_FILE_BYTES {
            return Err(DmsError::TooLarge);
        }
        // Selesaikan publikasi dan kompensasinya walau klien terputus setelah unggahan diterima.
        tokio::spawn(async move {
            let _permit = permit;
            self.publish(company_id, doc_id, uploaded_by, request, file)
                .await
        })
        .await
        .map_err(|_| DmsError::Unavailable)?
    }

    async fn publish(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        uploaded_by: Uuid,
        request: UploadVersionRequest,
        file: UploadFile,
    ) -> Result<VersionDTO, DmsError> {
        let storage = self.storage()?;
        let version_id = Uuid::new_v4();
        let key = object_key(company_id, doc_id, version_id);
        let size = file.bytes.len() as i64;
        let put = storage
            .put_object()
            .bucket(BUCKET)
            .key(&key)
            .if_none_match("*")
            .content_type(&file.mime_type)
            .body(ByteStream::from(file.bytes))
            .send();
        if !matches!(tokio::time::timeout(STORAGE_TIMEOUT, put).await, Ok(Ok(_))) {
            tracing::error!(%company_id, %doc_id, %version_id, "DM01 RustFS upload failed");
            return Err(DmsError::Unavailable);
        }
        let path = format!("{BUCKET}/{key}");
        let version = NewVersion {
            id: version_id,
            revision: request.revision,
            path: &path,
            name: &file.name,
            size,
            mime_type: &file.mime_type,
            change_log: request.change_log.as_deref(),
        };
        match self
            .repository
            .save_version(company_id, doc_id, uploaded_by, version)
            .await
        {
            Ok(version) => Ok(version),
            Err(SaveVersionError::RolledBack(error)) => {
                let delete = storage.delete_object().bucket(BUCKET).key(&key).send();
                if !matches!(
                    tokio::time::timeout(STORAGE_TIMEOUT, delete).await,
                    Ok(Ok(_))
                ) {
                    tracing::error!(%company_id, %doc_id, %version_id, "DM01 RustFS cleanup failed");
                }
                Err(error)
            }
            Err(SaveVersionError::CommitUnknown) => {
                // Metadata mungkin sudah tercatat. Pertahankan objek untuk rekonsiliasi.
                tracing::error!(%company_id, %doc_id, %version_id, "DM01 version commit uncertain");
                Err(DmsError::Unavailable)
            }
        }
    }

    pub(crate) async fn decide(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        approver: Uuid,
        request: ApprovalDecisionRequest,
    ) -> Result<DocumentDTO, DmsError> {
        validate_note(request.comments.as_deref())?;
        self.repository
            .decide(company_id, doc_id, approver, request)
            .await
    }

    pub(crate) async fn history(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<DocumentHistoryDTO>, DmsError> {
        validate_page(page, page_size)?;
        self.repository
            .history(company_id, doc_id, page, page_size)
            .await
    }

    pub(crate) async fn download(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        version_id: Option<Uuid>,
    ) -> Result<Download, DmsError> {
        let metadata = self
            .repository
            .download(company_id, doc_id, version_id)
            .await?;
        let get = self
            .storage()?
            .get_object()
            .bucket(BUCKET)
            .key(object_key(company_id, doc_id, metadata.version_id))
            .send();
        match tokio::time::timeout(STORAGE_TIMEOUT, get).await {
            Ok(Ok(object)) if object.content_length() == Some(metadata.file_size_bytes) => {
                Ok(Download {
                    metadata,
                    stream: object.body,
                })
            }
            _ => {
                tracing::error!(%company_id, %doc_id, version_id = %metadata.version_id,
                    "DM01 RustFS download unavailable");
                Err(DmsError::Unavailable)
            }
        }
    }

    fn storage(&self) -> Result<&Client, DmsError> {
        self.rustfs.as_ref().ok_or(DmsError::Unavailable)
    }
}

fn object_key(company_id: Uuid, doc_id: Uuid, version_id: Uuid) -> String {
    format!("{company_id}/{doc_id}/{version_id}")
}

fn normalize_code(value: &str) -> Result<String, DmsError> {
    let value = value.trim();
    if !(1..=16).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(DmsError::Invalid);
    }
    Ok(value.to_ascii_uppercase())
}

fn validate_note(value: Option<&str>) -> Result<(), DmsError> {
    if value.is_some_and(|note| note.chars().count() > 2000 || note.contains('\0')) {
        return Err(DmsError::Invalid);
    }
    Ok(())
}

fn validate_page(page: u32, page_size: u32) -> Result<(), DmsError> {
    if page == 0 || !(1..=100).contains(&page_size) {
        return Err(DmsError::Invalid);
    }
    Ok(())
}
