use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, Query},
    http::StatusCode,
    response::Response,
    Extension, Json,
};
use uuid::Uuid;

use crate::{
    application::rbac::RbacService,
    domain::{
        entities::rbac::{
            AreaAccessChange, CreateUserRequest, DelegableArea, RbacError, UpdateUserRequest,
            UserDTO, UserFormOptions, UserListQuery, UserPage,
        },
        AuthSession,
    },
    presentation::auth_input,
};

pub(crate) async fn list(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Query(query): Query<UserListQuery>,
) -> Result<Json<UserPage>, RbacError> {
    Ok(Json(service.list_users(session.company_id, query).await?))
}

pub(crate) async fn options(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<UserFormOptions>, RbacError> {
    Ok(Json(service.store.user_form_options(session).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    input: Result<Json<CreateUserRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<UserDTO>), Response> {
    let user = service
        .create_user(session, auth_input(input)?)
        .await
        .map_err(axum::response::IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(user)))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(target): Path<Uuid>,
    input: Result<Json<UpdateUserRequest>, JsonRejection>,
) -> Result<Json<UserDTO>, Response> {
    Ok(Json(
        service
            .update_user(session, target, auth_input(input)?)
            .await
            .map_err(axum::response::IntoResponse::into_response)?,
    ))
}

pub(crate) async fn remove(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(target): Path<Uuid>,
) -> Result<StatusCode, RbacError> {
    service.store.remove_user(session, target).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn area_access(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(target): Path<Uuid>,
) -> Result<Json<Vec<DelegableArea>>, RbacError> {
    Ok(Json(service.store.area_access(session, target).await?))
}

pub(crate) async fn change_area_access(
    Extension(service): Extension<Arc<RbacService>>,
    Extension(session): Extension<AuthSession>,
    Path(target): Path<Uuid>,
    input: Result<Json<AreaAccessChange>, JsonRejection>,
) -> Result<StatusCode, Response> {
    service
        .change_area_access(session, target, auth_input(input)?)
        .await
        .map_err(axum::response::IntoResponse::into_response)?;
    Ok(StatusCode::NO_CONTENT)
}
