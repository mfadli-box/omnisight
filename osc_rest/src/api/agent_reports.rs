use super::agent::AgentState;
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Deserialize)]
struct Report<T> {
    agent_id: String,
    timestamp: String,
    #[serde(flatten)]
    data: T,
}

fn time(value: &str) -> Result<f64, StatusCode> {
    let micros = DateTime::parse_from_rfc3339(value)
        .map_err(|_| StatusCode::BAD_REQUEST)?
        .timestamp_micros();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .as_micros() as i64;
    if now.abs_diff(micros) > 120_000_000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(micros as f64 / 1_000_000.0)
}

async fn authenticate<T: serde::de::DeserializeOwned>(
    state: &AgentState,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<(super::agent::Assignment, f64, T), StatusCode> {
    let assignment = state.authenticate_report(headers, body).await?;
    let report: Report<T> = serde_json::from_slice(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if report.agent_id != assignment.agent_id
        || headers.get("x-agent-company-id").is_some_and(|header| {
            header
                .to_str()
                .ok()
                .and_then(|value| Uuid::parse_str(value).ok())
                != Some(assignment.company_id)
        })
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok((assignment, time(&report.timestamp)?, report.data))
}

#[derive(Deserialize)]
struct Probes {
    results: Vec<ProbeResult>,
}

#[derive(Deserialize)]
pub(crate) struct ProbeResult {
    pub(crate) target_id: Uuid,
    pub(crate) status: String,
    pub(crate) latency_ms: i32,
    pub(crate) http_status_code: Option<i32>,
    pub(crate) ssl_days_remaining: Option<i32>,
    checked_at: String,
}

impl ProbeResult {
    pub(crate) fn checked_at_seconds(&self) -> f64 {
        DateTime::parse_from_rfc3339(&self.checked_at)
            .expect("validated timestamp")
            .timestamp_micros() as f64
            / 1_000_000.0
    }
}

pub(crate) async fn probes(
    State(state): State<AgentState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let (assignment, timestamp, mut report) =
        authenticate::<Probes>(&state, &headers, &body).await?;
    if report.results.is_empty() || report.results.len() > 1000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    report
        .results
        .sort_unstable_by_key(|result| result.target_id);
    if report
        .results
        .windows(2)
        .any(|pair| pair[0].target_id == pair[1].target_id)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    for result in &report.results {
        if time(&result.checked_at)? > timestamp
            || !matches!(
                result.status.as_str(),
                "UP" | "DOWN" | "TIMEOUT" | "SSL_WARN"
            )
            || !(0..=25_000).contains(&result.latency_ms)
            || result
                .http_status_code
                .is_some_and(|code| !(100..=599).contains(&code))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let mut tx = state.db.begin().await.map_err(unavailable)?;
    for result in &report.results {
        if !crate::service::uptime_checker::record_agent_probe(
            &mut tx,
            assignment.company_id,
            assignment.server_id,
            result,
        )
        .await
        .map_err(unavailable)?
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Incident {
    container_id: String,
    #[serde(default)]
    name: String,
    action: String,
    oom_killed: bool,
    #[serde(default)]
    exit_code: i32,
}

#[derive(Deserialize)]
struct Metrics {
    containers: Option<Vec<ContainerMetric>>,
}

#[derive(Deserialize, Serialize)]
struct ContainerMetric {
    container_id: String,
    #[serde(default)]
    name: String,
    cpu_percent: f64,
    memory_used_bytes: i64,
    memory_limit_bytes: i64,
}

fn valid_container(id: &str, name: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && name.len() <= 255
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

pub(crate) async fn docker_incident(
    State(state): State<AgentState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let (assignment, timestamp, event) = authenticate::<Incident>(&state, &headers, &body).await?;
    if !valid_container(&event.container_id, &event.name)
        || !matches!(event.action.as_str(), "die" | "oom" | "restart")
        || event.oom_killed != (event.action == "oom")
        || !(0..=255).contains(&event.exit_code)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let key = format!(
        "{}/{}/{}",
        assignment.server_id, event.container_id, event.action
    );
    let result = sqlx::query("INSERT INTO log_container_stack_event
        (stack_name,action,status,error_message,created_at,source_event_key,source_server_id)
        VALUES ($1,$2,$3,$4,to_timestamp($5),$6,$7) ON CONFLICT(created_at,source_event_key) DO NOTHING")
        .bind(if event.name.is_empty() { &event.container_id } else { &event.name })
        .bind(event.action.to_uppercase()).bind(if event.oom_killed || event.exit_code != 0 { "FAILED" } else { "SUCCESS" })
        .bind(format!("exit_code={}",event.exit_code)).bind(timestamp).bind(key).bind(assignment.server_id)
        .execute(&state.db).await.map_err(unavailable)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn docker_metrics(
    State(state): State<AgentState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let (assignment, timestamp, report) = authenticate::<Metrics>(&state, &headers, &body).await?;
    let containers = report.containers.unwrap_or_default();
    if containers.len() > 1000
        || containers.iter().any(|m| {
            !valid_container(&m.container_id, &m.name)
                || !m.cpu_percent.is_finite()
                || m.cpu_percent < 0.0
                || m.memory_used_bytes < 0
                || m.memory_limit_bytes < 0
        })
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let result = sqlx::query("INSERT INTO trx_agent_docker_metrics AS m(server_id,sampled_at,containers)
        VALUES ($1,to_timestamp($2),$3) ON CONFLICT(server_id) DO UPDATE SET sampled_at=excluded.sampled_at,
        containers=excluded.containers WHERE m.sampled_at < excluded.sampled_at")
        .bind(assignment.server_id).bind(timestamp).bind(sqlx::types::Json(containers))
        .execute(&state.db).await.map_err(unavailable)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn unavailable(_: sqlx::Error) -> StatusCode {
    tracing::error!("agent report persistence failed");
    StatusCode::SERVICE_UNAVAILABLE
}
