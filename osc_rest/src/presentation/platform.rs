use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    application::{
        use_cases::platform::{
            CreateCompany, PlatformError, PlatformService, PlatformStore, TenantAdminInput,
            UpdateCompany,
        },
        Security,
    },
    domain::traits::hris_repository::HrisClient,
};

use super::{auth_input, middleware::tenant::bearer, no_store, ApiError};

pub fn router(
    store: Arc<dyn PlatformStore>,
    security: Arc<dyn Security>,
    hris: Arc<dyn HrisClient>,
) -> Router {
    Router::new()
        .route("/api/v1/platform/login", post(login))
        .route("/api/v1/platform/logout", post(logout))
        .route(
            "/api/v1/platform/companies",
            get(companies).post(create_company),
        )
        .route(
            "/api/v1/platform/companies/{company_id}",
            patch(update_company),
        )
        .route(
            "/api/v1/platform/companies/{company_id}/super-admins",
            post(create_tenant_super_admin),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(Arc::new(PlatformService {
            store,
            security,
            hris,
        }))
}

#[derive(Deserialize)]
struct Login {
    password: String,
    mfa_code: String,
}

async fn login(
    State(service): State<Arc<PlatformService>>,
    input: Result<Json<Login>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let input = auth_input(input)?;
    let token = service
        .login(input.password, input.mfa_code)
        .await
        .map_err(|error| ApiError(error).into_response())?;
    Ok(Json(json!({ "access_token": token, "expires_in": 600 })))
}

async fn companies(
    State(service): State<Arc<PlatformService>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let claims = service.claims(&bearer(&headers)?)?;
    service
        .store
        .companies(&claims)
        .await
        .map(Json)
        .map_err(ApiError)
}

async fn create_company(
    State(service): State<Arc<PlatformService>>,
    headers: HeaderMap,
    input: Result<Json<CreateCompany>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let claims = bearer(&headers)
        .and_then(|token| service.claims(&token).map_err(ApiError))
        .map_err(IntoResponse::into_response)?;
    let id = service
        .create_company(claims, auth_input(input)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(json!({ "company_id": id }))))
}

async fn update_company(
    State(service): State<Arc<PlatformService>>,
    headers: HeaderMap,
    Path(target): Path<Uuid>,
    input: Result<Json<UpdateCompany>, JsonRejection>,
) -> Result<StatusCode, Response> {
    let claims = bearer(&headers)
        .and_then(|token| service.claims(&token).map_err(ApiError))
        .map_err(IntoResponse::into_response)?;
    service
        .update_company(claims, target, auth_input(input)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_tenant_super_admin(
    State(service): State<Arc<PlatformService>>,
    headers: HeaderMap,
    Path(target): Path<Uuid>,
    input: Result<Json<TenantAdminInput>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let claims = bearer(&headers)
        .and_then(|token| service.claims(&token).map_err(ApiError))
        .map_err(IntoResponse::into_response)?;
    let id = service
        .create_tenant_super_admin(claims, target, auth_input(input)?)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok((StatusCode::CREATED, Json(json!({"user_id": id}))))
}

impl IntoResponse for PlatformError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Auth(error) => return ApiError(error).into_response(),
            Self::Conflict => (StatusCode::CONFLICT, "already_exists"),
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}

async fn logout(
    State(service): State<Arc<PlatformService>>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let claims = service.claims(&bearer(&headers)?)?;
    service.store.logout(&claims).await.map_err(ApiError)?;
    Ok(StatusCode::NO_CONTENT)
}
