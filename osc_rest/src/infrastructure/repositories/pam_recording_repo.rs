use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    domain::entities::{
        pam::PamError,
        pam_recording::{
            AuditSummaryDTO, CommandLogDTO, CommandPage, ObservedCommand, PamRecordingDTO,
        },
    },
    infrastructure::connectors::pam_recording_store::Published,
};

pub struct PamRecordingRepository(pub PgPool);

pub(crate) struct StoredRecording {
    pub metadata: PamRecordingDTO,
    pub encrypted_bytes: i64,
}

impl PamRecordingRepository {
    async fn scoped(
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

    pub(crate) async fn insert(&self, record: &Published) -> Result<(), PamError> {
        let id = record.identity;
        let mut tx = self.scoped(id.company, false).await?;
        sqlx::query(
            "INSERT INTO public.log_pam_recordings
             (recording_id, session_id, company_id, file_path, file_size_bytes, encrypted_size_bytes, duration_sec, recording_type, is_complete)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        ).bind(id.recording).bind(id.session).bind(id.company).bind(id.file_name()).bind(record.plaintext_bytes)
            .bind(record.encrypted_bytes).bind(record.duration_sec).bind(record.format.code()).bind(record.complete)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn append_commands(
        &self,
        company: Uuid,
        session: Uuid,
        prior: i32,
        commands: &[ObservedCommand],
    ) -> Result<(), PamError> {
        let mut tx = self.scoped(company, false).await?;
        let ids: Vec<_> = commands.iter().map(|_| Uuid::new_v4()).collect();
        let signatures: Vec<_> = commands.iter().map(|command| command.signature).collect();
        let times: Vec<_> = commands.iter().map(|command| command.observed_at).collect();
        let flags: Vec<_> = commands.iter().map(|command| command.flagged).collect();
        sqlx::query(
            "INSERT INTO public.log_pam_commands (command_id, session_id, company_id, command_text, executed_at, is_flagged, sequence)
             SELECT item.id, $1, $2, item.signature, item.observed, item.flag, item.ordinal::integer + $7
             FROM unnest($3::uuid[], $4::text[], $5::timestamptz[], $6::bool[]) WITH ORDINALITY
             AS item(id, signature, observed, flag, ordinal)",
        ).bind(session).bind(company).bind(ids).bind(signatures).bind(times).bind(flags).bind(prior)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn recording(
        &self,
        company: Uuid,
        session: Uuid,
        user: Uuid,
        admin: bool,
    ) -> Result<StoredRecording, PamError> {
        let mut tx = self.scoped(company, true).await?;
        let row: (Uuid, i64, i32, String, DateTime<Utc>, i64, bool) = sqlx::query_as(
            "SELECT r.recording_id, r.file_size_bytes, r.duration_sec, r.recording_type, r.created_at,
                    r.encrypted_size_bytes, r.is_complete
             FROM public.log_pam_recordings r JOIN public.trx_pam_sessions s USING (company_id, session_id)
             WHERE r.company_id = $1 AND r.session_id = $2 AND (s.user_id = $3 OR $4)",
        ).bind(company).bind(session).bind(user).bind(admin).fetch_optional(&mut *tx).await?
            .ok_or(PamError::NotFound)?;
        tx.commit().await?;
        Ok(StoredRecording {
            metadata: PamRecordingDTO {
                recording_id: row.0,
                session_id: session,
                company_id: company,
                file_size_bytes: row.1,
                duration_sec: row.2,
                recording_type: row.3,
                created_at: row.4,
                is_complete: row.6,
            },
            encrypted_bytes: row.5,
        })
    }

    pub(crate) async fn commands(
        &self,
        company: Uuid,
        session: Uuid,
        user: Uuid,
        admin: bool,
        page: u32,
        page_size: u32,
    ) -> Result<CommandPage, PamError> {
        let mut tx = self.scoped(company, true).await?;
        let visible: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM public.trx_pam_sessions
             WHERE company_id = $1 AND session_id = $2 AND (user_id = $3 OR $4))",
        )
        .bind(company)
        .bind(session)
        .bind(user)
        .bind(admin)
        .fetch_one(&mut *tx)
        .await?;
        if !visible {
            return Err(PamError::NotFound);
        }
        let (total_commands, flagged_commands) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE is_flagged)
             FROM public.log_pam_commands WHERE company_id = $1 AND session_id = $2",
        )
        .bind(company)
        .bind(session)
        .fetch_one(&mut *tx)
        .await?;
        let rows: Vec<(Uuid, String, DateTime<Utc>, bool)> = sqlx::query_as(
            "SELECT command_id, command_text, executed_at, is_flagged FROM public.log_pam_commands
             WHERE company_id = $1 AND session_id = $2 ORDER BY sequence LIMIT $3 OFFSET $4",
        )
        .bind(company)
        .bind(session)
        .bind(i64::from(page_size))
        .bind(i64::from(page - 1) * i64::from(page_size))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let items = rows
            .into_iter()
            .map(
                |(command_id, command_text, executed_at, is_flagged)| CommandLogDTO {
                    command_id,
                    session_id: session,
                    company_id: company,
                    command_text,
                    executed_at,
                    is_flagged,
                },
            )
            .collect();
        Ok(CommandPage {
            items,
            page,
            page_size,
            summary: AuditSummaryDTO {
                total_commands,
                flagged_commands,
            },
        })
    }

    pub(crate) async fn termination_owner(
        &self,
        company: Uuid,
        session: Uuid,
    ) -> Result<Uuid, PamError> {
        let mut tx = self.scoped(company, true).await?;
        let owner = sqlx::query_scalar(
            "SELECT user_id FROM public.trx_pam_sessions
             WHERE company_id = $1 AND session_id = $2 AND status IN ('ready','closed') AND container_id IS NOT NULL",
        ).bind(company).bind(session).fetch_optional(&mut *tx).await?.ok_or(PamError::NotFound)?;
        tx.commit().await?;
        Ok(owner)
    }
}
