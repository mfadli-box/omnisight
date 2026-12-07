use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Map, Value};

pub enum IngestError {
    Unauthorized,
    InvalidPayload,
    Unavailable,
}

pub struct AuthenticatedSample<'a> {
    pub agent_id: &'a str,
    pub nonce: &'a str,
    pub expires_at: i64,
    pub require_registration: bool,
}

#[async_trait]
pub trait TelemetryRepository: Send + Sync {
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
    ) -> Result<(), IngestError> {
        let mut fields: Map<String, Value> =
            serde_json::from_slice(body).map_err(|_| IngestError::InvalidPayload)?;
        if fields.get("agent_id").and_then(Value::as_str) != Some(sample.agent_id) {
            return Err(IngestError::InvalidPayload);
        }
        // Atribusi tenant berasal dari registry.
        fields.remove("company_id");
        fields.remove("area_id");
        let payload = Value::Object(fields);
        if sample.require_registration {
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
