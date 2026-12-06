use crate::middleware::rbac::{authorize, Action, RbacState, TenantContext};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    middleware,
    routing::{get, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub fn router(db: PgPool, secret: &str) -> Result<Router, &'static str> {
    let policy = RbacState::new(db.clone(), secret, "CM02", Action::Read)?;
    let write = RbacState::new(db.clone(), secret, "CM02", Action::Update)?.require_superadmin();
    Ok(Router::new()
        .route("/baas/v1/tenant/context", get(context))
        .route("/baas/v1/tenant/permission-matrix", get(permission_matrix))
        .route_layer(middleware::from_fn_with_state(policy, authorize))
        .route(
            "/baas/v1/tenant/permission-matrix/{role}/{module}",
            put(update_permission).layer(middleware::from_fn_with_state(write, authorize)),
        )
        .with_state(db))
}

async fn context(Extension(tenant): Extension<TenantContext>) -> Json<TenantContext> {
    Json(tenant)
}

async fn permission_matrix(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let rows = sqlx::query_scalar(
        "WITH administrator AS (
            SELECT FROM dat_user u JOIN dat_role r ON r.role_id=$1 AND r.role_code='SUPERADMIN'
            WHERE u.user_id=$2 AND u.is_active AND u.is_superadmin
         )
         SELECT jsonb_build_object('id',r.role_id,'name',r.role_name,
           'editable',$3 AND r.role_code<>'SUPERADMIN' AND EXISTS(SELECT FROM administrator),
           'modules',coalesce((
             SELECT jsonb_agg(jsonb_build_object('code',m.sub_module_code,'label',m.menu_name,
               'can_create',coalesce(p.can_create,false),'can_read',coalesce(p.can_read,false),
               'can_update',coalesce(p.can_update,false),'can_delete',coalesce(p.can_delete,false),
               'can_execute',coalesce(p.can_execute,false)) ORDER BY m.sort_order,m.sub_module_code)
             FROM dat_menu m LEFT JOIN dat_permission p ON p.menu_id=m.menu_id AND p.role_id=r.role_id
             WHERE m.is_active),'[]'))
         FROM dat_role r WHERE r.role_id=$1 OR EXISTS(SELECT FROM administrator)
         ORDER BY r.role_name,r.role_id",
    )
    .bind(tenant.role_id).bind(tenant.user_id).bind(tenant.permissions.can_update)
    .fetch_all(&db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Permission {
    can_create: bool,
    can_read: bool,
    can_update: bool,
    can_delete: bool,
    can_execute: bool,
}

async fn update_permission(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
    Path((role, module)): Path<(Uuid, String)>,
    Json(input): Json<Permission>,
) -> Result<StatusCode, StatusCode> {
    let result = sqlx::query(
        "INSERT INTO dat_permission(role_id,menu_id,can_create,can_read,can_update,can_delete,can_execute)
         SELECT r.role_id,m.menu_id,$3,$4,$5,$6,$7 FROM dat_role r CROSS JOIN dat_menu m
         WHERE r.role_id=$1 AND r.role_code<>'SUPERADMIN' AND m.sub_module_code=$2 AND m.is_active
           AND EXISTS (SELECT FROM dat_user u WHERE u.user_id=$8 AND u.is_active AND u.is_superadmin)
         ON CONFLICT(role_id,menu_id) DO UPDATE SET can_create=excluded.can_create,
             can_read=excluded.can_read,can_update=excluded.can_update,
             can_delete=excluded.can_delete,can_execute=excluded.can_execute",
    )
    .bind(role).bind(module)
    .bind(input.can_create).bind(input.can_read).bind(input.can_update).bind(input.can_delete).bind(input.can_execute)
    .bind(tenant.user_id).execute(&db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(StatusCode::NO_CONTENT)
}
