use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use ring::hmac;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;

#[derive(Clone)]
struct AgentState {
    db: PgPool,
    secrets: Arc<HashMap<String, String>>,
}

#[derive(Serialize)]
struct Assignment {
    #[serde(skip)]
    server_id: Uuid,
    agent_id: String,
    company_id: Uuid,
    area_id: Uuid,
    store_id: String,
    company_code: String,
    area_code: String,
}

#[derive(Deserialize)]
struct Telemetry {
    agent_id: String,
    company_id: Uuid,
    area_id: Uuid,
    store_id: String,
    company_code: String,
    area_code: String,
    timestamp: String,
    metrics: Metrics,
}

#[derive(Deserialize)]
struct Metrics {
    cpu_percent: f64,
    ram_used_bytes: i64,
    ram_total_bytes: i64,
    disk_used_percent: f64,
    network_rx_bytes: i64,
    network_tx_bytes: i64,
}

pub fn router(db: PgPool, secrets: &str) -> Result<Router, &'static str> {
    let secrets: HashMap<String, String> = if secrets.trim().is_empty() {
        HashMap::new()
    } else {
        serde_json::from_str(secrets).map_err(|_| "invalid AGENT_HEARTBEAT_SECRETS")?
    };
    if secrets
        .iter()
        .any(|(id, key)| id.is_empty() || id.len() > 64 || key.len() < 32)
    {
        return Err("invalid agent credentials");
    }
    Ok(Router::new()
        .route("/api/v1/agent/tenant-context", get(tenant_context))
        .route("/api/v1/telemetry/agent", post(ingest))
        .layer(DefaultBodyLimit::max(8192))
        .with_state(AgentState {
            db,
            secrets: Arc::new(secrets),
        }))
}

