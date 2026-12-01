use futures_util::TryStreamExt;
use sqlx::{PgPool, Postgres, Transaction};
use std::{
    env,
    error::Error,
    time::{Duration, SystemTime},
};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

type Failure = Box<dyn Error + Send + Sync>;
type Tx<'a> = Transaction<'a, Postgres>;

fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

async fn archive(tx: &mut Tx<'_>, child: &str, bucket: &str) -> Result<(), Failure> {
    if bucket.is_empty()
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        || bucket == "."
        || bucket == ".."
    {
        return Err("invalid archive bucket".into());
    }
    let mut url = reqwest::Url::parse(&env::var("RUSTFS_ENDPOINT")?)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("invalid archive endpoint".into());
    }
    let temp = tempfile::NamedTempFile::new()?;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    // COPY biner mempertahankan tipe kolom PostgreSQL tanpa memuat partisi ke RAM.
    let query = format!("COPY public.\"{child}\" TO STDOUT (FORMAT BINARY)");
    let mut stream = tx.copy_out_raw(&query).await?;
    while let Some(chunk) = stream.try_next().await? {
        file.write_all(&chunk).await?;
        digest.update(&chunk);
    }
    file.flush().await?;
    let hash = data_encoding::HEXLOWER.encode(digest.finish().as_ref());
    url.path_segments_mut()
        .map_err(|_| "invalid endpoint")?
        .pop_if_empty()
        .push(bucket)
        .push(child)
        .push(&format!("{hash}.pgcopy"));
    let access = env::var("RUSTFS_ACCESS_KEY")?;
    let secret = env::var("RUSTFS_SECRET_KEY")?;
    let region = env::var("RUSTFS_REGION").unwrap_or_else(|_| "us-east-1".into());
    let utc: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
    let date = utc.format("%Y%m%d").to_string();
    let timestamp = utc.format("%Y%m%dT%H%M%SZ").to_string();
    let host = url.authority();
    let headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!("PUT\n{}\n\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{timestamp}\n\n{headers}\n{hash}", url.path());
    let digest = ring::digest::digest(&ring::digest::SHA256, canonical.as_bytes());
    let scope = format!("{date}/{region}/s3/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
        data_encoding::HEXLOWER.encode(digest.as_ref())
    );
    let mut signing_key =
        ring::hmac::Key::new(ring::hmac::HMAC_SHA256, format!("AWS4{secret}").as_bytes());
    for component in [&*date, &*region, "s3", "aws4_request"] {
        let tag = ring::hmac::sign(&signing_key, component.as_bytes());
        signing_key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, tag.as_ref());
    }
    let signature = ring::hmac::sign(&signing_key, to_sign.as_bytes());
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={headers}, Signature={}",
        data_encoding::HEXLOWER.encode(signature.as_ref())
    );
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(600))
        .build()?;
    let put = client
        .put(url)
        .header("x-amz-date", timestamp)
        .header("x-amz-content-sha256", hash)
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header(
            reqwest::header::CONTENT_LENGTH,
            file.metadata().await?.len(),
        );
    let body = tokio::fs::File::from_std(temp.reopen()?);
    if put.body(body).send().await?.status() != reqwest::StatusCode::OK {
        return Err("RustFS did not confirm PUT".into());
    }
    Ok(())
}

// Gunakan batas aktual dari katalog. Nama partisi hanya dipakai sebagai identifier.
const EXPIRED: &str = r"
    SELECT c.relname::text FROM pg_catalog.pg_inherits i
    JOIN pg_class c ON c.oid=i.inhrelid
    CROSS JOIN LATERAL regexp_match(pg_get_expr(c.relpartbound,c.oid),
        '^FOR VALUES FROM \(''([^'']+)''\) TO \(''([^'']+)''\)$') bounds
    WHERE i.inhparent=to_regclass(format('public.%I',$1::text))
      AND c.relnamespace='public'::regnamespace AND c.relkind='r'
      AND bounds[1]::timestamptz=date_trunc('month',bounds[1]::timestamptz)
      AND bounds[2]::timestamptz=bounds[1]::timestamptz+interval '1 month'
      AND bounds[2]::timestamptz < now()-make_interval(days=>greatest(90,$2))
    ORDER BY c.relname";

