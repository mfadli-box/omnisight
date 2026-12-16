use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PamProtocol {
    Ssh,
    Rdp,
    Browser,
}

impl PamProtocol {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Rdp => "rdp",
            Self::Browser => "browser",
        }
    }
    pub(crate) fn parse(code: &str) -> Option<Self> {
        match code {
            "ssh" => Some(Self::Ssh),
            "rdp" => Some(Self::Rdp),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub struct PamAssetDTO {
    pub asset_id: Uuid,
    pub company_id: Uuid,
    pub name: String,
    pub asset_type: String,
    pub host_ip: IpAddr,
    pub port: u16,
    pub protocol: PamProtocol,
    pub auth_type: String,
    pub is_active: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PamCredential {
    pub username: String,
    pub password: zeroize::Zeroizing<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatePamAssetRequest {
    pub name: String,
    pub asset_type: String,
    pub host_ip: IpAddr,
    pub port: u16,
    pub protocol: PamProtocol,
    pub credential: Option<PamCredential>,
}

#[derive(Serialize)]
pub struct PamSessionDTO {
    pub session_id: Uuid,
    pub company_id: Uuid,
    pub user_id: Uuid,
    pub asset_id: Uuid,
    pub protocol: PamProtocol,
    pub started_at: DateTime<Utc>,
    pub status: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartSessionRequest {
    pub asset_id: Uuid,
}

#[derive(Serialize)]
pub struct StartSessionResponse {
    pub session: PamSessionDTO,
    pub websocket_path: String,
    pub websocket_protocol: &'static str,
    pub websocket_ticket: String,
    pub ticket_expires_in_sec: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PamError {
    Invalid,
    Forbidden,
    NotFound,
    Conflict,
    Unavailable,
}

impl From<sqlx::Error> for PamError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
