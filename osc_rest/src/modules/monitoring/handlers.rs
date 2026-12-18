use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{OriginalUri, Path, Query, State},
    http::{HeaderMap, StatusCode},
    Extension, Json,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    modules::monitoring::model::{
        CreateMonitorRequest, MonitorCheckLogDTO, MonitorDTO, MonitorMetrics, MonitorPage,
        ProbeTarget, UpdateMonitorRequest,
    },
    presentation::middleware::tenant::TenantContext,
};

use super::{
    repository::{MonitoringError, MonitoringRepository, TARGET_PAGE_SIZE},
    telemetry_handlers::Receiver,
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
    let sample = receiver.authenticate(&headers, Some(&uri), &body).await?;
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
        .targets(sample, query.after, &query.allowed)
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
    let sample = receiver.authenticate(&headers, Some(&uri), &body).await?;
    let batch: Batch = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !valid_batch(&batch, Utc::now()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let inserted = repository.ingest(sample, &batch.checks).await?;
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

pub(crate) async fn publication(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Extension(tenant): Extension<TenantContext>,
    Extension(actor): Extension<crate::domain::AuthSession>,
    Path(id): Path<Uuid>,
    Json(input): Json<super::model::PublicationRequest>,
) -> Result<Json<Option<super::model::Publication>>, StatusCode> {
    let label = input.label.as_deref().unwrap_or_default().trim();
    if input.publish
        && (!(1..=80).contains(&label.chars().count()) || label.chars().any(char::is_control))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(Json(
        repository
            .publish(
                tenant.company_id,
                actor.user_id,
                id,
                input.publish.then_some(label),
            )
            .await?,
    ))
}

pub(crate) async fn public_status(
    Extension(repository): Extension<Arc<MonitoringRepository>>,
    Path(slug): Path<String>,
) -> Result<Json<super::model::PublicStatus>, StatusCode> {
    let id = slug.parse::<Uuid>().map_err(|_| StatusCode::NOT_FOUND)?;
    Ok(Json(repository.public_status(id).await?))
}
