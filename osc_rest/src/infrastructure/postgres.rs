use async_trait::async_trait;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::{
    ActivityAudit, AuditRepository, AuthMethod, AuthOutcome, AuthSession, Company, Error,
    SessionRepository, User, UserRepository,
};

pub struct PgAuthRepository(pub PgPool);

impl PgAuthRepository {
    async fn scoped(&self, company: Uuid) -> Result<Transaction<'_, Postgres>, Error> {
        let mut tx = self.0.begin().await.map_err(db_error)?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        Ok(tx)
    }
}

async fn save_hris_recovery(
    tx: &mut Transaction<'_, Postgres>,
    session: AuthSession,
    hash: String,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO public.trx_user_hris_recovery (user_id, company_id, password_hash)
         VALUES ($1, $2, $3)
         ON CONFLICT (user_id, company_id) DO UPDATE
         SET password_hash = EXCLUDED.password_hash, updated_at = now()",
    )
    .bind(session.user_id)
    .bind(session.company_id)
    .bind(hash)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn db_error(_: sqlx::Error) -> Error {
    Error::Internal
}

#[async_trait]
impl UserRepository for PgAuthRepository {
    async fn company(&self, id: Uuid) -> Result<Option<Company>, Error> {
        let mut tx = self.scoped(id).await?;
        let row = sqlx::query_as::<_, (Option<String>,)>(
            "SELECT hris_url FROM public.dat_company WHERE id = $1 AND is_active",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(row.map(|(hris_url,)| Company { id, hris_url }))
    }

    async fn login_user(&self, company: Uuid, username: &str) -> Result<Option<User>, Error> {
        let mut tx = self.scoped(company).await?;
        let row =
            sqlx::query_as::<_, (Uuid, Option<String>, Option<String>, bool, Option<Vec<u8>>)>(
                "SELECT u.id, u.local_password_hash, r.password_hash, u.is_hris_user,
                    u.mfa_secret_encrypted
             FROM public.dat_user u JOIN public.trx_user_company_access a ON a.user_id = u.id
             LEFT JOIN public.trx_user_hris_recovery r
                 ON r.user_id = u.id AND r.company_id = a.company_id
             WHERE a.company_id = $1 AND u.username = $2
               AND u.status = 'ACTIVE' AND NOT u.is_platform_root",
            )
            .bind(company)
            .bind(username)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(row.map(
            |(id, local_password_hash, hris_recovery_hash, is_hris_user, mfa_secret_encrypted)| {
                User {
                    id,
                    local_password_hash,
                    hris_recovery_hash,
                    is_hris_user,
                    mfa_secret_encrypted,
                }
            },
        ))
    }

    async fn member(&self, session: AuthSession) -> Result<bool, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let allowed = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM public.trx_user_company_access a
             JOIN public.dat_company c ON c.id = a.company_id AND c.is_active
             JOIN public.dat_user u ON u.id = a.user_id AND u.status = 'ACTIVE'
             WHERE a.company_id = $1 AND a.user_id = $2)",
        )
        .bind(session.company_id)
        .bind(session.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(allowed)
    }

    async fn roles(&self, session: AuthSession) -> Result<Vec<String>, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let roles = sqlx::query_scalar(
            "SELECT r.code FROM public.trx_user_role ur
             JOIN public.dat_role r ON r.id = ur.role_id
               AND (r.company_id IS NULL OR r.company_id = ur.company_id)
             WHERE ur.company_id = $1 AND ur.user_id = $2
             ORDER BY r.code",
        )
        .bind(session.company_id)
        .bind(session.user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(roles)
    }

    async fn role_ids(&self, session: AuthSession) -> Result<Vec<Uuid>, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let ids = sqlx::query_scalar(
            "SELECT role_id FROM public.trx_user_role
             WHERE company_id = $1 AND user_id = $2 ORDER BY role_id",
        )
        .bind(session.company_id)
        .bind(session.user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(ids)
    }

    async fn claim_mfa_attempt(&self, session: AuthSession) -> Result<Option<Vec<u8>>, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let secret = sqlx::query_scalar::<_, Option<Vec<u8>>>(
            "WITH attempt AS (
                 UPDATE public.trx_auth_session SET mfa_attempts = mfa_attempts + 1
                 WHERE company_id = $1 AND user_id = $2 AND id = $3
                   AND refresh_id IS NULL AND expires_at > now() AND mfa_attempts < 5
                 RETURNING user_id
             )
             SELECT u.mfa_secret_encrypted FROM public.dat_user u
             JOIN attempt ON attempt.user_id = u.id",
        )
        .bind(session.company_id)
        .bind(session.user_id)
        .bind(session.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(secret.flatten())
    }
}

#[async_trait]
impl AuditRepository for PgAuthRepository {
    async fn activity(&self, event: ActivityAudit) -> Result<(), Error> {
        let mut tx = self.scoped(event.company_id).await?;
        sqlx::query(
            "INSERT INTO public.log_activity
             (company_id, user_id, action, outcome, correlation_id, payload)
             VALUES ($1, $2, 'http.request', $3, $4, $5::text::jsonb)",
        )
        .bind(event.company_id)
        .bind(event.user_id)
        .bind(event.status.to_string())
        .bind(event.correlation_id)
        .bind(event.payload.to_string())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }

