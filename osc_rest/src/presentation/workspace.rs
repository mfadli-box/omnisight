use std::sync::Arc;

use axum::{
    extract::{Path, Query},
    middleware,
    routing::get,
    Extension, Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::{no_store, router::with_protection, ApiError};
use crate::{
    application::AuthService,
    domain::{AuthSession, Error},
};

pub fn router(auth: Arc<AuthService>, pool: PgPool) -> Router {
    let protected = with_protection(
        Router::new().route("/api/v1/protected/workspace", get(workspace)),
        auth.clone(),
    );
    protected
        .route("/api/v1/auth/companies", get(company_suggestions))
        .route("/api/v1/auth/companies/{code}", get(company_by_code))
        .layer(Extension(pool))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

#[derive(Deserialize)]
struct CompanySearch {
    q: String,
}

#[derive(Serialize)]
struct CompanySuggestion {
    code: String,
    name: String,
}

async fn company_suggestions(
    Extension(pool): Extension<PgPool>,
    Query(query): Query<CompanySearch>,
) -> Result<Json<Vec<CompanySuggestion>>, ApiError> {
    let term = query.q.trim();
    if term.is_empty() || term.chars().count() > 160 || term.chars().any(char::is_control) {
        return Ok(Json(Vec::new()));
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT code, name FROM public.site_company_suggestions($1)")
            .bind(term)
            .fetch_all(&pool)
            .await
            .map_err(|_| ApiError(Error::Internal))?;
    Ok(Json(
        rows.into_iter()
            .map(|(code, name)| CompanySuggestion { code, name })
            .collect(),
    ))
}

async fn company_by_code(
    Extension(pool): Extension<PgPool>,
    Path(code): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if code.is_empty()
        || code.len() > 64
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(ApiError(Error::Denied));
    }
    let id: Uuid = sqlx::query_scalar("SELECT id FROM public.site_company_by_code($1)")
        .bind(code.to_ascii_uppercase())
        .fetch_optional(&pool)
        .await
        .map_err(|_| ApiError(Error::Internal))?
        .ok_or(ApiError(Error::Denied))?;
    Ok(Json(json!({ "id": id })))
}

async fn workspace(
    Extension(pool): Extension<PgPool>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Value>, ApiError> {
    let value: Option<Value> = sqlx::query_scalar("SELECT public.site_workspace($1, $2, $3)")
        .bind(session.user_id)
        .bind(session.company_id)
        .bind(session.id)
        .fetch_one(&pool)
        .await
        .map_err(|_| ApiError(Error::Internal))?;
    value.map(Json).ok_or(ApiError(Error::Denied))
}
