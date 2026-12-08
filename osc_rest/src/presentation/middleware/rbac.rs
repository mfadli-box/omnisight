use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use super::tenant::company;
use crate::{
    application::rbac::RbacService,
    domain::{
        entities::rbac::{Action, RbacError, Section},
        AuthSession,
    },
};

#[derive(Clone)]
pub(crate) struct PermissionCheck {
    pub service: Arc<RbacService>,
    pub section: Section,
    pub action: Action,
    pub platform_only: bool,
}

pub(crate) async fn require_permission(
    State(check): State<PermissionCheck>,
    request: Request,
    next: Next,
) -> Response {
    let (Some(session), Ok(company_id)) = (
        request.extensions().get::<AuthSession>(),
        company(request.headers()),
    ) else {
        return RbacError::Forbidden.into_response();
    };
    if session.company_id != company_id {
        return RbacError::Forbidden.into_response();
    }
    if check.platform_only
        && !matches!(
            check.service.store.is_platform_admin(*session).await,
            Ok(true)
        )
    {
        return RbacError::Forbidden.into_response();
    }
    match check
        .service
        .store
        .has_permission(session.user_id, company_id, check.section, check.action)
        .await
    {
        Ok(true) => next.run(request).await,
        _ => RbacError::Forbidden.into_response(),
    }
}

impl IntoResponse for RbacError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Forbidden => (StatusCode::FORBIDDEN, "permission_denied"),
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "conflict"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}
