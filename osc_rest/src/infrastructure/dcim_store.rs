use crate::{
    domain::asset::dcim_service::{fits, Placement},
    infrastructure::area_scope,
};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(crate) struct Scope {
    pub user_id: Uuid,
    pub company_id: Uuid,
}

pub(crate) enum Error {
    Database(sqlx::Error),
    NotFound,
    InvalidPlacement,
}
impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Self::Database(e)
    }
}
type Result<T> = std::result::Result<T, Error>;
type Tx = Transaction<'static, Postgres>;
pub(crate) async fn list(db: &PgPool, t: &Scope) -> Result<Vec<Value>> {
    let mut tx = area_scope::for_user(db, t.user_id, t.company_id).await?;
    let racks = sqlx::query_scalar(
        "SELECT to_jsonb(r) FROM dat_rack_frame r JOIN dat_datacenter d USING(datacenter_id)
        WHERE d.company_id=$1 ORDER BY r.rack_name,r.rack_id",
    )
    .bind(t.company_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(racks)
}

async fn rack(db: &PgPool, t: &Scope, id: Uuid) -> Result<(Tx, i32, i32, i32)> {
    let mut tx = area_scope::for_user(db, t.user_id, t.company_id).await?;
    let (height, power, weight) = sqlx::query_as(
        "SELECT total_u_units,max_power_watts,max_weight_kg
        FROM dat_rack_frame JOIN dat_datacenter USING(datacenter_id)
        WHERE rack_id=$1 AND company_id=$2 FOR SHARE",
    )
    .bind(id)
    .bind(t.company_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::NotFound)?;
    Ok((tx, height, power, weight))
}

pub(crate) async fn map(db: &PgPool, t: &Scope, id: Uuid) -> Result<Value> {
    let (mut tx, height, power, weight) = rack(db, t, id).await?;
    let view = sqlx::query_scalar("WITH placements AS (
        SELECT p.asset_id,a.asset_name,p.start_u_position,p.u_height,p.power_draw_watts,p.weight_kg
        FROM trx_rack_unit_assignment p JOIN dat_asset a USING(asset_id) WHERE p.rack_id=$1 AND a.company_id=$2
    ), totals AS (
        SELECT COALESCE(sum(power_draw_watts),0) AS watts, COALESCE(sum(weight_kg),0) AS kg,
        count(*)-count(power_draw_watts) AS unknown_watts, count(*)-count(weight_kg) AS unknown_kg FROM placements
    ) SELECT jsonb_build_object('rack_id',$1,'total_power_watts',watts,'total_weight_kg',kg,
        'missing_power_count',unknown_watts,'missing_weight_count',unknown_kg,
        'max_power_watts',$4::int,'max_weight_kg',$5::int,'power_over_capacity',watts>$4,'weight_over_capacity',kg>$5,
        'slots',(SELECT coalesce(jsonb_agg(jsonb_build_object('unit',u,'placement',to_jsonb(p)) ORDER BY u DESC),'[]')
        FROM generate_series(1,$3::int) u LEFT JOIN placements p ON u BETWEEN p.start_u_position AND p.start_u_position+p.u_height-1))
        FROM totals")
        .bind(id).bind(t.company_id).bind(height.min(42)).bind(power).bind(weight).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(view)
}

pub(crate) async fn save(
    db: &PgPool,
    t: &Scope,
    id: Uuid,
    asset: Uuid,
    p: Placement,
    creating: bool,
) -> Result<()> {
    let (mut tx, height, _, _) = rack(db, t, id).await?;
    if !fits(p.start_u_position, p.u_height, height)
        || p.power_draw_watts < 0
        || !p.weight_kg.is_finite()
        || p.weight_kg < 0.0
    {
        return Err(Error::InvalidPlacement);
    }
    sqlx::query("SELECT 1 FROM dat_asset WHERE asset_id=$1 AND company_id=$2 FOR SHARE")
        .bind(asset)
        .bind(t.company_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
    let sql = if creating {
        "INSERT INTO trx_rack_unit_assignment (rack_id,asset_id,start_u_position,u_height,power_draw_watts,weight_kg)
        VALUES ($1,$2,$3,$4,$5,$6::float8)"
    } else {
        "UPDATE trx_rack_unit_assignment SET start_u_position=$3,u_height=$4,power_draw_watts=$5,weight_kg=$6::float8
        WHERE rack_id=$1 AND asset_id=$2"
    };
    let changed = sqlx::query(sql)
        .bind(id)
        .bind(asset)
        .bind(p.start_u_position)
        .bind(p.u_height)
        .bind(p.power_draw_watts)
        .bind(p.weight_kg)
        .execute(&mut *tx)
        .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    Ok(tx.commit().await?)
}

pub(crate) async fn remove(db: &PgPool, t: &Scope, id: Uuid, asset: Uuid) -> Result<()> {
    let (mut tx, _, _, _) = rack(db, t, id).await?;
    let changed = sqlx::query(
        "DELETE FROM trx_rack_unit_assignment p USING dat_asset a
        WHERE p.asset_id=a.asset_id AND p.rack_id=$1 AND p.asset_id=$2 AND a.company_id=$3",
    )
    .bind(id)
    .bind(asset)
    .bind(t.company_id)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    tx.commit().await?;
    Ok(())
}
