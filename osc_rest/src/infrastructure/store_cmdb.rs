use crate::domain::asset::store_cmdb_service::{Edc, Kind, Signage};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx = Transaction<'static, Postgres>;

pub async fn inventory(
    tx: &mut Tx,
    company: Uuid,
    user: Uuid,
    area: Option<Uuid>,
    store: Option<Uuid>,
    tid: Option<&str>,
    mid: Option<&str>,
) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar("SELECT jsonb_build_object(
        'company',jsonb_build_object('id',c.company_id,'name',c.company_name),
        'area',jsonb_build_object('id',a.area_id,'name',a.area_name),
        'store',jsonb_build_object('id',s.store_id,'name',s.store_name,'code',s.store_code),
        'edc',coalesce(e.units,'[]'), 'digisign',coalesce((
            SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM dat_store_digisign d WHERE d.store_id=s.store_id
        ),'[]'))
        FROM dat_store s JOIN dat_company c USING(company_id) JOIN dat_area a USING(company_id,area_id)
        JOIN trx_user_area g USING(company_id,area_id)
        CROSS JOIN LATERAL (SELECT jsonb_agg(to_jsonb(t) || jsonb_build_object('pos_id',p.id) ORDER BY t.id) AS units
            FROM dat_store_edc t LEFT JOIN dat_store_pos p ON p.store_id=t.store_id AND p.pos_slot=t.connect_target
            WHERE t.store_id=s.store_id AND ($5::text IS NULL OR t.tid_code=$5) AND ($6::text IS NULL OR t.mid_code=$6)
        ) e
        WHERE s.company_id=$1 AND g.user_id=$2 AND a.is_active
        AND ($3::uuid IS NULL OR s.area_id=$3) AND ($4::uuid IS NULL OR s.store_id=$4)
        AND (($5 IS NULL AND $6 IS NULL) OR e.units IS NOT NULL)
        ORDER BY a.area_name,s.store_name,s.store_id")
        .bind(company).bind(user).bind(area).bind(store).bind(tid).bind(mid).fetch_all(&mut **tx).await
}

pub async fn save_edc(tx: &mut Tx, store: Uuid, id: Option<Uuid>, e: Edc) -> sqlx::Result<Uuid> {
    sqlx::query("SELECT id FROM dat_store_pos WHERE store_id=$1 AND pos_slot=$2 FOR KEY SHARE")
        .bind(store)
        .bind(&e.connect_target)
        .fetch_one(&mut **tx)
        .await?;
    let sql = if id.is_some() {
        "UPDATE dat_store_edc SET bank_name=$2,edc_model=$3,connection_type=$4,connect_target=$5,
        mid_code=$6,tid_code=$7,is_active=$8 WHERE store_id=$1 AND id=$9 RETURNING id"
    } else {
        "INSERT INTO dat_store_edc(store_id,bank_name,edc_model,connection_type,connect_target,mid_code,tid_code,is_active,id)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id"
    };
    sqlx::query_scalar(sql)
        .bind(store)
        .bind(e.bank_name)
        .bind(e.edc_model)
        .bind(e.connection_type)
        .bind(e.connect_target)
        .bind(e.mid_code)
        .bind(e.tid_code)
        .bind(e.is_active)
        .bind(id.unwrap_or_else(Uuid::new_v4))
        .fetch_one(&mut **tx)
        .await
}

pub async fn save_signage(
    tx: &mut Tx,
    store: Uuid,
    id: Option<Uuid>,
    s: Signage,
) -> sqlx::Result<Uuid> {
    let sql = if id.is_some() {
        "UPDATE dat_store_digisign SET pc_brand=$2,pc_serial_number=$3,rental_status=$4,tv_unit_count=$5,
        tv1_brand=$6,tv1_serial_number=$7,tv2_brand=$8,tv2_serial_number=$9 WHERE store_id=$1 AND id=$10 RETURNING id"
    } else {
        "INSERT INTO dat_store_digisign(store_id,pc_brand,pc_serial_number,rental_status,tv_unit_count,
        tv1_brand,tv1_serial_number,tv2_brand,tv2_serial_number,id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id"
    };
    let first = s.displays.first();
    let second = s.displays.get(1);
    sqlx::query_scalar(sql)
        .bind(store)
        .bind(s.pc_brand)
        .bind(s.pc_serial_number)
        .bind(s.rental_status)
        .bind(s.displays.len() as i32)
        .bind(first.map(|d| &d.brand))
        .bind(first.map(|d| &d.serial_number))
        .bind(second.map(|d| &d.brand))
        .bind(second.map(|d| &d.serial_number))
        .bind(id.unwrap_or_else(Uuid::new_v4))
        .fetch_one(&mut **tx)
        .await
}

pub async fn remove(tx: &mut Tx, store: Uuid, id: Uuid, kind: Kind) -> sqlx::Result<Uuid> {
    let sql = match kind {
        Kind::Edc => "DELETE FROM dat_store_edc WHERE store_id=$1 AND id=$2 RETURNING id",
        Kind::Digisign => "DELETE FROM dat_store_digisign WHERE store_id=$1 AND id=$2 RETURNING id",
    };
    sqlx::query_scalar(sql)
        .bind(store)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
}
