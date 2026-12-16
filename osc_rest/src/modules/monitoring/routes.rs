use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post, put},
    Extension, Router,
};

use crate::{
    application::{rbac::RbacService, AuthService},
    domain::entities::rbac::{Action, Section},
    presentation::{
        middleware::{audit::MetadataOnly, tenant::tenant_middleware},
        no_store,
        router::{guard_permission, with_protection},
    },
};

use super::{
    handlers, repository::MonitoringRepository, telemetry_handlers,
    telemetry_repository::PgTelemetryRepository,
};

pub fn monitoring_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    repository: Arc<MonitoringRepository>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Monitoring, action);
    let routes = Router::new()
        .route(
            "/api/v1/monitoring/monitors",
            guard(get(handlers::list), Action::View)
                .merge(guard(post(handlers::create), Action::Create)),
        )
        .route(
            "/api/v1/monitoring/monitors/{id}",
            guard(put(handlers::update), Action::Update),
        )
        .route(
            "/api/v1/monitoring/monitors/{id}/metrics",
            guard(get(handlers::metrics), Action::View),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(repository))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(8 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

fn telemetry_routes() -> Router<Arc<telemetry_handlers::Receiver>> {
    Router::new()
        .route("/api/v1/telemetry/ingest", post(telemetry_handlers::ingest))
        .route(
            "/api/v1/agent/telemetry",
            post(telemetry_handlers::legacy_ingest),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

/// Telemetri memakai listener HTTPS agen yang terpisah dari API browser.
pub fn telemetry_router(receiver: telemetry_handlers::Receiver) -> Router {
    telemetry_routes().with_state(Arc::new(receiver))
}

pub fn telemetry_router_with_monitoring(
    receiver: telemetry_handlers::Receiver,
    repository: Arc<MonitoringRepository>,
) -> Router {
    let monitoring = Router::new()
        .route(
            "/api/v1/monitoring/telemetry/targets",
            post(handlers::targets).layer(DefaultBodyLimit::max(600 * 1024)),
        )
        .route(
            "/api/v1/monitoring/telemetry/ingest",
            post(handlers::ingest).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .layer(Extension(repository))
        .layer(middleware::from_fn(no_store));
    telemetry_routes()
        .merge(monitoring)
        .with_state(Arc::new(receiver))
}

pub fn telemetry_metrics_router(
    auth: Arc<AuthService>,
    repository: Arc<PgTelemetryRepository>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/telemetry/metrics",
            get(telemetry_handlers::metrics),
        )
        .route_layer(middleware::from_fn_with_state(auth, tenant_middleware))
        .layer(middleware::from_fn(no_store))
        .with_state(repository)
}
