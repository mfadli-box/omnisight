use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    application::{
        use_cases::platform::{
            PlatformCompany, PlatformError, PlatformStore, RootCredentials, UpdateCompany,
        },
        Claims,
    },
    domain::Error,
};

#[derive(Clone)]
pub struct PgPlatform(pub PgPool);

fn database_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(|err| err.code())
        .as_deref()
        == Some("42501")
    {
        Error::Denied
    } else {
        Error::Internal
    }
}

fn company_write_error(error: sqlx::Error) -> PlatformError {
    if error
        .as_database_error()
        .is_some_and(|db| db.is_unique_violation())
    {
        PlatformError::Conflict
    } else {
        PlatformError::Auth(database_error(error))
    }
}

#[async_trait]
impl PlatformStore for PgPlatform {
    async fn credentials(&self) -> Result<Option<RootCredentials>, Error> {
        let row: Option<(Uuid, String, Vec<u8>)> =
            sqlx::query_as("SELECT * FROM public.platform_login_account()")
                .fetch_optional(&self.0)
                .await
                .map_err(database_error)?;
        Ok(
            row.map(|(id, password_hash, encrypted_mfa)| RootCredentials {
                id,
                password_hash,
                encrypted_mfa,
            }),
        )
    }

    async fn login(
        &self,
        root: &RootCredentials,
        step: i64,
        claims: &Claims,
    ) -> Result<bool, Error> {
        sqlx::query_scalar("SELECT public.platform_login_finish($1, $2, $3, $4, $5, $6)")
            .bind(root.id)
            .bind(&root.password_hash)
            .bind(&root.encrypted_mfa)
            .bind(step)
            .bind(claims.sid)
            .bind(claims.jti)
            .fetch_one(&self.0)
            .await
            .map_err(database_error)
    }

    async fn companies(&self, claims: &Claims) -> Result<Vec<PlatformCompany>, Error> {
        let rows: Vec<(Uuid, String, String, bool, Option<String>)> =
            sqlx::query_as("SELECT * FROM public.platform_companies($1, $2, $3)")
                .bind(claims.sub)
                .bind(claims.sid)
                .bind(claims.jti)
                .fetch_all(&self.0)
                .await
                .map_err(database_error)?;
        Ok(rows
            .into_iter()
            .map(
                |(company_id, code, name, is_active, hris_url)| PlatformCompany {
                    company_id,
                    code,
                    name,
                    is_active,
                    hris_url,
                },
            )
            .collect())
    }

    async fn create_company(
        &self,
        claims: &Claims,
        company: (&str, &str, Option<&str>),
        admin: (&str, &str, &str),
    ) -> Result<Uuid, PlatformError> {
        sqlx::query_scalar(
            "SELECT public.platform_create_company($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(claims.sub)
        .bind(claims.sid)
        .bind(claims.jti)
        .bind(company.0)
        .bind(company.1)
        .bind(company.2)
        .bind(admin.0)
        .bind(admin.1)
        .bind(admin.2)
        .fetch_one(&self.0)
        .await
        .map_err(company_write_error)
    }

    async fn create_tenant_super_admin(
        &self,
        claims: &Claims,
        target: Uuid,
        admin: (&str, &str, &str),
    ) -> Result<Uuid, PlatformError> {
        let account: Option<Uuid> = sqlx::query_scalar(
            "SELECT public.platform_create_tenant_super_admin($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(claims.sub)
        .bind(claims.sid)
        .bind(claims.jti)
        .bind(target)
        .bind(admin.0)
        .bind(admin.1)
        .bind(admin.2)
        .fetch_one(&self.0)
        .await
        .map_err(company_write_error)?;
        account.ok_or(PlatformError::NotFound)
    }

    async fn update_company(
        &self,
        claims: &Claims,
        target: Uuid,
        input: UpdateCompany,
    ) -> Result<(), PlatformError> {
        let updated: bool = sqlx::query_scalar(
            "SELECT public.platform_update_company($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(claims.sub)
        .bind(claims.sid)
        .bind(claims.jti)
        .bind(target)
        .bind(input.code)
        .bind(input.name)
        .bind(input.hris_url.as_ref().and_then(Option::as_deref))
        .bind(input.hris_url.is_some())
        .bind(input.is_active)
        .fetch_one(&self.0)
        .await
        .map_err(company_write_error)?;
        if !updated {
            return Err(PlatformError::NotFound);
        }
        Ok(())
    }

    async fn logout(&self, claims: &Claims) -> Result<(), Error> {
        sqlx::query("SELECT public.platform_logout($1, $2, $3)")
            .bind(claims.sub)
            .bind(claims.sid)
            .bind(claims.jti)
            .execute(&self.0)
            .await
            .map_err(database_error)?;
        Ok(())
    }
}
