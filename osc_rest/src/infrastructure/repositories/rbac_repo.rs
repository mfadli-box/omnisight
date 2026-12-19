use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::rbac::{NewUser, RbacStore},
    application::use_cases::audit::{is_capturing, record_change},
    domain::{entities::rbac::*, AuthSession},
};

pub struct RbacRepository(pub PgPool);

type UserRow = (
    Uuid,
    String,
    String,
    Option<String>,
    bool,
    bool,
    Option<Uuid>,
    Option<Uuid>,
    String,
    DateTime<Utc>,
    Vec<Uuid>,
);
type RoleRow = (Uuid, Option<Uuid>, String, String, Option<String>);
type CatalogRow = (String, String, Option<Uuid>, Option<String>, Option<String>);
type MatrixRow = (Uuid, bool, bool, bool, bool, bool);
type PermissionSet = HashMap<Uuid, i32>;

const FLAGS: &str = "(p.can_view::int + 2*p.can_create::int + 4*p.can_update::int + 8*p.can_delete::int + 16*p.can_export::int)";
const USER_FILTER: &str = " FROM public.trx_user_company_access m
    JOIN public.dat_user u ON u.id = m.user_id
    WHERE m.company_id = $1 AND ($2::uuid IS NULL OR u.id = $2)
      AND ($3::text IS NULL OR u.status = $3)
      AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM public.trx_user_company_role a
          WHERE a.user_id = u.id AND a.company_id = m.company_id AND a.role_id = $4 AND a.is_active))
      AND ($5::text IS NULL OR strpos(lower(u.username), lower($5)) > 0
           OR strpos(lower(u.display_name), lower($5)) > 0
           OR strpos(lower(u.email), lower($5)) > 0)";
const USER_SELECT: &str =
    "SELECT u.id, u.username, u.display_name, u.email, u.is_hris_user, u.mfa_enabled,
    CASE WHEN u.primary_company_id = m.company_id THEN u.primary_company_id END,
    CASE WHEN u.primary_company_id = m.company_id THEN u.primary_area_id END,
    u.status, u.created_at, ARRAY(SELECT a.role_id FROM public.trx_user_company_role a
        WHERE a.user_id = u.id AND a.company_id = m.company_id AND a.is_active ORDER BY a.role_id)";

fn db_error(error: sqlx::Error) -> RbacError {
    match error
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
    {
        Some("23505" | "40001") => RbacError::Conflict,
        Some("23502" | "23503" | "23514" | "22P02") => RbacError::Invalid,
        Some("42501") => RbacError::Forbidden,
        _ => {
            tracing::error!("RBAC database operation failed");
            RbacError::Internal
        }
    }
}

fn user_dto(row: UserRow, company_id: Uuid) -> UserDTO {
    let (
        user_id,
        username,
        full_name,
        email,
        is_hris_user,
        mfa_enabled,
        primary_company_id,
        primary_area_id,
        status,
        created_at,
        roles,
    ) = row;
    UserDTO {
        user_id,
        username,
        full_name,
        email,
        is_hris_user,
        mfa_enabled,
        primary_company_id,
        primary_area_id,
        status,
        created_at,
        role_assignments: roles
            .into_iter()
            .map(|role_id| RoleAssignment {
                company_id,
                role_id,
            })
            .collect(),
    }
}

fn audit_user(user: &UserDTO) -> Value {
    serde_json::json!({
        "status": user.status,
        "is_hris_user": user.is_hris_user,
        "mfa_enabled": user.mfa_enabled,
        "primary_company_id": user.primary_company_id,
        "primary_area_id": user.primary_area_id,
        "role_assignments": user.role_assignments,
    })
}

fn audit_role(role: &RoleDTO) -> Value {
    serde_json::json!({"role_code": role.role_code, "role_name": role.role_name})
}

