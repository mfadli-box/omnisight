use async_trait::async_trait;
use serde::Serialize;
use sqlx::{types::Json, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::{is_capturing, record_change},
    application::use_cases::settings::SettingsStore,
    domain::{
        entities::{
            rbac::{Action, RbacError, Section},
            settings::*,
        },
        AuthSession,
    },
};

use super::rbac_repo::{lock_tenant_writes, permission};

pub struct SettingsRepository(pub PgPool);

const AREA_FIELDS: &str =
    "area_id, company_id, area_code, area_name, is_active, created_at, updated_at";
const AREA_FILTER: &str = "FROM public.dat_area WHERE company_id = $1
    AND ($2::boolean IS NULL OR is_active = $2)
    AND ($3::text IS NULL OR strpos(lower(area_code), lower($3)) > 0 OR strpos(lower(area_name), lower($3)) > 0)
    AND ($4::text IS NULL OR strpos(lower(area_code), lower($4)) > 0)
    AND ($5::text IS NULL OR strpos(lower(area_name), lower($5)) > 0)";

fn audit_company(row: &CompanyDTO) -> serde_json::Value {
    serde_json::json!({"company_code": row.company_code, "company_name": row.company_name, "is_active": row.is_active})
}

fn audit_area(row: &AreaDTO) -> serde_json::Value {
    serde_json::json!({"area_code": row.area_code, "area_name": row.area_name, "is_active": row.is_active})
}

fn db_error(error: sqlx::Error) -> RbacError {
    if let Some(data) = error.as_database_error() {
        match data.code().as_deref() {
            Some("23514") if data.constraint() == Some("settings_area_operational_store") => {
                return RbacError::Conflict
            }
            Some("23505" | "23503") => return RbacError::Conflict,
            Some("23502" | "23514" | "22P02") => return RbacError::Invalid,
            Some("42501") => return RbacError::Forbidden,
            _ => {}
        }
    }
    tracing::error!("Settings database operation failed");
    RbacError::Internal
}

impl SettingsRepository {
    async fn scoped(
        &self,
        actor: AuthSession,
        action: Action,
    ) -> Result<Transaction<'_, Postgres>, RbacError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        if matches!(action, Action::View) {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true), set_config('omnisight.area_id', '', true)")
            .bind(actor.company_id.to_string()).execute(&mut *tx).await.map_err(db_error)?;
        if !matches!(action, Action::View) {
            lock_tenant_writes(&mut tx, actor.company_id).await?;
        }
        if !permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Settings,
            action,
        )
        .await?
        {
            return Err(RbacError::Forbidden);
        }
        Ok(tx)
    }

    async fn write_company<T: Serialize + Send + Sync>(
        &self,
        actor: AuthSession,
        target: Option<Uuid>,
        action: Action,
        input: T,
    ) -> Result<CompanyDTO, RbacError> {
        let mut tx = self.scoped(actor, action).await?;
        let before = if is_capturing() && target == Some(actor.company_id) {
            sqlx::query_scalar::<_, Json<CompanyDTO>>(
                "SELECT to_jsonb(item) FROM (SELECT company_id, company_code, company_name, hris_link, is_active, created_at, updated_at FROM public.dat_company WHERE company_id = $1) item",
            )
            .bind(actor.company_id).fetch_optional(&mut *tx).await.map_err(db_error)?
            .map(|Json(item)| audit_company(&item))
        } else {
            None
        };
        let Json(company): Json<CompanyDTO> = sqlx::query_scalar(
            "SELECT to_jsonb(item) FROM public.settings_write_company($1,$2,$3,$4) item",
        )
        .bind(actor.user_id)
        .bind(actor.id)
        .bind(target)
        .bind(Json(input))
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(RbacError::NotFound)?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(company.company_id, before, Some(audit_company(&company)));
        }
        Ok(company)
    }

    pub async fn delete_company(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Action::Delete).await?;
        let deleted: bool = sqlx::query_scalar("SELECT public.settings_delete_company($1,$2,$3)")
            .bind(actor.user_id)
            .bind(actor.id)
            .bind(target)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        if !deleted {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }

    pub async fn delete_area(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Action::Delete).await?;
        let deleted =
            sqlx::query("DELETE FROM public.dat_area WHERE company_id = $1 AND area_id = $2")
                .bind(actor.company_id)
                .bind(target)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        if deleted.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }
}

#[async_trait]
impl SettingsStore for SettingsRepository {
    async fn companies(
        &self,
        actor: AuthSession,
        query: CompanyListQuery,
    ) -> Result<Vec<CompanyDTO>, RbacError> {
        let mut tx = self.scoped(actor, Action::View).await?;
        let rows = sqlx::query_scalar::<_, Json<CompanyDTO>>(
            "SELECT to_jsonb(item) FROM public.settings_list_companies($1,$2,$3) item",
        )
        .bind(actor.user_id)
        .bind(actor.id)
        .bind(query.include_inactive)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(rows.into_iter().map(|Json(item)| item).collect())
    }

