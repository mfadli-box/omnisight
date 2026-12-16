use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::{
        multipart::{Field, MultipartError},
        Multipart, Path, Query,
    },
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use futures_util::stream;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    modules::dms::model::{
        ApprovalDecisionRequest, CreateDocumentRequest, DmsError, DocumentDTO, DocumentHistoryDTO,
        DocumentListQuery, DocumentPage, Revision, UploadVersionRequest,
    },
    modules::dms::service::{DmsService, UploadFile, MAX_FILE_BYTES},
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for DmsError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "document_state_conflict"),
            Self::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "upload_too_large"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoryQuery {
    page: Option<u32>,
    page_size: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DownloadQuery {
    version_id: Option<Uuid>,
}

pub(crate) async fn list(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(filter): Query<DocumentListQuery>,
) -> Result<Json<DocumentPage>, DmsError> {
    Ok(Json(service.list(tenant.company_id, filter).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateDocumentRequest>,
) -> Result<(StatusCode, Json<DocumentDTO>), DmsError> {
    let document = service
        .create(tenant.company_id, tenant.user_id, request)
        .await?;
    Ok((StatusCode::CREATED, Json(document)))
}

pub(crate) async fn upload(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    multipart: Multipart,
) -> Result<impl IntoResponse, DmsError> {
    let permit = service.prepare_upload(tenant.company_id, id).await?;
    let (request, file) = tokio::time::timeout(Duration::from_secs(60), read_upload(multipart))
        .await
        .map_err(|_| DmsError::Unavailable)??;
    let version = service
        .upload(tenant.company_id, id, tenant.user_id, request, file, permit)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(DocumentHistoryDTO {
            doc_id: id,
            version,
            approval: None,
        }),
    ))
}

async fn read_upload(
    mut multipart: Multipart,
) -> Result<(UploadVersionRequest, UploadFile), DmsError> {
    let mut file = None;
    let mut revision = None;
    let mut change_log = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("file") if file.is_none() => {
                let name = field
                    .file_name()
                    .and_then(|name| name.rsplit(['/', '\\']).next())
                    .filter(|name| {
                        !name.trim().is_empty()
                            && !matches!(*name, "." | "..")
                            && name.len() <= 255
                            && !name.chars().any(char::is_control)
                    })
                    .ok_or(DmsError::Invalid)?
                    .to_owned();
                let mime_type = field
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .parse::<mime::Mime>()
                    .map_err(|_| DmsError::Invalid)?
                    .essence_str()
                    .to_owned();
                let bytes = read_field(field, MAX_FILE_BYTES).await?;
                file = Some(UploadFile {
                    name,
                    mime_type,
                    bytes,
                });
            }
            Some("revision") if revision.is_none() => {
                revision = Some(match read_field(field, 5).await?.as_slice() {
                    b"major" => Revision::Major,
                    b"minor" => Revision::Minor,
                    _ => return Err(DmsError::Invalid),
                });
            }
            Some("change_log") if change_log.is_none() => {
                let value = read_field(field, 8000).await?;
                change_log = Some(String::from_utf8(value).map_err(|_| DmsError::Invalid)?);
            }
            _ => return Err(DmsError::Invalid),
        }
    }
    Ok((
        UploadVersionRequest {
            revision: revision.ok_or(DmsError::Invalid)?,
            change_log,
        },
        file.ok_or(DmsError::Invalid)?,
    ))
}

async fn read_field(mut field: Field<'_>, limit: usize) -> Result<Vec<u8>, DmsError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        if chunk.len() > limit - bytes.len() {
            return Err(DmsError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn multipart_error(error: MultipartError) -> DmsError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        DmsError::TooLarge
    } else {
        DmsError::Invalid
    }
}

pub(crate) async fn approve(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Json(request): Json<ApprovalDecisionRequest>,
) -> Result<Json<DocumentDTO>, DmsError> {
    Ok(Json(
        service
            .decide(tenant.company_id, id, tenant.user_id, request)
            .await?,
    ))
}

pub(crate) async fn history(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<Vec<DocumentHistoryDTO>>, DmsError> {
    let history = service
        .history(
            tenant.company_id,
            id,
            query.page.unwrap_or(1),
            query.page_size.unwrap_or(25),
        )
        .await?;
    Ok(Json(history))
}

pub(crate) async fn download(
    Extension(service): Extension<Arc<DmsService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, DmsError> {
    let download = service
        .download(tenant.company_id, id, query.version_id)
        .await?;
    let filename = utf8_percent_encode(&download.metadata.file_name, NON_ALPHANUMERIC);
    let disposition = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{filename}"))
        .map_err(|_| DmsError::Unavailable)?;
    let mime_type =
        HeaderValue::from_str(&download.metadata.mime_type).map_err(|_| DmsError::Unavailable)?;
    let stream = stream::try_unfold(download.stream, |mut stream| async move {
        stream
            .try_next()
            .await
            .map(|chunk| chunk.map(|chunk| (chunk, stream)))
    });
    Ok((
        [
            (header::CONTENT_TYPE, mime_type),
            (header::CONTENT_DISPOSITION, disposition),
            (
                header::CONTENT_LENGTH,
                HeaderValue::from(download.metadata.file_size_bytes),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
