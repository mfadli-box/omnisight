use crate::middleware::rbac::{authorize, Action, RbacState, TenantContext};
use axum::{extract::State, http::StatusCode, middleware, routing::get, Extension, Json, Router};
use serde_json::Value;
use sqlx::PgPool;

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = RbacState::new(db.clone(), jwt, "MN02", Action::Read)?;
    Ok(Router::new()
        .route("/api/v1/mn/uptime", get(list))
        .route_layer(middleware::from_fn_with_state(policy, authorize))
        .with_state(db))
}

async fn list(
    State(db): State<PgPool>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let rows = sqlx::query_scalar(
        "WITH targets AS (
           SELECT target_id,target_name,target_type FROM dat_uptime_target
           WHERE company_id=$1 AND is_active AND target_type IN ('HTTP','HTTPS','TCP','ICMP_PING')
         ), periods(name,unit,step,count) AS (
           VALUES ('last_24h','hour',interval '1 hour',24),('last_30d','day',interval '1 day',30)
         )
         SELECT jsonb_build_object('target_id',t.target_id,'target_name',t.target_name,'target_type',t.target_type,
           'is_up',s.is_up,'http_status_code',s.http_status_code,'ssl_days_remaining',s.ssl_days_remaining,
           'last_check_at',s.last_check_at) || history.periods
         FROM targets t LEFT JOIN trx_uptime_status s USING(target_id)
         CROSS JOIN LATERAL (
           SELECT jsonb_object_agg(p.name,buckets.data) AS periods
           FROM periods p CROSS JOIN LATERAL (
             SELECT jsonb_agg(jsonb_build_object('checks',b.checks,'successful',b.successful,
               'avg_latency_ms',b.latency) ORDER BY g.bucket) AS data
             FROM generate_series(date_trunc(p.unit,now(),'UTC') - (p.count-1)*p.step,
               date_trunc(p.unit,now(),'UTC'),p.step,'UTC') g(bucket)
             CROSS JOIN LATERAL (
               SELECT count(*) AS checks,count(*) FILTER (WHERE h.is_up) AS successful,avg(h.latency_ms) AS latency
               FROM trx_uptime_history h WHERE h.target_id=t.target_id
                 AND h.checked_at >= g.bucket AND h.checked_at < g.bucket+p.step
             ) b
           ) buckets
         ) history ORDER BY t.target_name,t.target_id",
    )
    .bind(tenant.company_id)
    .fetch_all(&db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows))
}
