use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize)]
pub struct SecurityEventDTO {
    pub event_id: Uuid,
    pub company_id: Uuid,
    pub source_ip: String,
    pub attack_pattern: String,
    pub severity: String,
    pub raw_log: String,
    pub detected_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct BannedIpDTO {
    pub ban_id: Uuid,
    pub company_id: Uuid,
    pub ip_address: String,
    pub reason: String,
    pub jail_expires_at: DateTime<Utc>,
    pub is_active: bool,
    pub banned_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BanIpRequest {
    pub ip_address: IpAddr,
    pub reason: String,
    pub duration_sec: u32,
}

pub struct UnbanIpRequest {
    pub ip_address: IpAddr,
}

#[derive(Serialize)]
pub struct SiemSummaryDTO {
    pub events_last_24h: i64,
    pub active_bans: i64,
}

#[derive(Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Attack {
    SqlInjection,
    Xss,
    BruteForce,
    RateLimitAbuse,
    HttpErrorBurst,
}

impl Attack {
    pub fn code(self) -> &'static str {
        match self {
            Self::SqlInjection => "sql_injection",
            Self::Xss => "xss",
            Self::BruteForce => "brute_force",
            Self::RateLimitAbuse => "rate_limit_abuse",
            Self::HttpErrorBurst => "http_error_burst",
        }
    }

    pub fn threshold(self) -> usize {
        match self {
            Self::SqlInjection | Self::Xss => 2,
            Self::BruteForce => 5,
            Self::RateLimitAbuse => 10,
            Self::HttpErrorBurst => 30,
        }
    }

    pub fn auto_ban(self) -> bool {
        self != Self::HttpErrorBurst
    }
}

pub(crate) struct Detection {
    pub ip: IpAddr,
    pub attack: Attack,
    pub evidence: String,
}
