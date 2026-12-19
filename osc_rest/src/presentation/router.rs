use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post, put, MethodRouter},
    Extension, Json, Router,
};

use crate::{
    application::{
        rbac::RbacService,
        use_cases::{
            alert::AlertService,
            audit::AuditService,
            mcp::McpService,
            nginx::NginxService,
            settings::SettingsService,
            siem::SiemService,
        },
        AuthService,
    },
    domain::entities::rbac::{Action, Section},
};

use super::{
    handlers::{
        alert, area, audit, auth, company, mcp, nginx, pam,
        pam_recording, role, siem, user,
    },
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
            "/api/v1/users/{id}/area-access",
            guarded(get(user::area_access), Section::AreaAccess, Action::View).merge(guarded(
                patch(user::change_area_access),
                Section::AreaAccess,
                Action::Update,
            )),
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

pub(crate) fn guard_permission(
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

pub(crate) fn with_protection(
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

pub fn alert_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<AlertService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Alerting, action);
    let routes = Router::new()
        .route(
            "/api/v1/monitoring/alert-rules/{id}/activation",
            guard(put(alert::set_active), Action::Update).layer(Extension(crate::application::use_cases::alert::AlertResource::Rule)),
        )
        .route(
            "/api/v1/monitoring/notification-channels/{id}/activation",
            guard(put(alert::set_active), Action::Update).layer(Extension(crate::application::use_cases::alert::AlertResource::Channel)),
        )
        .route(
            "/api/v1/monitoring/alert-options",
            guard(get(alert::options), Action::View).layer(Extension(rbac.clone())),
        )
        .route(
            "/api/v1/monitoring/alert-rules",
            guard(get(alert::rules), Action::View)
                .merge(guard(post(alert::create_rule), Action::Create)),
        )
        .route(
            "/api/v1/monitoring/incidents",
            guard(get(alert::incidents), Action::View),
        )
        .route(
            "/api/v1/monitoring/incidents/{id}/acknowledge",
            guard(post(alert::acknowledge), Action::Update),
        )
        .route(
            "/api/v1/monitoring/notification-channels",
            guard(get(alert::channels), Action::View)
                .merge(guard(post(alert::create_channel), Action::Create)),
        );
    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(12 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn pam_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<pam::PamService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Pam, action);
    let state = pam::PamState {
        service,
        auth: auth.clone(),
        rbac: rbac.clone(),
    };
    let terminate = post(pam_recording::terminate).route_layer(middleware::from_fn_with_state(
        PermissionCheck {
            service: rbac.clone(),
            section: Section::Pam,
            action: Action::Delete,
            platform_only: true,
        },
        require_permission,
    ));
    let routes = Router::new()
        .route(
            "/api/v1/pam/assets",
            guard(get(pam::assets), Action::View).merge(guard(post(pam::create), Action::Create)),
        )
        .route(
            "/api/v1/pam/sessions/start",
            guard(post(pam::start), Action::Create),
        )
        .route(
            "/api/v1/pam/sessions/{id}",
            guard(delete(pam::end), Action::Delete),
        )
        .route(
            "/api/v1/pam/sessions/{id}/recording",
            guard(get(pam_recording::playback), Action::View),
        )
        .route(
            "/api/v1/pam/sessions/{id}/commands",
            guard(get(pam_recording::commands), Action::View),
        )
        .route("/api/v1/pam/sessions/{id}/terminate", terminate);
    let websocket = with_protection(
        Router::new().route(
            "/api/v1/pam/sessions/{id}/ws",
            guard(get(pam::websocket), Action::View),
        ),
        auth.clone(),
    )
    .route_layer(middleware::from_fn_with_state(
        state.clone(),
        pam::ticket_auth,
    ));
    with_protection(routes, auth.clone())
        .merge(websocket)
        .layer(Extension(state))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(8 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}

pub fn siem_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<SiemService>,
) -> Router {
    let guard = |method, action| guard_permission(&rbac, method, Section::Siem, action);
    let routes = Router::new()
        .route(
            "/api/v1/siem/blacklist-archives",
            guard(get(siem::archives), Action::View),
        )
        .route(
            "/api/v1/siem/blacklist-archives/{id}/download",
            guard(get(siem::download_archive), Action::Export),
        )
        .route(
            "/api/v1/siem/blacklist-archives/{id}",
            guard(delete(siem::delete_archive), Action::Delete),
        )
        .route(
            "/api/v1/siem/events",
            guard(get(siem::events), Action::View),
        )
        .route(
            "/api/v1/siem/summary",
            guard(get(siem::summary), Action::View),
        )
        .route(
            "/api/v1/siem/banned-ips",
            guard(get(siem::bans), Action::View).merge(guard(post(siem::ban), Action::Create)),
        )
        .route(
            "/api/v1/siem/banned-ips/{ip}",
            guard(delete(siem::unban), Action::Delete),
        );
    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(4 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
