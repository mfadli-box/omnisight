use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Serialize)]
pub struct AuditLogDTO {
    pub log_id: Uuid,
    pub company_id: Uuid,
    pub user_id: Option<Uuid>,
    pub action_type: String,
    pub module_code: String,
    pub resource_id: String,
    pub old_state: Option<Value>,
    pub new_state: Option<Value>,
    pub ip_address: Option<IpAddr>,
    pub user_agent: Option<String>,
    pub duration_ms: Option<i32>,
    pub http_status: Option<i16>,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuditQueryParam {
    pub company_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub action_type: Option<String>,
    pub module_code: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub page: u32,
    pub limit: u32,
}

impl Default for AuditQueryParam {
    fn default() -> Self {
        Self {
            company_id: None,
            user_id: None,
            action_type: None,
            module_code: None,
            start_date: None,
            end_date: None,
            page: 1,
            limit: 25,
        }
    }
}

#[derive(Serialize)]
pub struct AuditPage {
    pub items: Vec<AuditLogDTO>,
    pub page: u32,
    pub limit: u32,
    pub total: i64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct JsonDiffDTO {
    pub path: String,
    // Skip absent sides so explicit JSON null stays distinct from a missing field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_value: Option<Value>,
}

#[derive(Serialize)]
pub struct AuditDetail {
    #[serde(flatten)]
    pub log: AuditLogDTO,
    pub diff: Vec<JsonDiffDTO>,
}

pub struct AuditEvent {
    pub log_id: Uuid,
    pub company_id: Uuid,
    pub user_id: Option<Uuid>,
    pub action_type: &'static str,
    pub module_code: &'static str,
    pub resource_id: String,
    pub old_state: Option<Value>,
    pub new_state: Option<Value>,
    pub ip_address: Option<IpAddr>,
    pub user_agent: Option<String>,
    pub duration_ms: i32,
    pub http_status: i16,
    pub created_at: DateTime<Utc>,
}
