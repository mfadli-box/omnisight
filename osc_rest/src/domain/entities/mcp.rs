use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthType {
    None,
    Bearer,
    ApiKey,
}

impl AuthType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bearer => "bearer",
            Self::ApiKey => "api_key",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct McpToolDTO {
    pub tool_id: Uuid,
    pub company_id: Uuid,
    pub tool_name: String,
    pub endpoint_url: String,
    pub auth_type: AuthType,
    pub is_active: bool,
    pub rate_limit_per_min: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterToolRequest {
    pub tool_name: String,
    pub endpoint_url: String,
    pub auth_type: AuthType,
    pub api_key: Option<String>,
    pub rate_limit_per_min: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateToolRequest {
    pub api_key: Option<String>,
    pub is_active: Option<bool>,
    pub rate_limit_per_min: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvokeToolRequest {}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Ok,
    Degraded,
    Unavailable,
}

#[derive(Deserialize, Serialize)]
pub struct InvokeToolResponse {
    pub log_id: Uuid,
    pub tool_id: Uuid,
    pub status: HealthStatus,
    pub duration_ms: i32,
}

#[derive(Deserialize, Serialize)]
pub struct InvocationLog {
    pub log_id: Uuid,
    pub tool_id: Uuid,
    pub user_id: Uuid,
    pub request_payload: Value,
    pub response_status: Option<i32>,
    pub duration_ms: Option<i32>,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PageQuery {
    pub page: u32,
    pub page_size: u32,
}

impl Default for PageQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
        }
    }
}

#[derive(Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum McpError {
    Invalid,
    Denied,
    NotFound,
    Conflict,
    RateLimited,
    Busy,
    Unavailable,
    Downstream,
    Timeout,
    Internal,
}

impl McpError {
    pub fn status(&self) -> u16 {
        match self {
            Self::Invalid => 400,
            Self::Denied => 403,
            Self::NotFound => 404,
            Self::Conflict => 409,
            Self::RateLimited => 429,
            Self::Busy | Self::Unavailable => 503,
            Self::Downstream => 502,
            Self::Timeout => 504,
            Self::Internal => 500,
        }
    }
}
