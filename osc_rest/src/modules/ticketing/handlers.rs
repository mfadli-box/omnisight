use std::sync::Arc;

use axum::{
    extract::{Path, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    application::rbac::RbacService,
    domain::entities::rbac::{Action, Section},
    modules::ticketing::{
        model::{
            AddCommentRequest, CreateTicketRequest, TicketCommentDTO, TicketDTO, TicketError,
            TicketListQuery, TicketPage, TicketScope, UpdateTicketStatusRequest,
        },
        service::TicketingService,
    },
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for TicketError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "permission_denied"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "invalid_ticket_transition"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}

fn scope(tenant: TenantContext) -> TicketScope {
    TicketScope {
        company_id: tenant.company_id,
        user_id: tenant.user_id,
    }
}

pub(crate) async fn list(
    Extension(service): Extension<Arc<TicketingService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<TicketListQuery>,
) -> Result<Json<TicketPage>, TicketError> {
    Ok(Json(service.list(scope(tenant), query).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<TicketingService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(input): Json<CreateTicketRequest>,
) -> Result<(StatusCode, Json<TicketDTO>), TicketError> {
    let ticket = service.create(scope(tenant), input).await?;
    Ok((StatusCode::CREATED, Json(ticket)))
}

pub(crate) async fn update_status(
    Extension(service): Extension<Arc<TicketingService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(ticket_id): Path<Uuid>,
    Json(input): Json<UpdateTicketStatusRequest>,
) -> Result<Json<TicketDTO>, TicketError> {
    Ok(Json(
        service
            .update_status(scope(tenant), ticket_id, input)
            .await?,
    ))
}

pub(crate) async fn add_comment(
    Extension(service): Extension<Arc<TicketingService>>,
    Extension(rbac): Extension<Arc<RbacService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(ticket_id): Path<Uuid>,
    Json(input): Json<AddCommentRequest>,
) -> Result<(StatusCode, Json<TicketCommentDTO>), TicketError> {
    let scope = scope(tenant);
    if input.is_internal
        && !matches!(
            rbac.store
                .has_permission(
                    scope.user_id,
                    scope.company_id,
                    Section::Ticketing,
                    Action::Update
                )
                .await,
            Ok(true)
        )
    {
        return Err(TicketError::Forbidden);
    }
    let comment = service.add_comment(scope, ticket_id, input).await?;
    Ok((StatusCode::CREATED, Json(comment)))
}
