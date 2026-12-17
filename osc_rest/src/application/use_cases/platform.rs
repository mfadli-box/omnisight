use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    application::{now, Claims, Security, TokenKind},
    domain::{entities::rbac::nullable, traits::hris_repository::HrisClient, Error},
};

pub struct RootCredentials {
    pub id: Uuid,
    pub password_hash: String,
    pub encrypted_mfa: Vec<u8>,
}

#[derive(Serialize)]
pub struct PlatformCompany {
    pub company_id: Uuid,
    pub code: String,
    pub name: String,
    pub is_active: bool,
    pub hris_url: Option<String>,
}

#[async_trait]
pub trait PlatformStore: Send + Sync {
    async fn credentials(&self) -> Result<Option<RootCredentials>, Error>;
    async fn login(
        &self,
        root: &RootCredentials,
        step: i64,
        claims: &Claims,
    ) -> Result<bool, Error>;
    async fn companies(&self, claims: &Claims) -> Result<Vec<PlatformCompany>, Error>;
    async fn create_company(
        &self,
        claims: &Claims,
        company: (&str, &str, Option<&str>),
        admin: (&str, &str, &str),
    ) -> Result<Uuid, PlatformError>;
    async fn create_tenant_super_admin(
        &self,
        claims: &Claims,
        target: Uuid,
        admin: (&str, &str, &str),
    ) -> Result<Uuid, PlatformError>;
    async fn update_company(
        &self,
        claims: &Claims,
        target: Uuid,
        input: UpdateCompany,
    ) -> Result<(), PlatformError>;
    async fn logout(&self, claims: &Claims) -> Result<(), Error>;
}

pub struct PlatformService {
    pub store: Arc<dyn PlatformStore>,
    pub security: Arc<dyn Security>,
    pub hris: Arc<dyn HrisClient>,
}

#[derive(Deserialize)]
pub struct CreateCompany {
    code: String,
    name: String,
    hris_url: Option<String>,
    #[serde(flatten)]
    admin: TenantAdminInput,
}

#[derive(Deserialize)]
pub struct TenantAdminInput {
    admin_username: String,
    admin_name: String,
    admin_password: Zeroizing<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateCompany {
    pub code: Option<String>,
    pub name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub hris_url: Option<Option<String>>,
    pub is_active: Option<bool>,
}

impl PlatformService {
    pub async fn login(&self, password: String, mfa_code: String) -> Result<String, Error> {
        let password = Zeroizing::new(password);
        let mfa_code = Zeroizing::new(mfa_code);
        if !(12..=1024).contains(&password.len())
            || mfa_code.len() != 6
            || !mfa_code.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(Error::Denied);
        }
        let root = self.store.credentials().await?.ok_or(Error::Denied)?;
        if !self
            .security
            .verify_password(root.password_hash.clone(), password)
            .await?
        {
            return Err(Error::Denied);
        }
        let now = now()?;
        let step = self
            .security
            .verify_totp(root.id, &root.encrypted_mfa, &mfa_code, now)?
            .ok_or(Error::Denied)?;
        let claims = Claims {
            sub: root.id,
            company_id: Uuid::nil(),
            sid: Uuid::new_v4(),
            jti: Uuid::new_v4(),
            kind: TokenKind::Platform,
            exp: now + 600,
            iss: "omnisight".into(),
            aud: "omnisight-rest".into(),
            recovery: false,
            roles: Vec::new(),
        };
        let token = self.security.sign(claims.clone())?;
        if !self.store.login(&root, step, &claims).await? {
            return Err(Error::Denied);
        }
        Ok(token)
    }

    pub fn claims(&self, token: &str) -> Result<Claims, Error> {
        self.security.decode(token, TokenKind::Platform)
    }

    pub async fn create_company(
        &self,
        claims: Claims,
        input: CreateCompany,
    ) -> Result<Uuid, PlatformError> {
        let code = input.code.trim().to_ascii_uppercase();
        let name = input.name.trim();
        if !valid_identifier(&code, 32)
            || !valid_name(name)
            || input
                .hris_url
                .as_ref()
                .is_some_and(|url| !self.hris.endpoint_allowed(url))
        {
            return Err(PlatformError::Invalid);
        }
        let (username, admin_name, hash) = self.prepare_admin(input.admin).await?;
        self.store
            .create_company(
                &claims,
                (&code, name, input.hris_url.as_deref()),
                (&username, &admin_name, &hash),
            )
            .await
    }

    pub async fn create_tenant_super_admin(
        &self,
        claims: Claims,
        target: Uuid,
        input: TenantAdminInput,
    ) -> Result<Uuid, PlatformError> {
        let (username, name, hash) = self.prepare_admin(input).await?;
        self.store
            .create_tenant_super_admin(&claims, target, (&username, &name, &hash))
            .await
    }

    async fn prepare_admin(
        &self,
        input: TenantAdminInput,
    ) -> Result<(String, String, String), PlatformError> {
        let password = input.admin_password;
        let username = input.admin_username.trim().to_ascii_lowercase();
        let name = input.admin_name.trim();
        if !valid_identifier(&username, 64)
            || username == "root"
            || !valid_name(name)
            || !(12..=1024).contains(&password.len())
        {
            return Err(PlatformError::Invalid);
        }
        let hash = self
            .security
            .hash_password(password)
            .await
            .map_err(PlatformError::Auth)?;
        Ok((username, name.to_owned(), hash))
    }

    pub async fn update_company(
        &self,
        claims: Claims,
        target: Uuid,
        mut input: UpdateCompany,
    ) -> Result<(), PlatformError> {
        input.code = input.code.map(|code| code.trim().to_ascii_uppercase());
        input.name = input.name.map(|name| name.trim().to_owned());
        if (input.code.is_none()
            && input.name.is_none()
            && input.hris_url.is_none()
            && input.is_active.is_none())
            || input
                .code
                .as_deref()
                .is_some_and(|code| !valid_identifier(code, 32))
            || input.name.as_deref().is_some_and(|name| !valid_name(name))
            || input
                .hris_url
                .as_ref()
                .and_then(Option::as_deref)
                .is_some_and(|url| url.len() > 2048 || !self.hris.endpoint_allowed(url))
        {
            return Err(PlatformError::Invalid);
        }
        self.store.update_company(&claims, target, input).await
    }
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 160 && !value.chars().any(char::is_control)
}

pub enum PlatformError {
    Auth(Error),
    Conflict,
    Invalid,
    NotFound,
}
