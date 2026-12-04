use crate::middleware::rbac::{authorize, Action, RbacState, TenantContext};
use axum::{extract::State, http::StatusCode, middleware, routing::get, Extension, Json, Router};
use serde_json::{json, Value};
use sqlx::PgPool;

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = RbacState::new(db.clone(), jwt, "CM03", Action::Read)?;
    Ok(Router::new()
        .route("/api/v1/cm/audit-trail", get(list))
        .route_layer(middleware::from_fn_with_state(policy, authorize))
        .with_state(db))
}

async fn list(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<Value>, StatusCode> {
    let data: Value = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(jsonb_build_object(
            'id', item.id, 'created_at', item.created_at, 'user_name', item.user_name,
            'menu_code', item.menu_code, 'resource_name', item.resource_name, 'action', item.action,
            'old_values', NULL::jsonb,
            'new_values', CASE WHEN jsonb_typeof(item.new_values->'delta')='object' THEN
                (SELECT jsonb_object_agg(key, CASE
                    WHEN key IN ('is_active','can_create','can_read','can_update','can_delete','can_execute')
                      AND jsonb_typeof(value)='boolean' THEN value ELSE to_jsonb('[REDACTED]'::text) END)
                 FROM jsonb_each(item.new_values->'delta') WHERE key ~ '^[A-Za-z0-9_]{1,64}$')
                END
          ) ORDER BY item.created_at DESC, item.id), '[]'::jsonb)
         FROM (SELECT t.*, u.username AS user_name FROM trx_audit_trail t
           LEFT JOIN dat_user u ON u.user_id=t.user_id
           WHERE t.company_id=$1 AND t.action IN ('CREATE','UPDATE','DELETE')
           ORDER BY t.created_at DESC, t.id LIMIT 500) item",
    )
    .bind(tenant.company_id)
    .fetch_one(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(json!({"data":data})))
}
