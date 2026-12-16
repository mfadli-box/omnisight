use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{OriginalUri, Path, Query, State},
    http::{HeaderMap, StatusCode, Uri},
    Extension, Json,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    infrastructure::security::hmac::{TelemetrySignature, VerifiedNonce},
    modules::monitoring::ingest::AuthenticatedSample,
    modules::monitoring::model::{
        CreateMonitorRequest, MonitorCheckLogDTO, MonitorDTO, MonitorMetrics, MonitorPage,
        ProbeTarget, UpdateMonitorRequest,
    },
    presentation::middleware::tenant::TenantContext,
};

use super::{
    repository::{MonitoringError, MonitoringRepository, TARGET_PAGE_SIZE},
    telemetry_handlers::{header, Receiver},
};

impl From<MonitoringError> for StatusCode {
    fn from(value: MonitoringError) -> Self {
        match value {
            MonitoringError::Unauthorized => Self::UNAUTHORIZED,
            MonitoringError::Invalid => Self::BAD_REQUEST,
            MonitoringError::NotFound => Self::NOT_FOUND,
            MonitoringError::Database => Self::SERVICE_UNAVAILABLE,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    page: Option<u32>,
    page_size: Option<u32>,
}

pub(crate) async fn list(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<MonitorPage>, StatusCode> {
    let page = query.page.unwrap_or(1);
    let size = query.page_size.unwrap_or(25);
    if page == 0 || !(1..=100).contains(&size) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(Json(repository.list(tenant.company_id, page, size).await?))
}

pub(crate) async fn create(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateMonitorRequest>,
) -> Result<(StatusCode, Json<MonitorDTO>), StatusCode> {
    let monitor = repository.create(tenant.company_id, request).await?;
    Ok((StatusCode::CREATED, Json(monitor)))
}

pub(crate) async fn update(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Json(request): Json<UpdateMonitorRequest>,
) -> Result<Json<MonitorDTO>, StatusCode> {
    Ok(Json(
        repository.update(tenant.company_id, id, request).await?,
    ))
}

#[derive(Deserialize)]
pub(crate) struct MetricsQuery {
    days: Option<u32>,
}

pub(crate) async fn metrics(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Query(query): Query<MetricsQuery>,
) -> Result<Json<MonitorMetrics>, StatusCode> {
    let days = query.days.unwrap_or(30);
    if !(1..=90).contains(&days) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(Json(repository.metrics(tenant.company_id, id, days).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetQuery {
    after: Option<Uuid>,
    allowed: Vec<ProbeTarget>,
}

#[derive(Serialize)]
pub(crate) struct TargetPage {
    items: Vec<MonitorDTO>,
    next: Option<Uuid>,
}

pub(crate) async fn targets(
    State(receiver): State<Arc<Receiver>>,
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<TargetPage>, StatusCode> {
    let nonce = verify_agent(&receiver, &headers, &uri, &body)?;
    let query: TargetQuery = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if query.allowed.is_empty()
        || query.allowed.len() > 128
        || query
            .allowed
            .iter()
            .any(|target| target.target_url.is_empty() || target.target_url.len() > 2048)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let items = repository
        .targets(sample(&receiver, &nonce), query.after, &query.allowed)
        .await?;
    let next = (items.len() == TARGET_PAGE_SIZE).then(|| items[TARGET_PAGE_SIZE - 1].monitor_id);
    Ok(Json(TargetPage { items, next }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    checks: Vec<MonitorCheckLogDTO>,
}

#[derive(Serialize)]
pub(crate) struct IngestResult {
    inserted: u64,
}

pub(crate) async fn ingest(
    State(receiver): State<Arc<Receiver>>,
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<IngestResult>, StatusCode> {
    let nonce = verify_agent(&receiver, &headers, &uri, &body)?;
    let batch: Batch = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !valid_batch(&batch, Utc::now()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let inserted = repository
        .ingest(sample(&receiver, &nonce), &batch.checks)
        .await?;
    Ok(Json(IngestResult { inserted }))
}

fn valid_batch(batch: &Batch, now: chrono::DateTime<Utc>) -> bool {
    (1..=256).contains(&batch.checks.len())
        && batch.checks.iter().all(|check| {
            !check.check_id.is_nil()
                && !check.monitor_id.is_nil()
                && check.checked_at >= now - Duration::days(30)
                && check.checked_at <= now + Duration::minutes(5)
                && (0..=60_000).contains(&check.response_time_ms)
                && check.status_code.is_none_or(|code| {
                    (100..=599).contains(&code) && check.is_up == (200..=399).contains(&code)
                })
        })
}

fn sample<'a>(receiver: &'a Receiver, nonce: &'a VerifiedNonce) -> AuthenticatedSample<'a> {
    AuthenticatedSample {
        agent_id: &receiver.agent_id,
        nonce: &nonce.key,
        expires_at: nonce.expires_at,
        require_registration: true,
    }
}

fn verify_agent(
    receiver: &Receiver,
    headers: &HeaderMap,
    uri: &Uri,
    body: &[u8],
) -> Result<VerifiedNonce, StatusCode> {
    let unauthorized = StatusCode::UNAUTHORIZED;
    let signed = TelemetrySignature {
        agent_id: header(headers, "x-agent-id")
            .filter(|id| *id == receiver.agent_id)
            .ok_or(unauthorized)?,
        timestamp: header(headers, "x-agent-timestamp").ok_or(unauthorized)?,
        nonce: header(headers, "x-agent-nonce").ok_or(unauthorized)?,
        signature: header(headers, "authorization")
            .and_then(|value| value.strip_prefix("HMAC-SHA256 "))
            .ok_or(unauthorized)?,
    };
    let path = uri
        .path_and_query()
        .map_or(uri.path(), |value| value.as_str());
    signed
        .verify_legacy(&receiver.key, path, body, Utc::now().timestamp())
        .ok_or(unauthorized)
}
