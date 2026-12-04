use crate::domain::telemetry::uptime_poller::{certificate_alert, Observation};
use der::{
    asn1::{AnyRef, GeneralizedTime, UtcTime},
    Decode, Reader, SliceReader, Tag,
};
use futures_util::{stream, StreamExt};
use reqwest::{tls::TlsInfo, Client, Url};
use sqlx::{PgPool, Row};
use std::{
    collections::HashSet,
    process::Stdio,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::{lookup_host, TcpStream},
    process::Command,
    time::{self, MissedTickBehavior},
};
use uuid::Uuid;

const PERIOD: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(5);

// Rustls memverifikasi sertifikat sebelum reqwest menyediakan DER sertifikat peer.
pub(crate) fn certificate_expiry(cert: &[u8]) -> Option<Duration> {
    fn sequence(input: &[u8]) -> Option<SliceReader<'_>> {
        let value = AnyRef::from_der(input).ok()?;
        use der::Tagged;
        (value.tag() == Tag::Sequence)
            .then(|| SliceReader::new(value.value()).ok())
            .flatten()
    }
    let mut outer = sequence(cert)?;
    let mut tbs = sequence(outer.tlv_bytes().ok()?)?;
    if tbs.peek_byte() == Some(0xa0) {
        tbs.tlv_bytes().ok()?;
    }
    // serialNumber, signature, issuer, validity (RFC 5280).
    for _ in 0..3 {
        tbs.tlv_bytes().ok()?;
    }
    let mut validity = sequence(tbs.tlv_bytes().ok()?)?;
    validity.tlv_bytes().ok()?;
    let end = match validity.peek_tag().ok()? {
        Tag::UtcTime => validity.decode::<UtcTime>().ok()?.to_unix_duration(),
        Tag::GeneralizedTime => validity
            .decode::<GeneralizedTime>()
            .ok()?
            .to_unix_duration(),
        _ => return None,
    };
    Some(end)
}

fn expiry_days(cert: &[u8], now: Duration) -> Option<i32> {
    let seconds = certificate_expiry(cert)?.as_secs() as i64 - now.as_secs() as i64;
    i32::try_from(seconds.div_euclid(86400)).ok()
}

pub(crate) fn endpoint_url(protocol: &str, endpoint: &str) -> Option<Url> {
    let url = match protocol {
        "HTTP" | "HTTPS" => Url::parse(endpoint).ok()?,
        "TCP" | "ICMP" if endpoint.contains("://") => Url::parse(endpoint).ok()?,
        "TCP" => Url::parse(&format!("tcp://{endpoint}")).ok()?,
        "ICMP" => Url::parse(&format!("icmp://{endpoint}")).ok()?,
        _ => return None,
    };
    if !url.scheme().eq_ignore_ascii_case(protocol)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    if matches!(protocol, "TCP" | "ICMP") && (!url.path().is_empty() || url.query().is_some())
        || protocol == "TCP" && url.port().unwrap_or(0) == 0
        || protocol == "ICMP" && url.port().is_some()
    {
        return None;
    }
    url.host_str()?;
    Some(url)
}

fn host_name(url: &Url) -> &str {
    url.host_str().unwrap_or_default().trim_matches(['[', ']'])
}

