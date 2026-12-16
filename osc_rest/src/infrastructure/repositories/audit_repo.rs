use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{types::Json, PgPool, Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::{AuditFilter, AuditStore},
    domain::entities::{
        audit::{AuditEvent, AuditLogDTO, AuditPage},
        rbac::RbacError,
    },
};

pub struct AuditRepository(pub PgPool);

const FIELDS: &str = "log_id, company_id, user_id, action_type, module_code, resource_id,
    old_state, new_state, host(ip_address) AS ip_address, user_agent, duration_ms, http_status, created_at";

type AuditRow = (
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    String,
    String,
    Option<Json<Value>>,
    Option<Json<Value>>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<i16>,
    DateTime<Utc>,
);

fn into_dto(row: AuditRow) -> AuditLogDTO {
    let (
        log_id,
        company_id,
        user_id,
        action_type,
        module_code,
        resource_id,
        old_state,
        new_state,
        ip_address,
        user_agent,
        duration_ms,
        http_status,
        created_at,
    ) = row;
    AuditLogDTO {
        log_id,
        company_id,
        user_id,
        action_type,
        module_code,
        resource_id,
        old_state: old_state.map(|Json(value)| value),
        new_state: new_state.map(|Json(value)| value),
        ip_address: ip_address.and_then(|address| address.parse().ok()),
        user_agent,
        duration_ms,
        http_status,
        created_at,
    }
}

impl AuditRepository {
    async fn scoped(
        &self,
        company: Uuid,
        consistent_read: bool,
    ) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        if consistent_read {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    pub(crate) async fn insert(&self, event: &AuditEvent) -> Result<(), sqlx::Error> {
        let mut tx = self.scoped(event.company_id, false).await?;
        sqlx::query(
            "INSERT INTO public.log_audit_trail (
                log_id, company_id, user_id, action_type, module_code, resource_id,
                old_state, new_state, ip_address, user_agent, duration_ms, http_status, created_at
            ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9::text::inet,$10,$11,$12,$13)
            ON CONFLICT (log_id, created_at) DO NOTHING",
        )
        .bind(event.log_id)
        .bind(event.company_id)
        .bind(event.user_id)
        .bind(event.action_type)
        .bind(event.module_code)
        .bind(&event.resource_id)
        .bind(event.old_state.as_ref().map(Json))
        .bind(event.new_state.as_ref().map(Json))
        .bind(event.ip_address.map(|address| address.to_string()))
        .bind(&event.user_agent)
        .bind(event.duration_ms)
        .bind(event.http_status)
        .bind(event.created_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }
}

fn append_filters(
    query: &mut QueryBuilder<Postgres>,
    company: Uuid,
    filter: &AuditFilter,
) {
    query
        .push(" FROM public.log_audit_trail WHERE company_id = ")
        .push_bind(company);
    if let Some(user) = filter.user_id {
        query.push(" AND user_id = ").push_bind(user);
    }
    if let Some(action) = &filter.action_type {
        query.push(" AND action_type = ").push_bind(action);
    }
    if let Some(module) = &filter.module_code {
        query.push(" AND module_code = ").push_bind(module);
    }
    if let Some(start) = filter.start {
        query.push(" AND created_at >= ").push_bind(start);
    }
    if let Some(end) = filter.end {
        query.push(" AND created_at < ").push_bind(end);
    }
}

fn read_error(error: sqlx::Error) -> RbacError {
    tracing::error!(sqlstate = ?error.as_database_error().and_then(|error| error.code()), "audit read failed");
    match error {
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
            RbacError::Unavailable
        }
        _ => RbacError::Internal,
    }
}

#[async_trait]
impl AuditStore for AuditRepository {
    async fn list(&self, company_id: Uuid, filter: AuditFilter) -> Result<AuditPage, RbacError> {
        let mut tx = self.scoped(company_id, true).await.map_err(read_error)?;
        let mut count = QueryBuilder::new("SELECT count(*)");
        append_filters(&mut count, company_id, &filter);
        let total: i64 = count
            .build_query_scalar()
            .fetch_one(&mut *tx)
            .await
            .map_err(read_error)?;
        let mut list = QueryBuilder::new(format!("SELECT {FIELDS}"));
        append_filters(&mut list, company_id, &filter);
        let limit = i64::from(filter.limit);
        list.push(" ORDER BY created_at DESC, log_id DESC LIMIT ")
            .push_bind(limit)
            .push(" OFFSET ")
            .push_bind((i64::from(filter.page) - 1) * limit);
        let rows: Vec<AuditRow> = list
            .build_query_as()
            .fetch_all(&mut *tx)
            .await
            .map_err(read_error)?;
        tx.commit().await.map_err(read_error)?;
        Ok(AuditPage {
            items: rows.into_iter().map(into_dto).collect(),
            total,
            page: filter.page,
            limit: filter.limit,
        })
    }

    async fn detail(&self, company_id: Uuid, id: Uuid) -> Result<Option<AuditLogDTO>, RbacError> {
        let mut tx = self.scoped(company_id, false).await.map_err(read_error)?;
        let row = sqlx::query_as::<_, AuditRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {FIELDS} FROM public.log_audit_trail
             WHERE company_id = $1 AND log_id = $2 ORDER BY created_at DESC LIMIT 1"
        )))
        .bind(company_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(read_error)?;
        tx.commit().await.map_err(read_error)?;
        Ok(row.map(into_dto))
    }
}
