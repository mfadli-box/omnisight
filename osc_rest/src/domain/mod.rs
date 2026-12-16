pub mod entities;
pub mod traits;

use async_trait::async_trait;
use uuid::Uuid;

pub struct User {
    pub id: Uuid,
    pub local_password_hash: Option<String>,
    pub hris_recovery_hash: Option<String>,
    pub is_hris_user: bool,
    pub mfa_secret_encrypted: Option<Vec<u8>>,
}

pub struct Company {
    pub id: Uuid,
    pub hris_url: Option<String>,
}

#[derive(Clone, Copy)]
pub struct AuthSession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub company_id: Uuid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Denied,
    Forbidden,
    UnsafeHris,
    Unavailable,
    Internal,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn company(&self, id: Uuid) -> Result<Option<Company>, Error>;
    async fn login_user(&self, company: Uuid, username: &str) -> Result<Option<User>, Error>;
    async fn member(&self, session: AuthSession) -> Result<bool, Error>;
    async fn roles(&self, session: AuthSession) -> Result<Vec<String>, Error>;
    async fn role_ids(&self, session: AuthSession) -> Result<Vec<Uuid>, Error>;
    async fn claim_mfa_attempt(&self, session: AuthSession) -> Result<Option<Vec<u8>>, Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMethod {
    Local,
    Hris,
    Recovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    Accepted,
    FallbackUsed,
    Denied,
    Unavailable,
    Blocked,
}

pub struct ActivityAudit {
    pub user_id: Uuid,
    pub company_id: Uuid,
    pub correlation_id: Uuid,
    pub status: u16,
    pub payload: serde_json::Value,
}

#[async_trait]
pub trait AuditRepository: Send + Sync {
    async fn activity(&self, event: ActivityAudit) -> Result<(), Error>;
    async fn login(
        &self,
        session: AuthSession,
        method: AuthMethod,
        outcome: AuthOutcome,
    ) -> Result<(), Error>;
}

#[async_trait]
pub trait SessionRepository: Send + Sync {
    async fn create(
        &self,
        session: AuthSession,
        refresh: Option<Uuid>,
        exp: u64,
        hris_hash: Option<String>,
    ) -> Result<(), Error>;
    async fn finish_mfa(
        &self,
        session: AuthSession,
        step: i64,
        encrypted_secret: &[u8],
        refresh: Uuid,
        exp: u64,
    ) -> Result<bool, Error>;
    async fn rotate(&self, session: AuthSession, old: Uuid, next: Uuid) -> Result<bool, Error>;
    async fn active(&self, session: AuthSession) -> Result<bool, Error>;
    async fn revoke(&self, session: AuthSession) -> Result<(), Error>;
}
