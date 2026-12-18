use std::{collections::BTreeSet, time::Duration};

use chrono::{DateTime, Days, NaiveDate, Utc};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{
    modules::monitoring::ingest::AuthenticatedSample,
    modules::monitoring::model::{
        CreateMonitorRequest, DailyMetrics, MonitorCheckLogDTO, MonitorDTO, MonitorMetrics,
        MonitorPage, MonitorStats, ProbeTarget, UpdateMonitorRequest,
    },
    modules::monitoring::telemetry_repository::reserve_nonce,
};

pub struct MonitoringRepository(pub PgPool);

pub(crate) enum MonitoringError {
    Unauthorized,
    Invalid,
    NotFound,
    Database,
}

impl From<sqlx::Error> for MonitoringError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

const MONITOR_COLUMNS: &str =
    "monitor_id, company_id, name, type, target_url, interval_sec, timeout_sec, is_active";
type CheckRow = (Uuid, Uuid, Option<i32>, i32, bool, DateTime<Utc>);
pub(crate) const TARGET_PAGE_SIZE: usize = 100;

impl MonitoringRepository {
    async fn scoped(&self, company: Uuid) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        set_tenant(&mut tx, company).await?;
        Ok(tx)
    }

    async fn read_snapshot(&self, company: Uuid) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        set_tenant(&mut tx, company).await?;
        Ok(tx)
    }

    pub(crate) async fn list(
        &self,
        company: Uuid,
        page: u32,
        page_size: u32,
    ) -> Result<MonitorPage, MonitoringError> {
        let mut tx = self.read_snapshot(company).await?;
        let total =
            sqlx::query_scalar("SELECT count(*) FROM public.dat_monitors WHERE company_id = $1")
                .bind(company)
                .fetch_one(&mut *tx)
                .await?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {MONITOR_COLUMNS} FROM public.dat_monitors
             WHERE company_id = $1 ORDER BY monitor_id LIMIT $2 OFFSET $3"
        )))
        .bind(company)
        .bind(i64::from(page_size))
        .bind(i64::from(page - 1) * i64::from(page_size))
        .fetch_all(&mut *tx)
        .await?;
        let items = rows
            .into_iter()
            .map(monitor_dto)
            .collect::<Result<_, _>>()?;
        tx.commit().await?;
        Ok(MonitorPage {
            items,
            total,
            page,
            page_size,
        })
    }

    pub(crate) async fn create(
        &self,
        company: Uuid,
        request: CreateMonitorRequest,
    ) -> Result<MonitorDTO, MonitoringError> {
        let monitor = MonitorDTO {
            monitor_id: Uuid::new_v4(),
            company_id: company,
            name: request.name.trim().to_owned(),
            kind: request.kind.as_str().to_owned(),
            target_url: request.target_url,
            interval_sec: request.interval_sec,
            timeout_sec: request.timeout_sec,
            is_active: request.is_active.unwrap_or(true),
        };
        if !monitor.is_valid() {
            return Err(MonitoringError::Invalid);
        }
        let mut tx = self.scoped(company).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO public.dat_monitors ({MONITOR_COLUMNS}) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"
        )))
        .bind(monitor.monitor_id)
        .bind(company)
        .bind(&monitor.name)
        .bind(&monitor.kind)
        .bind(&monitor.target_url)
        .bind(monitor.interval_sec)
        .bind(monitor.timeout_sec)
        .bind(monitor.is_active)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(monitor)
    }

    pub(crate) async fn update(
        &self,
        company: Uuid,
        id: Uuid,
        request: UpdateMonitorRequest,
    ) -> Result<MonitorDTO, MonitoringError> {
        let mut tx = self.scoped(company).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {MONITOR_COLUMNS} FROM public.dat_monitors
             WHERE company_id = $1 AND monitor_id = $2 FOR UPDATE"
        )))
        .bind(company)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(MonitoringError::NotFound)?;
        let mut monitor = monitor_dto(row)?;
        let old_target = (monitor.kind.clone(), monitor.target_url.clone());
        monitor.apply_update(request);
        if !monitor.is_valid() {
            return Err(MonitoringError::Invalid);
        }
        if !monitor.is_active || old_target.0 != monitor.kind || old_target.1 != monitor.target_url {
            sqlx::query(
                "DELETE FROM public.dat_monitor_publication WHERE company_id=$1 AND monitor_id=$2",
            )
            .bind(company)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE public.dat_monitors SET name = $3, type = $4, target_url = $5,
                interval_sec = $6, timeout_sec = $7, is_active = $8
             WHERE company_id = $1 AND monitor_id = $2",
        )
        .bind(company)
        .bind(id)
        .bind(&monitor.name)
        .bind(&monitor.kind)
        .bind(&monitor.target_url)
        .bind(monitor.interval_sec)
        .bind(monitor.timeout_sec)
        .bind(monitor.is_active)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(monitor)
    }

    async fn agent_scope(
        &self,
        sample: AuthenticatedSample<'_>,
    ) -> Result<(Transaction<'_, Postgres>, Uuid), MonitoringError> {
        let mut tx = self.0.begin().await?;
        let company = sqlx::query_scalar(
            "SELECT company_id FROM public.dat_agent
             WHERE agent_id = $1 AND company_id = $2 AND credential_version = $3 FOR SHARE",
        )
        .bind(sample.agent_id)
        .bind(sample.identity.company_id)
        .bind(sample.identity.credential_version)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(MonitoringError::Unauthorized)?;
        if !reserve_nonce(&mut tx, &sample).await? {
            return Err(MonitoringError::Unauthorized);
        }
        set_tenant(&mut tx, company).await?;
        Ok((tx, company))
    }

    pub(crate) async fn targets(
        &self,
        sample: AuthenticatedSample<'_>,
        after: Option<Uuid>,
        allowed: &[ProbeTarget],
    ) -> Result<Vec<MonitorDTO>, MonitoringError> {
        let (mut tx, company) = self.agent_scope(sample).await?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {MONITOR_COLUMNS} FROM public.dat_monitors m
             WHERE company_id = $1 AND is_active AND monitor_id > $2
               AND EXISTS (
                   SELECT FROM jsonb_to_recordset($3) AS allowed (type text, target_url text)
                   WHERE allowed.type = m.type AND allowed.target_url = m.target_url
               )
             ORDER BY monitor_id LIMIT $4"
        )))
        .bind(company)
        .bind(after.unwrap_or(Uuid::nil()))
        .bind(sqlx::types::Json(allowed))
        .bind(TARGET_PAGE_SIZE as i64)
        .fetch_all(&mut *tx)
        .await?;
        let targets = rows
            .into_iter()
            .map(monitor_dto)
            .collect::<Result<_, _>>()?;
        tx.commit().await?;
        Ok(targets)
    }

    pub(crate) async fn ingest(
        &self,
        sample: AuthenticatedSample<'_>,
        checks: &[MonitorCheckLogDTO],
    ) -> Result<u64, MonitoringError> {
        let (mut tx, company) = self.agent_scope(sample).await?;
        let ids: Vec<Uuid> = checks
            .iter()
            .map(|check| check.monitor_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let owned: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.dat_monitors WHERE company_id = $1 AND monitor_id = ANY($2)",
        )
        .bind(company)
        .bind(&ids)
        .fetch_one(&mut *tx)
        .await?;
        if owned != ids.len() as i64 {
            return Err(MonitoringError::NotFound);
        }

        let inserted: i64 = sqlx::query_scalar(
            "WITH inserted AS (
                 INSERT INTO public.log_monitor_checks (
                     company_id, check_id, monitor_id, status_code, response_time_ms, is_up, checked_at
                 )
                 SELECT $1, check_id, monitor_id, status_code, response_time_ms, is_up, checked_at
                 FROM jsonb_to_recordset($2) AS x (
                     check_id uuid, monitor_id uuid, status_code integer,
                     response_time_ms integer, is_up boolean, checked_at timestamptz
                 )
                 ORDER BY check_id
                 ON CONFLICT (company_id, check_id) DO NOTHING
                 RETURNING monitor_id, checked_at, is_up, response_time_ms
             ), rolled_up AS (
                 INSERT INTO public.trx_monitor_daily
                     (company_id, monitor_id, day, check_count, up_count, total_response_time_ms)
                 SELECT $1, monitor_id, (checked_at AT TIME ZONE 'UTC')::date AS day,
                     count(*), count(*) FILTER (WHERE is_up), sum(response_time_ms)
                 FROM inserted
                 GROUP BY monitor_id, day
                 ORDER BY monitor_id, day
                 ON CONFLICT (company_id, monitor_id, day) DO UPDATE
                 SET check_count = trx_monitor_daily.check_count + EXCLUDED.check_count,
                     up_count = trx_monitor_daily.up_count + EXCLUDED.up_count,
                     total_response_time_ms =
                         trx_monitor_daily.total_response_time_ms + EXCLUDED.total_response_time_ms
             )
             SELECT count(*) FROM inserted",
        )
        .bind(company)
        .bind(sqlx::types::Json(checks))
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(inserted as u64)
    }

    pub(crate) async fn metrics(
        &self,
        company: Uuid,
        id: Uuid,
        days: u32,
    ) -> Result<MonitorMetrics, MonitoringError> {
        let through_day = Utc::now().date_naive();
        let from_day = through_day - Days::new(u64::from(days - 1));
        let mut tx = self.read_snapshot(company).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM public.dat_monitors WHERE company_id = $1 AND monitor_id = $2
             )",
        )
        .bind(company)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            return Err(MonitoringError::NotFound);
        }
        let publication = sqlx::query_as::<_,(Uuid,String)>(
            "SELECT slug,label FROM public.dat_monitor_publication WHERE company_id=$1 AND monitor_id=$2")
            .bind(company).bind(id).fetch_optional(&mut *tx).await?
            .map(|(slug,label)|super::model::Publication{slug,label});
        let daily = sqlx::query_as::<_, (NaiveDate, i64, i64, i64)>(
            "SELECT day, check_count, up_count, total_response_time_ms FROM public.trx_monitor_daily
             WHERE company_id = $1 AND monitor_id = $2 AND day BETWEEN $3 AND $4 ORDER BY day",
        )
        .bind(company)
        .bind(id)
        .bind(from_day)
        .bind(through_day)
        .fetch_all(&mut *tx)
        .await?;
        let latest_check = sqlx::query_as::<_, CheckRow>(
            "SELECT check_id, monitor_id, status_code, response_time_ms, is_up, checked_at
             FROM public.log_monitor_checks WHERE company_id = $1 AND monitor_id = $2
             ORDER BY checked_at DESC, check_id DESC LIMIT 1",
        )
        .bind(company)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(
            |(check_id, monitor_id, status_code, response_time_ms, is_up, checked_at)| {
                MonitorCheckLogDTO {
                    check_id,
                    monitor_id,
                    status_code,
                    response_time_ms,
                    is_up,
                    checked_at,
                }
            },
        );
        tx.commit().await?;

        let mut totals = (0, 0, 0);
        let history = daily
            .into_iter()
            .map(|(day, count, up, latency)| {
                totals.0 += count;
                totals.1 += up;
                totals.2 += latency;
                DailyMetrics {
                    day,
                    stats: MonitorStats::from_totals(count, up, latency),
                }
            })
            .collect();
        Ok(MonitorMetrics {
            publication,
            monitor_id: id,
            from_day,
            through_day,
            latest_check,
            history,
            stats: MonitorStats::from_totals(totals.0, totals.1, totals.2),
        })
    }

    pub async fn retain_history(&self) {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if sqlx::query("SELECT public.monitoring_purge_expired()")
                .execute(&self.0)
                .await
                .is_err()
            {
                tracing::warn!("monitoring retention failed");
            }
        }
    }
}

