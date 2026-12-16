use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
pub struct ProxyHostDTO {
    pub host_id: Uuid,
    pub company_id: Uuid,
    pub domain_name: String,
    pub upstream_url: String,
    pub upstreams: Vec<String>,
    pub ssl_enabled: bool,
    pub ssl_cert_path: Option<String>,
    pub ssl_key_path: Option<String>,
    pub is_active: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProxyHostRequest {
    pub domain_name: String,
    pub upstream_url: String,
    #[serde(default)]
    pub upstreams: Vec<String>,
    #[serde(default = "active")]
    pub is_active: bool,
}

fn active() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProxyHostRequest {
    pub upstream_url: Option<String>,
    pub upstreams: Option<Vec<String>>,
    pub ssl_enabled: Option<bool>,
    pub is_active: Option<bool>,
}

#[derive(Deserialize, Serialize)]
pub struct SslCertDTO {
    pub host_id: Uuid,
    pub domain_name: String,
    pub ssl_cert_path: String,
    pub ssl_enabled: bool,
}

#[derive(Deserialize, Serialize)]
pub struct NginxStatusDTO {
    pub config_valid: bool,
    pub reload_requested: bool,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostQuery {
    pub page: u32,
    pub page_size: u32,
}

impl Default for HostQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
        }
    }
}

#[derive(Serialize)]
pub struct HostPage {
    pub items: Vec<ProxyHostDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NginxError {
    Invalid,
    Forbidden,
    NotFound,
    Conflict,
    ConfigRejected,
    Unavailable,
    AcmeFailed,
    Internal,
}
