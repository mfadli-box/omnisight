use async_trait::async_trait;
use serde::de::DeserializeOwned;
use sqlx::{types::Json, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::{is_capturing, record_change},
    application::use_cases::mcp::{Invocation, McpStore, NewTool, HEALTH_TOOL},
    domain::{
        entities::{
            mcp::*,
            rbac::{Action, Section},
        },
        AuthSession,
    },
};

use super::rbac_repo::{lock_tenant_writes, permission};

const TOOLS: &str =
    "tool_id, company_id, tool_name, endpoint_url, auth_type, is_active, rate_limit_per_min";
const LOGS: &str =
    "log_id, tool_id, user_id, request_payload, response_status, duration_ms, created_at";

pub struct McpRepository(pub PgPool);

fn db_error(error: sqlx::Error) -> McpError {
    match error
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
    {
        Some("23505") => McpError::Conflict,
        Some("23514") => McpError::Invalid,
        Some("42501") => McpError::Denied,
        _ => {
            tracing::error!("MCP registry database operation failed");
            McpError::Internal
        }
    }
}

impl McpRepository {
    async fn scoped(
        &self,
        actor: AuthSession,
        action: Option<Action>,
    ) -> Result<Transaction<'_, Postgres>, McpError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        if matches!(action, Some(Action::View)) {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(actor.company_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        if let Some(action) = action {
            if !matches!(action, Action::View) {
                lock_tenant_writes(&mut tx, actor.company_id)
                    .await
                    .map_err(|_| McpError::Internal)?;
            }
            if !permission(
                &mut tx,
                actor.user_id,
                actor.company_id,
                Section::Gateway,
                action,
            )
            .await
            .map_err(|_| McpError::Internal)?
            {
                return Err(McpError::Denied);
            }
        }
        Ok(tx)
    }

    async fn page<T: DeserializeOwned + Send + Unpin + 'static>(
        &self,
        actor: AuthSession,
        query: PageQuery,
        relation: &'static str,
        fields: &'static str,
        order: &'static str,
    ) -> Result<Page<T>, McpError> {
        let mut tx = self.scoped(actor, Some(Action::View)).await?;
        let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {relation} WHERE company_id = $1"
        )))
        .bind(actor.company_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        let items = sqlx::query_scalar::<_, Json<T>>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(item) FROM (
                SELECT {fields} FROM {relation} WHERE company_id = $1 ORDER BY {order} LIMIT $2 OFFSET $3
             ) item ORDER BY {order}"
        ))).bind(actor.company_id).bind(i64::from(query.page_size))
            .bind(i64::from(query.page - 1) * i64::from(query.page_size))
            .fetch_all(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(Page {
            items: items.into_iter().map(|Json(item)| item).collect(),
            page: query.page,
            page_size: query.page_size,
            total,
        })
    }
}

#[async_trait]
impl McpStore for McpRepository {
    async fn tools(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<McpToolDTO>, McpError> {
        self.page(actor, query, "public.dat_mcp_tools", TOOLS, "tool_id")
            .await
    }

    async fn logs(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<InvocationLog>, McpError> {
        self.page(
            actor,
            query,
            "public.log_mcp_invocations",
            LOGS,
            "created_at DESC, log_id DESC",
        )
        .await
    }

    async fn register(&self, actor: AuthSession, tool: NewTool) -> Result<McpToolDTO, McpError> {
        let mut tx = self.scoped(actor, Some(Action::Create)).await?;
        let Json(record): Json<McpToolDTO> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH item AS (
                INSERT INTO public.dat_mcp_tools (tool_id, company_id, tool_name, endpoint_url, auth_type, api_key_encrypted, rate_limit_per_min)
                VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING {TOOLS}
             ) SELECT to_jsonb(item) FROM item"
        ))).bind(tool.id).bind(actor.company_id).bind(HEALTH_TOOL).bind(tool.endpoint)
            .bind(tool.auth_type.as_str()).bind(tool.credential).bind(tool.rate_limit)
            .fetch_one(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        if is_capturing() {
            record_change(record.tool_id, None, Some(audit_tool(&record)));
        }
        Ok(record)
    }

