use sqlx::{postgres::PgRow, PgPool, Postgres, QueryBuilder, Row, Transaction};
use uuid::Uuid;

use super::model::{
    ApprovalDTO, ApprovalDecisionRequest, DmsError, DocumentDTO, DocumentHistoryDTO,
    DocumentListQuery, DocumentPage, DocumentStatus, Revision, VersionDTO,
};

const DOCUMENT_FIELDS: &str = "doc_id, company_id, doc_number, title, category, status,
    current_version_id, owner_user_id, is_active, created_at";
const VERSION_FIELDS: &str = "version_id, version_number, file_name, file_size_bytes,
    mime_type, uploaded_by, change_log, created_at";

pub struct DmsRepository(pub PgPool);

pub(crate) struct NewVersion<'a> {
    pub id: Uuid,
    pub revision: Revision,
    pub path: &'a str,
    pub name: &'a str,
    pub size: i64,
    pub mime_type: &'a str,
    pub change_log: Option<&'a str>,
}

pub(crate) struct DownloadMetadata {
    pub version_id: Uuid,
    pub file_name: String,
    pub file_size_bytes: i64,
    pub mime_type: String,
}

pub(crate) enum SaveVersionError {
    RolledBack(DmsError),
    CommitUnknown,
}

impl From<DmsError> for SaveVersionError {
    fn from(error: DmsError) -> Self {
        Self::RolledBack(error)
    }
}

fn database_error(error: sqlx::Error) -> DmsError {
    tracing::error!(sqlstate = ?error.as_database_error().and_then(|error| error.code()),
        "DM01 PostgreSQL operation failed");
    DmsError::Unavailable
}

impl DmsRepository {
    async fn scoped(
        &self,
        company_id: Uuid,
        consistent_read: bool,
    ) -> Result<Transaction<'_, Postgres>, DmsError> {
        let mut tx = self.0.begin().await.map_err(database_error)?;
        if consistent_read {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        Ok(tx)
    }

    pub(crate) async fn list(
        &self,
        company_id: Uuid,
        filter: &DocumentListQuery,
    ) -> Result<DocumentPage, DmsError> {
        let mut tx = self.scoped(company_id, true).await?;
        let scope = |query: &mut QueryBuilder<Postgres>| {
            query
                .push(" FROM public.dat_dms_documents WHERE company_id = ")
                .push_bind(company_id);
            if let Some(status) = filter.status {
                query.push(" AND status = ").push_bind(status.as_str());
            }
            if let Some(category) = &filter.category {
                query.push(" AND category = ").push_bind(category.clone());
            }
        };
        let mut count = QueryBuilder::new("SELECT count(*)");
        scope(&mut count);
        let total = count
            .build_query_scalar()
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;
        let mut list = QueryBuilder::new(format!("SELECT {DOCUMENT_FIELDS}"));
        scope(&mut list);
        let size = i64::from(filter.page_size);
        list.push(" ORDER BY created_at DESC, doc_id DESC LIMIT ")
            .push_bind(size)
            .push(" OFFSET ")
            .push_bind((i64::from(filter.page) - 1) * size);
        let items = list
            .build()
            .try_map(document)
            .fetch_all(&mut *tx)
            .await
            .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(DocumentPage {
            items,
            page: filter.page,
            page_size: filter.page_size,
            total,
        })
    }

