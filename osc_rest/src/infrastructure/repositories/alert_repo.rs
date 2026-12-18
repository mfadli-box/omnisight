use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{postgres::PgRow, PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::application::use_cases::alert::AlertResource;
use crate::{
    application::use_cases::alert::{
        AlertStore, Delivery, EvaluateSample, Evaluation, EvaluationRule, Sample,
    },
    domain::entities::alert::{
        AlertError, AlertPage, AlertRuleDTO, ChannelType, CreateAlertRuleRequest, Event,
        IncidentDTO, NotificationChannelDTO, WebhookPayloadDTO,
    },
};

pub struct AlertRepository(pub PgPool);

impl From<sqlx::Error> for AlertError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

const RULE_COLUMNS: &str = "rule_id, company_id, monitor_id, agent_id, metric_type, condition,
    threshold_value, duration_sec, max_sample_gap_sec, is_active";
const INCIDENT_COLUMNS: &str =
    "incident_id, rule_id, company_id, status, triggered_at, acknowledged_at, resolved_at";
const CHANNEL_COLUMNS: &str = "channel_id, company_id, type, is_active";

impl AlertRepository {
    async fn scoped(&self, company: Uuid) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    async fn page<T>(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
        query: impl sqlx::SqlSafeStr + Send,
        decode: fn(PgRow) -> Result<T, sqlx::Error>,
    ) -> Result<AlertPage<T>, AlertError> {
        let mut tx = self.scoped(company).await?;
        let mut rows = sqlx::query(query)
            .bind(company)
            .bind(i64::from(size) + 1)
            .bind(i64::from(page - 1) * i64::from(size))
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        let has_more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let items = rows.into_iter().map(decode).collect::<Result<_, _>>()?;
        Ok(AlertPage {
            items,
            page,
            page_size: size,
            has_more,
        })
    }
}

#[async_trait]
impl AlertStore for AlertRepository {
    async fn rules(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<AlertRuleDTO>, AlertError> {
        let query = format!(
            "SELECT {RULE_COLUMNS} FROM public.dat_alert_rules
                            WHERE company_id = $1 ORDER BY rule_id LIMIT $2 OFFSET $3"
        );
        self.page(company, page, size, sqlx::AssertSqlSafe(query), rule_dto)
            .await
    }

    async fn incidents(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<IncidentDTO>, AlertError> {
        let query = format!(
            "SELECT {INCIDENT_COLUMNS} FROM public.trx_incidents
            WHERE company_id = $1 ORDER BY triggered_at DESC, incident_id LIMIT $2 OFFSET $3"
        );
        self.page(
            company,
            page,
            size,
            sqlx::AssertSqlSafe(query),
            incident_dto,
        )
        .await
    }

    async fn channels(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<NotificationChannelDTO>, AlertError> {
        let query = format!(
            "SELECT {CHANNEL_COLUMNS} FROM public.dat_notification_channels
                            WHERE company_id = $1 ORDER BY channel_id LIMIT $2 OFFSET $3"
        );
        self.page(company, page, size, sqlx::AssertSqlSafe(query), channel_dto)
            .await
    }

    async fn create_rule(
        &self,
        company: Uuid,
        rule: CreateAlertRuleRequest,
    ) -> Result<AlertRuleDTO, AlertError> {
        let mut tx = self.scoped(company).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO public.dat_alert_rules (company_id, monitor_id, agent_id, metric_type, condition,
                 threshold_value, duration_sec, max_sample_gap_sec, is_active)
             SELECT $1, $2, $3, $4, $5, $6, $7, COALESCE($8, sources.max_gap), $9
             FROM (
                 SELECT greatest(interval_sec * 2, 5) AS max_gap FROM public.dat_monitors
                 WHERE company_id = $1 AND monitor_id = $2
                 UNION ALL
                 SELECT 120 FROM public.dat_agent WHERE company_id = $1 AND agent_id = $3
             ) sources RETURNING {RULE_COLUMNS}"
        )))
        .bind(company)
        .bind(rule.monitor_id)
        .bind(rule.agent_id)
        .bind(rule.metric_type.as_str())
        .bind(rule.condition.as_str())
        .bind(rule.threshold_value)
        .bind(rule.duration_sec)
        .bind(rule.max_sample_gap_sec)
        .bind(rule.is_active.unwrap_or(true))
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AlertError::NotFound)?;
        let created = rule_dto(row)?;
        tx.commit().await?;
        Ok(created)
    }

    async fn create_channel(
        &self,
        channel: NotificationChannelDTO,
        sealed: &[u8],
    ) -> Result<NotificationChannelDTO, AlertError> {
        let mut tx = self.scoped(channel.company_id).await?;
        sqlx::query("INSERT INTO public.dat_notification_channels
                (channel_id, company_id, type, is_active, config_json_encrypted) VALUES ($1,$2,$3,$4,$5)")
            .bind(channel.channel_id)
            .bind(channel.company_id)
            .bind(&channel.kind)
            .bind(channel.is_active)
            .bind(sealed)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(channel)
    }

    async fn acknowledge(&self, company: Uuid, incident: Uuid) -> Result<IncidentDTO, AlertError> {
        let mut tx = self.scoped(company).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE public.trx_incidents SET status = 'ACKNOWLEDGED',
                 acknowledged_at = COALESCE(acknowledged_at, greatest(clock_timestamp(), triggered_at))
             WHERE company_id = $1 AND incident_id = $2 AND status IN ('TRIGGERED','ACKNOWLEDGED')
             RETURNING {INCIDENT_COLUMNS}"
        )))
        .bind(company)
        .bind(incident)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM public.trx_incidents WHERE company_id = $1 AND incident_id = $2)",
            )
            .bind(company).bind(incident).fetch_one(&mut *tx).await?;
            return Err(if exists {
                AlertError::Conflict
            } else {
                AlertError::NotFound
            });
        };
        let incident = incident_dto(row)?;
        tx.commit().await?;
        Ok(incident)
    }

    async fn set_active(
        &self,
        company: Uuid,
        actor: Uuid,
        kind: AlertResource,
        id: Uuid,
        active: bool,
    ) -> Result<(), AlertError> {
        let mut tx = self.scoped(company).await?;
        // Coordinate with the evaluator and, for channels, with delivery claims.
        for seed in [81_i64, 82] {
            if seed == 82 && matches!(kind, AlertResource::Rule) {
                break;
            }
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,$2))")
                .bind(company.to_string())
                .bind(seed)
                .execute(&mut *tx)
                .await?;
        }
        let (select, update, action) = match kind {
            AlertResource::Rule => ("SELECT is_active FROM public.dat_alert_rules WHERE company_id=$1 AND rule_id=$2 FOR UPDATE",
                "UPDATE public.dat_alert_rules SET is_active=$3 WHERE company_id=$1 AND rule_id=$2","ALERT_RULE_STATUS"),
            AlertResource::Channel => ("SELECT is_active FROM public.dat_notification_channels WHERE company_id=$1 AND channel_id=$2 FOR UPDATE",
                "UPDATE public.dat_notification_channels SET is_active=$3 WHERE company_id=$1 AND channel_id=$2","ALERT_CHANNEL_STATUS"),
        };
        let previous = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(select))
            .bind(company)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(AlertError::NotFound)?;
        if previous == active {
            tx.commit().await?;
            return Ok(());
        }
        if matches!(kind, AlertResource::Rule) {
            let open = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM public.trx_incidents
                WHERE company_id=$1 AND rule_id=$2 AND status IN ('TRIGGERED','ACKNOWLEDGED'))",
            )
            .bind(company)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if open {
                return Err(AlertError::OpenIncident);
            }
            // Start the duration window from scratch and ignore queued samples from the previous period.
            sqlx::query("INSERT INTO public.trx_alert_rule_state(company_id,rule_id,last_sample_at,violating_since)
                VALUES ($1,$2,clock_timestamp(),NULL) ON CONFLICT (company_id,rule_id)
                DO UPDATE SET last_sample_at=excluded.last_sample_at,violating_since=NULL")
                .bind(company).bind(id).execute(&mut *tx).await?;
        } else if !active {
            sqlx::query(
                "UPDATE public.trx_alert_deliveries SET finished_at=now(), outcome='failed'
                WHERE company_id=$1 AND channel_id=$2 AND finished_at IS NULL",
            )
            .bind(company)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(sqlx::AssertSqlSafe(update))
            .bind(company)
            .bind(id)
            .bind(active)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO public.log_audit_trail(company_id,user_id,module_code,action_type,resource_id,new_state,http_status)
            VALUES($1,$2,'MS03',$3,$4,jsonb_build_object('is_active',$5::boolean),204)")
            .bind(company).bind(actor).bind(action).bind(id.to_string()).bind(active).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn evaluation_companies(&self) -> Result<Vec<Uuid>, AlertError> {
        sqlx::query_scalar("SELECT public.alert_evaluation_companies()")
            .fetch_all(&self.0)
            .await
            .map_err(Into::into)
    }

    async fn process(&self, company: Uuid, evaluate: EvaluateSample) -> Result<(), AlertError> {
        let mut tx = self.scoped(company).await?;
        if !worker_lock(&mut tx, company, 81).await? {
            return Ok(());
        }
        let samples = sqlx::query_as::<
            _,
            (
                i64,
                Option<Uuid>,
                Option<String>,
                DateTime<Utc>,
                sqlx::types::Json<Value>,
            ),
        >(
            "SELECT id, monitor_id, agent_id, sampled_at, payload FROM public.trx_alert_samples
             WHERE company_id = $1 ORDER BY id LIMIT 64",
        )
        .bind(company)
        .fetch_all(&mut *tx)
        .await?;

        let mut processed = Vec::with_capacity(samples.len());
        for (id, monitor, agent, at, payload) in samples {
            let sample = Sample {
                at,
                payload: payload.0,
            };
            let rules = sqlx::query(
                "SELECT r.*, s.last_sample_at, s.violating_since,
                        i.incident_id AS open_incident
                 FROM public.dat_alert_rules r
                 LEFT JOIN public.trx_alert_rule_state s USING (company_id, rule_id)
                 LEFT JOIN public.trx_incidents i ON i.company_id = r.company_id AND i.rule_id = r.rule_id
                     AND i.status IN ('TRIGGERED','ACKNOWLEDGED')
                 WHERE r.company_id = $1 AND r.is_active AND r.created_at <= $4
                       AND (r.monitor_id = $2 OR r.agent_id = $3)
                 ORDER BY r.rule_id",
            )
            .bind(company).bind(monitor).bind(agent.as_deref()).bind(at)
            .fetch_all(&mut *tx).await?;
            for row in rules {
                let rule = EvaluationRule {
                    last_sample_at: row.try_get("last_sample_at")?,
                    violating_since: row.try_get("violating_since")?,
                    open_incident: row.try_get("open_incident")?,
                    rule: rule_dto(row)?,
                };
                if let Some(result) = evaluate(&rule, &sample) {
                    persist_evaluation(&mut tx, rule, sample.at, result).await?;
                }
            }
            processed.push(id);
        }
        if !processed.is_empty() {
            sqlx::query(
                "DELETE FROM public.trx_alert_samples WHERE company_id = $1 AND id = ANY($2)",
            )
            .bind(company)
            .bind(processed)
            .execute(&mut *tx)
            .await?;
        }
        Ok(tx.commit().await?)
    }

    async fn delivery_companies(&self) -> Result<Vec<Uuid>, AlertError> {
        sqlx::query_scalar("SELECT public.alert_delivery_companies()")
            .fetch_all(&self.0)
            .await
            .map_err(Into::into)
    }

    async fn claim(&self, company: Uuid) -> Result<Option<Delivery>, AlertError> {
        let mut tx = self.scoped(company).await?;
        if !worker_lock(&mut tx, company, 82).await? {
            return Ok(None);
        }

        sqlx::query(
            "UPDATE public.trx_alert_deliveries SET finished_at = now(), outcome = 'failed'
             WHERE company_id = $1 AND finished_at IS NULL AND available_at <= now() AND attempts = 3",
        )
        .bind(company).execute(&mut *tx).await?;

        let job = sqlx::query_as::<_, (Uuid, Uuid, String, Vec<u8>, bool, sqlx::types::Json<WebhookPayloadDTO>)>(
            "SELECT d.delivery_id, d.channel_id, c.type, c.config_json_encrypted, c.is_active, d.payload
             FROM public.trx_alert_deliveries d JOIN public.dat_notification_channels c USING (company_id, channel_id)
             WHERE d.company_id = $1 AND d.finished_at IS NULL AND d.available_at <= now()
               AND (d.event = 'TRIGGERED' OR NOT EXISTS (
                    SELECT FROM public.trx_alert_deliveries prior
                    WHERE (prior.company_id, prior.incident_id, prior.channel_id) =
                          (d.company_id, d.incident_id, d.channel_id)
                          AND prior.event = 'TRIGGERED' AND prior.finished_at IS NULL
               ))
             ORDER BY d.available_at, d.delivery_id LIMIT 1",
        )
        .bind(company).fetch_optional(&mut *tx).await?;
        let Some((id, channel, kind, sealed, is_active, payload)) = job else {
            tx.commit().await?;
            return Ok(None);
        };
        let granted = sqlx::query(
            "INSERT INTO public.trx_alert_delivery_budget (company_id, next_attempt_at)
             VALUES ($1, now() + interval '1 second')
             ON CONFLICT (company_id) DO UPDATE SET next_attempt_at = EXCLUDED.next_attempt_at
             WHERE trx_alert_delivery_budget.next_attempt_at <= now()",
        )
        .bind(company)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if granted == 0 {
            tx.commit().await?;
            return Ok(None);
        }
        let attempt = sqlx::query_scalar(
            "UPDATE public.trx_alert_deliveries SET attempts = attempts + 1,
                 available_at = now() + interval '30 seconds'
             WHERE company_id = $1 AND delivery_id = $2 RETURNING attempts",
        )
        .bind(company)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        let kind = ChannelType::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Protocol("unexpected notification channel type".into()))?;
        tx.commit().await?;
        Ok(Some(Delivery {
            id,
            company,
            channel,
            kind,
            sealed,
            is_active,
            payload: payload.0,
            attempt,
        }))
    }

    async fn finish(
        &self,
        delivery: &Delivery,
        outcome: Option<&str>,
        retry_sec: i32,
    ) -> Result<(), AlertError> {
        let mut tx = self.scoped(delivery.company).await?;
        sqlx::query(
            "UPDATE public.trx_alert_deliveries
             SET outcome = $4, finished_at = CASE WHEN $4::text IS NOT NULL THEN now() END,
                 available_at = now() + make_interval(secs => $5::int)
             WHERE company_id = $1 AND delivery_id = $2 AND attempts = $3 AND finished_at IS NULL",
        )
        .bind(delivery.company)
        .bind(delivery.id)
        .bind(delivery.attempt)
        .bind(outcome)
        .bind(retry_sec)
        .execute(&mut *tx)
        .await?;
        Ok(tx.commit().await?)
    }

    async fn prune_deliveries(&self) -> Result<(), AlertError> {
        sqlx::query("SELECT public.alert_prune_deliveries()")
            .execute(&self.0)
            .await?;
        Ok(())
    }
}

