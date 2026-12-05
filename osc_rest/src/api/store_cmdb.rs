use crate::{
    domain::asset::store_cmdb_service::{Edc, Kind, Signage},
    infrastructure::{area_scope, asset_store, store_cmdb},
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    middleware,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

type Result<T> = std::result::Result<T, StatusCode>;
type Tx = Transaction<'static, Postgres>;

pub fn router(db: PgPool, jwt: &str) -> std::result::Result<Router, &'static str> {
    let policy = |action| {
        RbacState::new(db.clone(), jwt, "AM03", action)
            .map(|p| middleware::from_fn_with_state(p, authorize))
    };
    Ok(Router::new()
        .route(
            "/api/v1/am/store-assets",
            get(list).layer(policy(Action::Read)?),
        )
        .route(
            "/api/v1/am/stores/{store_id}/equipment/{kind}",
            post(create).layer(policy(Action::Create)?),
        )
        .route(
            "/api/v1/am/stores/{store_id}/equipment/{kind}/{id}",
            put(update)
                .layer(policy(Action::Update)?)
                .merge(delete(remove).layer(policy(Action::Delete)?)),
        )
        .with_state(db))
}

fn status(err: sqlx::Error) -> StatusCode {
    if matches!(err, sqlx::Error::RowNotFound) {
        return StatusCode::NOT_FOUND;
    }
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("23503" | "23505") => StatusCode::CONFLICT,
        Some("23514" | "22001") => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[derive(Deserialize)]
struct Search {
    store_id: Option<Uuid>,
    tid: Option<String>,
    mid: Option<String>,
}

async fn list(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Query(q): Query<Search>,
) -> Result<Json<Vec<Value>>> {
    let mut tx = area_scope::for_user(&db, t.user_id, t.company_id)
        .await
        .map_err(status)?;
    let rows = store_cmdb::inventory(
        &mut tx,
        t.company_id,
        t.user_id,
        t.area_id,
        q.store_id,
        q.tid.as_deref(),
        q.mid.as_deref(),
    )
    .await
    .map_err(status)?;
    tx.commit().await.map_err(status)?;
    Ok(Json(rows))
}

async fn scoped(db: &PgPool, t: TenantContext, store: Uuid) -> Result<Tx> {
    asset_store::for_store(db, t.user_id, t.company_id, t.area_id, store)
        .await
        .map_err(status)?
        .ok_or(StatusCode::NOT_FOUND)
}

async fn save(
    db: &PgPool,
    t: TenantContext,
    store: Uuid,
    kind: Kind,
    id: Option<Uuid>,
    body: Value,
) -> Result<Uuid> {
    let mut tx = scoped(db, t, store).await?;
    let id = match kind {
        Kind::Edc => {
            let e: Edc =
                serde_json::from_value(body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
            if !e.valid() {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            store_cmdb::save_edc(&mut tx, store, id, e).await
        }
        Kind::Digisign => {
            let s: Signage =
                serde_json::from_value(body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
            if !s.valid() {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            store_cmdb::save_signage(&mut tx, store, id, s).await
        }
    }
    .map_err(status)?;
    tx.commit().await.map_err(status)?;
    Ok(id)
}

async fn create(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((store, kind)): Path<(Uuid, Kind)>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let id = save(&db, t, store, kind, None, body).await?;
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}
async fn update(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((store, kind, id)): Path<(Uuid, Kind, Uuid)>,
    Json(body): Json<Value>,
) -> Result<StatusCode> {
    save(&db, t, store, kind, Some(id), body).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn remove(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((store, kind, id)): Path<(Uuid, Kind, Uuid)>,
) -> Result<StatusCode> {
    let mut tx = scoped(&db, t, store).await?;
    store_cmdb::remove(&mut tx, store, id, kind)
        .await
        .map_err(status)?;
    tx.commit().await.map_err(status)?;
    Ok(StatusCode::NO_CONTENT)
}