impl AgentState {
    async fn assignment(&self, id: &str) -> Result<Assignment, StatusCode> {
        let mut tx = crate::infrastructure::area_scope::for_agent(&self.db, id)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let row = sqlx::query_as::<_, (Uuid, String, Uuid, Uuid, String, String, String)>(
            "SELECT s.server_id, s.agent_node_id AS agent_id, s.company_id, s.area_id,
                    ''::text AS store_id, c.company_code, a.area_code
             FROM dat_server s
             JOIN dat_company c ON c.company_id=s.company_id AND c.is_active
             JOIN dat_area a ON a.area_id=s.area_id AND a.company_id=s.company_id AND a.is_active
             LEFT JOIN dat_agent_config cfg ON cfg.server_id=s.server_id
             WHERE s.agent_node_id=$1 AND s.is_active AND coalesce(cfg.telemetry_enabled,true)",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        tx.commit()
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        row.map(
            |(server_id, agent_id, company_id, area_id, store_id, company_code, area_code)| {
                Assignment {
                    server_id,
                    agent_id,
                    company_id,
                    area_id,
                    store_id,
                    company_code,
                    area_code,
                }
            },
        )
        .ok_or(StatusCode::FORBIDDEN)
    }
}

async fn tenant_context(
    State(state): State<AgentState>,
    headers: HeaderMap,
) -> Result<Json<Assignment>, StatusCode> {
    let id = headers.get("x-agent-id").and_then(|v| v.to_str().ok());
    let token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let (Some(id), Some(token)) = (id, token) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let key = state.secrets.get(id).ok_or(StatusCode::UNAUTHORIZED)?;
    // Verifikasi digest berukuran tetap agar perbandingan tidak bergantung pada panjang token.
    let verifier = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
    let candidate = hmac::Key::new(hmac::HMAC_SHA256, token.as_bytes());
    let label = b"omnisight-agent-tenant-context";
    hmac::verify(&verifier, label, hmac::sign(&candidate, label).as_ref())
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    Ok(Json(state.assignment(id).await?))
}

async fn ingest(
    State(state): State<AgentState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let payload: Telemetry = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let key = state
        .secrets
        .get(&payload.agent_id)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let signature = headers
        .get("x-agent-signature")
        .and_then(|v| v.to_str().ok())
        .and_then(decode_signature)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes()),
        &body,
        &signature,
    )
    .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let assignment = state.assignment(&payload.agent_id).await?;
    if payload.company_id != assignment.company_id
        || payload.area_id != assignment.area_id
        || payload.store_id != assignment.store_id
        || payload.company_code != assignment.company_code
        || payload.area_code != assignment.area_code
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let timestamp = chrono::DateTime::parse_from_rfc3339(&payload.timestamp)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let timestamp = timestamp.timestamp_micros();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .as_micros() as i64;
    let m = payload.metrics;
    if now.abs_diff(timestamp) > 120_000_000
        || !(0.0..=100.0).contains(&m.cpu_percent)
        || !(0.0..=100.0).contains(&m.disk_used_percent)
        || m.ram_used_bytes < 0
        || m.ram_total_bytes < m.ram_used_bytes
        || m.network_rx_bytes < 0
        || m.network_tx_bytes < 0
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // Heartbeat dan metrik bergerak maju bersama. Pengulangan paket tidak menulis log kedua.
    let result = sqlx::query(
        "WITH accepted AS (
           INSERT INTO trx_agent_heartbeat (server_id, agent_version, status, last_ping_at)
           VALUES ($1, 'phase-1', 'ONLINE', to_timestamp($2::double precision / 1000000))
           ON CONFLICT (server_id) DO UPDATE SET status='ONLINE', last_ping_at=excluded.last_ping_at
           WHERE trx_agent_heartbeat.last_ping_at < excluded.last_ping_at
           RETURNING server_id, last_ping_at
         )
         INSERT INTO log_agent_telemetry
           (server_id,cpu_usage_pct,mem_used_bytes,mem_total_bytes,disk_used_pct,
            network_rx_bytes,network_tx_bytes,created_at)
         SELECT server_id,$3,$4,$5,$6,$7,$8,last_ping_at FROM accepted",
    )
    .bind(assignment.server_id)
    .bind(timestamp as f64)
    .bind(m.cpu_percent)
    .bind(m.ram_used_bytes)
    .bind(m.ram_total_bytes)
    .bind(m.disk_used_percent)
    .bind(m.network_rx_bytes)
    .bind(m.network_tx_bytes)
    .execute(&state.db)
    .await
    .map_err(|_| {
        tracing::error!("agent telemetry write failed");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn decode_signature(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 || !value.is_ascii() {
        return None;
    }
    let mut result = [0; 32];
    for (index, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(result)
}

pub fn metrics_router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    use crate::middleware::rbac::{authorize, Action, RbacState};
    let policy = RbacState::new(db.clone(), jwt, "MN01", Action::Read)?;
    Ok(Router::new()
        .route("/api/v1/mn/agent-metrics", get(list_metrics))
        .route_layer(axum::middleware::from_fn_with_state(policy, authorize))
        .with_state(db))
}

async fn list_metrics(
    State(db): State<PgPool>,
    axum::Extension(tenant): axum::Extension<crate::middleware::rbac::TenantContext>,
) -> Result<Json<Vec<serde_json::Value>>, StatusCode> {
    let rows = sqlx::query_as::<_, (String, Option<bool>, Option<f64>, Option<f64>, Option<f64>)>(
        "SELECT s.server_hostname, h.last_ping_at > now() - interval '45 seconds',
                m.cpu_usage_pct::float8,
                100 * m.mem_used_bytes::float8 / nullif(m.mem_total_bytes,0),
                m.disk_used_pct::float8
         FROM dat_server s LEFT JOIN trx_agent_heartbeat h USING (server_id)
         LEFT JOIN LATERAL (
           SELECT cpu_usage_pct,mem_used_bytes,mem_total_bytes,disk_used_pct
           FROM log_agent_telemetry WHERE server_id=s.server_id ORDER BY created_at DESC LIMIT 1
         ) m ON true WHERE s.company_id=$1 AND s.is_active AND s.agent_node_id IS NOT NULL
         ORDER BY s.server_hostname,s.server_id LIMIT 100",
    )
    .bind(tenant.company_id)
    .fetch_all(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows.into_iter().map(|(host, online, cpu, ram, disk)| {
        serde_json::json!({"host":host,"online":online,"cpu":cpu,"ram":ram,"disk":disk})
    }).collect()))
}
