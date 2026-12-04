use crate::{
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
    service::work_logger::{read, valid_name},
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    middleware,
    routing::{get, post},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::path::PathBuf;
use uuid::Uuid;

pub fn router(pool: PgPool, secret: &str) -> Result<Router, &'static str> {
    let policy = |action| RbacState::new(pool.clone(), secret, "AG02", action);
    let reads = Router::new()
        .route("/api/v1/ag/work-log", get(list))
        .route("/api/v1/ag/work-log/{log_id}", get(detail))
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Read)?,
            authorize,
        ));
    let writes = Router::new()
        .route(
            "/api/v1/ag/work-log/queue/{queue_id}/force-sync",
            post(force),
        )
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Execute)?,
            authorize,
        ));
    Ok(reads.merge(writes).with_state(pool))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    page: u32,
}

async fn list(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
    Query(page): Query<Page>,
) -> Result<Json<Value>, StatusCode> {
    let mut rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('queue_id', q.queue_id, 'log_id', l.log_id,
          'task_title', l.task_title, 'doc_path', l.doc_path, 'sync_status', q.sync_status,
          'retry_count', coalesce(q.retry_count,0), 'next_retry_at', q.next_retry_at)
         FROM trx_ai_work_log l LEFT JOIN trx_directus_sync_queue q USING(log_id)
         WHERE l.company_id=$1 ORDER BY l.created_at DESC, l.log_id, q.queue_id LIMIT 51 OFFSET $2",
    )
    .bind(tenant.company_id)
    .bind(i64::from(page.page) * 50)
    .fetch_all(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let has_more = rows.len() > 50;
    rows.truncate(50);
    Ok(Json(
        json!({"data":rows,"has_more":has_more,"can_execute":tenant.permissions.can_execute}),
    ))
}

async fn detail(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, StatusCode> {
    let path: String = sqlx::query_scalar(
        "SELECT doc_path FROM trx_ai_work_log WHERE company_id=$1 AND log_id=$2",
    )
    .bind(tenant.company_id)
    .bind(id)
    .fetch_optional(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .ok_or(StatusCode::NOT_FOUND)?;
    let name = path
        .strip_prefix("osc_note/")
        .filter(|s| valid_name(s))
        .ok_or(StatusCode::NOT_FOUND)?;
    let root = std::env::var_os("AG02_NOTE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "osc_note".into());
    let file = root.join(name);
    let markdown = tokio::task::spawn_blocking(move || read(&file))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::NOT_FOUND)?;
    Ok(Json(json!({"data":{"markdown":markdown}})))
}

async fn force(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    let result = sqlx::query(
        "UPDATE trx_directus_sync_queue q SET sync_status='PENDING', next_retry_at=now()
        FROM trx_ai_work_log l WHERE l.log_id=q.log_id AND l.company_id=$1 AND q.queue_id=$2
        AND q.sync_status IN ('PENDING','FAILED')",
    )
    .bind(tenant.company_id)
    .bind(id)
    .execute(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(StatusCode::ACCEPTED)
}
