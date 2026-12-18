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
            alert::AlertService,
            audit::AuditService,
            mcp::McpService,
            nginx::{NginxController, NginxService},
            settings::SettingsService,
            siem::SiemService,
        },
        AuthService,
    },
    config::{self, Config},
    infrastructure::{
        connectors::webhook::WebhookConnector,
        database,
        hris_client::HrisClientImpl,
        mcp_client::HttpMcp,
        middleware::audit::AuditQueue,
        nginx_controller::LocalNginx,
        platform::PgPlatform,
        postgres::PgAuthRepository,
        repositories::{
            alert_repo::AlertRepository, audit_repo::AuditRepository, mcp_repo::McpRepository,
            nginx_repo::NginxRepository, pam_repo::PamRepository, rbac_repo::RbacRepository,
            settings_repo::SettingsRepository, siem_repo::SiemRepository,
        },
        security::{hmac::AgentKeys, mcp::McpCipher, Crypto},
    },
    modules::{
        cmdb::{cmdb_router, repository::CmdbRepository, service::CmdbService},
        dms::{dms_router, repository::DmsRepository, service::DmsService},
        financial::{financial_router, repository::FinancialRepository, service::FinancialService},
        monitoring::{
            ingest::IngestTelemetryUseCase, monitoring_router, repository::MonitoringRepository,
            telemetry_metrics_router, telemetry_repository::PgTelemetryRepository,
            telemetry_router_with_monitoring, Receiver,
        },
        reporting::{reporting_router, repository::ReportingRepository, service::ReportingService},
        ticketing::{repository::TicketingRepository, service::TicketingService, ticketing_router},
    },
    presentation::{
        self,
        handlers::{health, pam::PamService},
        middleware::method_label,
        router::{
            alert_router, audit_router, mcp_router, nginx_router, pam_router, rbac_router,
            settings_router, siem_router,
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
    if env::args().nth(1).as_deref() == Some("root-setup-sql") {
        return root_setup_sql().map_err(Into::into);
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
        platform_database,
        jwt_secret,
        mfa_key,
        hris_allowed_hosts,
        cors_allowed_origins,
        telemetry,
        alert_key,
        alert_approved_webhooks,
        mcp_key,
        mcp_approved_connectors,
        rustfs_storage_path,
        dms_rustfs,
        reporting_rustfs,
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
    let platform = match platform_database {
        Some(config) => Some(database::connect(&config).await?),
        None => None,
    };
    let reporting = Arc::new(ReportingService::new(
        ReportingRepository(pool.clone()),
        reporting_rustfs,
    ));
    let ticketing = Arc::new(TicketingService(TicketingRepository(pool.clone())));
    let alerts = Arc::new(AlertService::new(
        AlertRepository(pool.clone()),
        WebhookConnector::new(
            alert_key.as_ref().map(|key| key.as_slice()),
            alert_approved_webhooks,
        )
        .map_err(|_| io::Error::other("invalid alert connector configuration"))?,
    ));
    drop(alert_key);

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
        passwords: security.clone(),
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
    let monitoring_repository = Arc::new(MonitoringRepository(pool.clone()));
    let siem_config = env::var_os("SIEM_CONFIG_FILE")
        .map(|path| {
            serde_json::from_slice(&std::fs::read(path)?)
                .map_err(|_| io::Error::other("invalid SC01 configuration"))
        })
        .transpose()?;
    let (siem, mut siem_worker) = SiemService::with_storage(
        SiemRepository(pool.clone()),
        siem_config,
        reporting.archive_client(),
    )?;
    if let Ok(ids) = env::var("NAX_BLACKLIST_ARCHIVE_COMPANIES") {
        for id in ids.split(',').map(str::trim).filter(|id| !id.is_empty()) {
            let company = uuid::Uuid::parse_str(id)?;
            if !siem_worker.archive_companies.contains(&company) {
                siem_worker.archive_companies.push(company);
            }
        }
    }
    let pam_config = env::var_os("PAM_CONFIG_FILE")
        .map(|path| {
            serde_json::from_slice(&std::fs::read(path)?)
                .map_err(|_| io::Error::other("invalid PM01 configuration"))
        })
        .transpose()?;
    let mut pam = PamService::new(PamRepository(pool.clone()), pam_config)?;
    match (rustfs_storage_path, env::var_os("PAM_RECORDING_KEY_FILE")) {
        (Some(root), Some(key)) => {
            pam = pam.with_recording_storage(&root, std::path::Path::new(&key))?
        }
        (_, Some(_)) => {
            return Err(io::Error::other("PAM recording storage path is required").into())
        }
        _ => {}
    }
    let pam = Arc::new(pam);
    let platform_router = platform.map_or_else(axum::Router::new, |pool| {
        presentation::platform::router(Arc::new(PgPlatform(pool)), security, auth.hris.clone())
    });
    let telemetry = match telemetry {
        Some(config) => {
            let tls = RustlsConfig::from_pem_file(config.tls_cert_file, config.tls_key_file).await?;
            Some((config.bind, tls, Arc::new(AgentKeys(config.master_key))))
        }
        None => None,
    };
    let telemetry_keys = telemetry.as_ref().map(|(_, _, keys)| keys.clone());

    let app = presentation::router(auth.clone())
        .merge(presentation::workspace::router(auth.clone(), pool.clone()))
        .merge(platform_router)
        .merge(audit_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(AuditService(audit_repository)),
        ))
        .merge(dms_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(DmsService::new(DmsRepository(pool.clone()), dms_rustfs)),
        ))
        .merge(rbac_router(auth.clone(), rbac.clone()))
        .merge(financial_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(FinancialService(FinancialRepository(pool.clone()))),
        ))
        .merge(reporting_router(
            auth.clone(),
            rbac.clone(),
            reporting.clone(),
        ))
        .merge(ticketing_router(
            auth.clone(),
            rbac.clone(),
            ticketing.clone(),
        ))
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
        .merge(alert_router(auth.clone(), rbac.clone(), alerts.clone()))
        .merge(monitoring_router(
            auth.clone(),
            rbac.clone(),
            monitoring_repository.clone(),
        ))
        .merge(pam_router(auth.clone(), rbac.clone(), pam))
        .merge(siem_router(auth.clone(), rbac.clone(), siem.clone()))
        .merge(cmdb_router(
            auth.clone(),
            rbac.clone(),
            Arc::new(CmdbService(Arc::new(CmdbRepository(pool.clone())))),
        ))
        .merge(telemetry_metrics_router(
            auth,
            rbac,
            Arc::new(PgTelemetryRepository(pool.clone())),
            telemetry_keys,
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

    let retention_repository = monitoring_repository.clone();
    let retention = tokio::spawn(async move { retention_repository.retain_history().await });
    let alert_worker = tokio::spawn(alerts.run());
    let siem_worker = tokio::spawn(siem_worker.run(siem));
    let reporting_worker = tokio::spawn(async move { reporting.run().await });
    let ticketing_worker = tokio::spawn(async move { ticketing.run_sla_worker().await });
    let server_result = if let Some((bind, tls, keys)) = telemetry {
        let app = telemetry_router_with_monitoring(
            Receiver {
                ingest: IngestTelemetryUseCase(Arc::new(PgTelemetryRepository(pool))),
                keys,
            },
            monitoring_repository,
        );
        let https = axum_server::bind_rustls(bind, tls)
            .handle(tls_handle)
            .serve(app.into_make_service());
        tokio::try_join!(http, https).map(|_| ())
    } else {
        http.await
    };
    siem_worker.abort();
    ticketing_worker.abort();
    reporting_worker.abort();
    alert_worker.abort();
    retention.abort();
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

fn root_setup_sql() -> io::Result<()> {
    use std::io::Write;

    use aes_gcm::{
        aead::{Aead, Payload},
        Aes256Gcm, KeyInit, Nonce,
    };
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ring::rand::{SecureRandom, SystemRandom};
    use uuid::Uuid;
    use zeroize::Zeroizing;

    let args: Vec<_> = env::args_os().skip(2).collect();
    let [id, password_file, totp_file] = args.as_slice() else {
        return Err(io::Error::other(
            "root-setup-sql requires user UUID, password file and TOTP file",
        ));
    };
    let user = id
        .to_str()
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| io::Error::other("invalid root UUID"))?;
    let password = Zeroizing::new(
        std::fs::read_to_string(password_file)
            .map_err(|_| io::Error::other("cannot read root password file"))?,
    );
    let password = password.trim_end_matches(['\r', '\n']);
    let encoded = Zeroizing::new(
        std::fs::read_to_string(totp_file)
            .map_err(|_| io::Error::other("cannot read root TOTP file"))?,
    );
    let seed = Zeroizing::new(
        STANDARD
            .decode(encoded.trim())
            .map_err(|_| io::Error::other("TOTP seed requires base64"))?,
    );
    if !(12..=1024).contains(&password.len()) || seed.len() != 20 {
        return Err(io::Error::other(
            "root password requires 12 to 1024 bytes and TOTP seed requires 20 bytes",
        ));
    }
    let key = config::mfa_encryption_key()?;
    let mut nonce = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| io::Error::other("cannot generate nonce"))?;
    let ciphertext = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| io::Error::other("invalid MFA key"))?
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &seed,
                aad: user.as_bytes(),
            },
        )
        .map_err(|_| io::Error::other("cannot encrypt root TOTP seed"))?;
    let hash = osc_rest::infrastructure::security::argon2::hash_password(password.as_bytes())
        .map_err(|_| io::Error::other("cannot hash root password"))?;
    let encrypted = hex::encode([nonce.as_slice(), &ciphertext].concat());
    writeln!(
        io::stdout().lock(),
        "UPDATE public.dat_user SET local_password_hash = '{hash}', \
         mfa_secret_encrypted = decode('{encrypted}', 'hex'), mfa_last_step = -1, status = 'ACTIVE' \
         WHERE id = '{user}' AND is_platform_root;"
    )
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
#[path = "modules/monitoring/ingest_tests.rs"]
mod ingest_telemetry_tests;

#[cfg(test)]
mod rbac_tests;

#[cfg(test)]
#[path = "modules/cmdb/tests.rs"]
mod cmdb_tests;

#[cfg(test)]
#[path = "modules/dms/tests.rs"]
mod dms_tests;

#[cfg(test)]
#[path = "modules/financial/tests.rs"]
mod financial_tests;

#[cfg(test)]
mod settings_tests;

#[cfg(test)]
mod mcp_tests;

#[cfg(test)]
mod nginx_tests;

#[cfg(test)]
mod audit_tests;

#[cfg(test)]
#[path = "modules/monitoring/tests.rs"]
mod monitoring_tests;

#[cfg(test)]
mod alert_tests;

#[cfg(test)]
mod siem_tests;

#[cfg(test)]
mod pam_tests;

#[cfg(test)]
mod pam_recording_tests;

#[cfg(test)]
#[path = "modules/ticketing/tests.rs"]
mod ticketing_tests;

#[cfg(test)]
#[path = "modules/reporting/tests.rs"]
mod reporting_tests;