async fn audit_role_before(
    db: &mut PgConnection,
    company: Uuid,
    target: Uuid,
) -> Result<Option<Value>, RbacError> {
    if !is_capturing() {
        return Ok(None);
    }
    let role = sqlx::query_as::<_, RoleRow>(
        "SELECT id, company_id, code, name, description FROM public.dat_role
         WHERE company_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(company)
    .bind(target)
    .fetch_optional(db)
    .await
    .map_err(db_error)?;
    Ok(role.map(|row| audit_role(&role_dto(row))))
}

fn role_dto((role_id, company_id, role_code, role_name, description): RoleRow) -> RoleDTO {
    RoleDTO {
        role_id,
        company_id,
        role_code,
        role_name,
        description,
    }
}

async fn list_company_roles(
    db: &mut PgConnection,
    company: Uuid,
) -> Result<Vec<RoleDTO>, RbacError> {
    let rows = sqlx::query_as::<_, RoleRow>(
        "SELECT id, company_id, code, name, description FROM public.dat_role
         WHERE company_id = $1 OR company_id IS NULL ORDER BY code, id",
    )
    .bind(company)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    Ok(rows.into_iter().map(role_dto).collect())
}

impl RbacRepository {
    async fn scoped(&self, company: Uuid) -> Result<Transaction<'_, Postgres>, RbacError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        Ok(tx)
    }

    async fn area_transaction(
        &self,
        actor: AuthSession,
        target: Uuid,
        action: Action,
    ) -> Result<Transaction<'_, Postgres>, RbacError> {
        if actor.user_id == target {
            return Err(RbacError::Forbidden);
        }
        let mut tx = self.writable(actor, Section::AreaAccess, action).await?;
        if !permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Users,
            Action::View,
        )
        .await?
            || !permission(
                &mut tx,
                actor.user_id,
                actor.company_id,
                Section::AreaAccess,
                Action::View,
            )
            .await?
        {
            return Err(RbacError::Forbidden);
        }
        ensure_member(&mut tx, actor.company_id, target).await?;
        protect_platform_user(&mut tx, actor, target).await?;
        let ceiling = user_permissions(&mut tx, actor.company_id, actor.user_id).await?;
        within_ceiling(
            &ceiling,
            user_permissions(&mut tx, actor.company_id, target).await?,
        )?;
        Ok(tx)
    }

    async fn writable(
        &self,
        actor: AuthSession,
        section: Section,
        action: Action,
    ) -> Result<Transaction<'_, Postgres>, RbacError> {
        let mut tx = self.scoped(actor.company_id).await?;
        // Serialize tenant writes so delegation checks see the latest matrix and assignments.
        lock_tenant_writes(&mut tx, actor.company_id).await?;
        if !permission(&mut tx, actor.user_id, actor.company_id, section, action).await? {
            return Err(RbacError::Forbidden);
        }
        Ok(tx)
    }
}

pub(crate) async fn lock_tenant_writes(
    db: &mut PgConnection,
    company: Uuid,
) -> Result<(), RbacError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('omnisight.rbac:' || $1::text, 0))")
        .bind(company.to_string())
        .execute(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub(crate) async fn permission(
    db: &mut PgConnection,
    user: Uuid,
    company: Uuid,
    section: Section,
    action: Action,
) -> Result<bool, RbacError> {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT FROM public.trx_user_company_role a
            JOIN public.dat_user u ON u.id = a.user_id
            JOIN public.trx_role_permission p ON p.role_id = a.role_id
            WHERE a.user_id = $1 AND a.company_id = $2 AND a.is_active AND u.status = 'ACTIVE'
              AND p.sub_module_id = COALESCE(
                  (SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = $3),
                  (SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = $5)
              ) AND CASE $4::int
                WHEN 1 THEN p.can_view WHEN 2 THEN p.can_create WHEN 4 THEN p.can_update
                WHEN 8 THEN p.can_delete WHEN 16 THEN p.can_export ELSE false END
        )",
    )
    .bind(user)
    .bind(company)
    .bind(section.code())
    .bind(action.bit())
    .bind(section.legacy_code())
    .fetch_one(db)
    .await
    .map_err(db_error)
}

async fn user_permissions(
    db: &mut PgConnection,
    company: Uuid,
    user: Uuid,
) -> Result<PermissionSet, RbacError> {
    // Include assigned grants of suspended users so reactivation cannot elevate a target.
    let rows = sqlx::query_as::<_, (Uuid, i32)>(sqlx::AssertSqlSafe(format!(
        "SELECT p.sub_module_id, bit_or({FLAGS}) FROM public.trx_role_permission p
         JOIN public.trx_user_company_role a ON a.role_id = p.role_id
         WHERE a.company_id = $1 AND a.user_id = $2 AND a.is_active GROUP BY p.sub_module_id"
    )))
    .bind(company)
    .bind(user)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    Ok(rows.into_iter().collect())
}

