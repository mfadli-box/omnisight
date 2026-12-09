use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, post, put, MethodRouter},
    Extension, Json, Router,
};

use crate::{
    application::{
        rbac::RbacService,
        use_cases::{
            audit::AuditService, cmdb::CmdbService, mcp::McpService, nginx::NginxService,
            settings::SettingsService,
        },
        AuthService,
    },
    domain::entities::rbac::{Action, Section},
};

use super::{
    handlers::{area, audit, auth, cmdb, company, mcp, nginx, role, telemetry, user},
    logout,
    middleware::{
        audit::{audit_logging_middleware, MetadataOnly},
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
    let guarded = |method, section, action| guard_permission(&service, method, section, action);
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

fn guard_permission(
    service: &Arc<RbacService>,
    method: MethodRouter<Arc<AuthService>>,
    section: Section,
    action: Action,
) -> MethodRouter<Arc<AuthService>> {
    method.route_layer(middleware::from_fn_with_state(
        PermissionCheck {
            service: service.clone(),
            section,
            action,
            platform_only: false,
        },
        require_permission,
    ))
}

pub fn audit_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<AuditService>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/audit-trail",
            guard_permission(&rbac, get(audit::list), Section::AuditTrail, Action::View),
        )
        .route(
            "/api/v1/audit-trail/{id}",
            guard_permission(&rbac, get(audit::detail), Section::AuditTrail, Action::View),
        )
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            tenant_middleware,
        ))
        .layer(Extension(service))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn nginx_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<NginxService>,
) -> Router {
    let section = Section::ReverseProxy;
    let guard = |method, action| guard_permission(&rbac, method, section, action);
    let global = |method: MethodRouter<Arc<AuthService>>| {
        method.route_layer(middleware::from_fn_with_state(
            PermissionCheck {
                service: rbac.clone(),
                section,
                action: Action::Update,
                platform_only: true,
            },
            require_permission,
        ))
    };
    let routes = Router::new()
        .route(
            "/api/v1/gateway/nginx/hosts",
            guard(get(nginx::list), Action::View).merge(guard(post(nginx::create), Action::Create)),
        )
        .route(
            "/api/v1/gateway/nginx/hosts/{id}",
            guard(put(nginx::update), Action::Update)
                .merge(guard(delete(nginx::delete), Action::Delete)),
        )
        .route(
            "/api/v1/gateway/nginx/hosts/{id}/ssl",
            guard(post(nginx::ssl), Action::Update),
        )
        .route(
            "/api/v1/gateway/nginx/test-config",
            global(post(nginx::test_config)),
        )
        .route("/api/v1/gateway/nginx/reload", global(post(nginx::reload)));
    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(40 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn mcp_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<McpService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Gateway, action);
    let routes = Router::new()
        .route(
            "/api/v1/gateway/mcp/tools",
            guard(get(mcp::list), Action::View).merge(guard(post(mcp::register), Action::Create)),
        )
        .route(
            "/api/v1/gateway/mcp/tools/{id}",
            guard(put(mcp::update), Action::Update),
        )
        .route(
            "/api/v1/gateway/mcp/tools/{id}/invoke",
            guard(post(mcp::invoke), Action::Update),
        )
        .route(
            "/api/v1/gateway/mcp/logs",
            guard(get(mcp::logs), Action::View),
        );
    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(8 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn settings_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<SettingsService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Settings, action);
    let elevated = |method: MethodRouter<Arc<AuthService>>, action| {
        method.route_layer(middleware::from_fn_with_state(
            PermissionCheck {
                service: rbac.clone(),
                section: Section::Settings,
                action,
                platform_only: true,
            },
            require_permission,
        ))
    };
    let routes = Router::new()
        .route(
            "/api/v1/companies",
            guard(get(company::list), Action::View)
                .merge(elevated(post(company::create), Action::Create)),
        )
        .route(
            "/api/v1/companies/{id}",
            elevated(put(company::update), Action::Update),
        )
        .route(
            "/api/v1/companies/options",
            guard(get(company::options), Action::View),
        )
        .route(
            "/api/v1/areas",
            guard(get(area::list), Action::View).merge(guard(post(area::create), Action::Create)),
        )
        .route(
            "/api/v1/areas/{id}",
            guard(put(area::update), Action::Update),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn cmdb_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<CmdbService>,
) -> Router {
    let guarded = |method, section, action| guard_permission(&rbac, method, section, action);
    let routes = Router::new()
        .route(
            "/api/v1/cmdb/stores",
            guarded(get(cmdb::list_stores), Section::Stores, Action::View).merge(guarded(
                post(cmdb::create_store),
                Section::Stores,
                Action::Create,
            )),
        )
        .route(
            "/api/v1/cmdb/stores/options",
            guarded(get(cmdb::store_options), Section::Stores, Action::View),
        )
        .route(
            "/api/v1/cmdb/stores/{code}",
            guarded(get(cmdb::store_details), Section::Stores, Action::View).merge(guarded(
                put(cmdb::update_store),
                Section::Stores,
                Action::Update,
            )),
        )
        .route(
            "/api/v1/cmdb/servers",
            guarded(get(cmdb::list_servers), Section::Servers, Action::View),
        )
        .route(
            "/api/v1/cmdb/ipam",
            guarded(get(cmdb::list_subnets), Section::Ipam, Action::View),
        );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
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
