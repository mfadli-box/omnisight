use osc_rest::domain::network::nginx_manager::allowed_upstreams;
use sqlx::postgres::PgPoolOptions;
use std::{
    env,
    error::Error,
    time::{Duration, Instant},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let url = env::var("DATABASE_URL")?;
    let email = env::var("NP01_ACME_EMAIL")?;
    let allowed = allowed_upstreams();
    if allowed.is_empty() || email.trim().is_empty() {
        return Err("NP01 requires an ACME email and approved upstreams".into());
    }
    let pool = PgPoolOptions::new().max_connections(1).connect_lazy(&url)?;
    let mut revision = None;
    let mut last_sync = None;
    loop {
        let current = sqlx::query_as::<_, (i64, Option<f64>)>(
            "SELECT count(*),extract(epoch FROM max(updated_at))::float8 FROM dat_nginx_vhost WHERE is_active"
        ).fetch_one(&pool).await;
        match current {
            Ok(current)
                if revision != Some(current)
                    || last_sync.is_none_or(|last: Instant| {
                        last.elapsed() >= Duration::from_secs(3600)
                    }) =>
            {
                match osc_rest::service::nginx_generator::sync(&pool, &allowed, &email).await {
                    Ok(()) => {
                        revision = Some(current);
                        last_sync = Some(Instant::now());
                    }
                    Err(error) => {
                        eprintln!("NP01 sync failed: {error}");
                        tokio::time::sleep(Duration::from_secs(900)).await;
                    }
                }
            }
            Err(_) => eprintln!("NP01 database unavailable"),
            _ => {}
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}
