use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::domain::AuthSession;

use super::ingest::{AgentIdentity, AuthenticatedSample, IngestError, TelemetryRepository};

use super::model::SystemMetricDTO;

pub struct PgTelemetryRepository(pub PgPool);

impl From<sqlx::Error> for IngestError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

pub(super) async fn reserve_nonce(
    connection: &mut PgConnection,
    sample: &AuthenticatedSample<'_>,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "DELETE FROM public.trx_telemetry_nonce
         WHERE agent_id = $1 AND expires_at <= clock_timestamp()",
    )
    .bind(sample.agent_id)
    .execute(&mut *connection)
    .await?;
    let reserved = sqlx::query(
        "INSERT INTO public.trx_telemetry_nonce (agent_id, nonce, expires_at)
         SELECT $1, $2, to_timestamp($3)
         WHERE to_timestamp($3) > clock_timestamp()
         ON CONFLICT DO NOTHING",
    )
    .bind(sample.agent_id)
    .bind(&sample.nonce)
    .bind(sample.expires_at as f64)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    Ok(reserved == 1)
}

#[async_trait]
impl TelemetryRepository for PgTelemetryRepository {
    async fn identity(&self, agent_id: &str) -> Result<Option<AgentIdentity>, IngestError> {
        let row = sqlx::query_as(
            "SELECT company_id, credential_version FROM public.dat_agent
             WHERE agent_id = $1 AND credential_version IS NOT NULL",
        )
        .bind(agent_id)
        .fetch_optional(&self.0)
        .await?;
        Ok(row.map(|(company_id, credential_version)| AgentIdentity {
            company_id,
            credential_version,
        }))
    }

