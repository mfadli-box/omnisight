use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MonitorType {
    Http,
    Https,
    Tcp,
    Icmp,
    Dns,
}

impl MonitorType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Tcp => "tcp",
            Self::Icmp => "icmp",
            Self::Dns => "dns",
        }
    }
}

#[derive(Serialize)]
pub struct MonitorDTO {
    pub monitor_id: Uuid,
    pub company_id: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub target_url: String,
    pub interval_sec: i32,
    pub timeout_sec: i32,
    pub is_active: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeTarget {
    #[serde(rename = "type")]
    pub kind: MonitorType,
    pub target_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateMonitorRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: MonitorType,
    pub target_url: String,
    pub interval_sec: i32,
    pub timeout_sec: i32,
    pub is_active: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateMonitorRequest {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<MonitorType>,
    pub target_url: Option<String>,
    pub interval_sec: Option<i32>,
    pub timeout_sec: Option<i32>,
    pub is_active: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MonitorCheckLogDTO {
    pub check_id: Uuid,
    pub monitor_id: Uuid,
    pub status_code: Option<i32>,
    pub response_time_ms: i32,
    pub is_up: bool,
    pub checked_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct SystemMetricDTO {
    pub cpu_percent: f64,
    pub memory_total_bytes: u64,
    pub memory_used_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,
    #[serde(default)]
    pub interfaces: Vec<InterfaceMetricDTO>,
}

#[derive(Deserialize, Serialize)]
pub struct InterfaceMetricDTO {
    pub name: String,
    #[serde(default)]
    pub loopback: bool,
    pub bytes_sent: Option<u64>,
    pub bytes_received: Option<u64>,
}

#[derive(Serialize)]
pub struct MonitorPage {
    pub items: Vec<MonitorDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Serialize)]
pub struct MonitorStats {
    pub check_count: i64,
    pub up_count: i64,
    pub uptime_percentage: Option<f64>,
    pub average_response_time_ms: Option<f64>,
}

impl MonitorStats {
    pub fn from_totals(check_count: i64, up_count: i64, response_time_ms: i64) -> Self {
        Self {
            check_count,
            up_count,
            uptime_percentage: (check_count > 0)
                .then(|| 100.0 * up_count as f64 / check_count as f64),
            average_response_time_ms: (check_count > 0)
                .then(|| response_time_ms as f64 / check_count as f64),
        }
    }
}

#[derive(Serialize)]
pub struct DailyMetrics {
    pub day: NaiveDate,
    #[serde(flatten)]
    pub stats: MonitorStats,
}

#[derive(Serialize)]
pub struct MonitorMetrics {
    pub publication: Option<Publication>,
    pub monitor_id: Uuid,
    pub from_day: NaiveDate,
    pub through_day: NaiveDate,
    #[serde(flatten)]
    pub stats: MonitorStats,
    pub history: Vec<DailyMetrics>,
    pub latest_check: Option<MonitorCheckLogDTO>,
}

impl MonitorDTO {
    pub fn is_valid(&self) -> bool {
        let target = self.target_url.as_str();
        let host_or_ip = |host: &str| host.parse::<std::net::IpAddr>().is_ok() || dns_name(host);
        (1..=120).contains(&self.name.chars().count())
            && !self.name.chars().any(char::is_control)
            && (1..=86400).contains(&self.interval_sec)
            && (1..=30).contains(&self.timeout_sec)
            && self.timeout_sec <= self.interval_sec
            && (1..=2048).contains(&target.len())
            && !target
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            && match self.kind.as_str() {
                "http" | "https" => reqwest::Url::parse(target).is_ok_and(|url| {
                    let allowed_scheme = if self.kind == "https" {
                        target.starts_with("https://") && url.scheme() == "https"
                    } else {
                        (target.starts_with("http://") && url.scheme() == "http")
                            || (target.starts_with("https://") && url.scheme() == "https")
                    };
                    allowed_scheme
                        && url.host().is_some()
                        && !target
                            .split('/')
                            .nth(2)
                            .is_some_and(|authority| authority.contains('@'))
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.fragment().is_none()
                        && !target.contains('\\')
                        && url.port() != Some(0)
                }),
                "tcp" => target.rsplit_once(':').is_some_and(|(host, port)| {
                    let valid_host =
                        match host.strip_prefix('[').and_then(|ip| ip.strip_suffix(']')) {
                            Some(ip) => ip.parse::<std::net::Ipv6Addr>().is_ok(),
                            None => host.parse::<std::net::Ipv4Addr>().is_ok() || dns_name(host),
                        };
                    valid_host
                        && port.bytes().all(|b| b.is_ascii_digit())
                        && port.parse::<u16>().is_ok_and(|port| port > 0)
                }),
                "icmp" => host_or_ip(target),
                "dns" => target.parse::<std::net::IpAddr>().is_err() && dns_name(target),
                _ => false,
            }
    }

    pub fn apply_update(&mut self, request: UpdateMonitorRequest) {
        if let Some(name) = request.name {
            self.name = name.trim().to_owned();
        }
        if let Some(kind) = request.kind {
            self.kind = kind.as_str().to_owned();
        }
        if let Some(target) = request.target_url {
            self.target_url = target;
        }
        self.interval_sec = request.interval_sec.unwrap_or(self.interval_sec);
        self.timeout_sec = request.timeout_sec.unwrap_or(self.timeout_sec);
        self.is_active = request.is_active.unwrap_or(self.is_active);
    }
}

fn dns_name(value: &str) -> bool {
    let value = value.strip_suffix('.').unwrap_or(value);
    !value.is_empty()
        && value.len() <= 253
        && value.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

#[derive(Serialize)]
pub struct Publication {
    pub slug: Uuid,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationRequest {
    pub publish: bool,
    pub label: Option<String>,
}

#[derive(Serialize)]
pub struct PublicStatus {
    pub name: String,
    pub status: String,
}
