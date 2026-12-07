use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::domain::{
    AuditRepository, AuthMethod, AuthOutcome, AuthSession, Error, HrisClient, HrisResult,
    SessionRepository, UserRepository,
};

const ACCESS_SECONDS: u64 = 300;
const MFA_SECONDS: u64 = 180;
const REFRESH_SECONDS: u64 = 604_800;
const RECOVERY_NOTICE: &str = "recovery_mode";

#[derive(Deserialize)]
pub struct LoginInput {
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub recovery_password: String,
}

#[derive(Deserialize)]
pub struct MfaInput {
    pub challenge_token: String,
    pub code: String,
}

#[derive(Deserialize)]
pub struct RefreshInput {
    pub refresh_token: String,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginResponse {
    RecoveryRequired {
        notice: &'static str,
    },
    MfaRequired {
        challenge_token: String,
        notice: Option<&'static str>,
    },
    Authenticated {
        access_token: String,
        refresh_token: String,
        notice: Option<&'static str>,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Access,
    Refresh,
    Mfa,
}

#[derive(Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub company_id: Uuid,
    pub sid: Uuid,
    pub jti: Uuid,
    pub kind: TokenKind,
    pub exp: u64,
    pub iss: String,
    pub aud: String,
    pub recovery: bool,
}

impl Claims {
    pub fn session(&self) -> AuthSession {
        AuthSession {
            id: self.sid,
            user_id: self.sub,
            company_id: self.company_id,
        }
    }
}

#[async_trait]
pub trait Security: Send + Sync {
    async fn verify_password(
        &self,
        hash: String,
        password: Zeroizing<String>,
    ) -> Result<bool, Error>;
    fn verify_totp(
        &self,
        user: Uuid,
        secret: &[u8],
        code: &str,
        now: u64,
    ) -> Result<Option<i64>, Error>;
    fn sign(&self, claims: Claims) -> Result<String, Error>;
    fn decode(&self, token: &str, kind: TokenKind) -> Result<Claims, Error>;
}

pub struct AuthService {
    pub users: Arc<dyn UserRepository>,
    pub hris: Arc<dyn HrisClient>,
    pub audit: Arc<dyn AuditRepository>,
    pub sessions: Arc<dyn SessionRepository>,
    pub security: Arc<dyn Security>,
}

pub struct LoginUseCase<'a>(pub &'a AuthService);
pub struct MfaVerifyUseCase<'a>(pub &'a AuthService);
pub struct RefreshTokenUseCase<'a>(pub &'a AuthService);

fn now() -> Result<u64, Error> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Internal)?
        .as_secs())
}

impl AuthService {
    fn sign(
        &self,
        session: AuthSession,
        kind: TokenKind,
        jti: Uuid,
        exp: u64,
        recovery: bool,
    ) -> Result<String, Error> {
        self.security.sign(Claims {
            sub: session.user_id,
            company_id: session.company_id,
            sid: session.id,
            kind,
            exp,
            jti,
            iss: "omnisight".into(),
            aud: "omnisight-rest".into(),
            recovery,
        })
    }

    fn tokens(
        &self,
        session: AuthSession,
        refresh: Uuid,
        exp: u64,
        now: u64,
        recovery: bool,
    ) -> Result<LoginResponse, Error> {
        Ok(LoginResponse::Authenticated {
            access_token: self.sign(
                session,
                TokenKind::Access,
                Uuid::new_v4(),
                exp.min(now + ACCESS_SECONDS),
                recovery,
            )?,
            refresh_token: self.sign(session, TokenKind::Refresh, refresh, exp, recovery)?,
            notice: recovery.then_some(RECOVERY_NOTICE),
        })
    }

    pub async fn authorize(&self, company: Uuid, token: &str) -> Result<AuthSession, Error> {
        let session = self.security.decode(token, TokenKind::Access)?.session();
        if session.company_id != company || !self.users.member(session).await? {
            return Err(Error::Forbidden);
        }
        if !self.sessions.active(session).await? {
            return Err(Error::Denied);
        }
        Ok(session)
    }

    async fn tenant_claims(
        &self,
        company: Uuid,
        token: &str,
        kind: TokenKind,
    ) -> Result<Claims, Error> {
        let claims = self.security.decode(token, kind)?;
        if claims.company_id != company || !self.users.member(claims.session()).await? {
            return Err(Error::Forbidden);
        }
        Ok(claims)
    }
}

