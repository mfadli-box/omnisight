use sqlx::postgres::PgPoolOptions;
use std::{collections::HashSet, env, error::Error, time::Duration};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let url = env::var("DATABASE_URL")?;
    let email = env::var("NP01_ACME_EMAIL")?;
    let allowed: HashSet<_> = env::var("NP01_ALLOWED_UPSTREAMS")?
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(String::from)
        .collect();
    if allowed.is_empty() || email.trim().is_empty() {
        return Err("NP01 requires an ACME email and approved upstreams".into());
    }
    let pool = PgPoolOptions::new().max_connections(1).connect_lazy(&url)?;
    loop {
        let delay = match osc_rest::service::nginx_generator::sync(&pool, &allowed, &email).await {
            Ok(()) => Duration::from_secs(3600),
            Err(error) => {
                eprintln!("NP01 sync failed: {error}");
                Duration::from_secs(900)
            }
        };
        tokio::time::sleep(delay).await;
    }
}
