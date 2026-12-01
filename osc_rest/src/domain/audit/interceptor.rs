//! Pindahkan snapshot yang sudah commit secara atomik. Beberapa replika dapat berbagi antrean.
use sqlx::PgPool;
use std::time::Duration;

pub async fn drain(db: &PgPool) -> sqlx::Result<u64> {
    Ok(sqlx::query(
        "WITH batch AS (
            SELECT id FROM public.trx_audit_queue ORDER BY created_at,id LIMIT 128
            FOR UPDATE SKIP LOCKED
        ), events AS (
            DELETE FROM public.trx_audit_queue q USING batch WHERE q.id=batch.id RETURNING q.*
        ) INSERT INTO public.trx_audit_trail
          (id,action,resource_name,resource_id,old_values,new_values,created_at)
          SELECT id,action,resource_name,resource_id,old_values,new_values,created_at FROM events",
    )
    .execute(db)
    .await?
    .rows_affected())
}

pub async fn run(db: PgPool) {
    loop {
        let delay = match drain(&db).await {
            Ok(128) => continue,
            Ok(_) => Duration::from_millis(250),
            Err(error) => {
                eprintln!(
                    "CM03: gagal memproses antrean audit ({})",
                    error
                        .as_database_error()
                        .and_then(|e| e.code())
                        .unwrap_or_default()
                );
                Duration::from_secs(5)
            }
        };
        tokio::time::sleep(delay).await;
    }
}
