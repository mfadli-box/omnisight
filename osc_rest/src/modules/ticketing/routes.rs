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
        middleware::audit::MetadataOnly,
        no_store,
        router::{guard_permission, with_protection},
    },
};

use super::{handlers, service::TicketingService};

pub fn ticketing_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<TicketingService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Ticketing, action);
    let routes = Router::new()
        .route(
            "/api/v1/tickets",
            guard(get(handlers::list), Action::View)
                .merge(guard(post(handlers::create), Action::Create)),
        )
        .route(
            "/api/v1/tickets/{id}/status",
            guard(put(handlers::update_status), Action::Update),
        )
        .route(
            "/api/v1/tickets/{id}/comments",
            guard(post(handlers::add_comment), Action::Create),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(rbac))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
