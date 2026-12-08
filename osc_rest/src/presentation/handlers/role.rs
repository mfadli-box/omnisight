use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path},
    http::StatusCode,
    response::Response,
    Extension, Json,
};
use uuid::Uuid;

use crate::{
    application::rbac::RbacService,
    domain::{
        entities::rbac::{
            PermissionMatrixDTO, RbacError, ReplacePermissions, RoleDTO, RoleMetadataRequest,
            RoleOptions,
        },
        AuthSession,
    },
    presentation::auth_input,
};

pub(crate) async fn list(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<RoleDTO>>, RbacError> {
    Ok(Json(service.store.list_roles(session.company_id).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    input: Result<Json<RoleMetadataRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<RoleDTO>), Response> {
    let role = service
        .create_role(session, auth_input(input)?)
        .await
        .map_err(axum::response::IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(role)))
}

pub(crate) async fn options(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<RoleOptions>, RbacError> {
    Ok(Json(service.store.role_options(session).await?))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(role): Path<Uuid>,
    input: Result<Json<RoleMetadataRequest>, JsonRejection>,
) -> Result<Json<RoleDTO>, Response> {
    Ok(Json(
        service
            .update_role(session, role, auth_input(input)?)
            .await
            .map_err(axum::response::IntoResponse::into_response)?,
    ))
}

pub(crate) async fn remove(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(role): Path<Uuid>,
) -> Result<StatusCode, RbacError> {
    service.store.remove_role(session, role).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn permissions(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(role): Path<Uuid>,
) -> Result<Json<Vec<PermissionMatrixDTO>>, RbacError> {
    Ok(Json(
        service.store.permissions(session.company_id, role).await?,
    ))
}

pub(crate) async fn replace_permissions(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(role): Path<Uuid>,
    input: Result<Json<ReplacePermissions>, JsonRejection>,
) -> Result<Json<Vec<PermissionMatrixDTO>>, Response> {
    let input = auth_input(input)?;
    Ok(Json(
        service
            .replace_permissions(session, role, input.permissions)
            .await
            .map_err(axum::response::IntoResponse::into_response)?,
    ))
}
