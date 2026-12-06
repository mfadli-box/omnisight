use super::agent::AgentState;
use crate::{
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
    service::work_logger::{read_checked, report_file, valid_name},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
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
    let (path, checksum): (String, Option<String>) = sqlx::query_as(
        "SELECT doc_path,checksum_sha256 FROM trx_ai_work_log WHERE company_id=$1 AND log_id=$2",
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
    let file = report_file(&root, name, tenant.company_id, checksum.as_deref());
    let markdown = tokio::task::spawn_blocking(move || read_checked(&file, checksum.as_deref()))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registration {
    agent_id: String,
    doc_path: String,
    filename: String,
    checksum_sha256: String,
    size_bytes: usize,
}

pub(crate) async fn register(
    State(state): State<AgentState>,
    headers: HeaderMap,
    Json(report): Json<Registration>,
) -> Result<StatusCode, StatusCode> {
    let agent = state.authenticate_bearer(&headers).await?;
    if report.agent_id != agent.agent_id {
        return Err(StatusCode::FORBIDDEN);
    }
    if !valid_name(&report.filename)
        || report.doc_path.strip_prefix("osc_note/") != Some(report.filename.as_str())
        || report.size_bytes > crate::service::work_logger::MAX_NOTE
        || report.checksum_sha256.len() != 64
        || !report
            .checksum_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let assigned: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM dat_worklog_agent w JOIN dat_ai_agent_profile p USING(agent_id)
                       WHERE w.server_id=$1 AND p.is_active)",
    )
    .bind(agent.server_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !assigned {
        return Err(StatusCode::FORBIDDEN);
    }
    let root = std::env::var_os("AG02_NOTE_DIR").ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let file = report_file(
        &PathBuf::from(root),
        &report.filename,
        agent.company_id,
        Some(&report.checksum_sha256),
    );
    let checksum = report.checksum_sha256.clone();
    let markdown = tokio::task::spawn_blocking(move || read_checked(&file, Some(&checksum)))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::CONFLICT)?;
    if markdown.len() != report.size_bytes {
        return Err(StatusCode::CONFLICT);
    }
    let meta = crate::domain::ag::directus_sync::metadata(&markdown)
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let code = meta
        .get("micro_prompt_code")
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 50
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
        .unwrap_or("AG02");
    let title = meta
        .get("task_title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= 200
                && !value.chars().any(char::is_control)
        })
        .unwrap_or(&report.filename);
    let result = sqlx::query(
        "WITH authorized AS (
            SELECT w.agent_id FROM dat_worklog_agent w JOIN dat_ai_agent_profile p USING(agent_id)
            WHERE w.server_id=$1 AND p.is_active AND EXISTS (
              SELECT FROM dat_server s WHERE s.server_id=w.server_id AND s.company_id=$2 AND s.is_active)
         ), changed AS (
            INSERT INTO trx_ai_work_log AS l(agent_id,company_id,micro_prompt_code,doc_path,task_title,source_server_id,checksum_sha256)
            SELECT agent_id,$2,$3,$4,$5,$1,$6 FROM authorized
            ON CONFLICT(company_id,doc_path) WHERE checksum_sha256 IS NOT NULL DO UPDATE
              SET micro_prompt_code=excluded.micro_prompt_code,task_title=excluded.task_title,checksum_sha256=excluded.checksum_sha256
            WHERE l.source_server_id=excluded.source_server_id AND l.checksum_sha256<>excluded.checksum_sha256
            RETURNING log_id
         ), reset AS (
            UPDATE trx_directus_sync_queue q SET sync_status='PENDING',retry_count=0,last_error_msg=NULL,
                next_retry_at=NULL,synced_at=NULL FROM changed WHERE q.log_id=changed.log_id RETURNING q.log_id
         )
         INSERT INTO trx_directus_sync_queue(log_id)
         SELECT log_id FROM changed WHERE NOT EXISTS (SELECT FROM reset WHERE reset.log_id=changed.log_id)",
    )
    .bind(agent.server_id).bind(agent.company_id).bind(code).bind(&report.doc_path)
    .bind(title).bind(&report.checksum_sha256).execute(&state.db)
    .await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if result.rows_affected() == 0 {
        let acknowledged: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM trx_ai_work_log WHERE company_id=$1 AND doc_path=$2 AND
                 source_server_id=$3 AND checksum_sha256=$4)",
        )
        .bind(agent.company_id)
        .bind(&report.doc_path)
        .bind(agent.server_id)
        .bind(&report.checksum_sha256)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        if !acknowledged {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
