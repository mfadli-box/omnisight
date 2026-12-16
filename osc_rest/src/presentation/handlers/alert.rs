use std::sync::Arc;

use axum::{
    extract::{Path, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    application::use_cases::alert::AlertService,
    domain::entities::alert::{
        AlertError, AlertPage, AlertRuleDTO, CreateAlertRuleRequest,
        CreateNotificationChannelRequest, IncidentDTO, NotificationChannelDTO,
    },
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for AlertError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_alert_configuration"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "incident_already_resolved"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "alerting_unavailable"),
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}

#[derive(Deserialize)]
pub(crate) struct Pagination {
    page: Option<u32>,
    page_size: Option<u32>,
}

impl Pagination {
    fn validated(self) -> Result<(u32, u32), AlertError> {
        let page = self.page.unwrap_or(1);
        let size = self.page_size.unwrap_or(25);
        if page == 0 || !(1..=100).contains(&size) {
            return Err(AlertError::Invalid);
        }
        Ok((page, size))
    }
}

pub(crate) async fn rules(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<Pagination>,
) -> Result<Json<AlertPage<AlertRuleDTO>>, AlertError> {
    let (page, size) = query.validated()?;
    Ok(Json(service.rules(tenant.company_id, page, size).await?))
}

pub(crate) async fn create_rule(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateAlertRuleRequest>,
) -> Result<(StatusCode, Json<AlertRuleDTO>), AlertError> {
    Ok((
        StatusCode::CREATED,
        Json(service.create_rule(tenant.company_id, request).await?),
    ))
}

pub(crate) async fn incidents(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<Pagination>,
) -> Result<Json<AlertPage<IncidentDTO>>, AlertError> {
    let (page, size) = query.validated()?;
    Ok(Json(
        service.incidents(tenant.company_id, page, size).await?,
    ))
}

pub(crate) async fn acknowledge(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<IncidentDTO>, AlertError> {
    Ok(Json(service.acknowledge(tenant.company_id, id).await?))
}

pub(crate) async fn channels(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<Pagination>,
) -> Result<Json<AlertPage<NotificationChannelDTO>>, AlertError> {
    let (page, size) = query.validated()?;
    Ok(Json(service.channels(tenant.company_id, page, size).await?))
}

pub(crate) async fn create_channel(
    Extension(service): Extension<Arc<AlertService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateNotificationChannelRequest>,
) -> Result<(StatusCode, Json<NotificationChannelDTO>), AlertError> {
    Ok((
        StatusCode::CREATED,
        Json(service.create_channel(tenant.company_id, request).await?),
    ))
}
