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
            settings::{
                CompanyDTO, CompanyListQuery, CreateCompanyRequest, SettingsOptions,
                UpdateCompanyRequest,
            },
        },
        AuthSession,
    },
    presentation::auth_input,
};

pub(crate) async fn list(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<CompanyListQuery>, QueryRejection>,
) -> Result<Json<Vec<CompanyDTO>>, RbacError> {
    let Query(query) = query.map_err(|_| RbacError::Invalid)?;
    Ok(Json(service.store.companies(actor, query).await?))
}

pub(crate) async fn options(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
) -> Result<Json<SettingsOptions>, RbacError> {
    Ok(Json(service.store.options(actor).await?))
}

pub(crate) async fn create(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    body: Result<Json<CreateCompanyRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<CompanyDTO>), Response> {
    let company = service
        .create_company(actor, auth_input(body)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(company)))
}

pub(crate) async fn update(
    Extension(service): Extension<Arc<SettingsService>>,
    Extension(actor): Extension<AuthSession>,
    Path(target): Path<Uuid>,
    body: Result<Json<UpdateCompanyRequest>, JsonRejection>,
) -> Result<Json<CompanyDTO>, Response> {
    service
        .update_company(actor, target, auth_input(body)?)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}
