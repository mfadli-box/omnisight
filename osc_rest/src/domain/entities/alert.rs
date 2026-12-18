use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricType {
    IsUp,
    ResponseTimeMs,
    StatusCode,
    CpuPercent,
    MemoryPercent,
    DiskPercent,
    NetworkBytesSent,
    NetworkBytesReceived,
}

impl MetricType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IsUp => "is_up",
            Self::ResponseTimeMs => "response_time_ms",
            Self::StatusCode => "status_code",
            Self::CpuPercent => "cpu_percent",
            Self::MemoryPercent => "memory_percent",
            Self::DiskPercent => "disk_percent",
            Self::NetworkBytesSent => "network_bytes_sent",
            Self::NetworkBytesReceived => "network_bytes_received",
        }
    }

    pub fn monitor_metric(self) -> bool {
        matches!(self, Self::IsUp | Self::ResponseTimeMs | Self::StatusCode)
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Condition {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
    Ne,
}

impl Condition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Eq => "eq",
            Self::Ne => "ne",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAlertRuleRequest {
    pub monitor_id: Option<Uuid>,
    pub agent_id: Option<String>,
    pub metric_type: MetricType,
    pub condition: Condition,
    pub threshold_value: f64,
    pub duration_sec: i32,
    pub max_sample_gap_sec: Option<i32>,
    pub is_active: Option<bool>,
}

impl CreateAlertRuleRequest {
    pub fn is_valid(&self) -> bool {
        self.threshold_value.is_finite()
            && (0..=86400).contains(&self.duration_sec)
            && self
                .max_sample_gap_sec
                .is_none_or(|gap| (1..=172800).contains(&gap))
            && if self.metric_type.monitor_metric() {
                self.monitor_id.is_some_and(|id| !id.is_nil()) && self.agent_id.is_none()
            } else {
                self.monitor_id.is_none()
                    && self.agent_id.as_ref().is_some_and(|id| {
                        (1..=128).contains(&id.len())
                            && id
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
                    })
            }
    }
}

#[derive(Serialize)]
pub struct AlertRuleDTO {
    pub rule_id: Uuid,
    pub company_id: Uuid,
    pub monitor_id: Option<Uuid>,
    pub agent_id: Option<String>,
    pub metric_type: String,
    pub condition: String,
    pub threshold_value: f64,
    pub duration_sec: i32,
    pub max_sample_gap_sec: i32,
    pub is_active: bool,
}

#[derive(Serialize)]
pub struct IncidentDTO {
    pub incident_id: Uuid,
    pub rule_id: Uuid,
    pub company_id: Uuid,
    pub status: String,
    pub triggered_at: DateTime<Utc>,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelType {
    Telegram,
    Whatsapp,
    Webhook,
}

impl ChannelType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Whatsapp => "whatsapp",
            Self::Webhook => "webhook",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "telegram" => Some(Self::Telegram),
            "whatsapp" => Some(Self::Whatsapp),
            "webhook" => Some(Self::Webhook),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateNotificationChannelRequest {
    #[serde(rename = "type")]
    pub kind: ChannelType,
    pub config: Value,
    pub is_active: Option<bool>,
}

#[derive(Serialize)]
pub struct NotificationChannelDTO {
    pub channel_id: Uuid,
    pub company_id: Uuid,
    #[serde(rename = "type")]
    pub kind: String,
    pub is_active: bool,
}

#[derive(Serialize, Deserialize)]
pub struct WebhookPayloadDTO {
    pub company_id: Uuid,
    pub incident_id: Uuid,
    pub rule_id: Uuid,
    pub monitor_id: Option<Uuid>,
    pub agent_id: Option<String>,
    pub status: Event,
    pub metric_type: String,
    pub observed_value: f64,
    pub threshold_value: f64,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event {
    Triggered,
    Resolved,
}

impl Event {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Triggered => "TRIGGERED",
            Self::Resolved => "RESOLVED",
        }
    }
}

#[derive(Debug)]
pub enum AlertError {
    OpenIncident,
    Invalid,
    NotFound,
    Conflict,
    Unavailable,
}

#[derive(Serialize)]
pub struct AlertPage<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}
