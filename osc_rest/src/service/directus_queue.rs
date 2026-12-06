use super::work_logger::{read_checked, report_file, valid_name};
use crate::domain::ag::directus_sync::metadata;
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{redirect::Policy, Client, Url};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::{env, path::PathBuf, time::Duration};
use uuid::Uuid;

struct Worker {
    client: Client,
    key: LessSafeKey,
    bases: Vec<Url>,
    directory: PathBuf,
}

pub fn start(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let Ok(encoded) = env::var("AG02_TOKEN_KEY") else {
        return Ok(());
    };
    if encoded.is_empty() {
        return Ok(());
    }
    let key = STANDARD
        .decode(encoded)
        .ok()
        .and_then(|bytes| UnboundKey::new(&AES_256_GCM, &bytes).ok())
        .ok_or("invalid AG02_TOKEN_KEY")?;
    let mut bases = Vec::new();
    for base in env::var("AG02_DIRECTUS_ALLOWED_URLS")?.split(',') {
        let url = Url::parse(base.trim())?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("invalid AG02_DIRECTUS_ALLOWED_URLS".into());
        }
        bases.push(url);
    }
    let worker = Worker {
        client: Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(10))
            .build()?,
        key: LessSafeKey::new(key),
        bases,
        directory: env::var_os("AG02_NOTE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "osc_note".into()),
    };
    tokio::spawn(async move {
        loop {
            match worker.process(&pool).await {
                Ok(true) => continue,
                Err(_) => tracing::warn!("AG02 queue database unavailable"),
                Ok(false) => {}
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    Ok(())
}

fn token(key: &LessSafeKey, encrypted: &str) -> Option<String> {
    let bytes = STANDARD.decode(encrypted).ok()?;
    let (nonce, ciphertext) = bytes.split_at_checked(12)?;
    let mut buffer = ciphertext.to_vec();
    let clear = key
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).ok()?,
            Aad::empty(),
            &mut buffer,
        )
        .ok()?;
    String::from_utf8(clear.to_vec())
        .ok()
        .filter(|s| !s.is_empty())
}

async fn response_data(mut response: reqwest::Response) -> Result<Value, &'static str> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "invalid CMS response")? {
        if bytes.len() + chunk.len() > 4096 {
            return Err("invalid CMS response");
        }
        bytes.extend_from_slice(&chunk);
    }
    #[derive(serde::Deserialize)]
    struct Envelope {
        data: Value,
    }
    serde_json::from_slice::<Envelope>(&bytes)
        .map(|body| body.data)
        .map_err(|_| "invalid CMS response")
}

