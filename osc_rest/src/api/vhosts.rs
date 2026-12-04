use crate::{
    domain::network::nginx_manager::{allowed_upstreams, Vhost},
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    middleware,
    routing::{get, patch, post},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::path::Path as FilePath;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    domain_name: String,
    forward_host: String,
    forward_port: u16,
    ssl_forced: bool,
    hsts_enabled: bool,
}

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = |action| RbacState::new(db.clone(), jwt, "NP01", action);
    Ok(Router::new()
        .route("/api/v1/np/vhosts", get(list))
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Read)?,
            authorize,
        ))
        .merge(
            Router::new()
                .route("/api/v1/np/vhosts", post(create))
                .route_layer(middleware::from_fn_with_state(
                    policy(Action::Create)?,
                    authorize,
                )),
        )
        .merge(
            Router::new()
                .route("/api/v1/np/vhosts/{id}", patch(update))
                .route_layer(middleware::from_fn_with_state(
                    policy(Action::Update)?,
                    authorize,
                )),
        )
        .merge(
            Router::new()
                .route("/api/v1/np/vhosts/{id}/renew", post(renew))
                .route_layer(middleware::from_fn_with_state(
                    policy(Action::Execute)?,
                    authorize,
                )),
        )
        .layer(DefaultBodyLimit::max(4096))
        .with_state(db))
}

async fn list(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('vhost_id',vhost_id,'domain_name',domain_name,
         'forward_host',forward_host,'forward_port',forward_port,'ssl_forced',ssl_forced,'hsts_enabled',hsts_enabled,
         'certificate',jsonb_build_object('valid_to',certificate_valid_to,'status',CASE
           WHEN certificate_valid_to IS NULL THEN 'PENDING' WHEN certificate_valid_to <= now() THEN 'EXPIRED'
           WHEN certificate_valid_to <= now() + interval '30 days' THEN 'EXPIRING' ELSE 'VALID' END))
         FROM dat_nginx_vhost WHERE company_id=$1 AND is_active ORDER BY domain_name",
    ).bind(t.company_id).fetch_all(&db).await.map(Json).map_err(db_error)
}

impl Input {
    fn validate(&self) -> Result<(), StatusCode> {
        let allowed = allowed_upstreams();
        if allowed.is_empty() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        if self.forward_host.len() > 100 {
            return Err(StatusCode::BAD_REQUEST);
        }
        Vhost {
            domain: &self.domain_name,
            scheme: "http",
            host: &self.forward_host,
            port: self.forward_port,
            redirect: self.ssl_forced,
            hsts: self.hsts_enabled,
            websocket: true,
            block_exploits: true,
        }
        .render(&allowed, FilePath::new("/etc/letsencrypt/live"))
        .map(|_| ())
        .map_err(|_| StatusCode::BAD_REQUEST)
    }
}

async fn create(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Json(input): Json<Input>,
) -> Result<StatusCode, StatusCode> {
    input.validate()?;
    sqlx::query("INSERT INTO dat_nginx_vhost(company_id,domain_name,forward_host,forward_port,ssl_forced,hsts_enabled)
                 VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(t.company_id).bind(input.domain_name).bind(input.forward_host).bind(i32::from(input.forward_port))
        .bind(input.ssl_forced).bind(input.hsts_enabled).execute(&db).await.map_err(db_error)?;
    Ok(StatusCode::CREATED)
}

async fn update(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<Input>,
) -> Result<StatusCode, StatusCode> {
    input.validate()?;
    let result = sqlx::query(
        "UPDATE dat_nginx_vhost SET domain_name=$3,forward_host=$4,forward_port=$5,ssl_forced=$6,
         hsts_enabled=$7,certificate_valid_to=CASE WHEN domain_name=$3 THEN certificate_valid_to END
         WHERE company_id=$1 AND vhost_id=$2 AND is_active",
    )
    .bind(t.company_id)
    .bind(id)
    .bind(input.domain_name)
    .bind(input.forward_host)
    .bind(i32::from(input.forward_port))
    .bind(input.ssl_forced)
    .bind(input.hsts_enabled)
    .execute(&db)
    .await
    .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn renew(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    if allowed_upstreams().is_empty() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let result = sqlx::query(
        "UPDATE dat_nginx_vhost SET renew_requested_at=now()
        WHERE company_id=$1 AND vhost_id=$2 AND is_active",
    )
    .bind(t.company_id)
    .bind(id)
    .execute(&db)
    .await
    .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::ACCEPTED)
}

fn db_error(error: sqlx::Error) -> StatusCode {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        return StatusCode::CONFLICT;
    }
    tracing::error!("NP01 database operation failed");
    StatusCode::SERVICE_UNAVAILABLE
}
