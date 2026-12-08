use std::{
    env, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{MatchedPath, Request},
    http::{header, HeaderName, Method},
};
use axum_server::tls_rustls::RustlsConfig;
use osc_rest::{
    application::{
        rbac::RbacService,
        use_cases::{
            cmdb::CmdbService, ingest_telemetry::IngestTelemetryUseCase, settings::SettingsService,
        },
        AuthService,
    },
    config::{self, Config},
    infrastructure::{
        database,
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        postgres_telemetry::PgTelemetryRepository,
        repositories::{
            cmdb_repo::CmdbRepository, rbac_repo::RbacRepository, settings_repo::SettingsRepository,
        },
        security::Crypto,
    },
    presentation::{
        self,
        handlers::{health, telemetry},
        middleware::method_label,
        router::{
            cmdb_router, rbac_router, settings_router, telemetry_metrics_router, telemetry_router,
        },
    },
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::EnvFilter;

async fn probe_health() -> Result<(), Box<dyn std::error::Error>> {
    let mut address = tokio::net::lookup_host(config::http_bind()?)
        .await?
        .next()
        .ok_or_else(|| io::Error::other("no HTTP bind address available"))?;
    match address.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => address.set_ip(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(ip) if ip.is_unspecified() => address.set_ip(Ipv6Addr::LOCALHOST.into()),
        _ => {}
    }

    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()?
        .get(format!("http://{address}/healthz"))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if env::args().nth(1).as_deref() == Some("healthcheck") {
        return probe_health().await;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let Config {
        bind_address,
        database: db_config,
        jwt_secret,
        mfa_key,
        hris_allowed_hosts,
        cors_allowed_origins,
        telemetry,
        ..
    } = Config::load()?;

    let security = Arc::new(
        Crypto::new(&jwt_secret, &mfa_key).map_err(|_| io::Error::other("invalid key length"))?,
    );
    drop((jwt_secret, mfa_key));
    let pool = database::connect(&db_config).await?;
    drop(db_config);

    let repo = Arc::new(PgAuthRepository(pool.clone()));
    let auth = Arc::new(AuthService {
        users: repo.clone(),
        hris: Arc::new(HrisClientImpl::new(hris_allowed_hosts)),
        audit: repo.clone(),
        sessions: repo,
        security: security.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool.clone())),
        passwords: security,
    });
    let app = presentation::router(auth.clone())
        .merge(rbac_router(auth.clone(), rbac.clone()))
        .merge(settings_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(SettingsService {
                store: Arc::new(SettingsRepository(pool.clone())),
                hris: auth.hris.clone(),
            }),
        ))
        .merge(cmdb_router(
            auth.clone(),
            rbac,
            Arc::new(CmdbService(Arc::new(CmdbRepository(pool.clone())))),
        ))
        .merge(telemetry_metrics_router(
            auth,
            Arc::new(PgTelemetryRepository(pool.clone())),
        ))
        .merge(health::router(pool.clone()))
        .layer(
            CorsLayer::new()
                .allow_origin(cors_allowed_origins)
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    HeaderName::from_static("x-company-id"),
                ]),
        )
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request| {
                tracing::info_span!(
                    "http_request",
                    method = method_label(request.method()),
                    route = request
                        .extensions()
                        .get::<MatchedPath>()
                        .map(MatchedPath::as_str),
                )
            }),
        );

    let listener = tokio::net::TcpListener::bind(bind_address).await?;
    tracing::info!(address = %listener.local_addr()?, "REST listener ready");
    let http = async { axum::serve(listener, app).await };

    if let Some(config) = telemetry {
        let tls = RustlsConfig::from_pem_file(config.tls_cert_file, config.tls_key_file).await?;
        let app = telemetry_router(telemetry::Receiver {
            ingest: IngestTelemetryUseCase(Arc::new(PgTelemetryRepository(pool))),
            agent_id: config.agent_id,
            key: config.hmac_key,
        });
        let https = axum_server::bind_rustls(config.bind, tls).serve(app.into_make_service());
        tokio::try_join!(http, https)?;
    } else {
        http.await?;
    }
    Ok(())
}

#[cfg(test)]
mod hris_client_tests;

#[cfg(test)]
#[path = "application/use_cases/login_tests.rs"]
mod login_tests;

#[cfg(test)]
mod tenant_middleware_tests;

#[cfg(test)]
mod ingest_telemetry_tests;

#[cfg(test)]
mod rbac_tests;

#[cfg(test)]
mod cmdb_tests;

#[cfg(test)]
mod settings_tests;
