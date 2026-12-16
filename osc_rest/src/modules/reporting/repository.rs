use chrono::NaiveDate;
use serde_json::{json, Value};
use sqlx::{types::Json, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::model::{
    ClaimedReport, DailySummaryDTO, GenerateReportRequest, MonthlySummaryDTO, ReportError,
    ReportFormat, ReportJobDTO, ReportKind, ReportPage, ReportPageQuery, ReportScope, ReportTable,
    ReportTemplateDTO,
};

pub struct ReportingRepository(pub PgPool);

const MAX_DETAIL_ROWS: i64 = 5000;
const DAILY: &str = "SELECT to_jsonb(s) FROM public.trx_report_summaries_daily s
    WHERE company_id = $1 AND summary_date BETWEEN $2 AND $3 ORDER BY summary_date";
const MONTHLY: &str = "SELECT to_jsonb(s) || jsonb_build_object(
     'total_depreciated_cost', total_depreciated_cost::text, 'digisign_rental_cost', digisign_rental_cost::text)
    FROM public.trx_report_summaries_monthly s WHERE company_id = $1
      AND (summary_year, summary_month) BETWEEN
          (extract(year FROM $2::date)::int, extract(month FROM $2::date)::int) AND
          (extract(year FROM $3::date)::int, extract(month FROM $3::date)::int)
    ORDER BY summary_year, summary_month";

fn database_error(error: sqlx::Error) -> ReportError {
    tracing::error!(sqlstate = ?error.as_database_error().and_then(|error| error.code()),
        "RP01 PostgreSQL operation failed");
    ReportError::Unavailable
}