async fn role_permissions(
    db: &mut PgConnection,
    roles: &[Uuid],
) -> Result<PermissionSet, RbacError> {
    let rows = sqlx::query_as::<_, (Uuid, i32)>(sqlx::AssertSqlSafe(format!(
        "SELECT p.sub_module_id, bit_or({FLAGS}) FROM public.trx_role_permission p
         WHERE p.role_id = ANY($1::uuid[]) GROUP BY p.sub_module_id"
    )))
    .bind(roles)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    Ok(rows.into_iter().collect())
}

fn within_ceiling(
    actor: &PermissionSet,
    target: impl IntoIterator<Item = (Uuid, i32)>,
) -> Result<(), RbacError> {
    if target
        .into_iter()
        .any(|(submodule, bits)| bits & !actor.get(&submodule).copied().unwrap_or(0) != 0)
    {
        return Err(RbacError::Forbidden);
    }
    Ok(())
}

async fn ensure_member(db: &mut PgConnection, company: Uuid, user: Uuid) -> Result<(), RbacError> {
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM public.trx_user_company_access WHERE company_id = $1 AND user_id = $2)"
    ).bind(company).bind(user).fetch_one(db).await.map_err(db_error)?;
    present.then_some(()).ok_or(RbacError::NotFound)
}

async fn platform_role_status(
    db: &mut PgConnection,
    company: Uuid,
    user: Uuid,
) -> Result<Option<bool>, RbacError> {
    sqlx::query_scalar(
        "SELECT a.is_active FROM public.trx_user_company_role a JOIN public.dat_role r ON r.id = a.role_id
        WHERE a.company_id = $1 AND a.user_id = $2 AND a.platform_scope AND r.company_id IS NULL AND r.code = 'SA'",
    )
    .bind(company)
    .bind(user)
    .fetch_optional(db)
    .await
    .map_err(db_error)
}

async fn protect_platform_user(
    db: &mut PgConnection,
    actor: AuthSession,
    target: Uuid,
) -> Result<(), RbacError> {
    if platform_role_status(db, actor.company_id, target)
        .await?
        .is_some()
        && platform_role_status(db, actor.company_id, actor.user_id).await? != Some(true)
    {
        return Err(RbacError::Forbidden);
    }
    Ok(())
}

async fn set_roles(
    db: &mut PgConnection,
    actor: AuthSession,
    user: Uuid,
    roles: &[Uuid],
    ceiling: &PermissionSet,
) -> Result<(), RbacError> {
    let available: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.dat_role r WHERE r.id = ANY($1::uuid[])
         AND (r.company_id = $2 OR r.company_id IS NULL)
         AND (r.company_id IS NOT NULL OR r.code NOT IN ('SA','CA') OR EXISTS (
             SELECT FROM public.trx_user_company_role x JOIN public.dat_role granted ON granted.id=x.role_id
             WHERE x.company_id=$2 AND x.user_id=$3 AND x.is_active AND granted.company_id IS NULL
               AND (granted.code='SA' OR granted.id=r.id)
         ))",
    )
    .bind(roles)
    .bind(actor.company_id)
    .bind(actor.user_id)
    .fetch_one(&mut *db)
    .await
    .map_err(db_error)?;
    if available != roles.len() as i64 {
        return Err(RbacError::Forbidden);
    }
    within_ceiling(ceiling, role_permissions(db, roles).await?)?;
    sqlx::query(
        "UPDATE public.trx_user_company_role SET is_active = false
         WHERE company_id = $1 AND user_id = $2 AND is_active AND role_id <> ALL($3::uuid[])",
    )
    .bind(actor.company_id)
    .bind(user)
    .bind(roles)
    .execute(&mut *db)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
         SELECT $1, $2, role FROM unnest($3::uuid[]) AS role
         ON CONFLICT (user_id, company_id, role_id) DO UPDATE SET is_active = true",
    )
    .bind(user)
    .bind(actor.company_id)
    .bind(roles)
    .execute(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn read_user(
    db: &mut PgConnection,
    company: Uuid,
    user: Uuid,
    lock: bool,
) -> Result<UserDTO, RbacError> {
    let lock = if lock { " FOR UPDATE OF u" } else { "" };
    let row = sqlx::query_as::<_, UserRow>(sqlx::AssertSqlSafe(format!("{USER_SELECT}{USER_FILTER}{lock}")))
        .bind(company)
        .bind(user)
        .bind(Option::<String>::None)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .fetch_optional(db)
        .await
        .map_err(db_error)?
        .ok_or(RbacError::NotFound)?;
    Ok(user_dto(row, company))
}

async fn read_matrix(
    db: &mut PgConnection,
    role: Uuid,
) -> Result<Vec<PermissionMatrixDTO>, RbacError> {
    let rows = sqlx::query_as::<_, MatrixRow>(
        "SELECT sub_module_id, can_view, can_create, can_update, can_delete, can_export
         FROM public.trx_role_permission WHERE role_id = $1 ORDER BY sub_module_id",
    )
    .bind(role)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(
            |(sub_module_id, can_view, can_create, can_update, can_delete, can_export)| {
                PermissionMatrixDTO {
                    sub_module_id,
                    can_view,
                    can_create,
                    can_update,
                    can_delete,
                    can_export,
                }
            },
        )
        .collect())
}