    async fn update(
        &self,
        actor: AuthSession,
        tool: Uuid,
        active: Option<bool>,
        rate: Option<i32>,
        credential: Option<Vec<u8>>,
    ) -> Result<McpToolDTO, McpError> {
        let mut tx = self.scoped(actor, Some(Action::Update)).await?;
        let before = if is_capturing() {
            sqlx::query_scalar::<_, Json<McpToolDTO>>(sqlx::AssertSqlSafe(format!(
                "SELECT to_jsonb(item) FROM (SELECT {TOOLS} FROM public.dat_mcp_tools
                   WHERE company_id = $1 AND tool_id = $2 FOR UPDATE) item",
            )))
            .bind(actor.company_id)
            .bind(tool)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .map(|Json(item)| audit_tool(&item))
        } else {
            None
        };
        let Json(record): Json<McpToolDTO> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH item AS (
                UPDATE public.dat_mcp_tools SET is_active = COALESCE($3, is_active),
                    rate_limit_per_min = COALESCE($4, rate_limit_per_min),
                    api_key_encrypted = COALESCE($5, api_key_encrypted)
                WHERE company_id = $1 AND tool_id = $2 RETURNING {TOOLS}
             ) SELECT to_jsonb(item) FROM item"
        )))
        .bind(actor.company_id)
        .bind(tool)
        .bind(active)
        .bind(rate)
        .bind(credential)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(McpError::NotFound)?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(tool, before, Some(audit_tool(&record)));
        }
        Ok(record)
    }

    async fn reserve(&self, actor: AuthSession, tool: Uuid) -> Result<Invocation, McpError> {
        let mut tx = self.scoped(actor, Some(Action::Update)).await?;
        let (endpoint, Json(auth_type), credential, active, rate, open, leased) =
            sqlx::query_as::<_, (String, Json<AuthType>, Option<Vec<u8>>, bool, i32, bool, bool)>(
                "SELECT endpoint_url, to_jsonb(auth_type), api_key_encrypted, is_active, rate_limit_per_min,
                    COALESCE(circuit_open_until > clock_timestamp(), false),
                    COALESCE(lease_until > clock_timestamp(), false)
                 FROM public.dat_mcp_tools WHERE company_id = $1 AND tool_id = $2 FOR UPDATE",
            ).bind(actor.company_id).bind(tool).fetch_optional(&mut *tx).await
                .map_err(db_error)?.ok_or(McpError::NotFound)?;
        if !active {
            return Err(McpError::Conflict);
        }
        if open {
            return Err(McpError::Unavailable);
        }
        if leased {
            return Err(McpError::Busy);
        }
        let limited: bool = sqlx::query_scalar(
            "SELECT count(*) >= $3 FROM public.log_mcp_invocations
             WHERE company_id = $1 AND tool_id = $2 AND created_at > clock_timestamp() - interval '60 seconds'",
        ).bind(actor.company_id).bind(tool).bind(i64::from(rate))
            .fetch_one(&mut *tx).await.map_err(db_error)?;
        if limited {
            return Err(McpError::RateLimited);
        }
        let log_id = Uuid::new_v4();
        sqlx::query("UPDATE public.dat_mcp_tools SET lease_id = $3, lease_until = clock_timestamp() + interval '30 seconds'
                     WHERE company_id = $1 AND tool_id = $2")
            .bind(actor.company_id).bind(tool).bind(log_id).execute(&mut *tx).await.map_err(db_error)?;
        sqlx::query("INSERT INTO public.log_mcp_invocations (log_id, company_id, tool_id, user_id) VALUES ($1,$2,$3,$4)")
            .bind(log_id).bind(actor.company_id).bind(tool).bind(actor.user_id)
            .execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(Invocation {
            log_id,
            endpoint,
            auth_type,
            credential,
        })
    }

    async fn finish(
        &self,
        actor: AuthSession,
        tool: Uuid,
        log: Uuid,
        status: i32,
        duration: i32,
    ) -> Result<(), McpError> {
        let mut tx = self.scoped(actor, None).await?;
        sqlx::query(
            "UPDATE public.dat_mcp_tools SET
                consecutive_failures = CASE WHEN $4 THEN LEAST(consecutive_failures + 1, 3) ELSE 0 END,
                circuit_open_until = CASE WHEN $4 AND consecutive_failures >= 2
                    THEN clock_timestamp() + interval '30 seconds' END,
                lease_id = NULL, lease_until = NULL
             WHERE company_id = $1 AND tool_id = $2 AND lease_id = $3",
        ).bind(actor.company_id).bind(tool).bind(log).bind(status >= 500)
            .execute(&mut *tx).await.map_err(db_error)?;
        let rows = sqlx::query(
            "UPDATE public.log_mcp_invocations SET response_status = $5, duration_ms = $6
             WHERE company_id = $1 AND tool_id = $2 AND log_id = $3 AND user_id = $4 AND response_status IS NULL",
        ).bind(actor.company_id).bind(tool).bind(log).bind(actor.user_id).bind(status).bind(duration)
            .execute(&mut *tx).await.map_err(db_error)?.rows_affected();
        if rows != 1 {
            return Err(McpError::Internal);
        }
        tx.commit().await.map_err(db_error)
    }
}

fn audit_tool(tool: &McpToolDTO) -> serde_json::Value {
    serde_json::json!({
        "tool_name": tool.tool_name,
        "auth_type": tool.auth_type,
        "is_active": tool.is_active,
        "rate_limit_per_min": tool.rate_limit_per_min,
    })
}
