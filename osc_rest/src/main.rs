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
            audit::AuditService,
            cmdb::CmdbService,
            ingest_telemetry::IngestTelemetryUseCase,
            mcp::McpService,
            nginx::{NginxController, NginxService},
            settings::SettingsService,
        },
        AuthService,
    },
    config::{self, Config},
    infrastructure::{
        database,
        hris_client::HrisClientImpl,
        mcp_client::HttpMcp,
        middleware::audit::AuditQueue,
        nginx_controller::LocalNginx,
        postgres::PgAuthRepository,
        postgres_telemetry::PgTelemetryRepository,
        repositories::{
            audit_repo::AuditRepository, cmdb_repo::CmdbRepository, mcp_repo::McpRepository,
            nginx_repo::NginxRepository, rbac_repo::RbacRepository,
            settings_repo::SettingsRepository,
        },
        security::{mcp::McpCipher, Crypto},
    },
    presentation::{
        self,
        handlers::{health, telemetry},
        middleware::method_label,
        router::{
            audit_router, cmdb_router, mcp_router, nginx_router, rbac_router, settings_router,
            telemetry_metrics_router, telemetry_router,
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

fn load_nginx() -> io::Result<Option<LocalNginx>> {
    let Some(path) = env::var_os("NGINX_MANAGER_CONFIG_FILE") else {
        return Ok(None);
    };
    let data = std::fs::read(path)?;
    let config = serde_json::from_slice(&data)
        .map_err(|_| io::Error::other("invalid NM01 configuration"))?;
    LocalNginx::new(config)
        .map(Some)
        .map_err(|_| io::Error::other("invalid NM01 configuration"))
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
    let nginx = load_nginx()?;
    if env::args().nth(1).as_deref() == Some("nginx-renew") {
        return nginx
            .ok_or_else(|| io::Error::other("NM01 configuration is required"))?
            .renew()
            .await
            .map_err(|error| io::Error::other(format!("NM01 renewal failed: {error:?}")).into());
    }

    let Config {
        bind_address,
        database: db_config,
        jwt_secret,
        mfa_key,
        hris_allowed_hosts,
        cors_allowed_origins,
        telemetry,
        mcp_key,
        mcp_approved_connectors,
        ..
    } = Config::load()?;

    let security = Arc::new(
        Crypto::new(&jwt_secret, &mfa_key).map_err(|_| io::Error::other("invalid key length"))?,
    );
    drop((jwt_secret, mfa_key));
    let secrets = McpCipher::new(mcp_key.as_ref().map(|key| key.as_slice()))
        .map_err(|_| io::Error::other("invalid MCP key"))?;
    drop(mcp_key);
    let transport = HttpMcp::new(mcp_approved_connectors)
        .map_err(|_| io::Error::other("invalid MCP approved connector"))?;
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
    let audit_repository = Arc::new(AuditRepository(pool.clone()));
    let trusted_proxies = env::var("AUDIT_TRUSTED_PROXY_IPS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
        .map(|ip| ip.parse::<IpAddr>().map(|ip| ip.to_canonical()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| io::Error::other("invalid AUDIT_TRUSTED_PROXY_IPS"))?;
    let (audit_queue, mut audit_worker) =
        AuditQueue::start(audit_repository.clone(), trusted_proxies);
    let app = presentation::router(auth.clone())
        .merge(audit_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(AuditService(audit_repository)),
        ))
        .merge(rbac_router(auth.clone(), rbac.clone()))
        .merge(nginx_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(NginxService {
                store: Box::new(NginxRepository(pool.clone())),
                controller: nginx
                    .map(|controller| Box::new(controller) as Box<dyn NginxController>),
            }),
        ))
        .merge(mcp_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(McpService {
                store: Arc::new(McpRepository(pool.clone())),
                secrets: Arc::new(secrets),
                transport: Arc::new(transport),
            }),
        ))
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
        .merge(health::router(pool.clone()));
    let app = audit_queue
        .layer(app)
        .layer(
            CorsLayer::new()
                .allow_origin(cors_allowed_origins)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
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
    let tls_handle = axum_server::Handle::new();
    let shutdown_handle = tls_handle.clone();
    let shutdown = async move {
        shutdown_signal().await;
        shutdown_handle.graceful_shutdown(Some(Duration::from_secs(5)));
    };
    let http = async {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown)
        .await
    };

    let server_result = if let Some(config) = telemetry {
        let tls = RustlsConfig::from_pem_file(config.tls_cert_file, config.tls_key_file).await?;
        let app = telemetry_router(telemetry::Receiver {
            ingest: IngestTelemetryUseCase(Arc::new(PgTelemetryRepository(pool))),
            agent_id: config.agent_id,
            key: config.hmac_key,
        });
        let https = axum_server::bind_rustls(config.bind, tls)
            .handle(tls_handle)
            .serve(app.into_make_service());
        tokio::try_join!(http, https).map(|_| ())
    } else {
        http.await
    };
    match tokio::time::timeout(Duration::from_secs(5), &mut audit_worker).await {
        Ok(Ok(())) => {}
        Ok(Err(_)) => tracing::error!("audit worker terminated unexpectedly"),
        Err(_) => {
            tracing::error!("audit worker drain timed out");
            audit_worker.abort();
        }
    }
    server_result?;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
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

#[cfg(test)]
mod mcp_tests;

#[cfg(test)]
mod nginx_tests;

#[cfg(test)]
mod audit_tests;