async fn find_role(
    db: &mut PgConnection,
    company: Uuid,
    role: Uuid,
) -> Result<Option<Uuid>, RbacError> {
    sqlx::query_scalar("SELECT company_id FROM public.dat_role WHERE id = $1 AND (company_id = $2 OR company_id IS NULL)")
        .bind(role).bind(company).fetch_optional(db).await.map_err(db_error)?.ok_or(RbacError::NotFound)
}

async fn editable_role(
    db: &mut PgConnection,
    actor: AuthSession,
    role: Uuid,
) -> Result<PermissionSet, RbacError> {
    if find_role(db, actor.company_id, role).await?.is_none() {
        return Err(RbacError::Forbidden);
    }
    let ceiling = user_permissions(db, actor.company_id, actor.user_id).await?;
    within_ceiling(&ceiling, role_permissions(db, &[role]).await?)?;
    Ok(ceiling)
}

#[async_trait]
impl RbacStore for RbacRepository {
    async fn is_platform_admin(&self, actor: AuthSession) -> Result<bool, RbacError> {
        let mut tx = self.scoped(actor.company_id).await?;
        let platform =
            platform_role_status(&mut tx, actor.company_id, actor.user_id).await? == Some(true);
        tx.commit().await.map_err(db_error)?;
        Ok(platform)
    }

    async fn has_permission(
        &self,
        user_id: Uuid,
        company_id: Uuid,
        section: Section,
        action: Action,
    ) -> Result<bool, RbacError> {
        let mut tx = self.scoped(company_id).await?;
        let allowed = permission(&mut tx, user_id, company_id, section, action).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(allowed)
    }

