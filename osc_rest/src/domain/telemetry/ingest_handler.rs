use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub(crate) struct Telemetry {
    pub(crate) agent_id: String,
    pub(crate) company_id: Uuid,
    pub(crate) area_id: Uuid,
    pub(crate) store_id: String,
    pub(crate) company_code: String,
    pub(crate) area_code: String,
    pub(crate) timestamp: String,
    pub(crate) metrics: Metrics,
}

#[derive(Deserialize)]
pub(crate) struct Metrics {
    pub(crate) cpu_percent: f64,
    pub(crate) ram_used_bytes: i64,
    pub(crate) ram_total_bytes: i64,
    pub(crate) disk_used_percent: f64,
    pub(crate) network_rx_bytes: i64,
    pub(crate) network_tx_bytes: i64,
    pub(crate) disk_read_bytes: Option<i64>,
    pub(crate) disk_write_bytes: Option<i64>,
}

impl Telemetry {
    pub(crate) fn validated_micros(&self, now: i64) -> Option<i64> {
        let timestamp = chrono::DateTime::parse_from_rfc3339(&self.timestamp)
            .ok()?
            .timestamp_micros();
        let m = &self.metrics;
        (now.abs_diff(timestamp) <= 120_000_000
            && (0.0..=100.0).contains(&m.cpu_percent)
            && (0.0..=100.0).contains(&m.disk_used_percent)
            && m.ram_used_bytes >= 0
            && m.ram_total_bytes >= m.ram_used_bytes
            && m.network_rx_bytes >= 0
            && m.network_tx_bytes >= 0
            && m.disk_read_bytes.is_none_or(|value| value >= 0)
            && m.disk_write_bytes.is_none_or(|value| value >= 0))
        .then_some(timestamp)
    }
}
