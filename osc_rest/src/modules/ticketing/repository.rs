use sqlx::{types::Json, PgPool, Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use super::model::{
    AddCommentRequest, CreateTicketRequest, SlaPolicyDTO, TicketCommentDTO, TicketDTO, TicketError,
    TicketListQuery, TicketPage, TicketScope, UpdateTicketStatusRequest,
};

pub struct TicketingRepository(pub PgPool);

fn database_error(error: sqlx::Error) -> TicketError {
    let state = error.as_database_error().and_then(|error| error.code());
    match state.as_deref() {
        Some("23503") => TicketError::NotFound,
        Some("23505") => TicketError::Conflict,
        Some("23514") => TicketError::Invalid,
        _ => {
            tracing::error!(sqlstate = ?state, "TC01 PostgreSQL operation failed");
            TicketError::Unavailable
        }
    }
}

impl TicketingRepository {
    async fn scoped(&self, scope: TicketScope) -> Result<Transaction<'_, Postgres>, TicketError> {
        let mut tx = self.0.begin().await.map_err(database_error)?;
        sqlx::query(
            "SELECT set_config('omnisight.company_id', $1, true),
                    set_config('omnisight.user_id', $2, true),
                    set_config('omnisight.area_id', '', true)",
        )
        .bind(scope.company_id.to_string())
        .bind(scope.user_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        Ok(tx)
    }

    pub(crate) async fn list(
        &self,
        scope: TicketScope,
        query: TicketListQuery,
    ) -> Result<TicketPage, TicketError> {
        let mut tx = self.scoped(scope).await?;
        let mut sql = QueryBuilder::new(
            "WITH matching AS NOT MATERIALIZED (
                 SELECT t.* FROM public.trx_tickets t WHERE t.company_id = ",
        );
        sql.push_bind(scope.company_id);
        for (condition, value) in [
            (
                " AND t.status = ",
                query.status.map(|status| status.as_str()),
            ),
            (
                " AND t.priority = ",
                query.priority.map(|priority| priority.as_str()),
            ),
            (
                " AND t.category = ",
                query.category.map(|category| category.as_str()),
            ),
            (" AND t.store_id = ", query.store_id.as_deref()),
        ] {
            if let Some(value) = value {
                sql.push(condition).push_bind(value);
            }
        }
        if let Some(assignee) = query.assignee_user_id {
            sql.push(" AND t.assignee_user_id = ").push_bind(assignee);
        }
        let size = i64::from(query.page_size);
        sql.push("), page AS (SELECT * FROM matching ORDER BY created_at DESC, ticket_id DESC LIMIT ")
            .push_bind(size)
            .push(" OFFSET ")
            .push_bind((i64::from(query.page) - 1) * size)
            .push(") SELECT json_build_object(
                       'items', COALESCE((SELECT json_agg(page ORDER BY created_at DESC, ticket_id DESC) FROM page), '[]'),
                       'total', (SELECT count(*) FROM matching), 'page', ")
            .push_bind(i64::from(query.page))
            .push("::bigint, 'page_size', ")
            .push_bind(size)
            .push("::bigint)");
        let Json(page) = sql
            .build_query_scalar()
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(page)
    }

    pub(crate) async fn create(
        &self,
        scope: TicketScope,
        input: CreateTicketRequest,
        default_targets: (i32, i32),
    ) -> Result<TicketDTO, TicketError> {
        let mut tx = self.scoped(scope).await?;
        let policy: Option<Json<SlaPolicyDTO>> = sqlx::query_scalar(
            "SELECT to_jsonb(p) FROM public.dat_sla_policies p
             WHERE p.company_id = $1 AND p.priority = $2 AND p.is_active",
        )
        .bind(scope.company_id)
        .bind(input.priority.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let (response_mins, resolution_mins) = policy.map_or(default_targets, |Json(policy)| {
            (policy.target_response_mins, policy.target_resolution_mins)
        });

        let Json(ticket) = sqlx::query_scalar(
            "INSERT INTO public.trx_tickets AS t (
                 company_id, store_id, title, description, category, priority,
                 reporter_user_id, response_due_at, resolution_due_at
             )
             SELECT $1, $2, $3, $4, $5, $6, $7,
                    statement_timestamp() + make_interval(mins => $8),
                    statement_timestamp() + make_interval(mins => $9)
             WHERE $2::text IS NULL OR EXISTS (
                 SELECT FROM public.dat_store WHERE company_id = $1 AND store_code = $2
             )
             RETURNING to_jsonb(t)",
        )
        .bind(scope.company_id)
        .bind(input.store_id)
        .bind(input.title)
        .bind(input.description)
        .bind(input.category.as_str())
        .bind(input.priority.as_str())
        .bind(scope.user_id)
        .bind(response_mins)
        .bind(resolution_mins)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or(TicketError::NotFound)?;
        record_history(&mut tx, scope, None, &ticket).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(ticket)
    }

    pub(crate) async fn update_status(
        &self,
        scope: TicketScope,
        ticket_id: Uuid,
        input: UpdateTicketStatusRequest,
    ) -> Result<TicketDTO, TicketError> {
        let mut tx = self.scoped(scope).await?;
        let Json(current): Json<TicketDTO> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM public.trx_tickets t
             WHERE t.company_id = $1 AND t.ticket_id = $2 FOR UPDATE",
        )
        .bind(scope.company_id)
        .bind(ticket_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or(TicketError::NotFound)?;
        let status = input.status.as_str();
        let assignee = input.assignee_user_id.unwrap_or(current.assignee_user_id);
        if current.status == status && current.assignee_user_id == assignee {
            tx.commit().await.map_err(database_error)?;
            return Ok(current);
        }
        if !input.status.allows_change_from(&current.status) {
            return Err(TicketError::Conflict);
        }

        if let Some(new_assignee) = assignee.filter(|_| current.assignee_user_id != assignee) {
            let eligible: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT FROM public.trx_user_company_access a
                    JOIN public.dat_user u ON u.id = a.user_id AND u.status = 'ACTIVE'
                    WHERE a.company_id = $1 AND a.user_id = $2
                      AND ($3::text IS NULL OR EXISTS (
                        SELECT FROM public.dat_store s
                        JOIN public.trx_user_area_access ua
                          ON (ua.company_id, ua.area_id) = (s.company_id, s.area_id)
                        WHERE s.company_id = a.company_id AND s.store_code = $3 AND ua.user_id = a.user_id
                      ))
                 )",
            )
            .bind(scope.company_id)
            .bind(new_assignee)
            .bind(current.store_id.as_deref())
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;
            if !eligible {
                return Err(TicketError::NotFound);
            }
        }

        let Json(ticket) = sqlx::query_scalar(
            "UPDATE public.trx_tickets AS t
             SET status = $3, assignee_user_id = $4,
                 first_response_at = CASE WHEN $3 = 'IN_PROGRESS'
                     THEN COALESCE(first_response_at, statement_timestamp()) ELSE first_response_at END,
                 resolved_at = CASE WHEN $3 = 'RESOLVED'
                     THEN COALESCE(resolved_at, statement_timestamp()) ELSE resolved_at END,
                 is_sla_breached = is_sla_breached OR
                     (status = 'IN_PROGRESS' AND $3 = 'RESOLVED' AND resolution_due_at < statement_timestamp())
             WHERE t.company_id = $1 AND t.ticket_id = $2
             RETURNING to_jsonb(t)",
        )
        .bind(scope.company_id)
        .bind(ticket_id)
        .bind(status)
        .bind(assignee)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        record_history(&mut tx, scope, Some(&current), &ticket).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(ticket)
    }

    pub(crate) async fn add_comment(
        &self,
        scope: TicketScope,
        ticket_id: Uuid,
        input: AddCommentRequest,
    ) -> Result<TicketCommentDTO, TicketError> {
        let mut tx = self.scoped(scope).await?;
        let Json(comment) = sqlx::query_scalar(
            "INSERT INTO public.trx_ticket_comments AS c (
                 ticket_id, company_id, author_user_id, comment_text, is_internal
             )
             SELECT ticket_id, company_id, $3, $4, $5 FROM public.trx_tickets
             WHERE company_id = $1 AND ticket_id = $2
             RETURNING to_jsonb(c)",
        )
        .bind(scope.company_id)
        .bind(ticket_id)
        .bind(scope.user_id)
        .bind(input.comment_text)
        .bind(input.is_internal)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?
        .ok_or(TicketError::NotFound)?;
        tx.commit().await.map_err(database_error)?;
        Ok(comment)
    }

    pub(crate) async fn mark_sla_breaches(&self) -> Result<i32, sqlx::Error> {
        sqlx::query_scalar("SELECT public.ticketing_mark_sla_breaches()")
            .fetch_one(&self.0)
            .await
    }
}

async fn record_history(
    tx: &mut Transaction<'_, Postgres>,
    scope: TicketScope,
    previous: Option<&TicketDTO>,
    ticket: &TicketDTO,
) -> Result<(), TicketError> {
    sqlx::query(
        "INSERT INTO public.log_ticket_history (
            company_id, ticket_id, actor_user_id, previous_status, status,
            previous_assignee_user_id, assignee_user_id
         ) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(scope.company_id)
    .bind(ticket.ticket_id)
    .bind(scope.user_id)
    .bind(previous.map(|ticket| ticket.status.as_str()))
    .bind(&ticket.status)
    .bind(previous.and_then(|ticket| ticket.assignee_user_id))
    .bind(ticket.assignee_user_id)
    .execute(&mut **tx)
    .await
    .map_err(database_error)?;
    Ok(())
}
