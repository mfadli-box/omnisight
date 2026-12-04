use crate::middleware::rbac::{authorize, Action, RbacState};
use axum::{extract::State, http::StatusCode, middleware, routing::get, Json, Router};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Serialize)]
struct Threat {
    event_type: String,
    severity: String,
    source_ip: String,
    route: Option<String>,
    action: String,
    timestamp: String,
}

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = RbacState::new(db.clone(), jwt, "SE02", Action::Read)?.require_superadmin();
    Ok(Router::new()
        .route("/api/v1/se/threats", get(list))
        .route_layer(middleware::from_fn_with_state(policy, authorize))
        .with_state(db))
}

async fn list(State(db): State<PgPool>) -> Result<Json<Vec<Threat>>, StatusCode> {
    let rows = sqlx::query_as::<_, (String, String, String, Option<String>, String, String)>(
        "SELECT event_type,severity,host(source_ip),request_uri,action_taken,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
         FROM log_security_guard ORDER BY created_at DESC, id LIMIT 100",
    )
    .fetch_all(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(event_type, severity, source_ip, route, action, timestamp)| Threat {
                    event_type,
                    severity,
                    source_ip,
                    route,
                    action,
                    timestamp,
                },
            )
            .collect(),
    ))
}
