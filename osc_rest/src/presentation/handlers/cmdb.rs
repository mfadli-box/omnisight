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

use crate::{
    application::use_cases::cmdb::CmdbService,
    domain::{
        entities::{cmdb::*, rbac::RbacError},
        AuthSession,
    },
    presentation::auth_input,
};

pub(crate) async fn list_stores(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<StoreListQuery>, QueryRejection>,
) -> Result<Json<StorePage>, RbacError> {
    let Query(query) = query.map_err(|_| RbacError::Invalid)?;
    Ok(Json(service.list_stores(actor, query).await?))
}

pub(crate) async fn store_options(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
) -> Result<Json<StoreOptions>, RbacError> {
    Ok(Json(service.0.store_options(actor).await?))
}

pub(crate) async fn store_details(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
    Path(code): Path<String>,
) -> Result<Json<StoreDetailsResponse>, RbacError> {
    Ok(Json(service.store_details(actor, &code).await?))
}

pub(crate) async fn create_store(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
    body: Result<Json<CreateStoreRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<StoreDTO>), Response> {
    let store = service
        .create_store(actor, auth_input(body)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(store)))
}

pub(crate) async fn update_store(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
    Path(code): Path<String>,
    body: Result<Json<UpdateStoreRequest>, JsonRejection>,
) -> Result<Response, Response> {
    let store = service
        .update_store(actor, &code, auth_input(body)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(match store {
        Some(store) => Json(store).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(crate) async fn list_servers(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
) -> Result<Json<Vec<ServerDTO>>, RbacError> {
    Ok(Json(service.0.list_servers(actor).await?))
}

pub(crate) async fn list_subnets(
    Extension(service): Extension<Arc<CmdbService>>,
    Extension(actor): Extension<AuthSession>,
) -> Result<Json<Vec<SubnetDTO>>, RbacError> {
    Ok(Json(service.0.list_subnets(actor).await?))
}
