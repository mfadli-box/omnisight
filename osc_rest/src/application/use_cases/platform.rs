use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    application::{now, Claims, Security, TokenKind},
    domain::{traits::hris_repository::HrisClient, Error},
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
    admin_username: String,
    admin_name: String,
    admin_password: String,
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
        let password = Zeroizing::new(input.admin_password);
        let code = input.code.trim().to_ascii_uppercase();
        let name = input.name.trim();
        let username = input.admin_username.trim().to_ascii_lowercase();
        let admin_name = input.admin_name.trim();
        if !valid_identifier(&code, 32)
            || !valid_identifier(&username, 64)
            || username == "root"
            || !valid_name(name)
            || !valid_name(admin_name)
            || !(12..=1024).contains(&password.len())
            || input
                .hris_url
                .as_ref()
                .is_some_and(|url| !self.hris.endpoint_allowed(url))
        {
            return Err(PlatformError::Invalid);
        }
        let hash = self
            .security
            .hash_password(password)
            .await
            .map_err(PlatformError::Auth)?;
        self.store
            .create_company(
                &claims,
                (&code, name, input.hris_url.as_deref()),
                (&username, admin_name, &hash),
            )
            .await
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
}
