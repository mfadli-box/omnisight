use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::Serialize;

use crate::{
    application::{AuthService, MfaInput, MfaVerifyUseCase, RefreshInput, RefreshTokenUseCase},
    domain::{AuthSession, Error},
};

use middleware::tenant::company;
pub use middleware::tenant::tenant_middleware;
pub use router::router;
pub mod platform;
pub mod workspace;

struct ApiError(Error);

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
}

impl From<Error> for ApiError {
    fn from(value: Error) -> Self {
        Self(value)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, error) = match self.0 {
            Error::Denied => (StatusCode::UNAUTHORIZED, "authentication_failed"),
            Error::Forbidden => (StatusCode::FORBIDDEN, "company_access_denied"),
            Error::UnsafeHris => (StatusCode::FORBIDDEN, "hris_policy_denied"),
            Error::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "authentication_unavailable",
            ),
            Error::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "authentication_error"),
        };
        (status, Json(ErrorBody { error })).into_response()
    }
}

pub(crate) async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("valid header"),
    );
    response
}

pub(crate) fn auth_input<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
    input.map(|Json(value)| value).map_err(|rejection| {
        (
            rejection.status(),
            Json(ErrorBody {
                error: "invalid_request",
            }),
        )
            .into_response()
    })
}

async fn verify_mfa(
    State(auth): State<Arc<AuthService>>,
    headers: HeaderMap,
    input: Result<Json<MfaInput>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let company_id = company(&headers).map_err(IntoResponse::into_response)?;
    let input = auth_input(input)?;
    Ok(Json(
        MfaVerifyUseCase(&auth)
            .run(company_id, input)
            .await
            .map_err(|error| ApiError(error).into_response())?,
    ))
}

async fn refresh(
    State(auth): State<Arc<AuthService>>,
    headers: HeaderMap,
    input: Result<Json<RefreshInput>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let company_id = company(&headers).map_err(IntoResponse::into_response)?;
    let input = auth_input(input)?;
    Ok(Json(
        RefreshTokenUseCase(&auth)
            .run(company_id, input)
            .await
            .map_err(|error| ApiError(error).into_response())?,
    ))
}

async fn logout(
    State(auth): State<Arc<AuthService>>,
    Extension(session): Extension<AuthSession>,
) -> Result<StatusCode, ApiError> {
    auth.sessions.revoke(session).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;

pub mod handlers;
pub mod middleware;
pub mod router;
