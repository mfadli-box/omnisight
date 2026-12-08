use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, post, put, MethodRouter},
    Extension, Json, Router,
};

use crate::{
    application::{rbac::RbacService, AuthService},
    domain::entities::rbac::{Action, Section},
};

use super::{
    handlers::{auth, role, telemetry, user},
    logout,
    middleware::{
        audit::audit_logging_middleware,
        rbac::{require_permission, PermissionCheck},
        tenant::{tenant_middleware, TenantContext},
    },
    no_store, refresh, verify_mfa,
};

pub fn router(auth: Arc<AuthService>) -> Router {
    let logout =
        Router::new()
            .route("/logout", post(logout))
            .route_layer(middleware::from_fn_with_state(
                auth.clone(),
                tenant_middleware,
            ));
    let auth_routes = Router::new()
        .route("/login", post(auth::login))
        .route("/mfa/verify", post(verify_mfa))
        .route("/refresh", post(refresh))
        .merge(logout);
    let protected = with_protection(Router::new().route("/context", get(context)), auth.clone());

    Router::new()
        .nest("/api/v1/auth", auth_routes)
        .nest("/api/v1/protected", protected)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn rbac_router(auth: Arc<AuthService>, service: Arc<RbacService>) -> Router {
    let guarded = |method: MethodRouter<Arc<AuthService>>, section, action| {
        method.route_layer(middleware::from_fn_with_state(
            PermissionCheck {
                service: service.clone(),
                section,
                action,
            },
            require_permission,
        ))
    };
    let routes = Router::new()
        .route(
            "/api/v1/users",
            guarded(get(user::list), Section::Users, Action::View).merge(guarded(
                post(user::create),
                Section::Users,
                Action::Create,
            )),
        )
        .route(
            "/api/v1/users/options",
            guarded(get(user::options), Section::Users, Action::View),
        )
        .route(
            "/api/v1/users/{id}",
            guarded(put(user::update), Section::Users, Action::Update).merge(guarded(
                delete(user::remove),
                Section::Users,
                Action::Delete,
            )),
        )
        .route(
            "/api/v1/roles",
            guarded(get(role::list), Section::Roles, Action::View).merge(guarded(
                post(role::create),
                Section::Roles,
                Action::Create,
            )),
        )
        .route(
            "/api/v1/roles/options",
            guarded(get(role::options), Section::Roles, Action::View),
        )
        .route(
            "/api/v1/roles/{id}",
            guarded(put(role::update), Section::Roles, Action::Update).merge(guarded(
                delete(role::remove),
                Section::Roles,
                Action::Delete,
            )),
        )
        .route(
            "/api/v1/roles/{id}/permissions",
            guarded(get(role::permissions), Section::Roles, Action::View).merge(guarded(
                put(role::replace_permissions),
                Section::Roles,
                Action::Update,
            )),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub(super) fn with_protection(
    router: Router<Arc<AuthService>>,
    auth: Arc<AuthService>,
) -> Router<Arc<AuthService>> {
    router
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            audit_logging_middleware,
        ))
        .route_layer(middleware::from_fn_with_state(auth, tenant_middleware))
}

async fn context(Extension(tenant): Extension<TenantContext>) -> Json<TenantContext> {
    Json(tenant)
}

/// Telemetri memakai listener HTTPS agen yang terpisah dari API browser.
pub fn telemetry_router(receiver: telemetry::Receiver) -> Router {
    Router::new()
        .route("/api/v1/telemetry/ingest", post(telemetry::ingest))
        .route("/api/v1/agent/telemetry", post(telemetry::legacy_ingest))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(Arc::new(receiver))
}

pub fn telemetry_metrics_router(
    auth: Arc<AuthService>,
    repository: Arc<crate::infrastructure::postgres_telemetry::PgTelemetryRepository>,
) -> Router {
    Router::new()
        .route("/api/v1/telemetry/metrics", get(telemetry::metrics))
        .route_layer(middleware::from_fn_with_state(auth, tenant_middleware))
        .layer(middleware::from_fn(no_store))
        .with_state(repository)
}