    async fn list_users(&self, company: Uuid, query: UserListQuery) -> Result<UserPage, RbacError> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let status = query.status.map(UserStatus::as_str);
        let search = query
            .q
            .as_deref()
            .map(str::trim)
            .filter(|term| !term.is_empty());
        let order = match query.sort {
            UserSort::Username => "u.username",
            UserSort::FullName => "u.display_name",
            UserSort::Status => "u.status",
            UserSort::CreatedAt => "u.created_at",
        };
        let direction = if query.desc { "DESC" } else { "ASC" };
        let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*){USER_FILTER}")))
            .bind(company)
            .bind(Option::<Uuid>::None)
            .bind(status)
            .bind(query.role_id)
            .bind(search)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        let rows = sqlx::query_as::<_, UserRow>(sqlx::AssertSqlSafe(format!(
            "{USER_SELECT}{USER_FILTER} ORDER BY {order} {direction}, u.id LIMIT $6 OFFSET $7"
        )))
        .bind(company)
        .bind(Option::<Uuid>::None)
        .bind(status)
        .bind(query.role_id)
        .bind(search)
        .bind(i64::from(query.page_size))
        .bind(i64::from(query.page - 1) * i64::from(query.page_size))
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(UserPage {
            items: rows.into_iter().map(|row| user_dto(row, company)).collect(),
            page: query.page,
            page_size: query.page_size,
            total,
        })
    }

    async fn user_form_options(&self, actor: AuthSession) -> Result<UserFormOptions, RbacError> {
        let mut tx = self.scoped(actor.company_id).await?;
        let areas = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, name FROM public.dat_area WHERE company_id = $1 ORDER BY name, id",
        )
        .bind(actor.company_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        let roles = list_company_roles(&mut tx, actor.company_id).await?;
        let can_create = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Users,
            Action::Create,
        )
        .await?;
        let can_update = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Users,
            Action::Update,
        )
        .await?;
        let can_export = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::Users,
            Action::Export,
        )
        .await?;
        let can_view_area_access = permission(
            &mut tx,
            actor.user_id,
            actor.company_id,
            Section::AreaAccess,
            Action::View,
        )
        .await?;
        let can_manage_area_access = can_view_area_access
            && permission(
                &mut tx,
                actor.user_id,
                actor.company_id,
                Section::AreaAccess,
                Action::Update,
            )
            .await?;
        tx.commit().await.map_err(db_error)?;
        Ok(UserFormOptions {
            actor_id: actor.user_id,
            can_view_area_access,
            can_manage_area_access,
            areas: areas
                .into_iter()
                .map(|(id, name)| AreaOption { id, name })
                .collect(),
            roles,
            can_create,
            can_update,
            can_export,
        })
    }

    async fn area_access(
        &self,
        actor: AuthSession,
        target: Uuid,
    ) -> Result<Vec<DelegableArea>, RbacError> {
        let mut tx = self.area_transaction(actor, target, Action::View).await?;
        let rows = sqlx::query_as::<_, (Uuid, String, String, bool, bool, bool)>(
            "SELECT id, code, name, active, assigned, active AND public.store_ho($3,code)
             FROM public.delegable_areas($1,$2) ORDER BY name,code",
        )
        .bind(actor.user_id)
        .bind(target)
        .bind(actor.company_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(rows
            .into_iter()
            .map(|(id, code, name, active, assigned, all_stores)| DelegableArea {
                id,
                code,
                name,
                active,
                assigned,
                all_stores,
            })
            .collect())
    }

    async fn change_area_access(
        &self,
        actor: AuthSession,
        target: Uuid,
        change: AreaAccessChange,
    ) -> Result<(), RbacError> {
        let mut tx = self.area_transaction(actor, target, Action::Update).await?;
        sqlx::query("SELECT public.change_area_access($1,$2,$3,$4,$5)")
            .bind(actor.user_id)
            .bind(actor.id)
            .bind(target)
            .bind(change.add)
            .bind(change.remove)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }

    async fn create_user(&self, actor: AuthSession, user: NewUser) -> Result<UserDTO, RbacError> {
        let mut tx = self.writable(actor, Section::Users, Action::Create).await?;
        let ceiling = user_permissions(&mut tx, actor.company_id, actor.user_id).await?;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.dat_user (username, display_name, email, local_password_hash,
                is_hris_user, primary_company_id, primary_area_id, status)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
        )
        .bind(user.username)
        .bind(user.full_name)
        .bind(user.email)
        .bind(user.password_hash)
        .bind(user.is_hris_user)
        .bind(user.primary_company_id)
        .bind(user.primary_area_id)
        .bind(user.status.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO public.trx_user_company_access (user_id, company_id) VALUES ($1,$2)",
        )
        .bind(id)
        .bind(actor.company_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        set_roles(&mut tx, actor, id, &user.roles, &ceiling).await?;
        let result = read_user(&mut tx, actor.company_id, id, false).await?;
        tx.commit().await.map_err(db_error)?;
        if is_capturing() {
            record_change(id, None, Some(audit_user(&result)));
        }
        Ok(result)
    }

    async fn update_user(
        &self,
        actor: AuthSession,
        target: Uuid,
        profile: Value,
        roles: Option<Vec<Uuid>>,
    ) -> Result<UserDTO, RbacError> {
        let mut tx = self.writable(actor, Section::Users, Action::Update).await?;
        ensure_member(&mut tx, actor.company_id, target).await?;
        protect_platform_user(&mut tx, actor, target).await?;
        let ceiling = user_permissions(&mut tx, actor.company_id, actor.user_id).await?;
        within_ceiling(
            &ceiling,
            user_permissions(&mut tx, actor.company_id, target).await?,
        )?;
        let before = if is_capturing() {
            Some(audit_user(
                &read_user(&mut tx, actor.company_id, target, true).await?,
            ))
        } else {
            None
        };
        if profile.as_object().is_some_and(|fields| !fields.is_empty()) {
            sqlx::query("SELECT public.rbac_update_user_profile($1, $2::text::jsonb)")
                .bind(target)
                .bind(profile.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        if let Some(roles) = roles {
            set_roles(&mut tx, actor, target, &roles, &ceiling).await?;
        }
        let result = read_user(&mut tx, actor.company_id, target, false).await?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(target, before, Some(audit_user(&result)));
        }
        Ok(result)
    }

    async fn remove_user(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError> {
        let mut tx = self.writable(actor, Section::Users, Action::Delete).await?;
        ensure_member(&mut tx, actor.company_id, target).await?;
        protect_platform_user(&mut tx, actor, target).await?;
        let ceiling = user_permissions(&mut tx, actor.company_id, actor.user_id).await?;
        within_ceiling(
            &ceiling,
            user_permissions(&mut tx, actor.company_id, target).await?,
        )?;
        let before = if is_capturing() {
            Some(audit_user(
                &read_user(&mut tx, actor.company_id, target, true).await?,
            ))
        } else {
            None
        };
        sqlx::query(
            "DELETE FROM public.trx_user_company_access WHERE company_id = $1 AND user_id = $2",
        )
        .bind(actor.company_id)
        .bind(target)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(target, before, None);
        }
        Ok(())
    }

    async fn list_roles(&self, company: Uuid) -> Result<Vec<RoleDTO>, RbacError> {
        let mut tx = self.scoped(company).await?;
        let roles = list_company_roles(&mut tx, company).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(roles)
    }

    async fn role_options(&self, actor: AuthSession) -> Result<RoleOptions, RbacError> {
        let mut tx = self.scoped(actor.company_id).await?;
        let rows = sqlx::query_as::<_, CatalogRow>(
            "SELECT m.code, m.name, s.sub_module_id, s.sub_code, s.sub_name
             FROM public.dat_module m LEFT JOIN public.dat_sub_module s ON s.module_id = m.id
             ORDER BY m.sort_order, m.code, s.sub_code",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        let effective = user_permissions(&mut tx, actor.company_id, actor.user_id).await?;
        tx.commit().await.map_err(db_error)?;
        let mut modules: Vec<ModuleOption> = Vec::new();
        let mut sm02 = 0;
        for (module_code, module_name, id, code, name) in rows {
            if modules
                .last()
                .is_none_or(|module| module.code != module_code)
            {
                modules.push(ModuleOption {
                    code: module_code,
                    name: module_name,
                    submodules: Vec::new(),
                });
            }
            if let (Some(id), Some(code), Some(name), Some(module)) =
                (id, code, name, modules.last_mut())
            {
                if code == "SM02" {
                    sm02 = effective.get(&id).copied().unwrap_or(0);
                }
                module.submodules.push(SubmoduleOption { id, code, name });
            }
        }
        let can = |action: Action| sm02 & action.bit() != 0;
        Ok(RoleOptions {
            modules,
            grantable: effective
                .into_iter()
                .map(|(id, bits)| PermissionMatrixDTO::from_bits(id, bits))
                .collect(),
            can_create: can(Action::Create),
            can_update: can(Action::Update),
            can_delete: can(Action::Delete),
            can_export: can(Action::Export),
        })
    }

    async fn create_role(
        &self,
        actor: AuthSession,
        role: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError> {
        let mut tx = self.writable(actor, Section::Roles, Action::Create).await?;
        let role = sqlx::query_as::<_, RoleRow>(
            "INSERT INTO public.dat_role (company_id, code, name, description)
             SELECT $1, $2, $3, $4 WHERE NOT EXISTS (SELECT FROM public.dat_role WHERE company_id IS NULL AND code = $2)
             RETURNING id, company_id, code, name, description"
        ).bind(actor.company_id).bind(role.role_code).bind(role.role_name).bind(role.description)
         .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or(RbacError::Conflict)?;
        tx.commit().await.map_err(db_error)?;
        let role = role_dto(role);
        if is_capturing() {
            record_change(role.role_id, None, Some(audit_role(&role)));
        }
        Ok(role)
    }

    async fn update_role(
        &self,
        actor: AuthSession,
        target: Uuid,
        role: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError> {
        let mut tx = self.writable(actor, Section::Roles, Action::Update).await?;
        editable_role(&mut tx, actor, target).await?;
        let before = audit_role_before(&mut tx, actor.company_id, target).await?;
        let updated = sqlx::query_as::<_, RoleRow>(
            "UPDATE public.dat_role SET code = $3, name = $4, description = $5
             WHERE id = $1 AND company_id = $2
               AND NOT EXISTS (SELECT FROM public.dat_role reserved WHERE reserved.company_id IS NULL AND reserved.code = $3)
             RETURNING id, company_id, code, name, description"
        ).bind(target).bind(actor.company_id).bind(role.role_code).bind(role.role_name).bind(role.description)
         .fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or(RbacError::Conflict)?;
        tx.commit().await.map_err(db_error)?;
        let updated = role_dto(updated);
        if before.is_some() {
            record_change(target, before, Some(audit_role(&updated)));
        }
        Ok(updated)
    }

    async fn remove_role(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError> {
        let mut tx = self.writable(actor, Section::Roles, Action::Delete).await?;
        editable_role(&mut tx, actor, target).await?;
        let before = audit_role_before(&mut tx, actor.company_id, target).await?;
        sqlx::query("DELETE FROM public.dat_role WHERE id = $1 AND company_id = $2")
            .bind(target)
            .bind(actor.company_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                if error
                    .as_database_error()
                    .and_then(|error| error.code())
                    .as_deref()
                    == Some("23503")
                {
                    RbacError::Conflict
                } else {
                    db_error(error)
                }
            })?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(target, before, None);
        }
        Ok(())
    }

    async fn permissions(
        &self,
        company: Uuid,
        role: Uuid,
    ) -> Result<Vec<PermissionMatrixDTO>, RbacError> {
        let mut tx = self.scoped(company).await?;
        find_role(&mut tx, company, role).await?;
        let matrix = read_matrix(&mut tx, role).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(matrix)
    }

    async fn replace_permissions(
        &self,
        actor: AuthSession,
        role: Uuid,
        matrix: Vec<PermissionMatrixDTO>,
    ) -> Result<Vec<PermissionMatrixDTO>, RbacError> {
        let mut tx = self.writable(actor, Section::Roles, Action::Update).await?;
        let ceiling = editable_role(&mut tx, actor, role).await?;
        within_ceiling(
            &ceiling,
            matrix.iter().map(|row| (row.sub_module_id, row.bits())),
        )?;
        let before = if is_capturing() {
            Some(serde_json::json!({"permissions": read_matrix(&mut tx, role).await?}))
        } else {
            None
        };
        sqlx::query("DELETE FROM public.trx_role_permission WHERE role_id = $1")
            .bind(role)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
             SELECT $1, sub_module_id, can_view, can_create, can_update, can_delete, can_export
             FROM jsonb_to_recordset($2::text::jsonb) AS entry(sub_module_id uuid, can_view boolean,
                 can_create boolean, can_update boolean, can_delete boolean, can_export boolean)"
        ).bind(role).bind(serde_json::to_string(&matrix).map_err(|_| RbacError::Internal)?)
         .execute(&mut *tx).await.map_err(db_error)?;
        let saved = read_matrix(&mut tx, role).await?;
        tx.commit().await.map_err(db_error)?;
        if before.is_some() {
            record_change(
                role,
                before,
                Some(serde_json::json!({"permissions": saved})),
            );
        }
        Ok(saved)
    }
}
