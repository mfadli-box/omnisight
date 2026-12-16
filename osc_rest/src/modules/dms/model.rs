use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocumentStatus {
    Draft,
    PendingReview,
    Approved,
    Rejected,
    Archived,
}

impl DocumentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::PendingReview => "PENDING_REVIEW",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
            Self::Archived => "ARCHIVED",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DocumentDTO {
    pub doc_id: Uuid,
    pub company_id: Uuid,
    pub doc_number: String,
    pub title: String,
    pub category: String,
    pub status: String,
    pub current_version_id: Option<Uuid>,
    pub owner_user_id: Uuid,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDocumentRequest {
    pub title: String,
    #[serde(alias = "category_code")]
    pub category: String,
    pub dept_code: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Revision {
    Major,
    Minor,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadVersionRequest {
    pub revision: Revision,
    pub change_log: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalDecision {
    Approved,
    Rejected,
}

impl ApprovalDecision {
    pub fn status(self) -> DocumentStatus {
        match self {
            Self::Approved => DocumentStatus::Approved,
            Self::Rejected => DocumentStatus::Rejected,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalDecisionRequest {
    pub version_id: Uuid,
    pub decision: ApprovalDecision,
    pub comments: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct VersionDTO {
    pub version_id: Uuid,
    pub version_number: String,
    pub file_name: String,
    pub file_size_bytes: i64,
    pub mime_type: String,
    pub uploaded_by: Uuid,
    pub change_log: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct ApprovalDTO {
    pub approval_id: Uuid,
    pub approver_user_id: Uuid,
    pub status: String,
    pub comments: Option<String>,
    pub action_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct DocumentHistoryDTO {
    pub doc_id: Uuid,
    #[serde(flatten)]
    pub version: VersionDTO,
    pub approval: Option<ApprovalDTO>,
}

#[derive(Serialize)]
pub struct DocumentPage {
    pub items: Vec<DocumentDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DocumentListQuery {
    pub page: u32,
    pub page_size: u32,
    pub status: Option<DocumentStatus>,
    pub category: Option<String>,
}

impl Default for DocumentListQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
            status: None,
            category: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmsError {
    Invalid,
    NotFound,
    Conflict,
    TooLarge,
    Unavailable,
}
