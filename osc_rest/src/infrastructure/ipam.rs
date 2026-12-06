use super::area_scope;
use crate::domain::network::ipam_service::{Status, Subnet};
use sqlx::{PgPool, Postgres, Transaction};
use std::net::IpAddr;
use uuid::Uuid;

pub type Tx = Transaction<'static, Postgres>;

pub async fn scoped(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
    area: Option<Uuid>,
    id: Uuid,
) -> sqlx::Result<(Tx, Subnet)> {
    let mut tx = area_scope::for_user(db, user, company).await?;
    let (network, gateway): (String, String) = sqlx::query_as(
        "SELECT s.cidr_prefix::text, host(s.gateway_ip) FROM dat_ip_subnet s
         WHERE s.subnet_id=$1 AND s.company_id=$2 AND s.is_active
         AND ($3::uuid IS NULL OR s.area_id=$3)
         AND (s.area_id IS NULL OR EXISTS (SELECT FROM trx_user_area g
             JOIN dat_area a USING(company_id,area_id) WHERE g.company_id=s.company_id
             AND g.user_id=$4 AND g.area_id=s.area_id AND a.is_active))
         FOR SHARE OF s",
    )
    .bind(id)
    .bind(company)
    .bind(area)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    let parse_error = || sqlx::Error::Protocol("invalid stored subnet".into());
    Ok((
        tx,
        Subnet {
            network: network.parse().map_err(|_| parse_error())?,
            gateway: gateway.parse().map_err(|_| parse_error())?,
        },
    ))
}

pub async fn available(tx: &mut Tx, id: Uuid, subnet: &Subnet) -> sqlx::Result<Option<String>> {
    let (first, last) = subnet.bounds();
    // Kandidat pertama yang kosong selalu berada di awal rentang atau sesudah alamat terpakai.
    sqlx::query_scalar(
        "WITH bounds AS (SELECT $2::text::inet AS lo,$3::text::inet AS hi),
         used AS (SELECT ip_address AS ip FROM trx_ip_allocation,bounds WHERE subnet_id=$1
                  AND status <> 'FREE' AND ip_address BETWEEN lo AND hi
                  UNION SELECT $4::text::inet),
         candidates AS (SELECT lo AS ip FROM bounds UNION ALL
             SELECT CASE WHEN ip >= lo AND ip < hi THEN ip+1 END FROM used,bounds)
         SELECT host(c.ip) FROM candidates c WHERE c.ip IS NOT NULL
           AND NOT EXISTS (SELECT FROM used u WHERE u.ip=c.ip) ORDER BY c.ip LIMIT 1",
    )
    .bind(id)
    .bind(first.to_string())
    .bind(last.to_string())
    .bind(subnet.gateway.to_string())
    .fetch_optional(&mut **tx)
    .await
}

