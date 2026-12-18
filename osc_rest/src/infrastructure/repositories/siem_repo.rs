use std::net::IpAddr;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::entities::siem::{
    BannedIpDTO, Detection, Page, SecurityEventDTO, SiemSummaryDTO,
};

pub struct SiemRepository(pub PgPool);

const MAX_ACTIVE_BANS: i64 = 4096;
const BAN_COLUMNS: &str =
    "ban_id, company_id, host(ip_address), reason, jail_expires_at, is_active, banned_at";
type BanRow = (
    Uuid,
    Uuid,
    String,
    String,
    DateTime<Utc>,
    bool,
    DateTime<Utc>,
);

impl From<BanRow> for BannedIpDTO {
    fn from(row: BanRow) -> Self {
        Self {
            ban_id: row.0,
            company_id: row.1,
            ip_address: row.2,
            reason: row.3,
            jail_expires_at: row.4,
            is_active: row.5,
            banned_at: row.6,
        }
    }
}

impl SiemRepository {
    pub(crate) async fn scoped(
        &self,
        company: Uuid,
        snapshot: bool,
    ) -> sqlx::Result<Transaction<'_, Postgres>> {
        let mut tx = self.0.begin().await?;
        if snapshot {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    pub async fn events(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> sqlx::Result<Page<SecurityEventDTO>> {
        let mut tx = self.scoped(company, true).await?;
        let total = sqlx::query_scalar(
            "SELECT count(*) FROM public.log_security_events WHERE company_id = $1",
        )
        .bind(company)
        .fetch_one(&mut *tx)
        .await?;
        let rows = sqlx::query_as(
            "SELECT event_id, company_id, host(source_ip), attack_pattern, severity, raw_log, detected_at
             FROM public.log_security_events WHERE company_id = $1
             ORDER BY detected_at DESC, event_id DESC LIMIT $2 OFFSET $3",
        )
        .bind(company)
        .bind(i64::from(size))
        .bind(offset(page, size))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let items = rows
            .into_iter()
            .map(
                |(
                    event_id,
                    company_id,
                    source_ip,
                    attack_pattern,
                    severity,
                    raw_log,
                    detected_at,
                )| {
                    SecurityEventDTO {
                        event_id,
                        company_id,
                        source_ip,
                        attack_pattern,
                        severity,
                        raw_log,
                        detected_at,
                    }
                },
            )
            .collect();
        Ok(Page {
            items,
            total,
            page,
            page_size: size,
        })
    }

    pub async fn bans(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> sqlx::Result<Page<BannedIpDTO>> {
        let mut tx = self.scoped(company, true).await?;
        let total = active_count(&mut tx, company).await?;
        let items = sqlx::query_as::<_, BanRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {BAN_COLUMNS} FROM public.dat_banned_ips
             WHERE company_id = $1 AND is_active AND jail_expires_at > now()
             ORDER BY banned_at DESC, ban_id DESC LIMIT $2 OFFSET $3"
        )))
        .bind(company)
        .bind(i64::from(size))
        .bind(offset(page, size))
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(BannedIpDTO::from)
        .collect();
        tx.commit().await?;
        Ok(Page {
            items,
            total,
            page,
            page_size: size,
        })
    }

    pub async fn summary(&self, company: Uuid) -> sqlx::Result<SiemSummaryDTO> {
        let mut tx = self.scoped(company, true).await?;
        let active_bans = active_count(&mut tx, company).await?;
        let events_last_24h = sqlx::query_scalar(
            "SELECT count(*) FROM public.log_security_events WHERE company_id = $1 AND detected_at >= now() - interval '24 hours'",
        ).bind(company).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(SiemSummaryDTO {
            events_last_24h,
            active_bans,
        })
    }

