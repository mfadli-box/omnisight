use super::area_scope;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(crate) async fn for_store(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
    area: Option<Uuid>,
    store: Uuid,
) -> sqlx::Result<Option<Transaction<'static, Postgres>>> {
    let mut tx = area_scope::for_user(db, user, company).await?;
    let grant = sqlx::query(
        "SELECT 1 FROM dat_store s JOIN dat_area a USING (area_id,company_id)
        JOIN trx_user_area g USING (area_id,company_id)
        WHERE s.store_id=$1 AND s.company_id=$2 AND g.user_id=$3
        AND ($4::uuid IS NULL OR s.area_id=$4) AND a.is_active FOR SHARE OF s,g",
    )
    .bind(store)
    .bind(company)
    .bind(user)
    .bind(area)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(grant.map(|_| tx))
}

pub(crate) async fn list_stores(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
    area: Option<Uuid>,
) -> sqlx::Result<Vec<serde_json::Value>> {
    let mut tx = area_scope::for_user(db, user, company).await?;
    let stores = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', s.store_id, 'label', s.store_name, 'sublabel', s.store_code)
         FROM dat_store s JOIN dat_area a USING (area_id, company_id)
         JOIN trx_user_area g USING (area_id, company_id)
         WHERE s.company_id=$1 AND g.user_id=$2 AND ($3::uuid IS NULL OR s.area_id=$3)
           AND s.is_active AND a.is_active ORDER BY s.store_name, s.store_code",
    )
    .bind(company)
    .bind(user)
    .bind(area)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(stores)
}
