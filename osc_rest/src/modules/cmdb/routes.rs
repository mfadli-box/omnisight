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

use super::{handlers, service::CmdbService};

pub fn cmdb_router(
    auth: Arc<AuthService>,
    rbac: Arc<RbacService>,
    service: Arc<CmdbService>,
) -> Router {
    let guarded = |method, section, action| guard_permission(&rbac, method, section, action);
    let routes =
        Router::new()
            .route(
                "/api/v1/cmdb/stores",
                guarded(get(handlers::list_stores), Section::Stores, Action::View).merge(guarded(
                    post(handlers::create_store),
                    Section::Stores,
                    Action::Create,
                )),
            )
            .route(
                "/api/v1/cmdb/stores/options",
                guarded(get(handlers::store_options), Section::Stores, Action::View),
            )
            .route(
                "/api/v1/cmdb/stores/{code}",
                guarded(get(handlers::store_details), Section::Stores, Action::View).merge(
                    guarded(put(handlers::update_store), Section::Stores, Action::Update),
                ),
            )
            .route(
                "/api/v1/cmdb/servers",
                guarded(get(handlers::list_servers), Section::Servers, Action::View),
            )
            .route(
                "/api/v1/cmdb/ipam",
                guarded(get(handlers::list_subnets), Section::Ipam, Action::View),
            );

    with_protection(routes, auth.clone())
        .layer(Extension(service))
        .layer(Extension(MetadataOnly))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(auth)
}
