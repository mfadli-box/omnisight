use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use ring::rand::{SecureRandom, SystemRandom};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::domain::entities::pam::{
    CreatePamAssetRequest, PamAssetDTO, PamCredential, PamError, PamProtocol, PamSessionDTO,
};

pub struct PamRepository(pub PgPool);
pub(crate) struct Vault(Aes256Gcm);

impl Vault {
    pub(crate) fn new(key: &[u8]) -> Result<Self, PamError> {
        Aes256Gcm::new_from_slice(key)
            .map(Self)
            .map_err(|_| PamError::Invalid)
    }

    fn seal(
        &self,
        tenant: Uuid,
        id: Uuid,
        credential: &PamCredential,
    ) -> Result<Vec<u8>, PamError> {
        let clear = Zeroizing::new(serde_json::to_vec(credential).map_err(|_| PamError::Invalid)?);
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| PamError::Unavailable)?;
        let ciphertext = self
            .0
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &clear,
                    aad: &aad(tenant, id),
                },
            )
            .map_err(|_| PamError::Unavailable)?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    fn open(&self, tenant: Uuid, id: Uuid, sealed: &[u8]) -> Result<PamCredential, PamError> {
        let (nonce, ciphertext) = sealed.split_at_checked(12).ok_or(PamError::Unavailable)?;
        let clear = Zeroizing::new(
            self.0
                .decrypt(
                    Nonce::from_slice(nonce),
                    Payload {
                        msg: ciphertext,
                        aad: &aad(tenant, id),
                    },
                )
                .map_err(|_| PamError::Unavailable)?,
        );
        serde_json::from_slice(&clear).map_err(|_| PamError::Unavailable)
    }
}

fn aad(tenant: Uuid, vault: Uuid) -> [u8; 32] {
    let mut out = [0; 32];
    out[..16].copy_from_slice(tenant.as_bytes());
    out[16..].copy_from_slice(vault.as_bytes());
    out
}

type AssetRow = (
    Uuid,
    Uuid,
    String,
    String,
    String,
    i32,
    String,
    String,
    bool,
);

fn asset(row: AssetRow) -> Result<PamAssetDTO, PamError> {
    Ok(PamAssetDTO {
        asset_id: row.0,
        company_id: row.1,
        name: row.2,
        asset_type: row.3,
        host_ip: row.4.parse().map_err(|_| PamError::Unavailable)?,
        port: row.5.try_into().map_err(|_| PamError::Unavailable)?,
        protocol: PamProtocol::parse(&row.6).ok_or(PamError::Unavailable)?,
        auth_type: row.7,
        is_active: row.8,
    })
}

const COLUMNS: &str =
    "asset_id, company_id, name, asset_type, host(host_ip), port, protocol, auth_type, is_active";

