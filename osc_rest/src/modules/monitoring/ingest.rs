use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::Uuid;

pub enum IngestError {
    Unauthorized,
    InvalidPayload,
    Unavailable,
}

pub struct AuthenticatedSample<'a> {
    pub agent_id: &'a str,
    pub identity: AgentIdentity,
    pub nonce: String,
    pub sent_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, Copy)]
pub struct AgentIdentity {
    pub company_id: Uuid,
    pub credential_version: Uuid,
}

#[async_trait]
pub trait TelemetryRepository: Send + Sync {
    async fn identity(&self, agent_id: &str) -> Result<Option<AgentIdentity>, IngestError>;

    async fn record(
        &self,
        sample: AuthenticatedSample<'_>,
        payload: &Value,
    ) -> Result<(), IngestError>;
}

pub struct IngestTelemetryUseCase(pub Arc<dyn TelemetryRepository>);

#[derive(Deserialize)]
struct Metrics {
    #[serde(rename = "cpu_percent")]
    cpu: f64,
    memory_total_bytes: u64,
    memory_used_bytes: u64,
    disk_total_bytes: u64,
    disk_used_bytes: u64,
    #[serde(rename = "interfaces")]
    _interfaces: Vec<InterfaceCounters>,
}

#[derive(Deserialize)]
struct InterfaceCounters {
    #[serde(rename = "bytes_sent")]
    _bytes_sent: u64,
    #[serde(rename = "bytes_received")]
    _bytes_received: u64,
}

impl IngestTelemetryUseCase {
    pub async fn run(
        &self,
        sample: AuthenticatedSample<'_>,
        body: &[u8],
        validate_metrics: bool,
    ) -> Result<(), IngestError> {
        let mut fields: Map<String, Value> =
            serde_json::from_slice(body).map_err(|_| IngestError::InvalidPayload)?;
        if fields.get("agent_id").and_then(Value::as_str) != Some(sample.agent_id) {
            return Err(IngestError::InvalidPayload);
        }
        if fields.contains_key("event") {
            if !validate_metrics
                || fields.len() != 3
                || fields.get("event").and_then(Value::as_str) != Some("uninstall")
                || !fields
                    .get("deployment")
                    .and_then(Value::as_str)
                    .is_some_and(valid_deployment)
            {
                return Err(IngestError::InvalidPayload);
            }
            return self.0.record(sample, &Value::Object(fields)).await;
        }
        // Atribusi tenant berasal dari registry.
        fields.remove("company_id");
        fields.remove("area_id");
        fields.remove("server_id");
        validate_delivery(&fields)?;
        fields.insert(
            "clock_offset_seconds".into(),
            Value::from(sample.sent_at - chrono::Utc::now().timestamp()),
        );
        let payload = Value::Object(fields);
        if validate_metrics {
            let metrics =
                Metrics::deserialize(&payload).map_err(|_| IngestError::InvalidPayload)?;
            if !(0.0..=100.0).contains(&metrics.cpu)
                || metrics.memory_used_bytes > metrics.memory_total_bytes
                || metrics.disk_used_bytes > metrics.disk_total_bytes
            {
                return Err(IngestError::InvalidPayload);
            }
        }
        self.0.record(sample, &payload).await
    }
}

pub(crate) fn valid_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(super) fn valid_origin(origin: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(origin) else {
        return false;
    };
    origin.len() <= 300
        && url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && origin.starts_with("https://")
        && !origin[8..].contains(['/', '@', ' ', '\\'])
        && !origin.chars().any(char::is_control)
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AgentInfo {
    version: String,
    mode: String,
    primary: String,
    secondary: Option<String>,
    deployment: Option<String>,
}

fn valid_version(s: &str) -> bool {
    (2..=32).contains(&s.len())
        && s.starts_with('A')
        && s[1..]
            .split('.')
            .all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_deployment(marker: &str) -> bool {
    match marker.split(':').collect::<Vec<_>>().as_slice() {
        ["install", id] => Uuid::parse_str(id).is_ok(),
        ["upgrade", id, prior] => Uuid::parse_str(id).is_ok() && valid_version(prior),
        _ => false,
    }
}

fn validate_delivery(fields: &Map<String, Value>) -> Result<(), IngestError> {
    if fields.get("queue_depth").is_some_and(|v| {
        !matches!(v.as_u64(), Some(0..=86400)) || fields.get("buffered") == Some(&Value::Bool(true))
    }) {
        return Err(IngestError::InvalidPayload);
    }
    if ![
        "agent_info",
        "queue_depth",
        "active_endpoint",
        "endpoint_role",
        "sample_id",
        "buffered",
    ]
    .iter()
    .any(|k| fields.contains_key(*k))
    {
        return Ok(());
    }
    let text = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_str)
            .ok_or(IngestError::InvalidPayload)
    };
    let origin = text("active_endpoint")?;
    if let Some(raw) = fields.get("agent_info") {
        let info = AgentInfo::deserialize(raw).map_err(|_| IngestError::InvalidPayload)?;
        if !valid_version(&info.version)
            || !info.deployment.as_deref().is_none_or(valid_deployment)
            || !matches!(
                info.mode.as_str(),
                "windows_service" | "systemd" | "container" | "process"
            )
            || !valid_origin(&info.primary)
            || info.secondary.as_deref().is_some_and(|u| {
                !valid_origin(u)
                    || reqwest::Url::parse(u).ok() == reqwest::Url::parse(&info.primary).ok()
            })
            || fields.get("buffered") == Some(&Value::Bool(true))
            || match text("endpoint_role")? {
                "primary" => origin != info.primary,
                "secondary" => Some(origin) != info.secondary.as_deref(),
                _ => true,
            }
        {
            return Err(IngestError::InvalidPayload);
        }
    }
    if !valid_origin(origin)
        || !matches!(text("endpoint_role")?, "primary" | "secondary")
        || Uuid::parse_str(text("sample_id")?).is_err()
        || fields.get("buffered").is_some_and(|v| !v.is_boolean())
    {
        return Err(IngestError::InvalidPayload);
    }
    Ok(())
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    #[test]
    fn restrict_endpoint_to_https_origin() {
        let mut fields = serde_json::json!({"sample_id":Uuid::new_v4(),"active_endpoint":"https://[::1]:8443","endpoint_role":"primary"});
        assert!(validate_delivery(fields.as_object().unwrap()).is_ok());
        for url in [
            "http://example.org",
            "https://user@example.org",
            "https://example.org/path",
            "https://example.org?key=secret",
            "https://example.org#x",
        ] {
            fields["active_endpoint"] = Value::from(url);
            assert!(validate_delivery(fields.as_object().unwrap()).is_err());
        }
    }
}
