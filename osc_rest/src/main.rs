use std::{env, io, sync::Arc};

use base64::{engine::general_purpose::STANDARD, Engine};
use osc_rest::{
    application::AuthService,
    infrastructure::{hris::HrisClientImpl, postgres::PgAuthRepository, security::Crypto},
    presentation,
};
use sqlx::postgres::PgPoolOptions;
use zeroize::Zeroizing;

fn key(name: &str) -> Result<Zeroizing<Vec<u8>>, io::Error> {
    let value = Zeroizing::new(
        env::var(name).map_err(|_| io::Error::other(format!("{name} is required")))?,
    );
    STANDARD
        .decode(value.as_bytes())
        .map(Zeroizing::new)
        .map_err(|_| io::Error::other(format!("{name} must be base64")))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let signing = key("JWT_SIGNING_KEY")?;
    let mfa = key("MFA_ENCRYPTION_KEY")?;
    let security =
        Crypto::new(&signing, &mfa).map_err(|_| io::Error::other("invalid key length"))?;
    let url = Zeroizing::new(
        env::var("DATABASE_URL").map_err(|_| io::Error::other("DATABASE_URL is required"))?,
    );
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&url)
        .await
        .map_err(|_| io::Error::other("database connection failed"))?;
    let repo = Arc::new(PgAuthRepository(pool));
    let hosts = env::var("HRIS_ALLOWED_HOSTS").unwrap_or_default();
    let hris = HrisClientImpl::new(
        hosts
            .split(',')
            .map(str::trim)
            .filter(|host| !host.is_empty())
            .map(str::to_ascii_lowercase),
    );
    let app = presentation::router(Arc::new(AuthService {
        users: repo.clone(),
        hris: Arc::new(hris),
        audit: repo.clone(),
        sessions: repo,
        security: Arc::new(security),
    }));
    let address = env::var("REST_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(address).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