    pub(crate) async fn create(
        &self,
        company_id: Uuid,
        user_id: Uuid,
        title: &str,
        category: &str,
        dept_code: &str,
    ) -> Result<DocumentDTO, DmsError> {
        let mut tx = self.scoped(company_id, false).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO public.dat_dms_documents (company_id, doc_number, title, category, owner_user_id)
             VALUES ($1, public.generate_dms_doc_number($1, $2, $3), $4, $2, $5)
             RETURNING {DOCUMENT_FIELDS}"
        )))
        .bind(company_id)
        .bind(category)
        .bind(dept_code)
        .bind(title)
        .bind(user_id)
        .try_map(document)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(row)
    }

    pub(crate) async fn check_upload(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
    ) -> Result<(), DmsError> {
        let mut tx = self.scoped(company_id, false).await?;
        let allowed = sqlx::query_scalar::<_, bool>(
            "SELECT is_active AND status <> 'ARCHIVED' FROM public.dat_dms_documents
             WHERE company_id = $1 AND doc_id = $2",
        )
        .bind(company_id)
        .bind(doc_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        match allowed {
            None => Err(DmsError::NotFound),
            Some(false) => Err(DmsError::Conflict),
            Some(true) => Ok(()),
        }
    }

    pub(crate) async fn save_version(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        uploaded_by: Uuid,
        upload: NewVersion<'_>,
    ) -> Result<VersionDTO, SaveVersionError> {
        let mut tx = self.scoped(company_id, false).await?;
        let (current, status, active) = lock_document(&mut tx, company_id, doc_id).await?;
        if !active || status == "ARCHIVED" {
            return Err(DmsError::Conflict.into());
        }
        let previous = if let Some(id) = current {
            Some(
                sqlx::query_as::<_, (i32, i32)>(
                    "SELECT version_major, version_minor FROM public.dat_dms_versions
                     WHERE company_id = $1 AND doc_id = $2 AND version_id = $3",
                )
                .bind(company_id)
                .bind(doc_id)
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(database_error)?,
            )
        } else {
            None
        };
        let (major, minor) = next_version(previous, upload.revision)?;
        let version = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO public.dat_dms_versions (company_id, doc_id, version_id, version_major,
                version_minor, file_path, file_name, file_size_bytes, mime_type, change_log, uploaded_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING {VERSION_FIELDS}"
        )))
        .bind(company_id)
        .bind(doc_id)
        .bind(upload.id)
        .bind(major)
        .bind(minor)
        .bind(upload.path)
        .bind(upload.name)
        .bind(upload.size)
        .bind(upload.mime_type)
        .bind(upload.change_log)
        .bind(uploaded_by)
        .try_map(version)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        sqlx::query(
            "UPDATE public.dat_dms_documents SET current_version_id = $3, status = 'PENDING_REVIEW'
             WHERE company_id = $1 AND doc_id = $2",
        )
        .bind(company_id)
        .bind(doc_id)
        .bind(upload.id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(|error| {
            database_error(error);
            SaveVersionError::CommitUnknown
        })?;
        Ok(version)
    }

    pub(crate) async fn decide(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        approver: Uuid,
        request: ApprovalDecisionRequest,
    ) -> Result<DocumentDTO, DmsError> {
        let mut tx = self.scoped(company_id, false).await?;
        let (current, status, active) = lock_document(&mut tx, company_id, doc_id).await?;
        if !active
            || status != DocumentStatus::PendingReview.as_str()
            || current != Some(request.version_id)
        {
            return Err(DmsError::Conflict);
        }
        let status = request.decision.status().as_str();
        sqlx::query(
            "INSERT INTO public.trx_dms_approvals
                (company_id, doc_id, version_id, approver_user_id, status, comments)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(company_id)
        .bind(doc_id)
        .bind(request.version_id)
        .bind(approver)
        .bind(status)
        .bind(request.comments)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let document = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE public.dat_dms_documents SET status = $3 WHERE company_id = $1 AND doc_id = $2
             RETURNING {DOCUMENT_FIELDS}"
        )))
        .bind(company_id)
        .bind(doc_id)
        .bind(status)
        .try_map(document)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(document)
    }

    pub(crate) async fn history(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<DocumentHistoryDTO>, DmsError> {
        let mut tx = self.scoped(company_id, true).await?;
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM public.dat_dms_documents WHERE company_id = $1 AND doc_id = $2)",
        )
        .bind(company_id)
        .bind(doc_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        if !exists {
            return Err(DmsError::NotFound);
        }
        let size = i64::from(page_size);
        let history = sqlx::query(
            "SELECT v.doc_id, v.version_id, v.version_number, v.file_name, v.file_size_bytes,
                v.mime_type, v.uploaded_by, v.change_log, v.created_at, a.approval_id,
                a.approver_user_id, a.status, a.comments, a.action_at
             FROM public.dat_dms_versions v LEFT JOIN public.trx_dms_approvals a
                USING (company_id, doc_id, version_id)
             WHERE v.company_id = $1 AND v.doc_id = $2
             ORDER BY v.version_major DESC, v.version_minor DESC LIMIT $3 OFFSET $4",
        )
        .bind(company_id)
        .bind(doc_id)
        .bind(size)
        .bind((i64::from(page) - 1) * size)
        .try_map(|row: PgRow| {
            let approval = match row.try_get::<Option<Uuid>, _>("approval_id")? {
                Some(approval_id) => Some(ApprovalDTO {
                    approval_id,
                    approver_user_id: row.try_get("approver_user_id")?,
                    status: row.try_get("status")?,
                    comments: row.try_get("comments")?,
                    action_at: row.try_get("action_at")?,
                }),
                None => None,
            };
            Ok(DocumentHistoryDTO {
                doc_id: row.try_get("doc_id")?,
                version: version(row)?,
                approval,
            })
        })
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(history)
    }

    pub(crate) async fn download(
        &self,
        company_id: Uuid,
        doc_id: Uuid,
        version_id: Option<Uuid>,
    ) -> Result<DownloadMetadata, DmsError> {
        let mut tx = self.scoped(company_id, false).await?;
        let (version_id, file_name, file_size_bytes, mime_type) = sqlx::query_as(
            "SELECT v.version_id, v.file_name, v.file_size_bytes, v.mime_type
             FROM public.dat_dms_documents d JOIN public.dat_dms_versions v USING (company_id, doc_id)
             WHERE d.company_id = $1 AND d.doc_id = $2
               AND v.version_id = COALESCE($3, d.current_version_id)",
        )
        .bind(company_id)
        .bind(doc_id)
        .bind(version_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or(DmsError::NotFound)?;
        tx.commit().await.map_err(database_error)?;
        Ok(DownloadMetadata {
            version_id,
            file_name,
            file_size_bytes,
            mime_type,
        })
    }
}

