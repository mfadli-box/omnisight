use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::entities::rbac::nullable;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TicketPriority {
    Low,
    Medium,
    High,
    Critical,
}

impl TicketPriority {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TicketCategory {
    Hardware,
    Software,
    Network,
    AccessRequest,
}

impl TicketCategory {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Hardware => "HARDWARE",
            Self::Software => "SOFTWARE",
            Self::Network => "NETWORK",
            Self::AccessRequest => "ACCESS_REQUEST",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TicketStatus {
    Open,
    InProgress,
    Resolved,
    Closed,
}

impl TicketStatus {
    pub(crate) fn allows_change_from(self, current: &str) -> bool {
        (current == self.as_str() && current != "CLOSED")
            || matches!(
                (current, self),
                ("OPEN", Self::InProgress)
                    | ("IN_PROGRESS", Self::Resolved)
                    | ("RESOLVED", Self::Closed)
            )
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::InProgress => "IN_PROGRESS",
            Self::Resolved => "RESOLVED",
            Self::Closed => "CLOSED",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct TicketDTO {
    pub ticket_id: Uuid,
    pub company_id: Uuid,
    pub store_id: Option<String>,
    pub ticket_number: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub priority: String,
    pub status: String,
    pub reporter_user_id: Uuid,
    pub assignee_user_id: Option<Uuid>,
    pub response_due_at: DateTime<Utc>,
    pub resolution_due_at: DateTime<Utc>,
    pub first_response_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub is_sla_breached: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTicketRequest {
    pub store_id: Option<String>,
    pub title: String,
    pub description: String,
    pub category: TicketCategory,
    pub priority: TicketPriority,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTicketStatusRequest {
    pub status: TicketStatus,
    #[serde(default, deserialize_with = "nullable")]
    pub assignee_user_id: Option<Option<Uuid>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddCommentRequest {
    pub comment_text: String,
    #[serde(default)]
    pub is_internal: bool,
}

#[derive(Deserialize, Serialize)]
pub struct SlaPolicyDTO {
    pub policy_id: Uuid,
    pub company_id: Uuid,
    pub priority: String,
    pub target_response_mins: i32,
    pub target_resolution_mins: i32,
    pub is_active: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct TicketCommentDTO {
    pub comment_id: Uuid,
    pub ticket_id: Uuid,
    pub author_user_id: Uuid,
    pub comment_text: String,
    pub is_internal: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TicketListQuery {
    pub page: u32,
    pub page_size: u32,
    pub status: Option<TicketStatus>,
    pub priority: Option<TicketPriority>,
    pub category: Option<TicketCategory>,
    pub assignee_user_id: Option<Uuid>,
    pub store_id: Option<String>,
}

impl Default for TicketListQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
            status: None,
            priority: None,
            category: None,
            assignee_user_id: None,
            store_id: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct TicketPage {
    pub items: Vec<TicketDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Clone, Copy)]
pub(crate) struct TicketScope {
    pub company_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Debug)]
pub(crate) enum TicketError {
    Invalid,
    Forbidden,
    NotFound,
    Conflict,
    Unavailable,
}
