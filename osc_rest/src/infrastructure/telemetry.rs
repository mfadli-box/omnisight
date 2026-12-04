use crate::domain::telemetry::ingest_handler::Metrics;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

/// Sampel terurut dari satu agen. Heartbeat mengunci batas replay untuk seluruh batch.
pub(crate) async fn write_batch(
    db: &PgPool,
    server: Uuid,
    rows: &[(i64, &Metrics)],
) -> sqlx::Result<bool> {
    let mut query = QueryBuilder::new(
        "WITH accepted AS (
        INSERT INTO trx_agent_heartbeat (server_id,agent_version,status,last_ping_at) VALUES (",
    );
    query.push_bind(server).push(", '2','ONLINE',to_timestamp(")
        .push_bind(rows.last().unwrap().0 as f64).push(" / 1000000))
        ON CONFLICT (server_id) DO UPDATE SET status='ONLINE',last_ping_at=excluded.last_ping_at
        WHERE trx_agent_heartbeat.last_ping_at < to_timestamp(")
        .push_bind(rows[0].0 as f64).push(" / 1000000) RETURNING server_id)
        INSERT INTO log_agent_telemetry (server_id,cpu_usage_pct,mem_used_bytes,mem_total_bytes,
        disk_used_pct,network_rx_bytes,network_tx_bytes,disk_read_bytes,disk_write_bytes,created_at)
        SELECT server_id,cpu,ram,total,disk,rx,tx,disk_read,disk_write,to_timestamp(ts / 1000000) FROM accepted CROSS JOIN (");
    query.push_values(rows, |mut row, (timestamp, m)| {
        row.push_bind(m.cpu_percent)
            .push_bind(m.ram_used_bytes)
            .push_bind(m.ram_total_bytes)
            .push_bind(m.disk_used_percent)
            .push_bind(m.network_rx_bytes)
            .push_bind(m.network_tx_bytes)
            .push_bind(m.disk_read_bytes)
            .push_bind(m.disk_write_bytes)
            .push_bind(*timestamp as f64);
    });
    query.push(") AS samples(cpu,ram,total,disk,rx,tx,disk_read,disk_write,ts)");
    Ok(query
        .build()
        .persistent(false)
        .execute(db)
        .await?
        .rows_affected()
        > 0)
}
