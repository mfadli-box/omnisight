use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
    Extension, Json, Router,
};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    application::{
        AuthService, LoginInput, LoginUseCase, MfaInput, MfaVerifyUseCase, RefreshInput,
        RefreshTokenUseCase,
    },
    domain::{AuthSession, Error},
};

pub fn router(auth: Arc<AuthService>) -> Router {
    let protected =
        Router::new()
            .route("/logout", post(logout))
            .route_layer(middleware::from_fn_with_state(
                auth.clone(),
                tenant_middleware,
            ));
    let routes = Router::new()
        .route("/login", post(login))
        .route("/mfa/verify", post(verify_mfa))
        .route("/refresh", post(refresh))
        .merge(protected);
    Router::new()
        .nest("/api/v1/auth", routes)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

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

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let all = headers.get_all(name);
    let mut values = all.iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn company(headers: &HeaderMap) -> Result<Uuid, ApiError> {
    single_header(headers, "x-company-id")
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or(ApiError(Error::Forbidden))
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("valid header"),
    );
    response
}

pub async fn tenant_middleware(
    State(auth): State<Arc<AuthService>>,
    mut request: Request,
    next: Next,
) -> Response {
    let company = match company(request.headers()) {
        Ok(company) => company,
        Err(error) => return error.into_response(),
    };
    let Some(token) = single_header(request.headers(), "authorization")
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.to_owned())
    else {
        return ApiError(Error::Denied).into_response();
    };
    let result = auth.authorize(company, &token).await;
    match result {
        Ok(session) => {
            request.extensions_mut().insert(session);
            next.run(request).await
        }
        Err(error) => ApiError(error).into_response(),
    }
}

fn auth_input<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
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

async fn login(
    State(auth): State<Arc<AuthService>>,
    headers: HeaderMap,
    input: Result<Json<LoginInput>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let company_id = company(&headers).map_err(IntoResponse::into_response)?;
    let input = auth_input(input)?;
    Ok(Json(
        LoginUseCase(&auth)
            .run(company_id, input)
            .await
            .map_err(|error| ApiError(error).into_response())?,
    ))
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

pub mod telemetry;