    async fn options(&self, actor: AuthSession) -> Result<SettingsOptions, RbacError> {
        let mut tx = self.scoped(actor, Action::View).await?;
        let (can_create_company, can_update_company, can_create_area, can_update_area, can_export) =
            sqlx::query_as(
            "SELECT
                COALESCE(bool_or(p.can_create AND a.platform_scope AND r.company_id IS NULL AND r.code = 'SA'), false) AS can_create_company,
                COALESCE(bool_or(p.can_update AND a.platform_scope AND r.company_id IS NULL AND r.code = 'SA'), false) AS can_update_company,
                COALESCE(bool_or(p.can_create), false) AS can_create_area,
                COALESCE(bool_or(p.can_update), false) AS can_update_area,
                COALESCE(bool_or(p.can_export), false) AS can_export
             FROM public.trx_user_company_role a
             JOIN public.dat_role r ON r.id = a.role_id
             JOIN public.trx_role_permission p ON p.role_id = r.id
             JOIN public.dat_sub_module m ON m.sub_module_id = p.sub_module_id
             WHERE a.company_id = $1 AND a.user_id = $2 AND a.is_active AND m.sub_code = 'SM00'",
        )
        .bind(actor.company_id)
        .bind(actor.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(SettingsOptions {
            can_create_company,
            can_update_company,
            can_create_area,
            can_update_area,
            can_export,
        })
    }

    async fn create_company(
        &self,
        actor: AuthSession,
        input: CreateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError> {
        self.write_company(actor, None, Action::Create, input).await
    }

    async fn update_company(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: UpdateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError> {
        self.write_company(actor, Some(target), Action::Update, input)
            .await
    }

    async fn areas(&self, actor: AuthSession, query: AreaListQuery) -> Result<AreaPage, RbacError> {
        let mut tx = self.scoped(actor, Action::View).await?;
        let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) {AREA_FILTER}")))
            .bind(actor.company_id)
            .bind(query.is_active)
            .bind(&query.q)
            .bind(&query.code)
            .bind(&query.name)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        let sort = query.sort.column();
        let direction = if query.desc { "DESC" } else { "ASC" };
        let order = format!("{sort} {direction}, area_id");
        let rows = sqlx::query_scalar::<_, Json<AreaDTO>>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(item) FROM (SELECT {AREA_FIELDS} {AREA_FILTER}
             ORDER BY {order} LIMIT $6 OFFSET $7) item ORDER BY {order}"
        )))
        .bind(actor.company_id)
        .bind(query.is_active)
        .bind(query.q)
        .bind(query.code)
        .bind(query.name)
        .bind(i64::from(query.page_size))
        .bind((i64::from(query.page) - 1) * i64::from(query.page_size))
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(AreaPage {
            items: rows.into_iter().map(|Json(item)| item).collect(),
            total,
            page: query.page,
            page_size: query.page_size,
        })
    }

    async fn create_area(
        &self,
        actor: AuthSession,
        input: CreateAreaRequest,
    ) -> Result<AreaDTO, RbacError> {
        let mut tx = self.scoped(actor, Action::Create).await?;
        let Json(area): Json<AreaDTO> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH item AS (
            INSERT INTO public.dat_area (company_id,code,name,is_active) VALUES ($1,$2,$3,$4)
            RETURNING {AREA_FIELDS}) SELECT to_jsonb(item) FROM item"
        )))
        .bind(actor.company_id)
        .bind(input.area_code)
        .bind(input.area_name)
        .bind(input.is_active)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        if is_capturing() {
            record_change(area.area_id, None, Some(audit_area(&area)));
        }
        Ok(area)
    }

    async fn update_area(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: UpdateAreaRequest,
    ) -> Result<AreaDTO, RbacError> {
        let mut tx = self.scoped(actor, Action::Update).await?;
        let before = if is_capturing() {
            sqlx::query_scalar::<_, Json<AreaDTO>>(sqlx::AssertSqlSafe(format!(
                "SELECT to_jsonb(item) FROM (
                    SELECT {AREA_FIELDS} FROM public.dat_area
                    WHERE company_id = $1 AND area_id = $2 FOR UPDATE
                ) item",
            )))
            .bind(actor.company_id)
            .bind(target)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .map(|Json(item)| audit_area(&item))
        } else {
            None
        };
        let Json(area): Json<AreaDTO> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("WITH item AS (
            UPDATE public.dat_area SET code = COALESCE($3,area_code), name = COALESCE($4,area_name),
                is_active = COALESCE($5,is_active)
            WHERE company_id = $1 AND area_id = $2 RETURNING {AREA_FIELDS}) SELECT to_jsonb(item) FROM item")))
            .bind(actor.company_id).bind(target).bind(input.area_code).bind(input.area_name).bind(input.is_active)
            .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or(RbacError::NotFound)?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(target, before, Some(audit_area(&area)));
        }
        Ok(area)
    }
}
