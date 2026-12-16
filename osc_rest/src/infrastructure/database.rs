use std::{io, time::Duration};

use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    ConnectOptions, PgPool,
};

use crate::config::DatabaseConfig;

pub async fn connect(config: &DatabaseConfig) -> io::Result<PgPool> {
    let options: PgConnectOptions = match config {
        DatabaseConfig::Url(url) => url
            .trim()
            .parse()
            .map_err(|_| io::Error::other("invalid DATABASE_URL"))?,
        DatabaseConfig::Compose { host, password } => PgConnectOptions::new()
            .host(host)
            .username("omnisight_user")
            .database("omnisight")
            .password(password.trim_end_matches(['\r', '\n'])),
        DatabaseConfig::Platform { host, password } => PgConnectOptions::new()
            .host(host)
            .username("omnisight_platform")
            .database("omnisight")
            .password(password.trim_end_matches(['\r', '\n'])),
    };

    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .test_before_acquire(true)
        .connect_with(options.disable_statement_logging())
        .await
        .map_err(|_| io::Error::other("database connection failed"))
}

pub enum DatabaseHealth {
    Ready,
    SchemaUnavailable,
    Unavailable,
}

pub async fn heartbeat(pool: &PgPool) -> DatabaseHealth {
    let result = tokio::time::timeout(Duration::from_secs(2), async {
        let mut connection = pool.acquire().await?;
        // Pastikan role runtime dapat melihat tabel sesi yang dibutuhkan REST.
        sqlx::query("SELECT id FROM public.trx_auth_session LIMIT 0")
            .execute(&mut *connection)
            .await
    })
    .await;

    match result {
        Ok(Ok(_)) => DatabaseHealth::Ready,
        Ok(Err(sqlx::Error::Database(error)))
            if matches!(error.code().as_deref(), Some("42P01" | "42501" | "42703")) =>
        {
            DatabaseHealth::SchemaUnavailable
        }
        _ => DatabaseHealth::Unavailable,
    }
}