    pub(crate) async fn record(
        &self,
        company: Uuid,
        detection: &Detection,
        auto_ban: bool,
    ) -> sqlx::Result<bool> {
        let mut tx = self.scoped(company, false).await?;
        let queued = if auto_ban {
            upsert_ban(
                &mut tx,
                company,
                detection.ip,
                detection.attack.code(),
                3600,
                false,
            )
            .await?
            .is_some()
        } else {
            false
        };
        sqlx::query(
            "INSERT INTO public.log_security_events
             (event_id, company_id, source_ip, attack_pattern, severity, raw_log)
             VALUES ($1, $2, $3::text::inet, $4, $5, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(detection.ip.to_string())
        .bind(detection.attack.code())
        .bind(if detection.attack.auto_ban() {
            "high"
        } else {
            "medium"
        })
        .bind(&detection.evidence)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(queued)
    }

    pub(crate) async fn ban(
        &self,
        company: Uuid,
        ip: IpAddr,
        reason: &str,
        duration: u32,
    ) -> sqlx::Result<Option<BannedIpDTO>> {
        let mut tx = self.scoped(company, false).await?;
        let ban = upsert_ban(&mut tx, company, ip, reason, duration, true).await?;
        tx.commit().await?;
        Ok(ban)
    }

    pub(crate) async fn unban(&self, company: Uuid, ip: IpAddr) -> sqlx::Result<bool> {
        let mut tx = self.scoped(company, false).await?;
        let result = sqlx::query(
            "UPDATE public.dat_banned_ips SET is_active = false
             WHERE company_id = $1 AND ip_address = $2::text::inet AND is_active AND jail_expires_at > now()",
        ).bind(company).bind(ip.to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result.rows_affected() != 0)
    }

    pub(crate) async fn desired(&self, company: Uuid) -> sqlx::Result<Vec<IpAddr>> {
        let mut tx = self.scoped(company, true).await?;
        let ips: Vec<String> = sqlx::query_scalar(
            "SELECT host(ip_address) FROM public.dat_banned_ips
             WHERE company_id = $1 AND is_active AND jail_expires_at > now() ORDER BY ip_address",
        )
        .bind(company)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        ips.into_iter()
            .map(|ip| {
                ip.parse()
                    .map_err(|error| sqlx::Error::Decode(Box::new(error)))
            })
            .collect()
    }
}

fn offset(page: u32, size: u32) -> i64 {
    i64::from(page.saturating_sub(1)) * i64::from(size)
}

async fn active_count(tx: &mut Transaction<'_, Postgres>, company: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM public.dat_banned_ips
         WHERE company_id = $1 AND is_active AND jail_expires_at > now()",
    )
    .bind(company)
    .fetch_one(&mut **tx)
    .await
}

async fn upsert_ban(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    ip: IpAddr,
    reason: &str,
    duration: u32,
    manual: bool,
) -> sqlx::Result<Option<BannedIpDTO>> {
    let ip = ip.to_string();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(format!("sc01:{company}"))
        .execute(&mut **tx)
        .await?;
    let row = sqlx::query_as::<_, BanRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO public.dat_banned_ips
            (ban_id, company_id, ip_address, reason, jail_expires_at)
         SELECT $1, $2, $3::text::inet, $4, now() + make_interval(secs => $5::double precision)
         WHERE (SELECT count(*) FROM public.dat_banned_ips
                WHERE company_id = $2 AND is_active AND jail_expires_at > now()
                AND ip_address <> $3::text::inet) < $6
         ON CONFLICT (company_id, ip_address) DO UPDATE SET
            reason = EXCLUDED.reason, jail_expires_at = EXCLUDED.jail_expires_at, is_active = true, banned_at = now()
         WHERE $7 OR dat_banned_ips.jail_expires_at <= now()
         RETURNING {BAN_COLUMNS}"
    )))
    .bind(Uuid::new_v4()).bind(company).bind(ip).bind(reason).bind(f64::from(duration))
    .bind(MAX_ACTIVE_BANS).bind(manual).fetch_optional(&mut **tx).await?;
    Ok(row.map(BannedIpDTO::from))
}

pub(crate) type BlacklistRow = (
    Uuid,
    DateTime<Utc>,
    String,
    String,
    String,
    String,
    Uuid,
    Option<DateTime<Utc>>,
);
impl SiemRepository {
    pub(crate) async fn pending(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        company: Uuid,
        until: DateTime<Utc>,
    ) -> sqlx::Result<Vec<BlacklistRow>> {
        let locked: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1::text, 0))")
                .bind(format!("blacklist-archive:{company}"))
                .fetch_one(&mut **tx)
                .await?;
        if !locked {
            return Ok(Vec::new());
        }
        sqlx::query_as(
            "SELECT id,occurred_at,host(ip),action,reason,evidence,source_id,expires_at
              FROM public.trx_blacklist_pending WHERE company_id=$1 AND occurred_at<$2
              ORDER BY occurred_at,id LIMIT 5000",
        )
        .bind(company)
        .bind(until)
        .fetch_all(&mut **tx)
        .await
    }
    pub(crate) async fn finish_archive(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        company: Uuid,
        ids: &[Uuid],
        first: DateTime<Utc>,
        last: DateTime<Utc>,
        hash: &str,
    ) -> sqlx::Result<()> {
        sqlx::query(
            "INSERT INTO public.log_blacklist_archive
            (archive_id,company_id,first_at,last_at,row_count,sha256)
            VALUES ($1,$2,$3,$4,$5,$6)",
        )
        .bind(ids[0])
        .bind(company)
        .bind(first)
        .bind(last)
        .bind(ids.len() as i32)
        .bind(hash)
        .execute(&mut **tx)
        .await?;
        sqlx::query("DELETE FROM public.trx_blacklist_pending WHERE company_id=$1 AND id=ANY($2)")
            .bind(company)
            .bind(ids)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }
    pub(crate) async fn archives(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> sqlx::Result<Page<serde_json::Value>> {
        let mut tx = self.scoped(company, true).await?;
        let total=sqlx::query_scalar("SELECT count(*) FROM public.log_blacklist_archive WHERE company_id=$1 AND deleted_at IS NULL").bind(company).fetch_one(&mut *tx).await?;
        let items = sqlx::query_scalar(
            "SELECT to_jsonb(a) FROM (
            SELECT archive_id,first_at,last_at,row_count,sha256,created_at
            FROM public.log_blacklist_archive WHERE company_id=$1 AND deleted_at IS NULL
            ORDER BY created_at DESC,archive_id LIMIT $2 OFFSET $3) a",
        )
        .bind(company)
        .bind(i64::from(size))
        .bind(i64::from(page - 1) * i64::from(size))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Page {
            items,
            total,
            page,
            page_size: size,
        })
    }
    pub(crate) async fn archive_hash(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> sqlx::Result<Option<String>> {
        let mut tx = self.scoped(company, true).await?;
        sqlx::query_scalar("SELECT sha256 FROM public.log_blacklist_archive WHERE company_id=$1 AND archive_id=$2 AND deleted_at IS NULL").bind(company).bind(id).fetch_optional(&mut *tx).await
    }
    pub(crate) async fn mark_deleted(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        company: Uuid,
        id: Uuid,
        actor: Uuid,
    ) -> sqlx::Result<bool> {
        Ok(sqlx::query("UPDATE public.log_blacklist_archive SET deleted_at=now(),deleted_by=$3 WHERE company_id=$1 AND archive_id=$2 AND deleted_at IS NULL").bind(company).bind(id).bind(actor).execute(&mut **tx).await?.rows_affected()==1)
    }
}