    async fn record(
        &self,
        sample: AuthenticatedSample<'_>,
        payload: &Value,
    ) -> Result<(), IngestError> {
        let mut tx = self.0.begin().await?;
        let company_id = sample.identity.company_id;
        let received_at = sqlx::query_scalar::<_, DateTime<Utc>>(
            "UPDATE public.dat_agent SET status = 'ONLINE', last_seen_at = GREATEST(last_seen_at, now())
             WHERE agent_id = $1 AND company_id = $2 AND credential_version = $3 RETURNING now()",
        )
        .bind(sample.agent_id)
        .bind(company_id)
        .bind(sample.identity.credential_version)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IngestError::Unauthorized)?;
        if !reserve_nonce(&mut tx, &sample).await? {
            return Err(IngestError::Unauthorized);
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company_id.to_string())
            .execute(&mut *tx)
            .await?;
        // The agent row lock serializes retries, including a retry through another listener.
        let buffered = payload["buffered"] == true;
        let sample_time = if buffered {
            payload["collected_at"]
                .as_str()
                .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                .filter(|t| *t <= received_at && *t >= received_at - chrono::Duration::minutes(7))
                .ok_or(IngestError::InvalidPayload)?
        } else {
            received_at
        };
        if let Some(id) = payload["sample_id"].as_str() {
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM public.trx_agent_telemetry
                WHERE company_id=$1 AND agent_id=$2 AND received_at >= now() - interval '15 minutes'
                AND payload->>'sample_id'=$3)",
            )
            .bind(company_id)
            .bind(sample.agent_id)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
            {
                tx.commit().await?;
                return Ok(());
            }
        }
        if !buffered && payload.get("active_endpoint").is_some() {
            sqlx::query("WITH prev AS (
                SELECT jsonb_build_object('origin',payload->>'active_endpoint','role',payload->>'endpoint_role') AS state
                FROM public.trx_agent_telemetry WHERE company_id=$1 AND agent_id=$2
                AND payload->>'buffered' IS DISTINCT FROM 'true'
                ORDER BY received_at DESC,id DESC LIMIT 1)
                INSERT INTO public.log_audit_trail(company_id,action_type,module_code,resource_id,old_state,new_state)
                SELECT $1,'AGENT_ENDPOINT_CHANGED','MS01',$2,(SELECT state FROM prev),$3::jsonb
                WHERE (SELECT state FROM prev) IS DISTINCT FROM $3::jsonb")
                .bind(company_id).bind(sample.agent_id)
                .bind(sqlx::types::Json(serde_json::json!({"origin":payload["active_endpoint"],"role":payload["endpoint_role"]})))
                .execute(&mut *tx).await?;
        }
        sqlx::query(
            "INSERT INTO public.trx_agent_telemetry (company_id, agent_id, received_at, payload)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(company_id)
        .bind(sample.agent_id)
        .bind(sample_time)
        .bind(sqlx::types::Json(payload))
        .execute(&mut *tx)
        .await?;
        if buffered {
            tx.commit().await?;
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO public.trx_telemetry_latest (agent_id, received_at, payload)
             VALUES ($1, now(), $2)
             ON CONFLICT (agent_id) DO UPDATE SET received_at = EXCLUDED.received_at,
                                                 payload = EXCLUDED.payload
             WHERE trx_telemetry_latest.received_at <= EXCLUDED.received_at",
        )
        .bind(sample.agent_id)
        .bind(sqlx::types::Json(payload))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

#[derive(serde::Serialize)]
pub struct TelemetryAgent {
    agent_id: String,
    server_id: Option<Uuid>,
    credential_active: bool,
    hostname: Option<String>,
    active_endpoint: Option<String>,
    endpoint_role: Option<String>,
    status: String,
    last_seen_at: Option<DateTime<Utc>>,
}

#[derive(serde::Serialize)]
pub struct TelemetrySample {
    received_at: DateTime<Utc>,
    metrics: SystemMetricDTO,
}

#[derive(serde::Serialize)]
pub struct TelemetryMetrics {
    agents: Vec<TelemetryAgent>,
    samples: Vec<TelemetrySample>,
}

impl PgTelemetryRepository {
    pub(super) async fn record_endpoint_plan(
        &self,
        actor: AuthSession,
        agent: &str,
        plan: Value,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(actor.company_id.to_string())
            .execute(&mut *tx)
            .await?;
        let result=sqlx::query(
            "INSERT INTO public.log_audit_trail(company_id,user_id,module_code,action_type,resource_id,new_state,http_status)
             SELECT company_id,$3,'MS01','AGENT_ENDPOINT_PLANNED',agent_id,$4,204
             FROM public.dat_agent WHERE company_id=$1 AND agent_id=$2 AND credential_version IS NOT NULL")
            .bind(actor.company_id).bind(agent).bind(actor.user_id).bind(sqlx::types::Json(plan))
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    pub(super) async fn change_identity(
        &self,
        actor: AuthSession,
        agent_id: &str,
        server_id: Option<Uuid>,
        version: Option<Uuid>,
        operation: &str,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT public.change_agent_identity($1, $2, $3, $4, $5, $6)")
            .bind(actor.user_id)
            .bind(actor.company_id)
            .bind(agent_id)
            .bind(server_id)
            .bind(version)
            .bind(operation)
            .fetch_one(&self.0)
            .await
    }

    pub async fn metrics(
        &self,
        company_id: Uuid,
        agent_id: Option<&str>,
    ) -> Result<Option<TelemetryMetrics>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company_id.to_string())
            .execute(&mut *tx)
            .await?;
        type AgentRow = (
            String,
            Option<Uuid>,
            bool,
            Option<String>,
            String,
            Option<DateTime<Utc>>,
            Option<String>,
            Option<String>,
        );
        let agents = sqlx::query_as::<_, AgentRow>(
            "SELECT a.agent_id, a.server_id, a.credential_version IS NOT NULL, latest.hostname,
                CASE WHEN a.credential_version IS NOT NULL AND a.status = 'ONLINE' AND a.last_seen_at >= now() - interval '5 minutes'
                    THEN 'ONLINE' ELSE 'OFFLINE' END AS status,
                a.last_seen_at, latest.active_endpoint, latest.endpoint_role
             FROM public.dat_agent a
             LEFT JOIN LATERAL (
                SELECT t.payload ->> 'hostname' AS hostname, t.payload->>'active_endpoint' AS active_endpoint, t.payload->>'endpoint_role' AS endpoint_role
                FROM public.trx_agent_telemetry t
                WHERE t.company_id = a.company_id AND t.agent_id = a.agent_id AND t.payload->>'buffered' IS DISTINCT FROM 'true'
                ORDER BY t.received_at DESC, t.id DESC LIMIT 1
             ) latest ON true
             WHERE a.company_id = $1
             ORDER BY a.agent_id",
        )
        .bind(company_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(
            |(agent_id, server_id, credential_active, hostname, status, last_seen_at, active_endpoint, endpoint_role)| TelemetryAgent {
                agent_id,
                server_id,
                credential_active,
                hostname,
                status,
                last_seen_at, active_endpoint, endpoint_role,
            },
        )
        .collect::<Vec<_>>();

        let samples = if let Some(agent_id) = agent_id {
            if !agents.iter().any(|agent| agent.agent_id == agent_id) {
                return Ok(None);
            }
            let rows = sqlx::query_as::<_, (DateTime<Utc>, sqlx::types::Json<Value>)>(
                "SELECT received_at, payload FROM public.trx_agent_telemetry
                 WHERE company_id = $1 AND agent_id = $2
                 ORDER BY received_at DESC, id DESC LIMIT 60",
            )
            .bind(company_id)
            .bind(agent_id)
            .fetch_all(&mut *tx)
            .await?;
            rows.into_iter()
                .rev()
                .filter_map(|(received_at, payload)| {
                    serde_json::from_value(payload.0)
                        .ok()
                        .map(|metrics| TelemetrySample {
                            received_at,
                            metrics,
                        })
                })
                .collect()
        } else {
            Vec::new()
        };
        tx.commit().await?;
        Ok(Some(TelemetryMetrics { agents, samples }))
    }
}
