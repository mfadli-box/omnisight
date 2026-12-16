use std::sync::Arc;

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
    application::use_cases::mcp::McpService,
    domain::{entities::mcp::*, AuthSession},
    presentation::auth_input,
};

impl IntoResponse for McpError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let code = match self {
            Self::Invalid => "invalid_request",
            Self::Denied => "permission_denied",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::RateLimited => "rate_limited",
            Self::Busy => "connector_busy",
            Self::Unavailable => "connector_unavailable",
            Self::Downstream => "downstream_error",
            Self::Timeout => "downstream_timeout",
            Self::Internal => "internal_error",
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}

pub(crate) async fn list(
    Extension(service): Extension<Arc<McpService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Page<McpToolDTO>>, McpError> {
    let Query(query) = query.map_err(|_| McpError::Invalid)?;
    service.tools(actor, query).await.map(Json)
}

pub(crate) async fn logs(
    Extension(service): Extension<Arc<McpService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Page<InvocationLog>>, McpError> {
    let Query(query) = query.map_err(|_| McpError::Invalid)?;
    service.logs(actor, query).await.map(Json)
}

pub(crate) async fn register(
    Extension(service): Extension<Arc<McpService>>,
    Extension(actor): Extension<AuthSession>,
    body: Result<Json<RegisterToolRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<McpToolDTO>), Response> {
    let tool = service
        .register(actor, auth_input(body)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(tool)))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<McpService>>,
    Extension(actor): Extension<AuthSession>,
    Path(tool): Path<Uuid>,
    body: Result<Json<UpdateToolRequest>, JsonRejection>,
) -> Result<Json<McpToolDTO>, Response> {
    service
        .update(actor, tool, auth_input(body)?)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}

pub(crate) async fn invoke(
    Extension(service): Extension<Arc<McpService>>,
    Extension(actor): Extension<AuthSession>,
    Path(tool): Path<Uuid>,
    body: Result<Json<InvokeToolRequest>, JsonRejection>,
) -> Result<Json<InvokeToolResponse>, Response> {
    auth_input(body)?;
    service
        .invoke(actor, tool)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}