async fn worker_lock(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    seed: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, $2))")
        .bind(company.to_string())
        .bind(seed)
        .fetch_one(&mut **tx)
        .await
}

async fn persist_evaluation(
    tx: &mut Transaction<'_, Postgres>,
    evaluation: EvaluationRule,
    at: DateTime<Utc>,
    result: Evaluation,
) -> Result<(), sqlx::Error> {
    let company = evaluation.rule.company_id;
    let rule = evaluation.rule;
    sqlx::query(
        "INSERT INTO public.trx_alert_rule_state (company_id, rule_id, last_sample_at, violating_since)
         VALUES ($1,$2,$3,$4)
         ON CONFLICT (company_id, rule_id) DO UPDATE SET last_sample_at = EXCLUDED.last_sample_at,
             violating_since = EXCLUDED.violating_since",
    )
    .bind(company).bind(rule.rule_id).bind(at).bind(result.violating_since)
    .execute(&mut **tx).await?;
    let Some((event, value)) = result.transition else {
        return Ok(());
    };

    let incident = match event {
        Event::Triggered => {
            sqlx::query_scalar(
                "INSERT INTO public.trx_incidents (company_id, rule_id, status, triggered_at)
             VALUES ($1,$2,'TRIGGERED',$3) RETURNING incident_id",
            )
            .bind(company)
            .bind(rule.rule_id)
            .bind(at)
            .fetch_one(&mut **tx)
            .await?
        }
        Event::Resolved => {
            sqlx::query_scalar(
                "UPDATE public.trx_incidents SET status = 'RESOLVED',
                 resolved_at = greatest($3, triggered_at, acknowledged_at)
             WHERE company_id = $1 AND incident_id = $2 RETURNING incident_id",
            )
            .bind(company)
            .bind(evaluation.open_incident)
            .bind(at)
            .fetch_one(&mut **tx)
            .await?
        }
    };
    let payload = WebhookPayloadDTO {
        company_id: company,
        incident_id: incident,
        rule_id: rule.rule_id,
        monitor_id: rule.monitor_id,
        agent_id: rule.agent_id,
        status: event,
        metric_type: rule.metric_type,
        observed_value: value,
        threshold_value: rule.threshold_value,
        occurred_at: at,
    };
    sqlx::query(
        "INSERT INTO public.trx_alert_deliveries (company_id, incident_id, channel_id, event, payload)
         SELECT company_id, $2, channel_id, $3, $4
         FROM public.dat_notification_channels WHERE company_id = $1 AND is_active",
    )
    .bind(company).bind(incident).bind(event.as_str()).bind(sqlx::types::Json(payload))
    .execute(&mut **tx).await?;
    Ok(())
}

