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

use super::{
    handlers,
    service::{DmsService, MAX_FILE_BYTES},
};

pub fn dms_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<DmsService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Documents, action);
    let routes = Router::new()
        .route(
            "/api/v1/dms/documents",
            guard(get(handlers::list), Action::View)
                .merge(guard(post(handlers::create), Action::Create)),
        )
        .route(
            "/api/v1/dms/documents/{id}/versions",
            guard(
                post(handlers::upload).layer(DefaultBodyLimit::max(MAX_FILE_BYTES + 64 * 1024)),
                Action::Update,
            ),
        )
        .route(
            "/api/v1/dms/documents/{id}/approve",
            guard(post(handlers::approve), Action::Update),
        )
        .route(
            "/api/v1/dms/documents/{id}/download",
            guard(get(handlers::download), Action::View),
        )
        .route(
            "/api/v1/dms/documents/{id}/history",
            guard(get(handlers::history), Action::View),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
