use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::HeaderMap,
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    application::{use_cases::audit::identify, AuthService},
    domain::Error,
    presentation::ApiError,
};

#[derive(Clone, Serialize)]
pub struct TenantContext {
    pub user_id: Uuid,
    pub company_id: Uuid,
    pub role_ids: Vec<Uuid>,
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let all = headers.get_all(name);
    let mut values = all.iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

pub(in crate::presentation) fn company(headers: &HeaderMap) -> Result<Uuid, ApiError> {
    single_header(headers, "x-company-id")
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or(ApiError(Error::Forbidden))
}

pub(in crate::presentation) fn bearer(headers: &HeaderMap) -> Result<String, ApiError> {
    single_header(headers, "authorization")
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, token)| scheme.eq_ignore_ascii_case("bearer") && !token.is_empty())
        .map(|(_, token)| token.to_owned())
        .ok_or(ApiError(Error::Denied))
}

pub async fn tenant_middleware(
    State(auth): State<Arc<AuthService>>,
    mut request: Request,
    next: Next,
) -> Response {
    let company_id = match company(request.headers()) {
        Ok(company_id) => company_id,
        Err(error) => return error.into_response(),
    };
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return error.into_response(),
    };
    let session = match auth.authorize(company_id, &token).await {
        Ok(session) => session,
        Err(error) => return ApiError(error).into_response(),
    };
    let role_ids = match auth.users.role_ids(session).await {
        Ok(role_ids) => role_ids,
        Err(error) => return ApiError(error).into_response(),
    };

    identify(session.company_id, Some(session.user_id));
    request.extensions_mut().insert(TenantContext {
        user_id: session.user_id,
        company_id: session.company_id,
        role_ids,
    });
    request.extensions_mut().insert(session);
    next.run(request).await
}