fn rule_dto(row: PgRow) -> Result<AlertRuleDTO, sqlx::Error> {
    Ok(AlertRuleDTO {
        rule_id: row.try_get("rule_id")?,
        company_id: row.try_get("company_id")?,
        monitor_id: row.try_get("monitor_id")?,
        agent_id: row.try_get("agent_id")?,
        metric_type: row.try_get("metric_type")?,
        condition: row.try_get("condition")?,
        threshold_value: row.try_get("threshold_value")?,
        duration_sec: row.try_get("duration_sec")?,
        max_sample_gap_sec: row.try_get("max_sample_gap_sec")?,
        is_active: row.try_get("is_active")?,
    })
}

fn incident_dto(row: PgRow) -> Result<IncidentDTO, sqlx::Error> {
    Ok(IncidentDTO {
        incident_id: row.try_get("incident_id")?,
        rule_id: row.try_get("rule_id")?,
        company_id: row.try_get("company_id")?,
        status: row.try_get("status")?,
        triggered_at: row.try_get("triggered_at")?,
        acknowledged_at: row.try_get("acknowledged_at")?,
        resolved_at: row.try_get("resolved_at")?,
    })
}

fn channel_dto(row: PgRow) -> Result<NotificationChannelDTO, sqlx::Error> {
    Ok(NotificationChannelDTO {
        channel_id: row.try_get("channel_id")?,
        company_id: row.try_get("company_id")?,
        kind: row.try_get("type")?,
        is_active: row.try_get("is_active")?,
    })
}
