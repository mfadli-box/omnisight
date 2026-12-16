use async_trait::async_trait;
use sqlx::{types::Json, PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::{is_capturing, record_change},
    domain::{
        entities::rbac::{Action, RbacError, Section},
        AuthSession,
    },
};

use crate::infrastructure::repositories::rbac_repo::{lock_tenant_writes, permission};

use super::{model::*, service::CmdbStore};

pub struct CmdbRepository(pub PgPool);

const STORE_COLUMNS: &str = "s.store_code, s.company_id, s.area_id, a.area_code, a.area_name,
    s.store_name, host(s.ip_address) AS ip_address, s.phone_type, s.phone_number, s.phone_imei,
    s.status, s.created_at, s.updated_at";
const STORE_FROM: &str = "FROM public.dat_store s
    JOIN public.dat_area a ON a.company_id = s.company_id AND a.id = s.area_id";
const STORE_LIST_FILTER: &str = "WHERE s.company_id = $1 AND ($2::uuid IS NULL OR s.area_id = $2)
    AND ($3::text IS NULL OR a.area_code = $3)
    AND ($4::text IS NULL OR strpos(lower(s.store_code), lower($4)) > 0
         OR strpos(lower(s.store_name), lower($4)) > 0)
    AND ($5::text IS NULL OR strpos(lower(s.store_name), lower($5)) > 0)";
const SERVER_SELECT: &str =
    "SELECT server_id, company_id, hostname, host(ip_address) AS ip_address,
    os_name, location, status, created_at, updated_at FROM public.dat_server WHERE company_id = $1";
const SUBNET_SELECT: &str = "SELECT n.subnet_id, n.company_id, n.area_id, a.area_code, a.area_name,
    n.store_code, n.subnet::text AS subnet, host(n.gateway) AS gateway, n.vlan_id,
    n.description, n.created_at, n.updated_at FROM public.dat_ip_subnet n
    JOIN public.dat_area a ON a.company_id = n.company_id AND a.id = n.area_id WHERE n.company_id = $1";

fn db_error(error: sqlx::Error) -> RbacError {
    match error
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
    {
        Some("23505") => RbacError::Conflict,
        Some("23502" | "23503" | "23514" | "22P02") => RbacError::Invalid,
        Some("42501") => RbacError::Forbidden,
        _ => {
            tracing::error!("CMDB database operation failed");
            RbacError::Internal
        }
    }
}

impl CmdbRepository {
    async fn scoped(
        &self,
        actor: AuthSession,
        section: Section,
        action: Action,
    ) -> Result<Transaction<'_, Postgres>, RbacError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        if matches!(action, Action::View) {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true),
                            set_config('omnisight.user_id', $2, true), set_config('omnisight.area_id', '', true)")
            .bind(actor.company_id.to_string()).bind(actor.user_id.to_string())
            .execute(&mut *tx).await.map_err(db_error)?;
        if !matches!(action, Action::View) {
            lock_tenant_writes(&mut tx, actor.company_id).await?;
        }
        if !permission(&mut tx, actor.user_id, actor.company_id, section, action).await? {
            return Err(RbacError::Forbidden);
        }
        Ok(tx)
    }
}

async fn allow_area(db: &mut PgConnection, company: Uuid, area: Uuid) -> Result<(), RbacError> {
    let allowed: bool = sqlx::query_scalar("SELECT public.cmdb_area_allowed($1, $2)")
        .bind(company)
        .bind(area)
        .fetch_one(db)
        .await
        .map_err(db_error)?;
    if allowed {
        Ok(())
    } else {
        Err(RbacError::Forbidden)
    }
}

async fn read_store(
    db: &mut PgConnection,
    company: Uuid,
    code: &str,
    lock: bool,
) -> Result<StoreDTO, RbacError> {
    let lock = if lock { "FOR UPDATE OF s" } else { "" };
    let Json(store) = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT to_jsonb(item) FROM (
        SELECT {STORE_COLUMNS} {STORE_FROM} WHERE s.company_id = $1 AND s.store_code = $2 {lock}
    ) item"
    )))
    .bind(company)
    .bind(code)
    .fetch_optional(db)
    .await
    .map_err(db_error)?
    .ok_or(RbacError::NotFound)?;
    Ok(store)
}

