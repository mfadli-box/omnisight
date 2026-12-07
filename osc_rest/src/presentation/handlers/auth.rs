use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    application::{
        use_cases::login::{LoginRequest, LoginUseCase},
        AuthService,
    },
    domain::Error,
    presentation::{auth_input, company, ApiError},
};

#[derive(Deserialize)]
pub(crate) struct LoginBody {
    username: String,
    #[serde(default)]
    password: String,
    company_id: Option<Uuid>,
    recovery_password: Option<String>,
}

pub(crate) async fn login(
    State(auth): State<Arc<AuthService>>,
    headers: HeaderMap,
    input: Result<Json<LoginBody>, JsonRejection>,
) -> Result<impl IntoResponse, Response> {
    let input = auth_input(input)?;
    let company_id = if headers.contains_key("x-company-id") {
        let header_company = company(&headers).map_err(IntoResponse::into_response)?;
        if input.company_id.is_some_and(|id| id != header_company) {
            return Err(ApiError(Error::Forbidden).into_response());
        }
        header_company
    } else {
        input
            .company_id
            .ok_or_else(|| ApiError(Error::Forbidden).into_response())?
    };

    // Klien lama mengirim company melalui header dan credential pemulihan terpisah.
    let recovery_password = if input.company_id.is_none() {
        Some(input.recovery_password.unwrap_or_default())
    } else {
        input.recovery_password
    };
    let request = LoginRequest {
        username: input.username,
        password: input.password,
        company_id,
    };
    let result = LoginUseCase(&auth)
        .run(request, recovery_password)
        .await
        .map_err(|error| ApiError(error).into_response())?;
    Ok(Json(result))
}
