use crate::{
    domain::{asset::hardware_service::book_value, pam::vault::VaultKey},
    infrastructure::asset_store,
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{Path, State},
    http::{header::CACHE_CONTROL, StatusCode},
    middleware,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use std::{net::IpAddr, sync::Arc};
use uuid::Uuid;

#[derive(Clone)]
struct AssetState {
    db: PgPool,
    key: Option<Arc<VaultKey>>,
}
type Tx = Transaction<'static, Postgres>;
type Result<T> = std::result::Result<T, StatusCode>;

const INVENTORY: &str = "/api/v1/am/stores/{store_id}/hardware";
const ITEM: &str = "/api/v1/am/stores/{store_id}/hardware/{kind}/{id}";
const ACCOUNTS: &str = "/api/v1/am/stores/{store_id}/accounts";

pub fn router(
    db: PgPool,
    jwt: &str,
    key: Option<&str>,
) -> std::result::Result<Router, &'static str> {
    let policy = |action| {
        RbacState::new(db.clone(), jwt, "AM01", action)
            .map(|policy| middleware::from_fn_with_state(policy, authorize))
    };
    let read = Router::new()
        .route("/api/v1/am/stores", get(stores))
        .route(INVENTORY, get(inventory))
        .route(ACCOUNTS, get(accounts))
        .route_layer(policy(Action::Read)?);
    let create = Router::new()
        .route(INVENTORY, post(create_hardware))
        .route(ACCOUNTS, post(create_account))
        .route_layer(policy(Action::Create)?);
    Ok(read
        .merge(create)
        .route(
            ITEM,
            put(update_hardware)
                .layer(policy(Action::Update)?)
                .merge(delete(remove_hardware).layer(policy(Action::Delete)?)),
        )
        .route(
            "/api/v1/am/stores/{store_id}/accounts/{id}/reveal",
            post(reveal).layer(policy(Action::Execute)?),
        )
        .with_state(AssetState {
            db,
            key: key.map(VaultKey::from_base64).transpose()?.map(Arc::new),
        }))
}

fn db_error(err: sqlx::Error) -> StatusCode {
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("23505") => StatusCode::CONFLICT,
        Some("22001" | "23514") => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn scoped(db: &PgPool, tenant: TenantContext, store: Uuid) -> Result<Tx> {
    asset_store::for_store(db, tenant.user_id, tenant.company_id, tenant.area_id, store)
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)
}