impl Worker {
    async fn process(&self, pool: &PgPool) -> Result<bool, sqlx::Error> {
        let mut tx = pool.begin().await?;
        let job = sqlx::query("SELECT q.queue_id, l.log_id, l.company_id, l.doc_path, l.directus_item_id, l.checksum_sha256
            FROM trx_directus_sync_queue q JOIN trx_ai_work_log l USING(log_id)
            WHERE (q.sync_status='PENDING' OR (q.sync_status='FAILED' AND q.next_retry_at IS NOT NULL))
              AND (q.next_retry_at IS NULL OR q.next_retry_at <= now())
            ORDER BY q.created_at, q.queue_id LIMIT 1 FOR UPDATE OF q,l SKIP LOCKED")
            .fetch_optional(&mut *tx).await?;
        let Some(job) = job else {
            tx.commit().await?;
            return Ok(false);
        };
        let queue: Uuid = job.try_get("queue_id")?;
        let log: Uuid = job.try_get("log_id")?;
        let config = sqlx::query(
            "SELECT directus_url, collection_name, static_token_enc FROM dat_directus_config
            WHERE company_id=$1 AND is_active ORDER BY created_at DESC, config_id LIMIT 1",
        )
        .bind(job.try_get::<Uuid, _>("company_id")?)
        .fetch_optional(&mut *tx)
        .await?;
        let result = match config {
            Some(c) => {
                self.upload(
                    log,
                    job.try_get("directus_item_id")?,
                    job.try_get("doc_path")?,
                    job.try_get("company_id")?,
                    job.try_get("checksum_sha256")?,
                    c.try_get("directus_url")?,
                    c.try_get("collection_name")?,
                    c.try_get("static_token_enc")?,
                )
                .await
            }
            None => Err("configuration missing"),
        };
        match result {
            Ok(id) => {
                sqlx::query("UPDATE trx_ai_work_log SET directus_item_id=$2 WHERE log_id=$1")
                    .bind(log)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "UPDATE trx_directus_sync_queue SET sync_status='SYNCED', synced_at=now(),
                    next_retry_at=NULL, last_error_msg=NULL WHERE queue_id=$1",
                )
                .bind(queue)
                .execute(&mut *tx)
                .await?;
            }
            Err(reason) => {
                sqlx::query("UPDATE trx_directus_sync_queue SET sync_status='FAILED', retry_count=retry_count+1,
                    last_error_msg=$2, next_retry_at=now()+make_interval(secs => LEAST(3600, 2 * (1 << LEAST(GREATEST(retry_count,0),11)))) WHERE queue_id=$1")
                    .bind(queue).bind(reason).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
        Ok(true)
    }

    async fn upload(
        &self,
        log: Uuid,
        previous: Option<&str>,
        path: &str,
        company: Uuid,
        checksum: Option<String>,
        base: &str,
        collection: &str,
        encrypted: &str,
    ) -> Result<String, &'static str> {
        let name = path
            .strip_prefix("osc_note/")
            .filter(|s| valid_name(s))
            .ok_or("invalid report path")?;
        let file = report_file(&self.directory, name, company, checksum.as_deref());
        let markdown =
            tokio::task::spawn_blocking(move || read_checked(&file, checksum.as_deref()))
                .await
                .map_err(|_| "report unavailable")?
                .map_err(|_| "report unavailable")?;
        let meta = metadata(&markdown).ok_or("invalid report metadata")?;
        let mut url = Url::parse(base).map_err(|_| "invalid CMS URL")?;
        if !self.bases.contains(&url)
            || collection.is_empty()
            || !collection
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err("CMS destination denied");
        }
        url.path_segments_mut()
            .map_err(|_| "invalid CMS URL")?
            .pop_if_empty()
            .extend(["items", collection]);
        let auth = token(&self.key, encrypted).ok_or("invalid CMS credential")?;
        let id = previous
            .map(str::to_owned)
            .unwrap_or_else(|| log.to_string());
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("invalid CMS item id");
        }
        let mut data = json!({"filename":name,"markdown":markdown,"metadata":meta});
        // Directus dapat menyembunyikan item yang belum ada dengan respons 403 pada GET /:id.
        let exists = self
            .client
            .get(url.clone())
            .bearer_auth(&auth)
            .query(&[
                ("filter[id][_eq]", id.as_str()),
                ("fields", "id"),
                ("limit", "1"),
            ])
            .send()
            .await
            .map_err(|_| "CMS unavailable")?;
        if !exists.status().is_success() {
            return Err("CMS lookup failed");
        }
        let rows = response_data(exists).await?;
        let rows = rows.as_array().ok_or("invalid CMS response")?;
        let request = if rows.is_empty() {
            data["id"] = json!(id);
            self.client.post(url)
        } else {
            url.path_segments_mut()
                .map_err(|_| "invalid CMS URL")?
                .push(&id);
            self.client.patch(url)
        };
        let result = request
            .bearer_auth(auth)
            .query(&[("fields", "id")])
            .header("content-type", "application/json")
            .body(data.to_string())
            .send()
            .await
            .map_err(|_| "CMS unavailable")?;
        if !result.status().is_success() {
            return Err("CMS upload failed");
        }
        let confirmed = response_data(result).await?;
        if confirmed["id"] != json!(id)
            && !confirmed["id"]
                .as_i64()
                .is_some_and(|n| n.to_string() == id)
        {
            return Err("CMS item id mismatch");
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test]
    #[ignore = "Memerlukan PostgreSQL dan koleksi Directus sementara"]
    async fn retries_and_updates_same_document(
        pool: PgPool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for schema in [
            include_str!("../../../osc_base/init/01_dat.sql"),
            include_str!("../../../osc_base/init/02_tsx.sql"),
        ] {
            sqlx::raw_sql(schema).execute(&pool).await?;
        }
        sqlx::query("ALTER TABLE trx_ai_work_log ADD COLUMN checksum_sha256 text")
            .execute(&pool)
            .await?;
        let dir = tempfile::tempdir()?;
        let url = env::var("AG02_TEST_URL")?;
        let auth = env::var("AG02_TEST_TOKEN")?;
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &ring_bytes::<32>()).unwrap());
        let encrypt = |token: &str| {
            let nonce = ring_bytes::<12>();
            let mut buf = token.as_bytes().to_vec();
            key.seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut buf,
            )
            .unwrap();
            STANDARD.encode([nonce.as_slice(), &buf].concat())
        };
        let rejected = encrypt(&Uuid::new_v4().to_string());
        let accepted = encrypt(&auth);
        let worker = Worker {
            client: Client::new(),
            key,
            bases: vec![Url::parse(&url)?],
            directory: dir.path().into(),
        };
        let name = "20261203-001.md";
        let markdown = "```json\r\n{\"test\":true}\r\n```\r\n\r\n## Verifikasi\r\n";
        std::fs::write(dir.path().join(name), markdown)?;
        let company: Uuid = sqlx::query_scalar("INSERT INTO dat_company(company_code,company_name) VALUES ('QA','QA') RETURNING company_id").fetch_one(&pool).await?;
        let agent: Uuid = sqlx::query_scalar("INSERT INTO dat_ai_agent_profile(agent_code,agent_name,role_description) VALUES ('QA','QA','QA') RETURNING agent_id").fetch_one(&pool).await?;
        let log: Uuid = sqlx::query_scalar("INSERT INTO trx_ai_work_log(company_id,agent_id,doc_path,micro_prompt_code,task_title) VALUES ($1,$2,$3,'QA','QA') RETURNING log_id").bind(company).bind(agent).bind(format!("osc_note/{name}")).fetch_one(&pool).await?;
        sqlx::query("INSERT INTO dat_directus_config(company_id,directus_url,static_token_enc) VALUES ($1,$2,$3)").bind(company).bind(&url).bind(rejected).execute(&pool).await?;
        sqlx::query("INSERT INTO trx_directus_sync_queue(log_id) VALUES($1)")
            .bind(log)
            .execute(&pool)
            .await?;
        assert!(worker.process(&pool).await?);
        assert!(sqlx::query_scalar::<_,bool>("SELECT sync_status='FAILED' AND retry_count=1 AND next_retry_at>now() FROM trx_directus_sync_queue").fetch_one(&pool).await?);
        assert!(!worker.process(&pool).await?);
        sqlx::query("UPDATE dat_directus_config SET static_token_enc=$1")
            .bind(accepted)
            .execute(&pool)
            .await?;
        sqlx::query("UPDATE trx_directus_sync_queue SET next_retry_at=now()")
            .execute(&pool)
            .await?;
        assert!(worker.process(&pool).await?);
        assert!(sqlx::query_scalar::<_,bool>("SELECT sync_status='SYNCED' AND last_error_msg IS NULL AND directus_item_id=log_id::text FROM trx_directus_sync_queue JOIN trx_ai_work_log USING(log_id)").fetch_one(&pool).await?);
        // Simulasikan pengulangan setelah CMS menerima POST tetapi transaksi basis data terputus.
        sqlx::raw_sql("UPDATE trx_ai_work_log SET directus_item_id=NULL; UPDATE trx_directus_sync_queue SET sync_status='PENDING'").execute(&pool).await?;
        let revised = format!("{markdown}**revisi**\r\n");
        std::fs::write(dir.path().join(name), &revised)?;
        assert!(worker.process(&pool).await?);
        let bytes = worker
            .client
            .get(format!("{url}/items/osc_work_logs/{log}"))
            .bearer_auth(auth)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let item: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(item["data"]["markdown"], revised);
        assert_eq!(item["data"]["metadata"], json!({"test":true}));
        Ok(())
    }

    fn ring_bytes<const N: usize>() -> [u8; N] {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0; N];
        SystemRandom::new().fill(&mut bytes).unwrap();
        bytes
    }
}