async fn rotate(
    tx: &mut Tx<'_>,
    parent: &str,
    retention: i32,
    action: &str,
    bucket: Option<&str>,
) -> Result<u64, Failure> {
    if !identifier(parent) || !(parent.starts_with("log_") || parent == "trx_audit_trail") {
        return Err("unsupported target".into());
    }
    if !matches!(action, "DROP_PARTITION" | "TRUNCATE" | "ARCHIVE_TO_RUSTFS") {
        return Err("unsupported rotation action".into());
    }
    // Mencegah perubahan struktur induk selama pemeriksaan katalog dan rotasi.
    sqlx::query(&format!(
        "LOCK TABLE ONLY public.\"{parent}\" IN SHARE UPDATE EXCLUSIVE MODE"
    ))
    .execute(&mut **tx)
    .await?;
    let ranges: Vec<(String,String,String)> = sqlx::query_as(
        "SELECT to_char(m,'YYYY\"m\"MM'),m::text,(m+interval '1 month')::text FROM generate_series(date_trunc('month',now()),date_trunc('month',now())+interval '1 month',interval '1 month') m")
        .fetch_all(&mut **tx).await?;
    for (month, start, end) in ranges {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid WHERE i.inhparent=to_regclass(format('public.%I',$1::text)) AND pg_get_expr(c.relpartbound,c.oid)=format('FOR VALUES FROM (%L) TO (%L)',$2::text,$3::text))").bind(parent).bind(&start).bind(&end).fetch_one(&mut **tx).await?;
        if !exists {
            let name = format!("{parent}_y{month}");
            if !identifier(&name) {
                return Err("partition name exceeds PostgreSQL limit".into());
            }
            let part: (String, Option<String>) = sqlx::query_as(
                "SELECT a.attname::text, d.relname::text
                 FROM pg_partitioned_table p JOIN pg_attribute a
                   ON a.attrelid=p.partrelid AND a.attnum=p.partattrs[0]
                 LEFT JOIN pg_class d ON d.oid=p.partdefid AND d.relnamespace='public'::regnamespace
                 WHERE p.partrelid=to_regclass(format('public.%I',$1::text))
                   AND p.partstrat='r' AND p.partnatts=1 AND a.atttypid='timestamptz'::regtype",
            )
            .bind(parent)
            .fetch_one(&mut **tx)
            .await?;
            let child = format!("public.\"{name}\"");
            let parent_table = format!("public.\"{parent}\"");
            if let (key, Some(default)) = part {
                if !identifier(&key) || !identifier(&default) {
                    return Err("unsupported partition layout".into());
                }
                let default = format!("public.\"{default}\"");
                sqlx::query(&format!("LOCK TABLE {default} IN ACCESS EXCLUSIVE MODE"))
                    .execute(&mut **tx)
                    .await?;
                sqlx::query(&format!(
                    "CREATE TABLE {child} (LIKE {parent_table} INCLUDING DEFAULTS)"
                ))
                .execute(&mut **tx)
                .await?;
                let relocate = format!("WITH moved AS (DELETE FROM {default} WHERE \"{key}\" >= $1::text::timestamptz AND \"{key}\" < $2::text::timestamptz RETURNING *) INSERT INTO {child} SELECT * FROM moved");
                sqlx::query(&relocate)
                    .bind(&start)
                    .bind(&end)
                    .execute(&mut **tx)
                    .await?;
                sqlx::query(&format!("ALTER TABLE {parent_table} ATTACH PARTITION {child} FOR VALUES FROM ('{start}') TO ('{end}')")).execute(&mut **tx).await?;
            } else {
                sqlx::query(&format!("CREATE TABLE {child} PARTITION OF {parent_table} FOR VALUES FROM ('{start}') TO ('{end}')")).execute(&mut **tx).await?;
            }
        }
    }
    let children: Vec<String> = sqlx::query_scalar(EXPIRED)
        .bind(parent)
        .bind(retention)
        .fetch_all(&mut **tx)
        .await?;
    let count = children.len() as u64;
    for child in children {
        if !identifier(&child) {
            return Err("unsupported child name".into());
        }
        if action == "ARCHIVE_TO_RUSTFS" {
            sqlx::query(&format!("LOCK TABLE public.\"{child}\" IN SHARE MODE"))
                .execute(&mut **tx)
                .await?;
            archive(tx, &child, bucket.ok_or("archive bucket missing")?).await?;
        }
        let ddl = if action == "TRUNCATE" {
            "TRUNCATE TABLE"
        } else {
            "DROP TABLE"
        };
        sqlx::query(&format!("{ddl} public.\"{child}\""))
            .execute(&mut **tx)
            .await?;
    }
    Ok(count)
}