impl ReportingRepository {
    async fn scoped(&self, scope: ReportScope) -> Result<Transaction<'_, Postgres>, ReportError> {
        let mut tx = self.0.begin().await.map_err(database_error)?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true),
                    set_config('omnisight.user_id', $2, true), set_config('omnisight.area_id', '', true)")
            .bind(scope.company_id.to_string())
            .bind(scope.user_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        Ok(tx)
    }

    pub(crate) async fn templates(
        &self,
        scope: ReportScope,
    ) -> Result<Vec<ReportTemplateDTO>, ReportError> {
        let mut tx = self.scoped(scope).await?;
        let rows: Vec<Json<ReportTemplateDTO>> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM public.dat_report_templates t
             WHERE company_id = $1 AND is_active ORDER BY code",
        )
        .bind(scope.company_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(rows.into_iter().map(|Json(row)| row).collect())
    }

    pub(crate) async fn enqueue(
        &self,
        scope: ReportScope,
        input: GenerateReportRequest,
    ) -> Result<ReportJobDTO, ReportError> {
        let job: Option<Json<ReportJobDTO>> =
            sqlx::query_scalar("SELECT public.reporting_enqueue_job($1, $2, $3, $4, $5)")
                .bind(scope.company_id)
                .bind(input.template_id)
                .bind(scope.user_id)
                .bind(input.from)
                .bind(input.to)
                .fetch_one(&self.0)
                .await
                .map_err(database_error)?;
        job.map(|Json(job)| job).ok_or(ReportError::NotFound)
    }

    pub(crate) async fn jobs(
        &self,
        scope: ReportScope,
        query: ReportPageQuery,
    ) -> Result<ReportPage, ReportError> {
        let mut tx = self.scoped(scope).await?;
        let size = i64::from(query.page_size);
        let Json(page) = sqlx::query_scalar(
            "WITH matching AS NOT MATERIALIZED (
                SELECT * FROM public.trx_report_jobs WHERE company_id = $1 AND requested_by_user_id = $2
             ), page AS (
                SELECT * FROM matching ORDER BY created_at DESC, job_id DESC LIMIT $3 OFFSET $4
             )
             SELECT json_build_object(
                 'items', COALESCE((SELECT json_agg(page ORDER BY created_at DESC, job_id DESC) FROM page), '[]'),
                 'total', (SELECT count(*) FROM matching), 'page', $5::bigint, 'page_size', $3::bigint)",
        )
        .bind(scope.company_id)
        .bind(scope.user_id)
        .bind(size)
        .bind((i64::from(query.page) - 1) * size)
        .bind(i64::from(query.page))
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(page)
    }

    pub(crate) async fn job(
        &self,
        scope: ReportScope,
        id: Uuid,
    ) -> Result<ReportJobDTO, ReportError> {
        let mut tx = self.scoped(scope).await?;
        let Json(job) = sqlx::query_scalar(
            "SELECT to_jsonb(j) FROM public.trx_report_jobs j
             WHERE company_id = $1 AND requested_by_user_id = $2 AND job_id = $3",
        )
        .bind(scope.company_id)
        .bind(scope.user_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or(ReportError::NotFound)?;
        tx.commit().await.map_err(database_error)?;
        Ok(job)
    }

    pub(crate) async fn download(
        &self,
        scope: ReportScope,
        id: Uuid,
    ) -> Result<(String, i64, ReportFormat), ReportError> {
        let mut tx = self.scoped(scope).await?;
        let (key, size, Json(format)): (Option<String>, Option<i64>, Json<ReportFormat>) =
            sqlx::query_as(
                "SELECT j.file_path, j.file_size_bytes, to_jsonb(t.format_type)
                 FROM public.trx_report_jobs j JOIN public.dat_report_templates t USING (company_id, template_id)
                 WHERE j.company_id = $1 AND j.requested_by_user_id = $2 AND j.job_id = $3",
            )
            .bind(scope.company_id)
            .bind(scope.user_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or(ReportError::NotFound)?;
        tx.commit().await.map_err(database_error)?;
        Ok((
            key.ok_or(ReportError::NotReady)?,
            size.ok_or(ReportError::NotReady)?,
            format,
        ))
    }

    pub(crate) async fn daily(
        &self,
        scope: ReportScope,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<DailySummaryDTO>, ReportError> {
        let mut tx = self.scoped(scope).await?;
        let rows = daily(&mut tx, scope.company_id, from, to).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(rows)
    }

    pub(crate) async fn monthly(
        &self,
        scope: ReportScope,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MonthlySummaryDTO>, ReportError> {
        let mut tx = self.scoped(scope).await?;
        let rows = monthly(&mut tx, scope.company_id, from, to).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(rows)
    }

    pub(crate) async fn claim(&self) -> Result<Option<ClaimedReport>, ReportError> {
        let claim: Option<Json<ClaimedReport>> =
            sqlx::query_scalar("SELECT public.reporting_claim_job()")
                .fetch_one(&self.0)
                .await
                .map_err(database_error)?;
        Ok(claim.map(|Json(claim)| claim))
    }

    pub(crate) async fn complete_job(
        &self,
        claim: &ClaimedReport,
        output: Result<(&str, i64), &'static str>,
    ) -> Result<bool, ReportError> {
        let scope = ReportScope {
            company_id: claim.job.company_id,
            user_id: claim.job.requested_by_user_id,
        };
        let mut tx = self.scoped(scope).await?;
        let (key, size, error) = match output {
            Ok((key, size)) => (Some(key), Some(size), None),
            Err(error) => (None, None, Some(error)),
        };
        let updated = sqlx::query(
            "UPDATE public.trx_report_jobs SET
                status = CASE WHEN $6::text IS NULL THEN 'COMPLETED' ELSE 'FAILED' END,
                file_path = $4, file_size_bytes = $5, error_message = $6,
                completed_at = statement_timestamp(), lease_id = NULL, lease_until = NULL
             WHERE company_id = $1 AND job_id = $2 AND lease_id = $3 AND status = 'RUNNING'",
        )
        .bind(scope.company_id)
        .bind(claim.job.job_id)
        .bind(claim.lease_id)
        .bind(key)
        .bind(size)
        .bind(error)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected();
        tx.commit().await.map_err(database_error)?;
        Ok(updated == 1)
    }

    pub(crate) async fn data(
        &self,
        claim: &ClaimedReport,
    ) -> Result<Vec<ReportTable>, ReportError> {
        let job = &claim.job;
        let mut tx = self
            .scoped(ReportScope {
                company_id: job.company_id,
                user_id: job.requested_by_user_id,
            })
            .await?;
        let result = match claim.code {
            ReportKind::ExecutiveSummary | ReportKind::DataExport => {
                let daily = daily(&mut tx, job.company_id, job.from_date, job.to_date).await?;
                let monthly = monthly(&mut tx, job.company_id, job.from_date, job.to_date).await?;
                vec![daily_table(daily), monthly_table(monthly)]
            }
            ReportKind::AssetUtilization => vec![details(&mut tx, job,
                "Server status", &["Host", "Status", "OS", "Registered (UTC)"],
                "SELECT jsonb_build_array(left(hostname, 160), status, left(os_name, 160),
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'))
                 FROM public.dat_server WHERE company_id = $1
                   AND created_at < (($3::date + 1)::timestamp AT TIME ZONE 'UTC')
                   AND $2::date <= $3::date ORDER BY status, hostname, server_id LIMIT $4").await?],
            ReportKind::TicketSla => vec![details(&mut tx, job, "Resolved tickets", 
                &["Ticket", "Priority", "Resolved (UTC)", "Deadline (UTC)", "SLA"],
                "SELECT jsonb_build_array(ticket_number, priority,
                            to_char(resolved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'),
                            to_char(resolution_due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'),
                            CASE WHEN resolved_at <= resolution_due_at THEN 'Met' ELSE 'Breached' END)
                 FROM public.trx_tickets WHERE company_id = $1
                   AND resolved_at >= ($2::date::timestamp AT TIME ZONE 'UTC')
                   AND resolved_at < (($3::date + 1)::timestamp AT TIME ZONE 'UTC')
                 ORDER BY resolved_at, ticket_id LIMIT $4").await?],
            ReportKind::SecurityAudit => vec![details(&mut tx, job,
                "Audit events", &["Time (UTC)", "Module", "Action", "HTTP status"],
                "SELECT jsonb_build_array(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS'),
                                          left(module_code, 80), left(action_type, 80), http_status)
                 FROM public.log_audit_trail WHERE company_id = $1
                   AND created_at >= ($2::date::timestamp AT TIME ZONE 'UTC')
                   AND created_at < (($3::date + 1)::timestamp AT TIME ZONE 'UTC')
                 ORDER BY created_at, log_id LIMIT $4").await?],
        };
        tx.commit().await.map_err(database_error)?;
        Ok(result)
    }
}

async fn daily(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<DailySummaryDTO>, ReportError> {
    let rows: Vec<Json<DailySummaryDTO>> = sqlx::query_scalar(DAILY)
        .bind(company)
        .bind(from)
        .bind(to)
        .fetch_all(&mut **tx)
        .await
        .map_err(database_error)?;
    Ok(rows.into_iter().map(|Json(row)| row).collect())
}

async fn monthly(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<MonthlySummaryDTO>, ReportError> {
    let rows: Vec<Json<MonthlySummaryDTO>> = sqlx::query_scalar(MONTHLY)
        .bind(company)
        .bind(from)
        .bind(to)
        .fetch_all(&mut **tx)
        .await
        .map_err(database_error)?;
    Ok(rows.into_iter().map(|Json(row)| row).collect())
}

async fn details(
    tx: &mut Transaction<'_, Postgres>,
    job: &ReportJobDTO,
    title: &'static str,
    headers: &'static [&'static str],
    query: &'static str,
) -> Result<ReportTable, ReportError> {
    let rows: Vec<Json<Vec<Value>>> = sqlx::query_scalar(query)
        .bind(job.company_id)
        .bind(job.from_date)
        .bind(job.to_date)
        .bind(MAX_DETAIL_ROWS + 1)
        .fetch_all(&mut **tx)
        .await
        .map_err(database_error)?;
    if rows.len() > MAX_DETAIL_ROWS as usize {
        return Err(ReportError::TooManyRows);
    }
    Ok(ReportTable {
        title,
        headers,
        rows: rows.into_iter().map(|Json(row)| row).collect(),
    })
}

fn daily_table(rows: Vec<DailySummaryDTO>) -> ReportTable {
    ReportTable {
        title: "Daily metrics",
        headers: &[
            "Date (UTC)",
            "Servers",
            "Active monitors",
            "Uptime %",
            "Opened",
            "Resolved",
            "Security events",
        ],
        rows: rows
            .into_iter()
            .map(|row| {
                vec![
                    json!(row.summary_date),
                    json!(row.total_assets),
                    json!(row.active_monitors),
                    json!(row.uptime_percentage),
                    json!(row.total_tickets_opened),
                    json!(row.total_tickets_resolved),
                    json!(row.total_security_events),
                ]
            })
            .collect(),
    }
}

fn monthly_table(rows: Vec<MonthlySummaryDTO>) -> ReportTable {
    ReportTable {
        title: "Monthly metrics",
        headers: &[
            "Month (UTC)",
            "Depreciation (IDR)",
            "Rental cost (IDR)",
            "SLA compliance %",
        ],
        rows: rows
            .into_iter()
            .map(|row| {
                vec![
                    json!(format!("{:04}-{:02}", row.summary_year, row.summary_month)),
                    json!(row.total_depreciated_cost),
                    json!(row.digisign_rental_cost),
                    json!(row.sla_compliance_rate),
                ]
            })
            .collect(),
    }
}
