use crate::{
    domain::{pam::vault::VaultKey, telemetry::ingest_handler::Telemetry},
    infrastructure::telemetry::write_batch,
};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{
        header::{AUTHORIZATION, CACHE_CONTROL},
        HeaderMap, StatusCode,
    },
    routing::{get, post},
    Json, Router,
};
use ring::hmac;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct AgentState {
    pub(crate) db: PgPool,
    vault: Option<Arc<VaultKey>>,
    secrets: Arc<HashMap<String, String>>,
}

#[derive(Serialize)]
pub(crate) struct Assignment {
    #[serde(skip)]
    pub(crate) server_id: Uuid,
    #[serde(skip)]
    encrypted_key: Option<String>,
    pub(crate) agent_id: String,
    pub(crate) company_id: Uuid,
    pub(crate) area_id: Uuid,
    store_id: String,
    company_code: String,
    area_code: String,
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
    let vault = std::env::var("PAM_ENCRYPTION_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .map(|value| VaultKey::from_base64(&value).map(Arc::new))
        .transpose()?;
    Ok(Router::new()
        .route("/api/v1/agent/tenant-context", get(tenant_context))
        .route("/api/v1/agent/register", post(register))
        .route("/api/v1/telemetry/agent", post(ingest))
        .route(
            "/api/v1/agent/probe-report",
            post(super::agent_reports::probes),
        )
        .route(
            "/api/v1/agent/docker-incidents",
            post(super::agent_reports::docker_incident),
        )
        .route(
            "/api/v1/agent/docker-metrics",
            post(super::agent_reports::docker_metrics),
        )
        .route(
            "/api/v1/agent/ipam-observations",
            post(super::agent_reports::ipam),
        )
        .route(
            "/api/v1/agent/store-health",
            post(super::agent_reports::store_health),
        )
        .route("/api/v1/agent/work-log", post(super::work_log::register))
        .route(
            "/api/v1/agent/dcim-sensors",
            post(super::agent_reports::dcim_sensor),
        )
        .route(
            "/api/v1/agent/dcim-overheat",
            post(super::agent_reports::dcim_overheat),
        )
        .layer(DefaultBodyLimit::max(512 * 1024))
        .with_state(AgentState {
            db,
            vault,
            secrets: Arc::new(secrets),
        }))
}

impl AgentState {
    pub(crate) async fn authenticate_report(
        &self,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Result<Assignment, StatusCode> {
        let id = headers
            .get("x-agent-id")
            .and_then(|v| v.to_str().ok())
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let signature = headers
            .get("x-agent-signature")
            .and_then(|v| v.to_str().ok())
            .and_then(decode_signature)
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let assignment = self.assignment(id).await?;
        hmac::verify(&self.signing_key(&assignment)?, body, &signature)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        Ok(assignment)
    }

    fn signing_key(&self, assignment: &Assignment) -> Result<hmac::Key, StatusCode> {
        if let Some(envelope) = &assignment.encrypted_key {
            let vault = self.vault.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
            let scope = format!("agent/{}/hmac", assignment.server_id);
            let secret = vault
                .open(envelope, &scope)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if secret.len() < 32 {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            return Ok(hmac::Key::new(hmac::HMAC_SHA256, &secret));
        }
        let secret = self
            .secrets
            .get(&assignment.agent_id)
            .ok_or(StatusCode::UNAUTHORIZED)?;
        Ok(hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()))
    }

    async fn assignment(&self, id: &str) -> Result<Assignment, StatusCode> {
        let mut tx = crate::infrastructure::area_scope::for_agent(&self.db, id)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let row = sqlx::query_as::<
            _,
            (
                Uuid,
                String,
                Uuid,
                Uuid,
                String,
                String,
                String,
                Option<String>,
            ),
        >(
            "SELECT s.server_id, s.agent_node_id AS agent_id, s.company_id, s.area_id,
                    ''::text AS store_id, c.company_code, a.area_code, cfg.hmac_secret_enc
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
            |(
                server_id,
                agent_id,
                company_id,
                area_id,
                store_id,
                company_code,
                area_code,
                encrypted_key,
            )| {
                Assignment {
                    server_id,
                    encrypted_key,
                    agent_id,
                    company_id,
                    area_id,
                    store_id,
                    company_code,
                    area_code,
                }
            },
        )
        .ok_or(StatusCode::UNAUTHORIZED)
    }
}

async fn tenant_context(
    State(state): State<AgentState>,
    headers: HeaderMap,
) -> Result<Json<Assignment>, StatusCode> {
    Ok(Json(state.authenticate_bearer(&headers).await?))
}

impl AgentState {
    pub(crate) async fn authenticate_bearer(
        &self,
        headers: &HeaderMap,
    ) -> Result<Assignment, StatusCode> {
        let id = headers.get("x-agent-id").and_then(|v| v.to_str().ok());
        let token = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        let (Some(id), Some(token)) = (id, token) else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        let assignment = self.assignment(id).await?;
        let verifier = self.signing_key(&assignment)?;
        let candidate = hmac::Key::new(hmac::HMAC_SHA256, token.as_bytes());
        let label = b"omnisight-agent-tenant-context";
        hmac::verify(&verifier, label, hmac::sign(&candidate, label).as_ref())
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        Ok(assignment)
    }
}

async fn ingest(
    State(state): State<AgentState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let signature = headers
        .get("x-agent-signature")
        .and_then(|v| v.to_str().ok())
        .and_then(decode_signature)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Payload {
        Single(Telemetry),
        Batch(Vec<Telemetry>),
    }
    let samples = match serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)? {
        Payload::Single(sample) => vec![sample],
        Payload::Batch(samples) => samples,
    };
    if samples.len() > 1024 {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let first = samples.first().ok_or(StatusCode::BAD_REQUEST)?;
    let assignment = state.assignment(&first.agent_id).await?;
    hmac::verify(&state.signing_key(&assignment)?, &body, &signature)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .as_micros() as i64;
    let mut rows = Vec::with_capacity(samples.len());
    for sample in &samples {
        if sample.agent_id != assignment.agent_id
            || sample.company_id != assignment.company_id
            || sample.area_id != assignment.area_id
            || sample.store_id != assignment.store_id
            || sample.company_code != assignment.company_code
            || sample.area_code != assignment.area_code
        {
            return Err(StatusCode::FORBIDDEN);
        }
        rows.push((
            sample
                .validated_micros(now)
                .ok_or(StatusCode::BAD_REQUEST)?,
            &sample.metrics,
        ));
    }
    rows.sort_unstable_by_key(|row| row.0);
    if rows.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(StatusCode::CONFLICT);
    }
    if !write_batch(&state.db, assignment.server_id, &rows)
        .await
        .map_err(|_| {
            tracing::error!("agent telemetry write failed");
            StatusCode::SERVICE_UNAVAILABLE
        })?
    {
        return Err(StatusCode::CONFLICT);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn decode_signature(value: &str) -> Option<[u8; 32]> {
    data_encoding::HEXLOWER_PERMISSIVE
        .decode(value.as_bytes())
        .ok()?
        .try_into()
        .ok()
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
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('server_id',s.server_id,'host',s.server_hostname,
            'online',h.last_ping_at > now() - interval '45 seconds',
            'cpu',m.cpu_usage_pct,'ram',100 * m.mem_used_bytes::float8 / nullif(m.mem_total_bytes,0),
            'disk',m.disk_used_pct,'sample_at',m.created_at,
            'disk_read_bytes_per_second',CASE WHEN m.disk_read_bytes >= p.disk_read_bytes
                THEN (m.disk_read_bytes-p.disk_read_bytes)/elapsed.seconds END,
            'disk_write_bytes_per_second',CASE WHEN m.disk_write_bytes >= p.disk_write_bytes
                THEN (m.disk_write_bytes-p.disk_write_bytes)/elapsed.seconds END,
            'network_rx_bytes_per_second',CASE WHEN m.network_rx_bytes >= p.network_rx_bytes
                THEN (m.network_rx_bytes-p.network_rx_bytes)/elapsed.seconds END,
            'network_tx_bytes_per_second',CASE WHEN m.network_tx_bytes >= p.network_tx_bytes
                THEN (m.network_tx_bytes-p.network_tx_bytes)/elapsed.seconds END)
         FROM dat_server s LEFT JOIN trx_agent_heartbeat h USING (server_id)
         LEFT JOIN LATERAL (
           SELECT * FROM log_agent_telemetry WHERE server_id=s.server_id ORDER BY created_at DESC LIMIT 1
         ) m ON true
         LEFT JOIN LATERAL (
           SELECT * FROM log_agent_telemetry WHERE server_id=s.server_id AND created_at < m.created_at
           AND created_at >= m.created_at - interval '2 minutes' ORDER BY created_at DESC LIMIT 1
         ) p ON true
         CROSS JOIN LATERAL (SELECT extract(epoch FROM m.created_at-p.created_at) AS seconds) elapsed
         WHERE s.company_id=$1 AND s.is_active AND s.agent_node_id IS NOT NULL
         ORDER BY s.server_hostname,s.server_id LIMIT 100",
    )
    .bind(tenant.company_id)
    .fetch_all(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct HostFingerprint {
    fingerprint: String,
}

#[derive(Serialize)]
struct IssuedIdentity {
    agent_id: String,
    agent_token: String,
}

fn hex_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

async fn register(
    State(state): State<AgentState>,
    headers: HeaderMap,
    Json(host): Json<HostFingerprint>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<IssuedIdentity>,
    ),
    StatusCode,
> {
    let bootstrap = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| hex_digest(value))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !hex_digest(&host.fingerprint) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let vault = state
        .vault
        .as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let hash = data_encoding::HEXLOWER
        .encode(ring::digest::digest(&ring::digest::SHA256, bootstrap.as_bytes()).as_ref());
    let unavailable = |_| StatusCode::SERVICE_UNAVAILABLE;
    let mut tx = state.db.begin().await.map_err(unavailable)?;
    let (server, registered, prior, issued): (Uuid, Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT e.server_id,s.agent_node_id,e.fingerprint,e.issued_agent_id
         FROM dat_agent_enrollment e JOIN dat_server s USING(server_id) JOIN dat_company c USING(company_id)
         WHERE e.token_hash=$1 AND e.expires_at>now() AND s.is_active AND c.is_active
         FOR UPDATE OF e,s",
    ).bind(&hash).fetch_optional(&mut *tx).await.map_err(unavailable)?.ok_or(StatusCode::UNAUTHORIZED)?;
    let key_scope = format!("agent/{server}/hmac");
    let identity = if let Some(issued_id) = issued {
        if prior.as_deref() != Some(&host.fingerprint) || registered.as_ref() != Some(&issued_id) {
            return Err(StatusCode::FORBIDDEN);
        }
        let envelope: String = sqlx::query_scalar(
            "SELECT hmac_secret_enc FROM dat_agent_config
             WHERE server_id=$1 AND hmac_secret_enc IS NOT NULL AND telemetry_enabled",
        )
        .bind(server)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or(StatusCode::FORBIDDEN)?;
        let key = vault
            .open(&envelope, &key_scope)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        IssuedIdentity {
            agent_id: issued_id,
            agent_token: String::from_utf8(key).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
        }
    } else {
        if registered.is_some() {
            return Err(StatusCode::CONFLICT);
        }
        let agent_id = format!("node-{}", Uuid::new_v4().simple());
        let mut secret = [0u8; 32];
        use ring::rand::SecureRandom;
        ring::rand::SystemRandom::new()
            .fill(&mut secret)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let agent_token = data_encoding::HEXLOWER.encode(&secret);
        let envelope = vault
            .seal(&agent_token, &key_scope)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        sqlx::query("UPDATE dat_server SET agent_node_id=$2 WHERE server_id=$1")
            .bind(server)
            .bind(&agent_id)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let changed = sqlx::query(
            "INSERT INTO dat_agent_config(server_id,hmac_secret_enc) VALUES($1,$2)
             ON CONFLICT(server_id) DO UPDATE SET hmac_secret_enc=excluded.hmac_secret_enc
             WHERE dat_agent_config.telemetry_enabled AND dat_agent_config.hmac_secret_enc IS NULL",
        )
        .bind(server)
        .bind(envelope)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        if changed.rows_affected() == 0 {
            return Err(StatusCode::CONFLICT);
        }
        sqlx::query(
            "UPDATE dat_agent_enrollment SET fingerprint=$2,issued_agent_id=$3 WHERE token_hash=$1",
        )
        .bind(&hash)
        .bind(&host.fingerprint)
        .bind(&agent_id)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        IssuedIdentity {
            agent_id,
            agent_token,
        }
    };
    tx.commit().await.map_err(unavailable)?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(identity)))
}