async fn policy(db: &PgPool, id: Uuid, server: Option<Uuid>) -> Result<bool, Failure> {
    let mut tx = db.begin().await?;
    sqlx::query("SET LOCAL TIME ZONE 'UTC'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    let row: Option<(String,i32,String,Option<String>)> = sqlx::query_as("SELECT target_table_name,retention_days,expire_action,archive_bucket FROM public.dat_log_rotation_policy WHERE policy_id=$1 AND is_enabled AND (last_rotated_at IS NULL OR last_rotated_at < date_trunc('day',now())) FOR UPDATE SKIP LOCKED").bind(id).fetch_optional(&mut *tx).await?;
    let Some((parent, days, action, bucket)) = row else {
        return Ok(true);
    };
    let job: Uuid = sqlx::query_scalar("INSERT INTO public.trx_job_execution(server_id,job_name,command_executed,status) VALUES ($1,'cm03_log_rotation',$2,'RUNNING') RETURNING id").bind(server).bind(format!("{action} {parent}")).fetch_one(&mut *tx).await?;
    sqlx::query("SAVEPOINT rotation").execute(&mut *tx).await?;
    let result = rotate(&mut tx, &parent, days, &action, bucket.as_deref()).await;
    let success = result.is_ok();
    let (status, output, err) = match result {
        Ok(count) => {
            sqlx::query("UPDATE public.dat_log_rotation_policy SET last_rotated_at=now() WHERE policy_id=$1").bind(id).execute(&mut *tx).await?;
            ("SUCCESS", Some(format!("{count} partitions")), None)
        }
        Err(error) => {
            sqlx::query("ROLLBACK TO SAVEPOINT rotation")
                .execute(&mut *tx)
                .await?;
            // Jangan salin pesan server, URL, atau konfigurasi ke log.
            let reason = error
                .downcast_ref::<sqlx::Error>()
                .and_then(|e| e.as_database_error())
                .and_then(|e| e.code())
                .map(|c| c.into_owned())
                .unwrap_or_else(|| "rotation or archive failed".into());
            ("FAILED", None, Some(reason))
        }
    };
    sqlx::query("UPDATE public.trx_job_execution SET status=$2,stdout_output=$3,stderr_output=$4,exit_code=$5,completed_at=clock_timestamp(),duration_ms=(extract(epoch FROM clock_timestamp()-started_at)*1000)::bigint WHERE id=$1").bind(job).bind(status).bind(output).bind(err).bind(if success {0} else {1}).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(success)
}

pub async fn cycle(db: &PgPool, server: Option<Uuid>) -> Result<bool, Failure> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT policy_id FROM public.dat_log_rotation_policy WHERE is_enabled ORDER BY policy_id",
    )
    .fetch_all(db)
    .await?;
    let mut success = true;
    for id in ids {
        if !policy(db, id, server).await.unwrap_or(false) {
            eprintln!("CM03: gagal merotasi kebijakan {id}");
            success = false;
        }
    }
    Ok(success)
}

pub async fn run(db: PgPool, server: Option<Uuid>) {
    loop {
        let delay = match cycle(&db, server).await {
            Ok(true) => 3600,
            _ => {
                eprintln!("CM03: rotasi akan dicoba kembali");
                300
            }
        };
        tokio::time::sleep(Duration::from_secs(delay)).await;
    }
}