pub async fn allocate(
    tx: &mut Tx,
    id: Uuid,
    ip: IpAddr,
    mac: Option<&str>,
    status: Status,
    user: Uuid,
    company: Uuid,
) -> sqlx::Result<bool> {
    let ip = ip.to_string();
    let changed = sqlx::query(
        "INSERT INTO trx_ip_allocation(subnet_id,ip_address,mac_address,status)
        VALUES ($1,$2::text::inet,$3::text::macaddr,$4)
        ON CONFLICT (subnet_id,ip_address) DO UPDATE SET mac_address=excluded.mac_address,
        status=excluded.status, discovered_by=excluded.discovered_by,
        device_hostname=NULL, server_id=NULL, store_id=NULL, notes=NULL,last_ping_at=NULL
        WHERE trx_ip_allocation.status='FREE'",
    )
    .bind(id)
    .bind(&ip)
    .bind(mac)
    .bind(status.as_str())
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if changed == 0 {
        sqlx::query("INSERT INTO log_ipam_audit(company_id,subnet_id,user_id,ip_address,existing_mac,requested_mac)
            SELECT $3,subnet_id,$4,ip_address,mac_address,$5::text::macaddr FROM trx_ip_allocation
            WHERE subnet_id=$1 AND ip_address=$2::text::inet")
            .bind(id).bind(ip).bind(company).bind(user).bind(mac).execute(&mut **tx).await?;
    }
    Ok(changed == 1)
}

pub async fn list(
    tx: &mut Tx,
    id: Uuid,
    mac: Option<&str>,
    after: Option<IpAddr>,
) -> sqlx::Result<Vec<serde_json::Value>> {
    sqlx::query_scalar("SELECT jsonb_build_object('ip_address',host(ip_address),'mac_address',mac_address,
        'status',status,'device_hostname',device_hostname,'store_id',store_id,'server_id',server_id)
        FROM trx_ip_allocation WHERE subnet_id=$1 AND ($2::text IS NULL OR mac_address=$2::text::macaddr)
        AND ($3::text IS NULL OR ip_address>$3::text::inet) ORDER BY ip_address LIMIT 256")
        .bind(id).bind(mac).bind(after.map(|v|v.to_string())).fetch_all(&mut **tx).await
}

pub async fn set_status(tx: &mut Tx, id: Uuid, ip: IpAddr, status: Status) -> sqlx::Result<bool> {
    Ok(sqlx::query(
        "UPDATE trx_ip_allocation SET status=$3,
        mac_address=CASE WHEN $3='FREE' THEN NULL ELSE mac_address END
        WHERE subnet_id=$1 AND ip_address=$2::text::inet AND (status<>'FREE' OR $3='FREE')",
    )
    .bind(id)
    .bind(ip.to_string())
    .bind(status.as_str())
    .execute(&mut **tx)
    .await?
    .rows_affected()
        == 1)
}

pub(crate) async fn record_observation(
    tx: &mut Tx,
    agent: &crate::api::agent::Assignment,
    timestamp: f64,
    subnet: Uuid,
    ip: IpAddr,
    mac: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO log_ipam_audit
            (created_at,company_id,subnet_id,ip_address,existing_mac,requested_mac,event_type,source_server_id)
         SELECT to_timestamp($1),s.company_id,s.subnet_id,$2::text::inet,a.mac_address,$3::text::macaddr,
            CASE WHEN a.mac_address IS NULL THEN 'UNKNOWN_IP' ELSE 'MAC_MISMATCH' END,$4
         FROM dat_ip_subnet s
         JOIN dat_server server ON server.server_id=$4 AND server.company_id=s.company_id
                               AND server.area_id=s.area_id AND server.is_active
         LEFT JOIN trx_ip_allocation a ON a.subnet_id=s.subnet_id AND a.ip_address=$2::text::inet AND a.status<>'FREE'
         WHERE s.subnet_id=$5 AND s.company_id=$6 AND s.area_id=$7 AND s.is_active
           AND $2::text::inet <<= s.cidr_prefix AND host($2::text::inet)<>host(s.gateway_ip)
           AND (a.mac_address IS NULL OR a.mac_address<>$3::text::macaddr)
         ON CONFLICT DO NOTHING",
    )
    .bind(timestamp)
    .bind(ip.to_string())
    .bind(mac)
    .bind(agent.server_id)
    .bind(subnet)
    .bind(agent.company_id)
    .bind(agent.area_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn observations(
    tx: &mut Tx,
    id: Uuid,
    company: Uuid,
) -> sqlx::Result<Vec<serde_json::Value>> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('ip_address',host(ip_address),'mac_address',requested_mac,
                'reason',event_type,'observed_at',created_at)
         FROM log_ipam_audit
         WHERE subnet_id=$1 AND company_id=$2 AND source_server_id IS NOT NULL
         ORDER BY created_at DESC,ip_address LIMIT 50",
    )
    .bind(id)
    .bind(company)
    .fetch_all(&mut **tx)
    .await
}

pub(crate) async fn subnets(
    tx: &mut Tx,
    company: Uuid,
    area: Option<Uuid>,
    user: Uuid,
) -> sqlx::Result<Vec<serde_json::Value>> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('id',s.subnet_id,'label',s.subnet_name,'sublabel',s.cidr_prefix)
         FROM dat_ip_subnet s
         WHERE s.company_id=$1 AND s.is_active AND ($2::uuid IS NULL OR s.area_id=$2)
           AND (s.area_id IS NULL OR EXISTS (SELECT FROM trx_user_area g
               JOIN dat_area a USING(company_id,area_id) WHERE g.company_id=s.company_id
               AND g.user_id=$3 AND g.area_id=s.area_id AND a.is_active))
         ORDER BY s.subnet_name,s.subnet_id",
    )
    .bind(company)
    .bind(area)
    .bind(user)
    .fetch_all(&mut **tx)
    .await
}
