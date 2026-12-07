use async_trait::async_trait;
use uuid::Uuid;

pub struct User {
    pub id: Uuid,
    pub backup_password_hash: Option<String>,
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

pub enum HrisResult {
    Accepted,
    Rejected,
    Unavailable,
    Unsafe,
    InvalidResponse,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn company(&self, id: Uuid) -> Result<Option<Company>, Error>;
    async fn login_user(&self, company: Uuid, username: &str) -> Result<Option<User>, Error>;
    async fn member(&self, session: AuthSession) -> Result<bool, Error>;
    async fn claim_mfa_attempt(&self, session: AuthSession) -> Result<Option<Vec<u8>>, Error>;
}

#[async_trait]
pub trait HrisClient: Send + Sync {
    async fn authenticate(&self, url: &str, username: &str, password: &str) -> HrisResult;
}

#[derive(Clone, Copy)]
pub enum AuthMethod {
    Hris,
    Recovery,
}

#[derive(Clone, Copy)]
pub enum AuthOutcome {
    Accepted,
    Denied,
    Unavailable,
    Blocked,
}

#[async_trait]
pub trait AuditRepository: Send + Sync {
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
