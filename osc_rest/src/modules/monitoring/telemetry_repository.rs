use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::domain::AuthSession;

use super::ingest::{AgentIdentity, AuthenticatedSample, IngestError, TelemetryRepository};

use super::ingest::AgentInfo;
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

// A buffered record and its verified send timestamp share the agent clock.
// Adjust the history index only. Keep the signed collected_at in the payload.
fn history_time(
    collected: DateTime<Utc>,
    sent_at: i64,
    received: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let age = sent_at.checked_sub(collected.timestamp())?;
    if !(0..=86400 + 120).contains(&age) {
        return None;
    }
    let skew = sent_at.checked_sub(received.timestamp())?;
    let adjusted = if skew.unsigned_abs() > 2 {
        collected.checked_sub_signed(chrono::Duration::try_seconds(skew)?)?
    } else {
        collected
    };
    let indexed = adjusted.min(received);
    (indexed >= received - chrono::Duration::minutes(24 * 60 + 2)).then_some(indexed)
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
        // Only the latest authenticated installation may report its removal.
        // Do not refresh last_seen_at or create a synthetic metrics sample.
        if payload["event"] == "uninstall" {
            sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
                .bind(company_id.to_string())
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "SELECT agent_id FROM public.dat_agent
                WHERE agent_id=$1 AND company_id=$2 AND credential_version=$3 FOR UPDATE",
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
            let version = sqlx::query_scalar::<_, String>(
                "SELECT payload->'agent_info'->>'version' FROM public.trx_telemetry_latest
                 WHERE agent_id=$1 AND payload->'agent_info'->>'deployment'=$2",
            )
            .bind(sample.agent_id)
            .bind(payload["deployment"].as_str())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(IngestError::InvalidPayload)?;
            let changed = sqlx::query(
                "UPDATE public.dat_agent SET status='OFFLINE'
                 WHERE company_id=$1 AND agent_id=$2 AND status='ONLINE'",
            )
            .bind(company_id)
            .bind(sample.agent_id)
            .execute(&mut *tx)
            .await?;
            if changed.rows_affected() == 1 {
                sqlx::query(
                    "INSERT INTO public.log_audit_trail
                    (company_id,action_type,module_code,resource_id,new_state)
                    VALUES ($1,'AGENT_UNINSTALL','MS01',$2,jsonb_build_object('version',$3::text))",
                )
                .bind(company_id)
                .bind(sample.agent_id)
                .bind(version)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            return Ok(());
        }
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
            let collected = payload["collected_at"]
                .as_str()
                .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                .ok_or(IngestError::InvalidPayload)?;
            history_time(collected, sample.sent_at, received_at)
                .ok_or(IngestError::InvalidPayload)?
        } else {
            received_at
        };
        if let Some(id) = payload["sample_id"].as_str() {
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM public.trx_agent_telemetry
                WHERE company_id=$1 AND agent_id=$2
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
        if !buffered && payload.get("agent_info").is_some() {
            // The agent row is locked until both the event and the live sample commit.
            sqlx::query("WITH prev AS (
                SELECT payload->'agent_info' AS info FROM public.trx_telemetry_latest WHERE agent_id=$2
            ), delta AS (SELECT (SELECT info FROM prev) AS old, $3::jsonb AS info)
            INSERT INTO public.log_audit_trail(company_id,action_type,module_code,resource_id,old_state,new_state)
            SELECT $1, CASE
                WHEN info->>'deployment' LIKE 'upgrade:%' THEN 'AGENT_UPGRADE'
                WHEN info->>'deployment' LIKE 'install:%' THEN 'AGENT_INSTALL'
                WHEN old->>'version' IS NULL THEN 'AGENT_VERSION_SEEN'
                ELSE 'AGENT_VERSION_CHANGED' END, 'MS01', $2,
                jsonb_build_object('version',coalesce(nullif(split_part(info->>'deployment',':',3),''),old->>'version')),
                jsonb_build_object('version',info->>'version') FROM delta
            WHERE old->>'version' IS DISTINCT FROM info->>'version'
               OR old->>'deployment' IS DISTINCT FROM info->>'deployment'")
                .bind(company_id).bind(sample.agent_id).bind(sqlx::types::Json(&payload["agent_info"]))
                .execute(&mut *tx).await?;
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
    uninstalled: bool,
    hostname: Option<String>,
    active_endpoint: Option<String>,
    endpoint_role: Option<String>,
    status: String,
    last_seen_at: Option<DateTime<Utc>>,
    agent_info: Option<AgentInfo>,
    clock_offset_seconds: Option<i64>,
    delivery_age_seconds: Option<u64>,
    queue_depth: Option<u64>,
    last_sync_at: Option<DateTime<Utc>>,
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
    pub(super) async fn agent_history(
        &self,
        company: Uuid,
        agent: &str,
    ) -> Result<Option<Value>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SELECT set_config('omnisight.company_id',$1,true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await?;
        let result=sqlx::query_scalar::<_,sqlx::types::Json<Value>>(
            "SELECT jsonb_build_object(
              'plan',(SELECT jsonb_build_object('primary',new_state->>'primary','secondary',new_state->>'secondary')
                  FROM public.log_audit_trail WHERE company_id=$1 AND resource_id=$2 AND module_code='MS01'
                  AND action_type='AGENT_ENDPOINT_PLANNED' ORDER BY created_at DESC,log_id DESC LIMIT 1),
              'events',coalesce((SELECT jsonb_agg(e) FROM (
                SELECT created_at, action_type, old_state->>'version' AS previous_version,
                  new_state->>'version' AS version,old_state->>'role' AS previous_role,
                  new_state->>'role' AS role,old_state->>'origin' AS previous_origin,new_state->>'origin' AS origin,
                  new_state->>'primary' AS primary_origin,new_state->>'secondary' AS secondary_origin
                FROM public.log_audit_trail WHERE company_id=$1 AND resource_id=$2 AND module_code='MS01'
                AND action_type IN ('AGENT_REGISTER','AGENT_ROTATE','AGENT_REVOKE','AGENT_UNINSTALL','AGENT_ENDPOINT_PLANNED',
                    'AGENT_ENDPOINT_CHANGED','AGENT_INSTALL','AGENT_UPGRADE','AGENT_VERSION_SEEN','AGENT_VERSION_CHANGED')
                ORDER BY created_at DESC,log_id DESC LIMIT 100) e),'[]'::jsonb))
              FROM public.dat_agent WHERE company_id=$1 AND agent_id=$2")
            .bind(company).bind(agent).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        Ok(result.map(|r| r.0))
    }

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
            sqlx::types::Json<Value>,
            Option<DateTime<Utc>>,
        );
        let agents = sqlx::query_as::<_, AgentRow>(
            "SELECT a.agent_id, a.server_id, a.credential_version IS NOT NULL, latest.hostname,
                CASE WHEN a.credential_version IS NOT NULL AND a.status = 'ONLINE' AND a.last_seen_at >= now() - interval '5 minutes'
                    THEN 'ONLINE' ELSE 'OFFLINE' END AS status,
                a.last_seen_at, latest.active_endpoint, latest.endpoint_role, jsonb_build_object('info',latest.payload->'agent_info','depth',latest.payload->'queue_depth',
                  'age',CASE WHEN latest.received_at IS NOT NULL THEN
                    greatest(0,floor(extract(epoch FROM now()-latest.received_at)))::bigint END,
                  'offset',latest.payload->'clock_offset_seconds',
                  'uninstalled',a.status='OFFLINE' AND EXISTS (SELECT FROM public.log_audit_trail l
                     WHERE l.company_id=a.company_id AND l.module_code='MS01' AND l.resource_id=a.agent_id
                     AND l.action_type='AGENT_UNINSTALL' AND l.created_at>=a.last_seen_at)), latest.received_at
             FROM public.dat_agent a
             LEFT JOIN LATERAL (
                SELECT t.received_at, t.payload, t.payload ->> 'hostname' AS hostname, t.payload->>'active_endpoint' AS active_endpoint, t.payload->>'endpoint_role' AS endpoint_role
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
            |(agent_id, server_id, credential_active, hostname, status, last_seen_at, active_endpoint, endpoint_role, meta, last_sync_at)| TelemetryAgent {
                agent_id,
                server_id,
                credential_active,
                hostname,
                status,
                last_seen_at, active_endpoint, endpoint_role,
                uninstalled: meta.0["uninstalled"]==true,
                agent_info: serde_json::from_value(meta.0["info"].clone()).ok(),
                delivery_age_seconds: meta.0["age"].as_u64(),
                clock_offset_seconds: meta.0["offset"].as_i64(),
                queue_depth: meta.0["depth"].as_u64().filter(|n| *n <= 86400),
                last_sync_at,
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

#[cfg(test)]
mod history_tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn preserves_replay_order_with_agent_clock_drift() {
        let now = Utc::now();
        for skew in [-28, 0, 28] {
            let sent = now + Duration::seconds(skew);
            for age in [86400, 40, 30, 20, 10] {
                let delta = Duration::seconds(age);
                assert_eq!(
                    history_time(sent - delta, sent.timestamp(), now),
                    Some(now - delta)
                );
            }
            assert!(history_time(sent + Duration::seconds(10), sent.timestamp(), now).is_none());
            assert!(history_time(sent - Duration::hours(25), sent.timestamp(), now).is_none());
        }
    }
}
