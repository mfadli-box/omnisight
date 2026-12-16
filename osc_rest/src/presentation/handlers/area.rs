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
use uuid::Uuid;

use crate::{
    application::use_cases::settings::SettingsService,
    domain::{
        entities::{
            rbac::RbacError,
            settings::{AreaDTO, AreaListQuery, AreaPage, CreateAreaRequest, UpdateAreaRequest},
        },
        AuthSession,
    },
    presentation::auth_input,
};

pub(crate) async fn list(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<AreaListQuery>, QueryRejection>,
) -> Result<Json<AreaPage>, RbacError> {
    let Query(query) = query.map_err(|_| RbacError::Invalid)?;
    Ok(Json(service.areas(actor, query).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    body: Result<Json<CreateAreaRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<AreaDTO>), Response> {
    let area = service
        .create_area(actor, auth_input(body)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(area)))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    Path(target): Path<Uuid>,
    body: Result<Json<UpdateAreaRequest>, JsonRejection>,
) -> Result<Json<AreaDTO>, Response> {
    service
        .update_area(actor, target, auth_input(body)?)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}
