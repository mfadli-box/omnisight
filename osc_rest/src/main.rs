use std::{env, fs, io, sync::Arc, time::Duration};

use axum::{http::StatusCode, routing::get};
use axum_server::tls_rustls::RustlsConfig;
use base64::{engine::general_purpose::STANDARD, Engine};
use osc_rest::{
    application::AuthService,
    infrastructure::{hris::HrisClientImpl, postgres::PgAuthRepository, security::Crypto},
    presentation::{self, telemetry},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use zeroize::Zeroizing;

fn required(name: &str) -> io::Result<String> {
    env::var(name).map_err(|_| io::Error::other(format!("{name} is required")))
}

fn secret_file(name: &str) -> io::Result<Zeroizing<String>> {
    fs::read_to_string(required(name)?)
        .map(Zeroizing::new)
        .map_err(|_| io::Error::other(format!("cannot read {name}")))
}

fn key(name: &str) -> io::Result<Zeroizing<Vec<u8>>> {
    let file_name = format!("{name}_FILE");
    let value = if env::var_os(&file_name).is_some() {
        secret_file(&file_name)?
    } else {
        Zeroizing::new(required(name)?)
    };
    STANDARD
        .decode(value.trim())
        .map(Zeroizing::new)
        .map_err(|_| io::Error::other(format!("{name} must be base64")))
}

async fn database() -> io::Result<sqlx::PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5));
    let result = if env::var_os("DB_PASSWORD_FILE").is_some() {
        let password = secret_file("DB_PASSWORD_FILE")?;
        pool.connect_with(
            PgConnectOptions::new()
                .host(&required("DB_HOST")?)
                .username("omnisight_user")
                .database("omnisight_db")
                .password(password.trim_end_matches(['\r', '\n'])),
        )
        .await
    } else {
        let url = Zeroizing::new(required("DATABASE_URL")?);
        pool.connect(&url).await
    };
    result.map_err(|_| io::Error::other("database connection failed"))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if env::args().nth(1).as_deref() == Some("healthcheck") {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()?
            .get("http://127.0.0.1:8080/healthz")
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let signing = key("JWT_SIGNING_KEY")?;
    let mfa = key("MFA_ENCRYPTION_KEY")?;
    let security =
        Crypto::new(&signing, &mfa).map_err(|_| io::Error::other("invalid key length"))?;
    let pool = database().await?;
    let repo = Arc::new(PgAuthRepository(pool.clone()));
    let hosts = env::var("HRIS_ALLOWED_HOSTS").unwrap_or_default();
    let hris = HrisClientImpl::new(
        hosts
            .split(',')
            .map(str::trim)
            .filter(|host| !host.is_empty())
            .map(str::to_ascii_lowercase),
    );
    let health_pool = pool.clone();
    let app = presentation::router(Arc::new(AuthService {
        users: repo.clone(),
        hris: Arc::new(hris),
        audit: repo.clone(),
        sessions: repo,
        security: Arc::new(security),
    }))
    .route(
        "/healthz",
        get(move || async move {
            if matches!(
                tokio::time::timeout(
                    Duration::from_secs(2),
                    sqlx::query("SELECT id FROM public.trx_auth_session LIMIT 0")
                        .execute(&health_pool),
                )
                .await,
                Ok(Ok(_))
            ) {
                StatusCode::OK
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            }
        }),
    );

    let address = env::var("REST_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(address).await?;
    let http = async { axum::serve(listener, app).await };
    if let Ok(tls_bind) = env::var("TELEMETRY_BIND") {
        let tls = RustlsConfig::from_pem_file(
            required("TELEMETRY_TLS_CERT_FILE")?,
            required("TELEMETRY_TLS_KEY_FILE")?,
        )
        .await?;
        let agent_id = required("TELEMETRY_AGENT_ID")?;
        let secret = secret_file("TELEMETRY_HMAC_KEY_FILE")?;
        let key = Zeroizing::new(secret.trim().as_bytes().to_vec());
        if !(32..=4096).contains(&key.len()) {
            return Err(io::Error::other("invalid telemetry key length").into());
        }
        let app = telemetry::router(telemetry::Receiver {
            pool,
            agent_id,
            key,
        });
        let https = axum_server::bind_rustls(tls_bind.parse::<std::net::SocketAddr>()?, tls)
            .serve(app.into_make_service());
        tokio::try_join!(http, https)?;
    } else {
        http.await?;
    }
    Ok(())
}
