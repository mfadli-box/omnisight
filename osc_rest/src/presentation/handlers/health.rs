use axum::{
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::PgPool;

use crate::infrastructure::database::{heartbeat, DatabaseHealth};

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
}

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .with_state(pool)
}

async fn healthz(State(pool): State<PgPool>) -> impl IntoResponse {
    let (http_status, status, database) = match heartbeat(&pool).await {
        DatabaseHealth::Ready => (StatusCode::OK, "ok", "connected"),
        DatabaseHealth::SchemaUnavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "schema_unavailable",
        ),
        DatabaseHealth::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "unavailable",
        ),
    };

    (
        http_status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(HealthResponse { status, database }),
    )
}
