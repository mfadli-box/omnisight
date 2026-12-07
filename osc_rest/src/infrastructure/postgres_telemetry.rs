use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::application::use_cases::ingest_telemetry::{
    AuthenticatedSample, IngestError, TelemetryRepository,
};

pub struct PgTelemetryRepository(pub PgPool);

impl From<sqlx::Error> for IngestError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

#[async_trait]
impl TelemetryRepository for PgTelemetryRepository {
    async fn record(
        &self,
        sample: AuthenticatedSample<'_>,
        payload: &Value,
    ) -> Result<(), IngestError> {
        let mut tx = self.0.begin().await?;
        sqlx::query(
            "DELETE FROM public.trx_telemetry_nonce
             WHERE agent_id = $1 AND expires_at <= clock_timestamp()",
        )
        .bind(sample.agent_id)
        .execute(&mut *tx)
        .await?;
        let reserved = sqlx::query(
            "INSERT INTO public.trx_telemetry_nonce (agent_id, nonce, expires_at)
             SELECT $1, $2, to_timestamp($3)
             WHERE to_timestamp($3) > clock_timestamp()
             ON CONFLICT DO NOTHING",
        )
        .bind(sample.agent_id)
        .bind(sample.nonce)
        .bind(sample.expires_at as f64)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if reserved == 0 {
            return Err(IngestError::Unauthorized);
        }
        let registered = sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
            "UPDATE public.dat_agent SET status = 'ONLINE', last_seen_at = GREATEST(last_seen_at, now())
             WHERE agent_id = $1 RETURNING company_id, now()",
        )
        .bind(sample.agent_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((company_id, received_at)) = registered {
            sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
                .bind(company_id.to_string())
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO public.trx_agent_telemetry (company_id, agent_id, received_at, payload)
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(company_id)
            .bind(sample.agent_id)
            .bind(received_at)
            .bind(sqlx::types::Json(payload))
            .execute(&mut *tx)
            .await?;
        } else if sample.require_registration {
            return Err(IngestError::Unauthorized);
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
    hostname: Option<String>,
    status: String,
    last_seen_at: Option<DateTime<Utc>>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct InterfaceMetrics {
    name: String,
    #[serde(default)]
    loopback: bool,
    bytes_sent: Option<u64>,
    bytes_received: Option<u64>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct ChartMetrics {
    cpu_percent: f64,
    memory_total_bytes: u64,
    memory_used_bytes: u64,
    disk_total_bytes: u64,
    disk_used_bytes: u64,
    #[serde(default)]
    interfaces: Vec<InterfaceMetrics>,
}

#[derive(serde::Serialize)]
pub struct TelemetrySample {
    received_at: DateTime<Utc>,
    metrics: ChartMetrics,
}

#[derive(serde::Serialize)]
pub struct TelemetryMetrics {
    agents: Vec<TelemetryAgent>,
    samples: Vec<TelemetrySample>,
}

impl PgTelemetryRepository {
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
        let agents = sqlx::query_as::<_, (String, Option<String>, String, Option<DateTime<Utc>>)>(
            "SELECT a.agent_id, latest.hostname,
                CASE WHEN a.status = 'ONLINE' AND a.last_seen_at >= now() - interval '5 minutes'
                    THEN 'ONLINE' ELSE 'OFFLINE' END AS status,
                a.last_seen_at
             FROM public.dat_agent a
             LEFT JOIN LATERAL (
                SELECT t.payload ->> 'hostname' AS hostname
                FROM public.trx_agent_telemetry t
                WHERE t.company_id = a.company_id AND t.agent_id = a.agent_id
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
            |(agent_id, hostname, status, last_seen_at)| TelemetryAgent {
                agent_id,
                hostname,
                status,
                last_seen_at,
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
