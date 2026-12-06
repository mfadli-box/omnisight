use osc_rest::{
    api::{auth, tenant},
    middleware::audit,
};
use sqlx::postgres::PgPoolOptions;
use std::{env, error::Error, net::SocketAddr};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let pool = PgPoolOptions::new().connect_lazy(&env::var("DATABASE_URL")?)?;
    let jwt = env::var("JWT_SECRET")?;
    let hosts = env::var("HRIS_ALLOWED_HOSTS").unwrap_or_default();
    let store_key = env::var("AM01_ENCRYPTION_KEY")
        .ok()
        .filter(|key| !key.is_empty())
        .or_else(|| env::var("STORE_ACCOUNT_ENCRYPTION_KEY").ok())
        .filter(|key| !key.is_empty());
    let siem_key = env::var("SIEM_ENCRYPTION_KEY")
        .ok()
        .filter(|key| !key.is_empty());
    let app = auth::router(pool.clone(), &jwt, &hosts)?
        .merge(tenant::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::audit_trail::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::agent::metrics_router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::assets::router(
            pool.clone(),
            &jwt,
            store_key.as_deref(),
        )?)
        .merge(osc_rest::api::dcim::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::store_cmdb::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::uptime::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::ipam::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::vhosts::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::siem::router(
            pool.clone(),
            &jwt,
            siem_key.as_deref(),
        )?)
        .merge(osc_rest::api::threats::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::pam::router(
            pool.clone(),
            &jwt,
            env::var("PAM_ENCRYPTION_KEY")
                .ok()
                .filter(|key| !key.is_empty())
                .as_deref(),
        )?)
        .merge(osc_rest::api::agent::router(
            pool.clone(),
            &env::var("AGENT_HEARTBEAT_SECRETS").unwrap_or_default(),
        )?)
        .merge(osc_rest::api::containers::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::stacks::router(pool.clone(), &jwt)?)
        .merge(osc_rest::api::work_log::router(pool.clone(), &jwt)?)
        .layer(axum::middleware::from_fn_with_state(
            audit::AuditState::new(pool.clone(), &jwt)?,
            audit::intercept,
        ))
        .layer(axum::middleware::from_fn_with_state(
            pool.clone(),
            osc_rest::middleware::waf::inspect,
        ));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    let rotation_pool = match env::var("CM03_ROTATION_DATABASE_URL") {
        Ok(url) => PgPoolOptions::new().max_connections(1).connect_lazy(&url)?,
        Err(_) => pool.clone(),
    };
    let server = env::var("CM03_SERVER_ID")
        .ok()
        .map(|s| s.parse())
        .transpose()?;
    osc_rest::service::directus_queue::start(pool.clone())?;
    tokio::spawn(osc_rest::service::uptime_checker::run(pool.clone()));
    tokio::spawn(osc_rest::domain::audit::interceptor::run(pool));
    tokio::spawn(osc_rest::service::log_rotator::run(rotation_pool, server));
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
