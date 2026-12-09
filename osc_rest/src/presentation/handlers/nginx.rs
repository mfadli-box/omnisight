use std::{future::Future, sync::Arc};

use axum::{
    extract::{
        rejection::{JsonRejection, QueryRejection},
        Path, Query,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    application::use_cases::{audit::propagate_capture, nginx::NginxService},
    domain::{entities::nginx::*, AuthSession},
    presentation::auth_input,
};

impl IntoResponse for NginxError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_proxy_host"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "permission_denied"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "proxy_host_conflict"),
            Self::ConfigRejected => (StatusCode::UNPROCESSABLE_ENTITY, "nginx_config_rejected"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "nginx_unavailable"),
            Self::AcmeFailed => (StatusCode::BAD_GATEWAY, "acme_failed"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}

async fn finish_change<T: Send + 'static>(
    task: impl Future<Output = Result<T, NginxError>> + Send + 'static,
) -> Result<T, NginxError> {
    // Keep ownership of the rollout and rollback if the HTTP client disconnects.
    tokio::spawn(propagate_capture(task))
        .await
        .map_err(|_| NginxError::Internal)?
}

pub(crate) async fn list(
    Extension(service): Extension<Arc<NginxService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<HostQuery>, QueryRejection>,
) -> Result<Json<HostPage>, NginxError> {
    let Query(query) = query.map_err(|_| NginxError::Invalid)?;
    service.list(actor, query).await.map(Json)
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<NginxService>>,
    Extension(actor): Extension<AuthSession>,
    body: Result<Json<CreateProxyHostRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<ProxyHostDTO>), Response> {
    let input = auth_input(body)?;
    let host = finish_change(async move { service.create(actor, input).await })
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(host)))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<NginxService>>,
    Extension(actor): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    body: Result<Json<UpdateProxyHostRequest>, JsonRejection>,
) -> Result<Json<ProxyHostDTO>, Response> {
    let input = auth_input(body)?;
    finish_change(async move { service.update(actor, id, input).await })
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}

pub(crate) async fn delete(
    Extension(service): Extension<Arc<NginxService>>,
    Extension(actor): Extension<AuthSession>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, NginxError> {
    finish_change(async move { service.delete(actor, id).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn ssl(
    Extension(service): Extension<Arc<NginxService>>,
    Extension(actor): Extension<AuthSession>,
    Path(id): Path<Uuid>,
) -> Result<Json<SslCertDTO>, NginxError> {
    finish_change(async move { service.ssl(actor, id).await })
        .await
        .map(Json)
}

pub(crate) async fn test_config(
    Extension(service): Extension<Arc<NginxService>>,
) -> Result<Json<NginxStatusDTO>, NginxError> {
    service.check(false).await.map(Json)
}

pub(crate) async fn reload(
    Extension(service): Extension<Arc<NginxService>>,
) -> Result<Json<NginxStatusDTO>, NginxError> {
    finish_change(async move { service.check(true).await })
        .await
        .map(Json)
}
