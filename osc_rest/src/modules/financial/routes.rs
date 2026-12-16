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

use super::{handlers, service::FinancialService};

pub fn financial_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<FinancialService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Financial, action);
    let routes = Router::new()
        .route(
            "/api/v1/financial/costs",
            guard(get(handlers::costs), Action::View),
        )
        .route(
            "/api/v1/financial/expenses",
            guard(post(handlers::create_expense), Action::Create),
        )
        .route(
            "/api/v1/financial/digisign-rentals",
            guard(get(handlers::rentals), Action::View)
                .merge(guard(post(handlers::create_rental), Action::Create)),
        )
        .route(
            "/api/v1/financial/summary",
            guard(get(handlers::summary), Action::View),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