async fn set_tenant(tx: &mut Transaction<'_, Postgres>, company: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
        .bind(company.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn monitor_dto(row: sqlx::postgres::PgRow) -> Result<MonitorDTO, sqlx::Error> {
    Ok(MonitorDTO {
        monitor_id: row.try_get("monitor_id")?,
        company_id: row.try_get("company_id")?,
        name: row.try_get("name")?,
        kind: row.try_get("type")?,
        target_url: row.try_get("target_url")?,
        interval_sec: row.try_get("interval_sec")?,
        timeout_sec: row.try_get("timeout_sec")?,
        is_active: row.try_get("is_active")?,
    })
}

impl MonitoringRepository {
    pub(crate) async fn public_status(
        &self,
        slug: Uuid,
    ) -> Result<super::model::PublicStatus, MonitoringError> {
        let (name, status) = sqlx::query_as::<_, (String, String)>(
            "SELECT label,status FROM public.monitor_public_status($1)",
        )
        .bind(slug)
        .fetch_optional(&self.0)
        .await?
        .ok_or(MonitoringError::NotFound)?;
        Ok(super::model::PublicStatus { name, status })
    }

    pub(crate) async fn publish(
        &self,
        company: Uuid,
        actor: Uuid,
        monitor: Uuid,
        label: Option<&str>,
    ) -> Result<Option<super::model::Publication>, MonitoringError> {
        let mut tx = self.scoped(company).await?;
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM public.dat_monitors
            WHERE company_id=$1 AND monitor_id=$2 FOR UPDATE",
        )
        .bind(company)
        .bind(monitor)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(MonitoringError::NotFound)?;
        let publication = if let Some(label) = label {
            if !active {
                return Err(MonitoringError::Invalid);
            }
            let slug=sqlx::query_scalar("INSERT INTO public.dat_monitor_publication(company_id,monitor_id,label)
                VALUES ($1,$2,$3) ON CONFLICT (company_id,monitor_id) DO UPDATE SET label=excluded.label RETURNING slug")
                .bind(company).bind(monitor).bind(label).fetch_one(&mut *tx).await?;
            Some(super::model::Publication {
                slug,
                label: label.to_owned(),
            })
        } else {
            sqlx::query(
                "DELETE FROM public.dat_monitor_publication WHERE company_id=$1 AND monitor_id=$2",
            )
            .bind(company)
            .bind(monitor)
            .execute(&mut *tx)
            .await?;
            None
        };
        sqlx::query("INSERT INTO public.log_audit_trail(company_id,user_id,module_code,action_type,resource_id,new_state,http_status)
            VALUES($1,$2,'MS02',$3,$4,jsonb_build_object('published',$5::boolean),200)")
            .bind(company).bind(actor).bind(if label.is_some() {"STATUS_PUBLISHED"} else {"STATUS_UNPUBLISHED"})
            .bind(monitor.to_string()).bind(label.is_some()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(publication)
    }
}