    async fn login(
        &self,
        session: AuthSession,
        method: AuthMethod,
        outcome: AuthOutcome,
    ) -> Result<(), Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let (method_name, action) = match method {
            AuthMethod::Local => (None, "auth.local"),
            AuthMethod::Hris => (Some("hris"), "auth.hris"),
            AuthMethod::Recovery => (Some("recovery"), "auth.recovery"),
        };
        let outcome_name = match outcome {
            AuthOutcome::Accepted => "accepted",
            AuthOutcome::FallbackUsed => "FALLBACK_USED",
            AuthOutcome::Denied => "denied",
            AuthOutcome::Unavailable => "unavailable",
            AuthOutcome::Blocked => "blocked",
        };
        if let Some(method_name) = method_name {
            sqlx::query(
                "INSERT INTO public.log_hris_auth (company_id, user_id, auth_method, outcome, correlation_id)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(session.company_id)
            .bind(session.user_id)
            .bind(method_name)
            .bind(outcome_name)
            .bind(session.id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
        sqlx::query(
            "INSERT INTO public.log_activity (company_id, user_id, action, outcome, correlation_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(session.company_id)
        .bind(session.user_id)
        .bind(action)
        .bind(outcome_name)
        .bind(session.id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }
}

#[async_trait]
impl SessionRepository for PgAuthRepository {
    async fn create(
        &self,
        session: AuthSession,
        refresh: Option<Uuid>,
        exp: u64,
        hris_hash: Option<String>,
    ) -> Result<(), Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let (verified, pending) = if refresh.is_some() {
            (hris_hash, None)
        } else {
            (None, hris_hash)
        };
        sqlx::query(
            "INSERT INTO public.trx_auth_session
                (id, company_id, user_id, refresh_id, expires_at, pending_hris_hash)
             VALUES ($1, $2, $3, $4, to_timestamp($5::double precision), $6)",
        )
        .bind(session.id)
        .bind(session.company_id)
        .bind(session.user_id)
        .bind(refresh)
        .bind(exp as f64)
        .bind(pending)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if let Some(hash) = verified {
            save_hris_recovery(&mut tx, session, hash).await?;
        }
        tx.commit().await.map_err(db_error)
    }

    async fn finish_mfa(
        &self,
        session: AuthSession,
        step: i64,
        encrypted_secret: &[u8],
        refresh: Uuid,
        exp: u64,
    ) -> Result<bool, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let updated = sqlx::query(
            "UPDATE public.dat_user SET mfa_last_step = $2
             WHERE id = $1 AND mfa_secret_encrypted = $3 AND mfa_last_step < $2",
        )
        .bind(session.user_id)
        .bind(step)
        .bind(encrypted_secret)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        if updated == 0 {
            tx.rollback().await.map_err(db_error)?;
            return Ok(false);
        }
        let pending_hash: Option<Option<String>> = sqlx::query_scalar(
            "SELECT pending_hris_hash FROM public.trx_auth_session
             WHERE id = $1 AND company_id = $2 AND user_id = $3
               AND refresh_id IS NULL AND expires_at > now()
             FOR UPDATE",
        )
        .bind(session.id)
        .bind(session.company_id)
        .bind(session.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(pending_hash) = pending_hash else {
            tx.rollback().await.map_err(db_error)?;
            return Ok(false);
        };
        sqlx::query(
            "UPDATE public.trx_auth_session SET refresh_id = $2,
             expires_at = to_timestamp($3::double precision), pending_hris_hash = NULL WHERE id = $1",
        )
        .bind(session.id)
        .bind(refresh)
        .bind(exp as f64)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if let Some(hash) = pending_hash {
            save_hris_recovery(&mut tx, session, hash).await?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(true)
    }

    async fn rotate(&self, session: AuthSession, old: Uuid, next: Uuid) -> Result<bool, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let updated = sqlx::query(
            "UPDATE public.trx_auth_session SET refresh_id = $5
             WHERE id = $1 AND company_id = $2 AND user_id = $3 AND refresh_id = $4 AND expires_at > now()",
        ).bind(session.id).bind(session.company_id).bind(session.user_id).bind(old).bind(next)
         .execute(&mut *tx).await.map_err(db_error)?.rows_affected();
        tx.commit().await.map_err(db_error)?;
        Ok(updated == 1)
    }

    async fn active(&self, session: AuthSession) -> Result<bool, Error> {
        let mut tx = self.scoped(session.company_id).await?;
        let active = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM public.trx_auth_session WHERE id = $1 AND company_id = $2
               AND user_id = $3 AND refresh_id IS NOT NULL AND expires_at > now())",
        )
        .bind(session.id)
        .bind(session.company_id)
        .bind(session.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(active)
    }

    async fn revoke(&self, session: AuthSession) -> Result<(), Error> {
        let mut tx = self.scoped(session.company_id).await?;
        sqlx::query("DELETE FROM public.trx_auth_session WHERE id = $1 AND company_id = $2 AND user_id = $3")
            .bind(session.id).bind(session.company_id).bind(session.user_id)
            .execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }
}