impl PamRepository {
    async fn scoped(&self, company: Uuid) -> sqlx::Result<Transaction<'_, Postgres>> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
            .bind(company.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    pub(crate) async fn assets(
        &self,
        company: Uuid,
        after: Uuid,
        limit: u32,
    ) -> Result<Vec<PamAssetDTO>, PamError> {
        let mut tx = self.scoped(company).await?;
        let rows = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM public.dat_pam_assets WHERE company_id = $1 AND asset_id > $2 ORDER BY asset_id LIMIT $3",
        ))).bind(company).bind(after).bind(i64::from(limit)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        rows.into_iter().map(asset).collect()
    }

    pub(crate) async fn create(
        &self,
        company: Uuid,
        input: CreatePamAssetRequest,
        vault: &Vault,
    ) -> Result<PamAssetDTO, PamError> {
        let mut tx = self.scoped(company).await?;
        let vault_id = if let Some(credential) = &input.credential {
            let id = Uuid::new_v4();
            sqlx::query("INSERT INTO public.dat_pam_vault (vault_id, company_id, ciphertext) VALUES ($1,$2,$3)")
                .bind(id).bind(company).bind(vault.seal(company, id, credential)?).execute(&mut *tx).await?;
            Some(id)
        } else {
            None
        };
        let row = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
            "INSERT INTO public.dat_pam_assets
             (asset_id, company_id, name, asset_type, host_ip, port, protocol, auth_type, credential_vault_id)
             VALUES ($1,$2,$3,$4,$5::text::inet,$6,$7,$8,$9) RETURNING {COLUMNS}"
        ))).bind(Uuid::new_v4()).bind(company).bind(input.name.trim()).bind(input.asset_type)
            .bind(input.host_ip.to_canonical().to_string()).bind(i32::from(input.port)).bind(input.protocol.code())
            .bind(if vault_id.is_some() { "password" } else { "none" }).bind(vault_id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        asset(row)
    }

    pub(crate) async fn reserve(
        &self,
        company: Uuid,
        user: Uuid,
        asset_id: Uuid,
        vault: &Vault,
    ) -> Result<(PamAssetDTO, PamSessionDTO, Option<PamCredential>), PamError> {
        let mut tx = self.scoped(company).await?;
        let row = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM public.dat_pam_assets WHERE company_id = $1 AND asset_id = $2 AND is_active",
        ))).bind(company).bind(asset_id).fetch_optional(&mut *tx).await?.ok_or(PamError::NotFound)?;
        let model = asset(row)?;
        let sealed: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
            "SELECT v.vault_id, v.ciphertext FROM public.dat_pam_assets a JOIN public.dat_pam_vault v
             ON v.company_id = a.company_id AND v.vault_id = a.credential_vault_id
             WHERE a.company_id = $1 AND a.asset_id = $2 AND a.is_active",
        ).bind(company).bind(asset_id).fetch_optional(&mut *tx).await?;
        let credential = sealed
            .map(|(id, sealed)| vault.open(company, id, &sealed))
            .transpose()?;
        if model.auth_type == "password" && credential.is_none() {
            return Err(PamError::Unavailable);
        }
        let session_id = Uuid::new_v4();
        let started_at = sqlx::query_scalar(
            "INSERT INTO public.trx_pam_sessions (session_id,company_id,user_id,asset_id,protocol,status)
             VALUES ($1,$2,$3,$4,$5,'provisioning') RETURNING started_at",
        ).bind(session_id).bind(company).bind(user).bind(asset_id).bind(model.protocol.code()).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        let session = PamSessionDTO {
            session_id,
            company_id: company,
            user_id: user,
            asset_id,
            protocol: model.protocol,
            started_at,
            status: "provisioning",
        };
        Ok((model, session, credential))
    }

    pub(crate) async fn ready(
        &self,
        session: &PamSessionDTO,
        container_id: &str,
    ) -> Result<(), PamError> {
        let mut tx = self.scoped(session.company_id).await?;
        let result = sqlx::query(
            "UPDATE public.trx_pam_sessions SET status = 'ready', container_id = $4
             WHERE company_id = $1 AND user_id = $2 AND session_id = $3 AND status = 'provisioning'",
        ).bind(session.company_id).bind(session.user_id).bind(session.session_id).bind(container_id).execute(&mut *tx).await?;
        tx.commit().await?;
        if result.rows_affected() == 0 {
            return Err(PamError::Conflict);
        }
        Ok(())
    }

    pub(crate) async fn active(
        &self,
        company: Uuid,
        user: Uuid,
        id: Uuid,
    ) -> Result<bool, PamError> {
        Ok(self.active_protocol(company, user, id).await?.is_some())
    }

    pub(crate) async fn active_protocol(
        &self,
        company: Uuid,
        user: Uuid,
        id: Uuid,
    ) -> Result<Option<PamProtocol>, PamError> {
        let mut tx = self.scoped(company).await?;
        let result: Option<String> = sqlx::query_scalar(
            "SELECT s.protocol FROM public.trx_pam_sessions s JOIN public.dat_pam_assets a
             USING (company_id, asset_id) WHERE s.company_id = $1 AND s.user_id = $2 AND s.session_id = $3
             AND s.status = 'ready' AND s.started_at > now() - interval '1 hour' AND a.is_active",
        ).bind(company).bind(user).bind(id).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        result
            .map(|code| PamProtocol::parse(&code).ok_or(PamError::Unavailable))
            .transpose()
    }

    pub(crate) async fn finish(
        &self,
        company: Uuid,
        user: Uuid,
        id: Uuid,
        failed: bool,
    ) -> Result<bool, PamError> {
        let mut tx = self.scoped(company).await?;
        let result = sqlx::query(
            "UPDATE public.trx_pam_sessions SET status = $4, ended_at = now()
             WHERE company_id = $1 AND user_id = $2 AND session_id = $3 AND status IN ('ready','provisioning')",
        ).bind(company).bind(user).bind(id).bind(if failed { "failed" } else { "closed" })
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result.rows_affected() != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pam_vault_binds_credential_to_company_and_record() {
        let cipher = Vault::new(&[42; 32]).unwrap();
        let (company, id) = (Uuid::new_v4(), Uuid::new_v4());
        let input = PamCredential {
            username: "fixture".into(),
            password: Zeroizing::new("fixture-only-value".into()),
        };
        let sealed = cipher.seal(company, id, &input).unwrap();
        assert!(!sealed
            .windows(input.password.len())
            .any(|v| v == input.password.as_bytes()));
        assert!(cipher.open(company, Uuid::new_v4(), &sealed).is_err());
        assert!(cipher.open(Uuid::new_v4(), id, &sealed).is_err());
        assert!(cipher.open(company, id, &sealed).is_ok());
    }
}