async fn stores(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Value>>> {
    asset_store::list_stores(&s.db, t.user_id, t.company_id, t.area_id)
        .await
        .map(Json)
        .map_err(db_error)
}

async fn inventory(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path(store): Path<Uuid>,
) -> Result<Json<Value>> {
    let company = t.company_id;
    let mut tx = scoped(&s.db, t, store).await?;
    let pos: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM dat_store_pos p WHERE store_id=$1 ORDER BY pos_slot,id",
    )
    .bind(store)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;
    let telephony: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM dat_store_telephony p WHERE store_id=$1 ORDER BY id",
    )
    .bind(store)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;
    let rows = sqlx::query_as::<_, (Value, i64, i32, i32, i32)>(
        "SELECT to_jsonb(a) || jsonb_build_object('category_name',c.category_name),
        (purchase_cost*100)::bigint,(salvage_percent*100)::int,CURRENT_DATE-purchase_date,
        (purchase_date + make_interval(years => useful_life_years))::date-purchase_date
        FROM dat_asset a JOIN dat_asset_category c USING(category_id)
        WHERE a.company_id=$2 AND EXISTS (SELECT 1 FROM trx_asset_assignment x
        WHERE x.asset_id=a.asset_id AND x.assigned_to_store=$1 AND x.assigned_date<=CURRENT_DATE
        AND (x.returned_date IS NULL OR x.returned_date>CURRENT_DATE)) ORDER BY a.asset_tag",
    )
    .bind(store)
    .bind(company)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;
    let mut assets = Vec::with_capacity(rows.len());
    for (mut asset, cost, salvage, elapsed, life) in rows {
        let cents =
            book_value(cost, salvage, elapsed, life).ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        asset["book_value"] = json!(cents as f64 / 100.0);
        assets.push(asset);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(
        json!({"pos":pos,"telephony":telephony,"assets":assets}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Pos,
    Telephony,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Hardware {
    Pos {
        pos_slot: String,
        pc_model: String,
        ram_capacity: String,
        printer_model: String,
        #[serde(default = "active")]
        is_active: bool,
    },
    Telephony {
        ip_address: IpAddr,
        phone_type: String,
        phone_number: String,
        phone_imei: Option<String>,
        #[serde(default = "active")]
        is_active: bool,
    },
}
fn active() -> bool {
    true
}

fn field(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains('\0')
}

async fn save(tx: &mut Tx, store: Uuid, id: Option<Uuid>, data: Hardware) -> Result<Uuid> {
    let row = match data {
        Hardware::Pos {
            pos_slot,
            pc_model,
            ram_capacity,
            printer_model,
            is_active,
        } => {
            if !field(&pos_slot, 20)
                || !field(&pc_model, 100)
                || !field(&ram_capacity, 20)
                || !field(&printer_model, 100)
            {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            let query = if id.is_some() {
                "UPDATE dat_store_pos SET pos_slot=$2,pc_model=$3,ram_capacity=$4,printer_model=$5,is_active=$6 WHERE store_id=$1 AND id=$7 RETURNING id"
            } else {
                "INSERT INTO dat_store_pos(store_id,pos_slot,pc_model,ram_capacity,printer_model,is_active,id) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id"
            };
            sqlx::query_scalar(query)
                .bind(store)
                .bind(pos_slot)
                .bind(pc_model)
                .bind(ram_capacity)
                .bind(printer_model)
                .bind(is_active)
                .bind(id.unwrap_or_else(Uuid::new_v4))
                .fetch_optional(&mut **tx)
                .await
        }
        Hardware::Telephony {
            ip_address,
            phone_type,
            phone_number,
            phone_imei,
            is_active,
        } => {
            if !field(&phone_type, 50)
                || !field(&phone_number, 30)
                || phone_imei.as_ref().is_some_and(|v| !field(v, 35))
            {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            let query = if id.is_some() {
                "UPDATE dat_store_telephony SET ip_address=$2::text::inet,phone_type=$3,phone_number=$4,phone_imei=$5,is_active=$6 WHERE store_id=$1 AND id=$7 RETURNING id"
            } else {
                "INSERT INTO dat_store_telephony(store_id,ip_address,phone_type,phone_number,phone_imei,is_active,id) VALUES ($1,$2::text::inet,$3,$4,$5,$6,$7) RETURNING id"
            };
            sqlx::query_scalar(query)
                .bind(store)
                .bind(ip_address.to_string())
                .bind(phone_type)
                .bind(phone_number)
                .bind(phone_imei)
                .bind(is_active)
                .bind(id.unwrap_or_else(Uuid::new_v4))
                .fetch_optional(&mut **tx)
                .await
        }
    };
    row.map_err(db_error)?.ok_or(StatusCode::NOT_FOUND)
}

async fn create_hardware(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path(store): Path<Uuid>,
    Json(data): Json<Hardware>,
) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = scoped(&s.db, t, store).await?;
    let id = save(&mut tx, store, None, data).await?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}

async fn update_hardware(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path((store, kind, id)): Path<(Uuid, Kind, Uuid)>,
    Json(data): Json<Hardware>,
) -> Result<StatusCode> {
    if !matches!(
        (&kind, &data),
        (Kind::Pos, Hardware::Pos { .. }) | (Kind::Telephony, Hardware::Telephony { .. })
    ) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let mut tx = scoped(&s.db, t, store).await?;
    save(&mut tx, store, Some(id), data).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_hardware(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path((store, kind, id)): Path<(Uuid, Kind, Uuid)>,
) -> Result<StatusCode> {
    let mut tx = scoped(&s.db, t, store).await?;
    let query = match kind {
        Kind::Pos => "DELETE FROM dat_store_pos WHERE store_id=$1 AND id=$2",
        Kind::Telephony => "DELETE FROM dat_store_telephony WHERE store_id=$1 AND id=$2",
    };
    if sqlx::query(query)
        .bind(store)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected()
        == 0
    {
        return Err(StatusCode::NOT_FOUND);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    account_type: String,
    username: String,
    password: String,
}

async fn create_account(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path(store): Path<Uuid>,
    Json(a): Json<Account>,
) -> Result<(StatusCode, Json<Value>)> {
    if !field(&a.account_type, 50)
        || !field(&a.username, 100)
        || a.password.is_empty()
        || a.password.len() > 4096
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let company = t.company_id;
    let mut tx = scoped(&s.db, t, store).await?;
    let id = Uuid::new_v4();
    let key = s.key.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let envelope = key
        .seal(&a.password, &format!("am01/{company}/{store}/{id}"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query("INSERT INTO dat_store_account(id,store_id,account_type,username,encrypted_password) VALUES ($1,$2,$3,$4,$5)")
        .bind(id).bind(store).bind(a.account_type).bind(a.username).bind(envelope).execute(&mut *tx).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}

async fn accounts(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path(store): Path<Uuid>,
) -> Result<Json<Vec<Value>>> {
    let mut tx = scoped(&s.db, t, store).await?;
    let rows = sqlx::query_scalar("SELECT jsonb_build_object('id',id,'account_type',account_type,'username',username) FROM dat_store_account WHERE store_id=$1 ORDER BY account_type,username,id")
        .bind(store).fetch_all(&mut *tx).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(rows))
}

async fn reveal(
    State(s): State<AssetState>,
    Extension(t): Extension<TenantContext>,
    Path((store, id)): Path<(Uuid, Uuid)>,
) -> Result<impl axum::response::IntoResponse> {
    let company = t.company_id;
    let mut tx = scoped(&s.db, t, store).await?;
    let envelope: String = sqlx::query_scalar("SELECT encrypted_password FROM dat_store_account WHERE store_id=$1 AND id=$2 AND encrypted_password IS NOT NULL")
        .bind(store).bind(id).fetch_optional(&mut *tx).await.map_err(db_error)?.ok_or(StatusCode::NOT_FOUND)?;
    let key = s.key.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let bytes = key
        .open(&envelope, &format!("am01/{company}/{store}/{id}"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let password = String::from_utf8(bytes).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().await.map_err(db_error)?;
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(json!({"password":password})),
    ))
}
