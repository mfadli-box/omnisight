use crate::{
    domain::asset::dcim_service::Placement,
    infrastructure::dcim_store::{self, Error, Scope},
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    middleware,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

type Result<T> = std::result::Result<T, StatusCode>;

pub fn router(db: PgPool, jwt: &str) -> std::result::Result<Router, &'static str> {
    let policy = |action| {
        RbacState::new(db.clone(), jwt, "AM02", action)
            .map(|p| middleware::from_fn_with_state(p, authorize))
    };
    Ok(Router::new()
        .route(
            "/api/v1/am/dcim-sensors",
            get(sensors).layer(policy(Action::Read)?),
        )
        .route("/api/v1/am/racks", get(list).layer(policy(Action::Read)?))
        .route(
            "/api/v1/am/racks/{rack_id}",
            get(map).layer(policy(Action::Read)?),
        )
        .route(
            "/api/v1/am/racks/{rack_id}/placements",
            post(create).layer(policy(Action::Create)?),
        )
        .route(
            "/api/v1/am/racks/{rack_id}/placements/{asset_id}",
            put(update)
                .layer(policy(Action::Update)?)
                .merge(delete(remove).layer(policy(Action::Delete)?)),
        )
        .with_state(db))
}

fn status(error: Error) -> StatusCode {
    match error {
        Error::NotFound => StatusCode::NOT_FOUND,
        Error::InvalidPlacement => StatusCode::UNPROCESSABLE_ENTITY,
        Error::Database(e) => match e.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("23P01" | "23505") => StatusCode::CONFLICT,
            Some("23514" | "22003") => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        },
    }
}

fn scope(t: TenantContext) -> Scope {
    Scope {
        user_id: t.user_id,
        company_id: t.company_id,
    }
}

async fn sensors(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>> {
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('host',s.server_hostname,'measured_at',m.measured_at,
                                   'cpu_temperature_c',m.cpu_temperature_c,'fan_rpm',m.fan_rpm,'power_watts',m.power_watts,
                                   'overheated_at',m.overheated_at,'overheat_temperature_c',m.overheat_temperature_c)
         FROM trx_dcim_sensor m JOIN dat_server s USING(server_id)
         WHERE s.company_id=$1 AND s.is_active AND ($2::uuid IS NULL OR s.area_id=$2)
         ORDER BY s.server_hostname,s.server_id",
    ).bind(t.company_id).bind(t.area_id).fetch_all(&db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows))
}

async fn list(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>> {
    dcim_store::list(&db, &scope(t))
        .await
        .map(Json)
        .map_err(status)
}
async fn map(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    dcim_store::map(&db, &scope(t), id)
        .await
        .map(Json)
        .map_err(status)
}
#[derive(Deserialize)]
struct NewPlacement {
    asset_id: Uuid,
    #[serde(flatten)]
    placement: Placement,
}

async fn create(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Json(p): Json<NewPlacement>,
) -> Result<(StatusCode, Json<Value>)> {
    dcim_store::save(&db, &scope(t), id, p.asset_id, p.placement, true)
        .await
        .map_err(status)?;
    Ok((StatusCode::CREATED, Json(json!({"asset_id":p.asset_id}))))
}
async fn update(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((id, asset)): Path<(Uuid, Uuid)>,
    Json(p): Json<Placement>,
) -> Result<StatusCode> {
    dcim_store::save(&db, &scope(t), id, asset, p, false)
        .await
        .map_err(status)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn remove(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((id, asset)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode> {
    dcim_store::remove(&db, &scope(t), id, asset)
        .await
        .map_err(status)?;
    Ok(StatusCode::NO_CONTENT)
}
