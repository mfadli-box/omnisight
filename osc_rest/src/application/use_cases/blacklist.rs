use super::siem::{SiemError, SiemService};
use crate::infrastructure::repositories::siem_repo::BlacklistRow;
use aws_sdk_s3::{primitives::ByteStream, Client};
use chrono::{DateTime, Utc};
use rust_xlsxwriter::Workbook;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use tokio::time::{interval, timeout};
use uuid::Uuid;

const BUCKET: &str = "reports";
fn object_key(company: Uuid, id: Uuid) -> String {
    format!("blacklist/{company}/{id}.xlsx")
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn workbook(rows: Vec<BlacklistRow>) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Blacklist")?.set_freeze_panes(1, 0)?;
    for (i, title) in [
        "Waktu UTC",
        "IP",
        "Aksi",
        "Alasan",
        "Bukti SIEM",
        "ID sumber",
        "Berlaku hingga UTC",
    ]
    .iter()
    .enumerate()
    {
        sheet
            .write_string(0, i as u16, *title)?
            .set_column_width(i as u16, [34, 40, 12, 32, 65, 40, 34][i])?;
    }
    for (i, (_, time, ip, action, reason, evidence, source, expires)) in
        rows.into_iter().enumerate()
    {
        for (j, text) in [
            time.to_rfc3339(),
            ip,
            action,
            reason,
            evidence,
            source.to_string(),
            expires.map(|t| t.to_rfc3339()).unwrap_or_default(),
        ]
        .into_iter()
        .enumerate()
        {
            sheet.write_string(i as u32 + 1, j as u16, text)?;
        }
    }
    book.save_to_buffer()
}

async fn verified(client: &Client, key: &str, hash: &str) -> Result<Vec<u8>, SiemError> {
    let result = client
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .map_err(|_| SiemError::Unavailable)?;
    if !matches!(result.content_length(), Some(1..=33554432)) {
        return Err(SiemError::Unavailable);
    }
    let bytes = result
        .body
        .collect()
        .await
        .map_err(|_| SiemError::Unavailable)?
        .into_bytes();
    if digest(&bytes) != hash {
        return Err(SiemError::Unavailable);
    }
    Ok(bytes.to_vec())
}

impl SiemService {
    pub(crate) async fn archive_worker(
        self: Arc<Self>,
        source: Option<Uuid>,
        companies: Vec<Uuid>,
    ) {
        let mut tick = interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut rotation = DateTime::<Utc>::MIN_UTC;
        loop {
            tokio::select! {
                _ = tick.tick() => {},
                _ = self.rotated.notified() => rotation = Utc::now(),
            }
            let midnight = Utc::now()
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc();
            for &company in &companies {
                let until = if Some(company) == source {
                    midnight.max(rotation)
                } else {
                    midnight
                };
                // Batasi satu putaran agar perusahaan dengan antrean besar tidak menahan yang lain.
                for _ in 0..10 {
                    match timeout(Duration::from_secs(45), self.archive_batch(company, until)).await
                    {
                        Ok(Ok(true)) => continue,
                        Ok(Ok(false)) => break,
                        _ => {
                            tracing::warn!("Arsip blacklist tertunda, antrean dipertahankan");
                            break;
                        }
                    }
                }
            }
        }
    }