async fn lock_document(
    tx: &mut Transaction<'_, Postgres>,
    company_id: Uuid,
    doc_id: Uuid,
) -> Result<(Option<Uuid>, String, bool), DmsError> {
    sqlx::query_as(
        "SELECT current_version_id, status, is_active FROM public.dat_dms_documents
         WHERE company_id = $1 AND doc_id = $2 FOR UPDATE",
    )
    .bind(company_id)
    .bind(doc_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(database_error)?
    .ok_or(DmsError::NotFound)
}

fn next_version(current: Option<(i32, i32)>, revision: Revision) -> Result<(i32, i32), DmsError> {
    match (current, revision) {
        (None, _) => Some((1, 0)),
        (Some((major, _)), Revision::Major) => major.checked_add(1).map(|next| (next, 0)),
        (Some((major, minor)), Revision::Minor) => minor.checked_add(1).map(|next| (major, next)),
    }
    .ok_or(DmsError::Conflict)
}

fn document(row: PgRow) -> Result<DocumentDTO, sqlx::Error> {
    Ok(DocumentDTO {
        doc_id: row.try_get("doc_id")?,
        company_id: row.try_get("company_id")?,
        doc_number: row.try_get("doc_number")?,
        title: row.try_get("title")?,
        category: row.try_get("category")?,
        status: row.try_get("status")?,
        current_version_id: row.try_get("current_version_id")?,
        owner_user_id: row.try_get("owner_user_id")?,
        is_active: row.try_get("is_active")?,
        created_at: row.try_get("created_at")?,
    })
}

fn version(row: PgRow) -> Result<VersionDTO, sqlx::Error> {
    Ok(VersionDTO {
        version_id: row.try_get("version_id")?,
        version_number: row.try_get("version_number")?,
        file_name: row.try_get("file_name")?,
        file_size_bytes: row.try_get("file_size_bytes")?,
        mime_type: row.try_get("mime_type")?,
        uploaded_by: row.try_get("uploaded_by")?,
        change_log: row.try_get("change_log")?,
        created_at: row.try_get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dms_versions_progress_numerically() {
        let first = next_version(None, Revision::Minor).unwrap();
        let second = next_version(Some(first), Revision::Minor).unwrap();
        let third = next_version(Some(second), Revision::Major).unwrap();
        assert_eq!((first, second, third), ((1, 0), (1, 1), (2, 0)));
        assert_eq!(next_version(Some((1, 9)), Revision::Minor), Ok((1, 10)));
        assert_eq!(
            next_version(Some((i32::MAX, 7)), Revision::Major),
            Err(DmsError::Conflict)
        );
    }
}
