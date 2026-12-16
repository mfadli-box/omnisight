use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
    Extension, Router,
};

use crate::{
    application::{rbac::RbacService, AuthService},
    domain::entities::rbac::{Action, Section},
    presentation::{
        middleware::audit::MetadataOnly,
        no_store,
        router::{guard_permission, with_protection},
    },
};

use super::{handlers, service::ReportingService};

pub fn reporting_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<ReportingService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Reporting, action);
    let routes = Router::new()
        .route(
            "/api/v1/reports/templates",
            guard(get(handlers::templates), Action::View),
        )
        .route(
            "/api/v1/reports/generate",
            guard(post(handlers::generate), Action::Create),
        )
        .route(
            "/api/v1/reports/jobs",
            guard(get(handlers::jobs), Action::View),
        )
        .route(
            "/api/v1/reports/jobs/{id}",
            guard(get(handlers::job), Action::View),
        )
        .route(
            "/api/v1/reports/jobs/{id}/download",
            guard(get(handlers::download), Action::Export),
        )
        .route(
            "/api/v1/reports/summaries/daily",
            guard(get(handlers::daily), Action::View),
        )
        .route(
            "/api/v1/reports/summaries/monthly",
            guard(get(handlers::monthly), Action::View),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