pub(crate) fn allowed_hosts() -> HashSet<String> {
    std::env::var("UPTIME_ALLOWED_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

async fn probe(
    protocol: &str,
    endpoint: &str,
    allowed: &HashSet<String>,
    timeout: Duration,
    expected_code: i32,
) -> Option<Observation> {
    let url = endpoint_url(protocol, endpoint)?;
    let host = host_name(&url).to_ascii_lowercase();
    if !allowed.contains(&host) {
        return None;
    }
    let port = if protocol == "ICMP" {
        0
    } else {
        url.port_or_known_default()?
    };
    let addresses: Vec<_> = lookup_host((host.as_str(), port)).await.ok()?.collect();
    let first = addresses.first()?;
    let available = match protocol {
        "HTTP" | "HTTPS" => {
            let client = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .resolve_to_addrs(&host, &addresses)
                .timeout(timeout)
                .tls_info(true)
                .build()
                .ok()?;
            let response = client.get(url).send().await.ok()?;
            let status = response.status();
            let days = response
                .extensions()
                .get::<TlsInfo>()
                .and_then(TlsInfo::peer_certificate)
                .and_then(|cert| {
                    expiry_days(cert, SystemTime::now().duration_since(UNIX_EPOCH).ok()?)
                });
            return Some(Observation {
                available: (i32::from(status.as_u16()) == expected_code)
                    && (protocol != "HTTPS" || days.is_some()),
                http_status: Some(status.as_u16() as i32),
                ssl_days: days,
            });
        }
        "TCP" => TcpStream::connect(addresses.as_slice()).await.is_ok(),
        "ICMP" if url.port().is_none() => Command::new("ping")
            .args(["-n", "-c", "1", "--"])
            .arg(first.ip().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status()
            .await
            .ok()?
            .success(),
        _ => return None,
    };
    Some(Observation {
        available,
        ..Default::default()
    })
}

const DUE: &str = "FROM dat_uptime_target t LEFT JOIN trx_uptime_status s USING(target_id)
    WHERE t.is_active AND t.probe_server_id IS NULL AND t.target_type IN ('HTTP','HTTPS','TCP','ICMP_PING')
    AND (s.last_check_at IS NULL OR s.last_check_at <= now() - make_interval(secs => greatest(t.check_interval_s,1)))";

async fn check(db: &PgPool, id: Uuid, allowed: &HashSet<String>) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    // Ambil lock sebelum membaca status agar replika selalu membaca hasil commit terbaru.
    let locked: Option<Uuid> = sqlx::query_scalar(
        "SELECT target_id FROM dat_uptime_target WHERE target_id=$1 FOR UPDATE SKIP LOCKED",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if locked.is_none() {
        return Ok(());
    }
    let query = format!("SELECT t.*,(SELECT h.response_summary FROM trx_uptime_history h WHERE h.target_id=t.target_id ORDER BY h.checked_at DESC LIMIT 1) AS previous_summary {DUE} AND t.target_id=$1");
    let Some(target) = sqlx::query(&query)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let kind: &str = target.get("target_type");
    let protocol = if kind == "ICMP_PING" { "ICMP" } else { kind };
    let start = Instant::now();
    let result = time::timeout(
        TIMEOUT,
        probe(
            protocol,
            target.get("endpoint_url"),
            allowed,
            TIMEOUT,
            target.get("expected_code"),
        ),
    )
    .await;
    let timed_out = result.is_err();
    let obs = result.ok().flatten().unwrap_or_default();
    let latency = start.elapsed().as_millis().min(i32::MAX as u128) as i32;
    record(&mut tx, &target, &obs, latency, timed_out).await?;
    tx.commit().await
}

async fn record(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target: &sqlx::postgres::PgRow,
    obs: &Observation,
    latency: i32,
    timed_out: bool,
) -> Result<(), sqlx::Error> {
    let id: Uuid = target.get("target_id");
    let kind: &str = target.get("target_type");
    let warn = target.get("ssl_warn_days");
    let critical = target.get("ssl_crit_days");
    let alert = certificate_alert(obs.ssl_days, warn, critical);
    let status = if timed_out {
        "TIMEOUT"
    } else if !obs.available {
        "DOWN"
    } else {
        alert.unwrap_or("UP")
    };
    sqlx::query("INSERT INTO trx_uptime_status(target_id,is_up,latency_ms,http_status_code,ssl_days_remaining,last_check_at)
        VALUES ($1,$2,$3,$4,$5,now()) ON CONFLICT(target_id) DO UPDATE SET is_up=excluded.is_up,
        latency_ms=excluded.latency_ms,http_status_code=excluded.http_status_code,ssl_days_remaining=excluded.ssl_days_remaining,last_check_at=excluded.last_check_at")
        .bind(id).bind(obs.available).bind(latency).bind(obs.http_status).bind(obs.ssl_days).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO trx_uptime_history(target_id,is_up,latency_ms,response_summary) VALUES ($1,$2,$3,$4)")
        .bind(id).bind(obs.available).bind(latency).bind(alert.unwrap_or(status)).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO log_uptime_check(target_id,check_type,status,response_time_ms,http_status_code,ssl_days_remaining)
        VALUES ($1,$2,$3,$4,$5,$6)").bind(id).bind(kind).bind(status).bind(latency).bind(obs.http_status).bind(obs.ssl_days).execute(&mut **tx).await?;
    // Setiap probe gagal mewakili satu interval downtime. Pertahankan estimasi
    // sebelumnya jika operator mengubah interval pada hari yang sama.
    let downtime = if obs.available {
        0
    } else {
        target.get::<i32, _>("check_interval_s").clamp(1, 86400)
    };
    sqlx::query("INSERT INTO trx_uptime_summary_daily AS d (target_id,summary_date,availability_pct,avg_latency_ms,total_downtime_s)
        SELECT $1,(now() AT TIME ZONE 'UTC')::date,100*avg(is_up::integer),round(avg(latency_ms))::integer,$2
        FROM trx_uptime_history WHERE target_id=$1 AND checked_at >= (date_trunc('day',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')
        AND checked_at < ((date_trunc('day',now() AT TIME ZONE 'UTC') + interval '1 day') AT TIME ZONE 'UTC')
        ON CONFLICT(summary_date,target_id) DO UPDATE SET availability_pct=excluded.availability_pct,
        avg_latency_ms=excluded.avg_latency_ms,total_downtime_s=least(86400,d.total_downtime_s+excluded.total_downtime_s)")
        .bind(id).bind(downtime).execute(&mut **tx).await?;
    if let Some(level) = alert {
        if Some(level) != target.get::<Option<&str>, _>("previous_summary") {
            let event = serde_json::json!({"target_id":id,"severity":level,"ssl_days_remaining":obs.ssl_days});
            sqlx::query("SELECT pg_notify('mn02_ssl_expiry',$1)")
                .bind(event.to_string())
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}

pub(crate) async fn record_agent_probe(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company: Uuid,
    server: Uuid,
    result: &crate::api::agent_reports::ProbeResult,
) -> Result<bool, sqlx::Error> {
    let target = sqlx::query("SELECT t.*,
        (SELECT h.response_summary FROM trx_uptime_history h WHERE h.target_id=t.target_id
         ORDER BY h.checked_at DESC LIMIT 1) AS previous_summary
        FROM dat_uptime_target t
        WHERE t.target_id=$1 AND t.company_id=$2 AND t.probe_server_id=$3 AND t.is_active FOR UPDATE OF t")
        .bind(result.target_id).bind(company).bind(server)
        .fetch_optional(&mut **tx).await?;
    let Some(target) = target else {
        return Ok(false);
    };
    // Baca status kembali setelah memperoleh lock bila laporan tiba bersamaan.
    let stale: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM trx_uptime_status
        WHERE target_id=$1 AND last_check_at >= to_timestamp($2))",
    )
    .bind(result.target_id)
    .bind(result.checked_at_seconds())
    .fetch_one(&mut **tx)
    .await?;
    if stale {
        return Ok(false);
    }
    let obs = Observation {
        available: matches!(result.status.as_str(), "UP" | "SSL_WARN"),
        http_status: result.http_status_code,
        ssl_days: result.ssl_days_remaining,
    };
    record(
        tx,
        &target,
        &obs,
        result.latency_ms,
        result.status == "TIMEOUT",
    )
    .await?;
    Ok(true)
}

async fn poll(db: &PgPool, allowed: &HashSet<String>) -> Result<(), sqlx::Error> {
    let query = format!("SELECT t.target_id {DUE} ORDER BY s.last_check_at NULLS FIRST");
    let targets: Vec<Uuid> = sqlx::query_scalar(&query).fetch_all(db).await?;
    stream::iter(targets)
        .for_each_concurrent(4, |id| async move {
            if let Err(error) = check(db, id, allowed).await {
                tracing::error!(%id,%error,"uptime check transaction failed");
            }
        })
        .await;
    Ok(())
}

pub async fn run(db: PgPool) {
    let allowed = allowed_hosts();
    if allowed.is_empty() {
        tracing::warn!("configure UPTIME_ALLOWED_HOSTS to enable uptime polling");
        return;
    }
    let mut interval = time::interval(PERIOD);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if let Err(error) = poll(&db, &allowed).await {
            tracing::error!(%error,"uptime poll failed");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    #[test]
    fn reads_expiry_from_der() {
        let cert = include_bytes!("../../tests/fixtures/isrg-root-x1.der");
        // ISRG Root X1: notAfter 2035-06-04 11:04:38 UTC.
        let expiry = 2064567878;
        for (seconds_before, days) in [(86400, 1), (86399, 0), (-1, -1)] {
            let now = Duration::from_secs((expiry - seconds_before) as u64);
            assert_eq!(expiry_days(cert, now), Some(days));
        }
        assert_eq!(expiry_days(&cert[..40], Duration::ZERO), None);
    }

    #[tokio::test]
    async fn probes_http_and_tcp_with_no_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = axum::Router::new()
            .route(
                "/",
                axum::routing::get(|| async { axum::response::Redirect::temporary("/failed") }),
            )
            .route(
                "/failed",
                axum::routing::get(|| async { axum::http::StatusCode::SERVICE_UNAVAILABLE }),
            );
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let allowed = HashSet::from([address.ip().to_string()]);
        let endpoint = format!("http://{address}/");
        let redirect = probe("HTTP", &endpoint, &allowed, TIMEOUT, 307)
            .await
            .unwrap();
        assert!(redirect.available);
        assert_eq!(redirect.http_status, Some(307));
        let failed = probe("HTTP", &format!("{endpoint}failed"), &allowed, TIMEOUT, 307)
            .await
            .unwrap();
        assert!(!failed.available);
        assert_eq!(failed.http_status, Some(503));
        assert!(
            probe("TCP", &address.to_string(), &allowed, TIMEOUT, 307)
                .await
                .unwrap()
                .available
        );
        assert!(probe("HTTP", &endpoint, &HashSet::new(), TIMEOUT, 200)
            .await
            .is_none());
        task.abort();
    }

    #[tokio::test]
    #[ignore = "Memerlukan ping dengan izin ICMP pada loopback"]
    async fn icmp_loopback() {
        let allowed = HashSet::from(["127.0.0.1".to_owned()]);
        assert!(
            time::timeout(TIMEOUT, probe("ICMP", "127.0.0.1", &allowed, TIMEOUT, 307))
                .await
                .unwrap()
                .unwrap()
                .available
        );
    }

    #[sqlx::test(migrations = false)]
    #[ignore = "Memerlukan PostgreSQL sementara melalui DATABASE_URL"]
    async fn persists_uptime_and_signals_tls_changes(db: PgPool) -> sqlx::Result<()> {
        for migration in [
            include_str!("../../../osc_base/init/01_dat.sql"),
            include_str!("../../../osc_base/init/02_tsx.sql"),
            include_str!("../../../osc_base/init/03_log.sql"),
        ] {
            sqlx::raw_sql(migration).execute(&db).await?;
        }
        sqlx::query("ALTER TABLE dat_uptime_target ADD COLUMN probe_server_id uuid")
            .execute(&db)
            .await?;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let allowed = HashSet::from(["127.0.0.1".to_owned()]);
        let id: Uuid = sqlx::query_scalar("WITH c AS (
            INSERT INTO dat_company(company_code,company_name) VALUES ('MN','Monitor') RETURNING company_id)
            INSERT INTO dat_uptime_target(company_id,target_name,target_type,endpoint_url)
            SELECT company_id,'MN02','TCP',$1 FROM c RETURNING target_id")
            .bind(listener.local_addr().unwrap().to_string()).fetch_one(&db).await?;
        tokio::try_join!(check(&db, id, &allowed), check(&db, id, &allowed))?;
        drop(listener);
        sqlx::query("UPDATE trx_uptime_status SET last_check_at=now()-interval '2 minutes' WHERE target_id=$1")
            .bind(id).execute(&db).await?;
        check(&db, id, &allowed).await?;
        let row: (bool,i32,i32,i64) = sqlx::query_as(
            "SELECT is_up,availability_pct::int,total_downtime_s,
            (SELECT count(*) FROM trx_uptime_history WHERE target_id=$1)
            FROM trx_uptime_status JOIN trx_uptime_summary_daily USING(target_id) WHERE target_id=$1")
            .bind(id).fetch_one(&db).await?;
        assert_eq!(row, (false, 50, 60, 2));
        let mut events = sqlx::postgres::PgListener::connect_with(&db).await?;
        events.listen("mn02_ssl_expiry").await?;
        for days in [30, 29, 7] {
            let mut tx = db.begin().await?;
            let row = sqlx::query(
                "SELECT t.*, (SELECT response_summary FROM trx_uptime_history
                WHERE target_id=t.target_id ORDER BY checked_at DESC LIMIT 1) AS previous_summary
                FROM dat_uptime_target t WHERE target_id=$1",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            record(
                &mut tx,
                &row,
                &Observation {
                    available: true,
                    http_status: Some(200),
                    ssl_days: Some(days),
                },
                1,
                false,
            )
            .await?;
            tx.commit().await?;
        }
        for (days, level) in [(30, "CERT_WARNING"), (7, "CERT_CRITICAL")] {
            let event = time::timeout(TIMEOUT, events.recv()).await.unwrap()?;
            let data: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            assert_eq!(data["ssl_days_remaining"], days);
            assert_eq!(data["severity"], level);
        }
        Ok(())
    }
}