#[async_trait]
impl CmdbStore for CmdbRepository {
    async fn list_stores(
        &self,
        actor: AuthSession,
        query: StoreListQuery,
    ) -> Result<StorePage, RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::View).await?;
        let sort = match query.sort {
            StoreSort::Code => "store_code",
            StoreSort::Name => "store_name",
            StoreSort::Area => "area_code",
            StoreSort::Status => "status",
        };
        let direction = if query.desc { "DESC" } else { "ASC" };
        let sort_order = format!("{sort} {direction}, store_code ASC");
        let total =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) {STORE_FROM} {STORE_LIST_FILTER}")))
                .bind(actor.company_id)
                .bind(query.area_id)
                .bind(&query.area_code)
                .bind(&query.q)
                .bind(&query.store_name)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
        let items = sqlx::query_scalar::<_, Json<StoreDTO>>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(item) FROM (
            SELECT {STORE_COLUMNS} {STORE_FROM} {STORE_LIST_FILTER}
            ORDER BY {sort_order} LIMIT $6 OFFSET $7
        ) item ORDER BY {sort_order}"
        )))
        .bind(actor.company_id)
        .bind(query.area_id)
        .bind(&query.area_code)
        .bind(&query.q)
        .bind(&query.store_name)
        .bind(i64::from(query.page_size))
        .bind((i64::from(query.page) - 1) * i64::from(query.page_size))
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(StorePage {
            items: items.into_iter().map(|Json(item)| item).collect(),
            page: query.page,
            page_size: query.page_size,
            total,
        })
    }

    async fn store_options(&self, actor: AuthSession) -> Result<StoreOptions, RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::View).await?;
        let rows = sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT a.id, a.area_code, a.area_name FROM public.trx_user_area_access access
             JOIN public.dat_area a ON a.company_id = access.company_id AND a.id = access.area_id
             WHERE access.company_id = $1 AND access.user_id = $2 ORDER BY a.area_code, a.id",
        )
        .bind(actor.company_id)
        .bind(actor.user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        let can_create = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Stores,
            Action::Create,
        )
        .await?;
        let can_update = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Stores,
            Action::Update,
        )
        .await?;
        let can_export = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Stores,
            Action::Export,
        )
        .await?;
        let can_export_digisign = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Digisign,
            Action::Export,
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        Ok(StoreOptions {
            areas: rows
                .into_iter()
                .map(|(id, code, name)| StoreAreaOption { id, code, name })
                .collect(),
            can_create,
            can_update,
            can_export,
            can_export_digisign,
        })
    }

    async fn store_details(
        &self,
        actor: AuthSession,
        code: &str,
    ) -> Result<StoreDetailsResponse, RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::View).await?;
        let digisign = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Digisign,
            Action::View,
        )
        .await?;
        let Json(details) = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(item) FROM (
            SELECT {STORE_COLUMNS},
                COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.pos_type) FROM public.dat_store_pos p
                    WHERE p.store_code = s.store_code), '[]') AS pos,
                COALESCE((SELECT jsonb_agg(to_jsonb(account) ORDER BY account.account_type, account.username)
                    FROM (SELECT account_id, account_type, username, phone_number, sid, mid, merchant_uuid
                        FROM public.dat_store_account WHERE store_code = s.store_code) account), '[]') AS accounts,
                COALESCE((SELECT jsonb_agg(to_jsonb(e) ORDER BY e.bank_name, e.tid) FROM public.dat_store_edc e
                    WHERE e.store_code = s.store_code), '[]') AS edc,
                CASE WHEN $3 THEN (SELECT to_jsonb(d) FROM public.dat_store_digisign d
                    WHERE d.store_code = s.store_code) END AS digisign
            {STORE_FROM} WHERE s.company_id = $1 AND s.store_code = $2
        ) item")))
        .bind(actor.company_id).bind(code).bind(digisign)
        .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or(RbacError::NotFound)?;
        tx.commit().await.map_err(db_error)?;
        Ok(details)
    }

    async fn create_store(
        &self,
        actor: AuthSession,
        input: CreateStoreRequest,
    ) -> Result<StoreDTO, RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::Create).await?;
        allow_area(&mut tx, actor.company_id, input.area_id).await?;
        sqlx::query("INSERT INTO public.dat_store (company_id, area_id, store_code, store_name, ip_address,
            phone_type, phone_number, phone_imei, status) VALUES ($1,$2,$3,$4,$5::text::inet,$6,$7,$8,$9)")
            .bind(actor.company_id).bind(input.area_id).bind(&input.store_code).bind(input.store_name)
            .bind(input.ip_address.map(|ip| ip.to_string())).bind(input.phone_type).bind(input.phone_number)
            .bind(input.phone_imei).bind(input.status.as_str()).execute(&mut *tx).await.map_err(db_error)?;
        let store = read_store(&mut tx, actor.company_id, &input.store_code, false).await?;
        tx.commit().await.map_err(db_error)?;
        if is_capturing() {
            record_change(&store.store_code, None, Some(audit_store(&store)));
        }
        Ok(store)
    }

    async fn update_store(
        &self,
        actor: AuthSession,
        code: &str,
        input: UpdateStoreRequest,
    ) -> Result<Option<StoreDTO>, RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::Update).await?;
        if let Some(area) = input.area_id {
            allow_area(&mut tx, actor.company_id, area).await?;
        }
        let before = if is_capturing() {
            Some(audit_store(
                &read_store(&mut tx, actor.company_id, code, true).await?,
            ))
        } else {
            None
        };
        let updated = sqlx::query("UPDATE public.dat_store SET
            area_id = COALESCE(($3->>'area_id')::uuid, area_id),
            store_name = COALESCE($3->>'store_name', store_name),
            ip_address = CASE WHEN $3 ? 'ip_address' THEN ($3->>'ip_address')::inet ELSE ip_address END,
            phone_type = CASE WHEN $3 ? 'phone_type' THEN $3->>'phone_type' ELSE phone_type END,
            phone_number = CASE WHEN $3 ? 'phone_number' THEN $3->>'phone_number' ELSE phone_number END,
            phone_imei = CASE WHEN $3 ? 'phone_imei' THEN $3->>'phone_imei' ELSE phone_imei END,
            status = COALESCE($3->>'status', status)
            WHERE company_id = $1 AND store_code = $2")
            .bind(actor.company_id).bind(code).bind(Json(input))
            .execute(&mut *tx).await.map_err(db_error)?;
        if updated.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        let can_view = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Stores,
            Action::View,
        )
        .await?;
        let store = if can_view || before.is_some() {
            Some(read_store(&mut tx, actor.company_id, code, false).await?)
        } else {
            None
        };
        tx.commit().await.map_err(db_error)?;
        if let Some(prior) = before {
            record_change(code, Some(prior), store.as_ref().map(audit_store));
        }
        Ok(store.filter(|_| can_view))
    }

    async fn list_servers(&self, actor: AuthSession) -> Result<Vec<ServerDTO>, RbacError> {
        let mut tx = self.scoped(actor, Section::Servers, Action::View).await?;
        let servers = sqlx::query_scalar::<_, Json<ServerDTO>>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(item) FROM ({SERVER_SELECT}) item ORDER BY item.hostname, item.server_id")))
            .bind(actor.company_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(servers.into_iter().map(|Json(item)| item).collect())
    }

    async fn list_subnets(&self, actor: AuthSession) -> Result<Vec<SubnetDTO>, RbacError> {
        let mut tx = self.scoped(actor, Section::Ipam, Action::View).await?;
        let subnets = sqlx::query_scalar::<_, Json<SubnetDTO>>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(item) FROM ({SUBNET_SELECT}) item ORDER BY item.area_code, item.subnet, item.subnet_id")))
            .bind(actor.company_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(subnets.into_iter().map(|Json(item)| item).collect())
    }
}

impl CmdbRepository {
    pub async fn delete_store(&self, actor: AuthSession, code: &str) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Section::Stores, Action::Delete).await?;
        let deleted =
            sqlx::query("DELETE FROM public.dat_store WHERE company_id = $1 AND store_code = $2")
                .bind(actor.company_id)
                .bind(code)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        if deleted.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }

    pub async fn create_server(
        &self,
        actor: AuthSession,
        input: ServerInput,
    ) -> Result<Uuid, RbacError> {
        let mut tx = self.scoped(actor, Section::Servers, Action::Create).await?;
        let id = sqlx::query_scalar("INSERT INTO public.dat_server (company_id, hostname, ip_address, os_name, location, status)
            VALUES ($1,$2,$3::text::inet,$4,$5,$6) RETURNING server_id")
            .bind(actor.company_id).bind(input.hostname).bind(input.ip_address.to_string())
            .bind(input.os_name).bind(input.location).bind(input.status.as_str())
            .fetch_one(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(id)
    }

    pub async fn update_server(
        &self,
        actor: AuthSession,
        id: Uuid,
        input: ServerInput,
    ) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Section::Servers, Action::Update).await?;
        let updated = sqlx::query(
            "UPDATE public.dat_server SET hostname = $3, ip_address = $4::text::inet,
            os_name = $5, location = $6, status = $7 WHERE company_id = $1 AND server_id = $2",
        )
        .bind(actor.company_id)
        .bind(id)
        .bind(input.hostname)
        .bind(input.ip_address.to_string())
        .bind(input.os_name)
        .bind(input.location)
        .bind(input.status.as_str())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if updated.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }

    pub async fn delete_server(&self, actor: AuthSession, id: Uuid) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Section::Servers, Action::Delete).await?;
        let deleted =
            sqlx::query("DELETE FROM public.dat_server WHERE company_id = $1 AND server_id = $2")
                .bind(actor.company_id)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        if deleted.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }

    pub async fn create_subnet(
        &self,
        actor: AuthSession,
        input: SubnetInput,
    ) -> Result<Uuid, RbacError> {
        let mut tx = self.scoped(actor, Section::Ipam, Action::Create).await?;
        allow_area(&mut tx, actor.company_id, input.area_id).await?;
        let id = sqlx::query_scalar("INSERT INTO public.dat_ip_subnet (company_id, area_id, store_code, subnet, gateway, vlan_id, description)
            VALUES ($1,$2,$3,$4::text::cidr,$5::text::inet,$6,$7) RETURNING subnet_id")
            .bind(actor.company_id).bind(input.area_id).bind(input.store_code).bind(input.subnet)
            .bind(input.gateway.map(|ip| ip.to_string())).bind(input.vlan_id).bind(input.description)
            .fetch_one(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(id)
    }

    pub async fn update_subnet(
        &self,
        actor: AuthSession,
        id: Uuid,
        input: SubnetInput,
    ) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Section::Ipam, Action::Update).await?;
        allow_area(&mut tx, actor.company_id, input.area_id).await?;
        let updated = sqlx::query(
            "UPDATE public.dat_ip_subnet SET area_id = $3, store_code = $4,
            subnet = $5::text::cidr, gateway = $6::text::inet, vlan_id = $7, description = $8
            WHERE company_id = $1 AND subnet_id = $2",
        )
        .bind(actor.company_id)
        .bind(id)
        .bind(input.area_id)
        .bind(input.store_code)
        .bind(input.subnet)
        .bind(input.gateway.map(|ip| ip.to_string()))
        .bind(input.vlan_id)
        .bind(input.description)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if updated.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }

    pub async fn delete_subnet(&self, actor: AuthSession, id: Uuid) -> Result<(), RbacError> {
        let mut tx = self.scoped(actor, Section::Ipam, Action::Delete).await?;
        let deleted = sqlx::query(
            "DELETE FROM public.dat_ip_subnet WHERE company_id = $1 AND subnet_id = $2",
        )
        .bind(actor.company_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if deleted.rows_affected() == 0 {
            return Err(RbacError::NotFound);
        }
        tx.commit().await.map_err(db_error)
    }
}

fn audit_store(store: &StoreDTO) -> serde_json::Value {
    serde_json::json!({
        "area_id": store.area_id,
        "store_name": store.store_name,
        "ip_address": store.ip_address,
        "status": store.status,
    })
}