impl LoginUseCase<'_> {
    pub async fn run(&self, company_id: Uuid, input: LoginInput) -> Result<LoginResponse, Error> {
        let auth = self.0;
        let password = Zeroizing::new(input.password);
        let recovery_password = Zeroizing::new(input.recovery_password);
        let username = input.username.trim();
        if username.is_empty()
            || username.len() > 256
            || password.len() > 1024
            || recovery_password.len() > 1024
        {
            return Err(Error::Denied);
        }
        let company = auth.users.company(company_id).await?.ok_or(Error::Denied)?;
        let user = auth
            .users
            .login_user(company.id, username)
            .await?
            .ok_or(Error::Denied)?;
        let session = AuthSession {
            id: Uuid::new_v4(),
            user_id: user.id,
            company_id,
        };
        let recover = match company.hris_url {
            Some(url) => {
                if password.is_empty() {
                    return Err(Error::Denied);
                }
                let (outcome, decision) =
                    match auth.hris.authenticate(&url, username, &password).await {
                        HrisResult::Accepted => (AuthOutcome::Accepted, Ok(false)),
                        HrisResult::Rejected => (AuthOutcome::Denied, Err(Error::Denied)),
                        HrisResult::Unavailable => (AuthOutcome::Unavailable, Ok(true)),
                        HrisResult::Unsafe => (AuthOutcome::Blocked, Err(Error::UnsafeHris)),
                        HrisResult::InvalidResponse => (AuthOutcome::Blocked, Err(Error::Internal)),
                    };
                auth.audit.login(session, AuthMethod::Hris, outcome).await?;
                decision?
            }
            None => true,
        };
        if recover {
            if recovery_password.is_empty() {
                return Ok(LoginResponse::RecoveryRequired {
                    notice: RECOVERY_NOTICE,
                });
            }
            let valid = match user.backup_password_hash {
                Some(hash) => {
                    auth.security
                        .verify_password(hash, recovery_password)
                        .await?
                }
                _ => false,
            };
            let outcome = if valid {
                AuthOutcome::Accepted
            } else {
                AuthOutcome::Denied
            };
            auth.audit
                .login(session, AuthMethod::Recovery, outcome)
                .await?;
            if !valid {
                return Err(Error::Denied);
            }
        }

        let now = now()?;
        if user.mfa_secret_encrypted.is_some() {
            let exp = now + MFA_SECONDS;
            let challenge_token = auth.sign(session, TokenKind::Mfa, session.id, exp, recover)?;
            auth.sessions.create(session, None, exp).await?;
            return Ok(LoginResponse::MfaRequired {
                challenge_token,
                notice: recover.then_some(RECOVERY_NOTICE),
            });
        }
        let exp = now + REFRESH_SECONDS;
        let refresh = Uuid::new_v4();
        let response = auth.tokens(session, refresh, exp, now, recover)?;
        auth.sessions.create(session, Some(refresh), exp).await?;
        Ok(response)
    }
}

impl MfaVerifyUseCase<'_> {
    pub async fn run(&self, company: Uuid, input: MfaInput) -> Result<LoginResponse, Error> {
        let auth = self.0;
        let claims = auth
            .tenant_claims(company, &input.challenge_token, TokenKind::Mfa)
            .await?;
        let session = claims.session();
        let secret = auth
            .users
            .claim_mfa_attempt(session)
            .await?
            .ok_or(Error::Denied)?;
        let now = now()?;
        let step = auth
            .security
            .verify_totp(session.user_id, &secret, &input.code, now)?
            .ok_or(Error::Denied)?;
        let exp = now + REFRESH_SECONDS;
        let refresh = Uuid::new_v4();
        let response = auth.tokens(session, refresh, exp, now, claims.recovery)?;
        if !auth
            .sessions
            .finish_mfa(session, step, &secret, refresh, exp)
            .await?
        {
            return Err(Error::Denied);
        }
        Ok(response)
    }
}

impl RefreshTokenUseCase<'_> {
    pub async fn run(&self, company: Uuid, input: RefreshInput) -> Result<LoginResponse, Error> {
        let auth = self.0;
        let claims = auth
            .tenant_claims(company, &input.refresh_token, TokenKind::Refresh)
            .await?;
        let session = claims.session();
        let next = Uuid::new_v4();
        let response = auth.tokens(session, next, claims.exp, now()?, claims.recovery)?;
        if !auth.sessions.rotate(session, claims.jti, next).await? {
            return Err(Error::Denied);
        }
        Ok(response)
    }
}
