use crate::{
    domain::network::ipam_service::{Status, Subnet},
    infrastructure::ipam::{self, Tx},
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    middleware,
    routing::{get, patch, post},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::net::IpAddr;
use uuid::Uuid;

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = |action| {
        RbacState::new(db.clone(), jwt, "NP02", action)
            .map(|p| middleware::from_fn_with_state(p, authorize))
    };
    Ok(Router::new()
        .route(
            "/api/v1/np/ipam/subnets",
            get(subnets).layer(policy(Action::Read)?),
        )
        .route(
            "/api/v1/np/ipam/subnets/{id}/available",
            get(available).layer(policy(Action::Read)?),
        )
        .route(
            "/api/v1/np/ipam/subnets/{id}/allocations",
            get(list)
                .layer(policy(Action::Read)?)
                .merge(post(allocate).layer(policy(Action::Create)?)),
        )
        .route(
            "/api/v1/np/ipam/subnets/{id}/allocations/{ip}",
            patch(set_status).layer(policy(Action::Update)?),
        )
        .route(
            "/api/v1/np/ipam/subnets/{id}/observations",
            get(observations).layer(policy(Action::Read)?),
        )
        .with_state(db))
}

fn error(err: sqlx::Error) -> StatusCode {
    if matches!(err, sqlx::Error::RowNotFound) {
        return StatusCode::NOT_FOUND;
    }
    if err.as_database_error().and_then(|e| e.code()).as_deref() == Some("22P02") {
        return StatusCode::UNPROCESSABLE_ENTITY;
    }
    StatusCode::SERVICE_UNAVAILABLE
}

async fn scope(db: &PgPool, t: &TenantContext, id: Uuid) -> Result<(Tx, Subnet), StatusCode> {
    ipam::scoped(db, t.user_id, t.company_id, t.area_id, id)
        .await
        .map_err(error)
}

async fn subnets(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let mut tx = crate::infrastructure::area_scope::for_user(&db, t.user_id, t.company_id)
        .await
        .map_err(error)?;
    Ok(Json(
        ipam::subnets(&mut tx, t.company_id, t.area_id, t.user_id)
            .await
            .map_err(error)?,
    ))
}

async fn available(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, StatusCode> {
    let (mut tx, subnet) = scope(&db, &t, id).await?;
    let ip = ipam::available(&mut tx, id, &subnet).await.map_err(error)?;
    let (first, last) = subnet.bounds();
    Ok(Json(
        json!({"cidr_prefix":subnet.network.to_string(),"gateway_ip":subnet.gateway,
        "first_host":first,"last_host":last,"available_ip":ip}),
    ))
}

async fn observations(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let (mut tx, _) = scope(&db, &t, id).await?;
    Ok(Json(
        ipam::observations(&mut tx, id, t.company_id)
            .await
            .map_err(error)?,
    ))
}

#[derive(Deserialize)]
struct Search {
    mac_address: Option<String>,
    after: Option<IpAddr>,
}

async fn list(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Query(q): Query<Search>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let (mut tx, _) = scope(&db, &t, id).await?;
    Ok(Json(
        ipam::list(&mut tx, id, q.mac_address.as_deref(), q.after)
            .await
            .map_err(error)?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Allocation {
    ip_address: IpAddr,
    mac_address: Option<String>,
    status: Option<Status>,
}

async fn allocate(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Json(body): Json<Allocation>,
) -> Result<StatusCode, StatusCode> {
    let (mut tx, subnet) = scope(&db, &t, id).await?;
    let status = body.status.unwrap_or(Status::Allocated);
    if !subnet.usable(body.ip_address) || status == Status::Free {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let created = ipam::allocate(
        &mut tx,
        id,
        body.ip_address,
        body.mac_address.as_deref(),
        status,
        t.user_id,
        t.company_id,
    )
    .await
    .map_err(error)?;
    tx.commit().await.map_err(error)?;
    Ok(if created {
        StatusCode::CREATED
    } else {
        StatusCode::CONFLICT
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusChange {
    status: Status,
}

async fn set_status(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((id, ip)): Path<(Uuid, IpAddr)>,
    Json(body): Json<StatusChange>,
) -> Result<StatusCode, StatusCode> {
    let (mut tx, subnet) = scope(&db, &t, id).await?;
    if body.status != Status::Free && !subnet.usable(ip) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let changed = ipam::set_status(&mut tx, id, ip, body.status)
        .await
        .map_err(error)?;
    if !changed {
        return Err(StatusCode::NOT_FOUND);
    }
    tx.commit().await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}