    pub(crate) async fn archive_batch(
        &self,
        company: Uuid,
        until: DateTime<Utc>,
    ) -> Result<bool, SiemError> {
        let client = self.storage.as_ref().ok_or(SiemError::Unavailable)?;
        let mut tx = self.repository.scoped(company, false).await?;
        let rows = self.repository.pending(&mut tx, company, until).await?;
        if rows.is_empty() {
            return Ok(false);
        }
        let ids: Vec<_> = rows.iter().map(|r| r.0).collect();
        let first = rows[0].1;
        let last = rows[rows.len() - 1].1;
        let key = object_key(company, ids[0]);
        let bytes = tokio::task::spawn_blocking(move || workbook(rows))
            .await
            .map_err(|_| SiemError::Unavailable)?
            .map_err(|_| SiemError::Unavailable)?;
        let hash = digest(&bytes);
        client
            .put_object()
            .bucket(BUCKET)
            .key(&key)
            .body(ByteStream::from(bytes))
            .content_type("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
            .send()
            .await
            .map_err(|_| SiemError::Unavailable)?;
        verified(client, &key, &hash).await?;
        self.repository
            .finish_archive(&mut tx, company, &ids, first, last, &hash)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub(crate) async fn download_archive(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> Result<Vec<u8>, SiemError> {
        let hash = self
            .repository
            .archive_hash(company, id)
            .await?
            .ok_or(SiemError::NotFound)?;
        let storage = self.storage.as_ref().ok_or(SiemError::Unavailable)?;
        timeout(
            Duration::from_secs(30),
            verified(storage, &object_key(company, id), &hash),
        )
        .await
        .map_err(|_| SiemError::Unavailable)?
    }

    pub(crate) async fn delete_archive(
        &self,
        company: Uuid,
        id: Uuid,
        actor: Uuid,
    ) -> Result<(), SiemError> {
        let mut tx = self.repository.scoped(company, false).await?;
        if !self
            .repository
            .mark_deleted(&mut tx, company, id, actor)
            .await?
        {
            return Err(SiemError::NotFound);
        }
        let storage = self.storage.as_ref().ok_or(SiemError::Unavailable)?;
        timeout(
            Duration::from_secs(20),
            storage
                .delete_object()
                .bucket(BUCKET)
                .key(object_key(company, id))
                .send(),
        )
        .await
        .map_err(|_| SiemError::Unavailable)?
        .map_err(|_| SiemError::Unavailable)?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::DmsRustFsConfig,
        domain::entities::siem::{Attack, Detection},
        infrastructure::{connectors::rustfs, repositories::siem_repo::SiemRepository},
    };
    use std::env;

    #[tokio::test]
    #[ignore = "Memerlukan PostgreSQL dan RustFS uji kosong"]
    async fn blacklist_archive_round_trip() {
        let pool = sqlx::PgPool::connect(&env::var("NAX_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let company = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let config = DmsRustFsConfig {
            endpoint: env::var("NAX_TEST_ENDPOINT").unwrap(),
            region: "us-east-1".into(),
            access_key: env::var("NAX_TEST_KEY").unwrap().into(),
            secret_key: env::var("NAX_TEST_SECRET").unwrap().into(),
        };
        let storage = rustfs::client(config, "nax-test");
        let (service, _) =
            SiemService::with_storage(SiemRepository(pool), None, Some(storage.clone())).unwrap();
        let repo = &service.repository;
        for (ip, block) in [("192.0.2.9", false), ("192.0.2.1", true)] {
            let event = Detection {
                ip: ip.parse().unwrap(),
                attack: Attack::Xss,
                evidence: "=1+1".into(),
            };
            repo.record(company, &event, block).await.unwrap();
        }
        repo.unban(company, "192.0.2.1".parse().unwrap())
            .await
            .unwrap();
        assert!(service.archive_batch(company, Utc::now()).await.is_err());
        storage.create_bucket().bucket(BUCKET).send().await.unwrap();
        let worker = tokio::spawn(
            service
                .clone()
                .archive_worker(Some(company), vec![company, other]),
        );
        service.rotated.notify_one();
        timeout(Duration::from_secs(15), async {
            while repo.archives(company, 1, 10).await.unwrap().total == 0 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        worker.abort();
        assert!(!service.archive_batch(company, Utc::now()).await.unwrap());
        let files = repo.archives(company, 1, 10).await.unwrap();
        assert_eq!(files.total, 1);
        assert_eq!(files.items[0]["row_count"], 3);
        let id = Uuid::parse_str(files.items[0]["archive_id"].as_str().unwrap()).unwrap();
        assert_eq!(repo.archives(other, 1, 10).await.unwrap().total, 0);
        assert!(matches!(
            service.download_archive(other, id).await,
            Err(SiemError::NotFound)
        ));
        assert!(matches!(
            service.delete_archive(other, id, Uuid::new_v4()).await,
            Err(SiemError::NotFound)
        ));
        let bytes = service.download_archive(company, id).await.unwrap();
        assert!(bytes.starts_with(b"PK"));
        std::fs::write(env::var("NAX_TEST_FILE").unwrap(), bytes).unwrap();
        service
            .delete_archive(company, id, Uuid::new_v4())
            .await
            .unwrap();
        assert!(storage
            .head_object()
            .bucket(BUCKET)
            .key(object_key(company, id))
            .send()
            .await
            .is_err());
        assert_eq!(repo.archives(company, 1, 10).await.unwrap().total, 0);
        assert_eq!(repo.events(company, 1, 10).await.unwrap().total, 2);
    }
}
