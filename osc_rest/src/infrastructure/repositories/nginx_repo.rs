use async_trait::async_trait;
use sqlx::{types::Json, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::use_cases::nginx::{HostTransaction, NginxStore},
    domain::{
        entities::{
            nginx::*,
            rbac::{Action, Section},
        },
        AuthSession,
    },
};

use super::rbac_repo::{lock_tenant_writes, permission};

pub struct NginxRepository(pub PgPool);

struct HostChanges {
    tx: Transaction<'static, Postgres>,
    company: Uuid,
}

const RECORD: &str = "to_jsonb(h) || jsonb_build_object('upstreams', COALESCE((
    SELECT jsonb_agg(u.upstream_url ORDER BY u.position)
    FROM public.dat_nginx_upstreams u WHERE u.company_id = h.company_id AND u.host_id = h.host_id
), '[]'::jsonb))";

fn db_error(error: sqlx::Error) -> NginxError {
    match error.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("23505") => NginxError::Conflict,
        Some("23514") => NginxError::Invalid,
        Some("42501") => NginxError::Forbidden,
        _ => {
            tracing::error!("NM01 database operation failed");
            NginxError::Internal
        }
    }
}

impl NginxRepository {
    async fn scoped(
        &self,
        actor: AuthSession,
        action: Action,
    ) -> Result<Transaction<'static, Postgres>, NginxError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        if matches!(action, Action::View) {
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
        if !matches!(action, Action::View) {
            lock_tenant_writes(&mut tx, actor.company_id)
                .await
                .map_err(|_| NginxError::Internal)?;
        }
        if !permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::ReverseProxy,
            action,
        )
        .await
        .map_err(|_| NginxError::Internal)?
        {
            return Err(NginxError::Forbidden);
        }
        Ok(tx)
    }
}

#[async_trait]
impl NginxStore for NginxRepository {
    async fn list(&self, actor: AuthSession, query: HostQuery) -> Result<HostPage, NginxError> {
        let mut tx = self.scoped(actor, Action::View).await?;
        let total =
            sqlx::query_scalar("SELECT count(*) FROM public.dat_nginx_hosts WHERE company_id = $1")
                .bind(actor.company_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
        let rows = sqlx::query_scalar::<_, Json<ProxyHostDTO>>(sqlx::AssertSqlSafe(format!(
            "SELECT {RECORD} FROM public.dat_nginx_hosts h WHERE company_id = $1 ORDER BY domain_name LIMIT $2 OFFSET $3"
        ))).bind(actor.company_id).bind(i64::from(query.page_size))
            .bind(i64::from(query.page - 1) * i64::from(query.page_size))
            .fetch_all(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(HostPage {
            items: rows.into_iter().map(|Json(host)| host).collect(),
            total,
            page: query.page,
            page_size: query.page_size,
        })
    }

    async fn begin(
        &self,
        actor: AuthSession,
        action: Action,
    ) -> Result<Box<dyn HostTransaction>, NginxError> {
        Ok(Box::new(HostChanges {
            tx: self.scoped(actor, action).await?,
            company: actor.company_id,
        }))
    }
}

#[async_trait]
impl HostTransaction for HostChanges {
    async fn get(&mut self, id: Uuid) -> Result<ProxyHostDTO, NginxError> {
        let Json(host) = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {RECORD} FROM public.dat_nginx_hosts h WHERE company_id = $1 AND host_id = $2 FOR UPDATE"
        ))).bind(self.company).bind(id).fetch_optional(&mut *self.tx).await
            .map_err(db_error)?.ok_or(NginxError::NotFound)?;
        Ok(host)
    }

    async fn save(&mut self, host: &ProxyHostDTO, create: bool) -> Result<(), NginxError> {
        let statement = if create {
            "INSERT INTO public.dat_nginx_hosts
                (company_id, host_id, upstream_url, ssl_enabled, ssl_cert_path, ssl_key_path, is_active, domain_name)
              VALUES ($1,$2,$3,$4,$5,$6,$7,$8)"
        } else {
            "UPDATE public.dat_nginx_hosts SET upstream_url=$3, ssl_enabled=$4, ssl_cert_path=$5, ssl_key_path=$6,
                is_active=$7 WHERE company_id=$1 AND host_id=$2 AND domain_name=$8"
        };
        let rows = sqlx::query(statement)
            .bind(self.company)
            .bind(host.host_id)
            .bind(&host.upstream_url)
            .bind(host.ssl_enabled)
            .bind(&host.ssl_cert_path)
            .bind(&host.ssl_key_path)
            .bind(host.is_active)
            .bind(&host.domain_name)
            .execute(&mut *self.tx)
            .await
            .map_err(db_error)?;
        if rows.rows_affected() != 1 {
            return Err(NginxError::NotFound);
        }
        sqlx::query("DELETE FROM public.dat_nginx_upstreams WHERE company_id=$1 AND host_id=$2")
            .bind(self.company)
            .bind(host.host_id)
            .execute(&mut *self.tx)
            .await
            .map_err(db_error)?;
        sqlx::query("INSERT INTO public.dat_nginx_upstreams (company_id,host_id,position,upstream_url)
            SELECT $1,$2,ordinality::smallint,url FROM unnest($3::text[]) WITH ORDINALITY AS input(url,ordinality)")
            .bind(self.company).bind(host.host_id).bind(&host.upstreams)
            .execute(&mut *self.tx).await.map_err(db_error)?;
        Ok(())
    }

    async fn remove(&mut self, host: Uuid) -> Result<(), NginxError> {
        sqlx::query("DELETE FROM public.dat_nginx_hosts WHERE company_id=$1 AND host_id=$2")
            .bind(self.company)
            .bind(host)
            .execute(&mut *self.tx)
            .await
            .map_err(db_error)?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), NginxError> {
        self.tx.commit().await.map_err(db_error)
    }
}
