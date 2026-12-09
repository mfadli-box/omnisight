use uuid::Uuid;

use super::audit::identify;
use zeroize::Zeroizing;

use crate::{
    application::{
        now, AuthService, LoginResponse, TokenKind, MFA_SECONDS, RECOVERY_NOTICE, REFRESH_SECONDS,
    },
    domain::{
        traits::hris_repository::{HrisAuthResult, HrisError},
        AuthMethod, AuthOutcome, AuthSession, Error,
    },
};

pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub company_id: Uuid,
}

pub struct LoginUseCase<'a>(pub &'a AuthService);

impl LoginUseCase<'_> {
    pub async fn run(
        &self,
        input: LoginRequest,
        recovery_password: Option<String>,
    ) -> Result<LoginResponse, Error> {
        let auth = self.0;
        let password = Zeroizing::new(input.password);
        let recovery_password = recovery_password.map(Zeroizing::new);
        let username = input.username.trim();
        if username.is_empty()
            || username.len() > 256
            || password.len() > 1024
            || recovery_password
                .as_ref()
                .is_some_and(|value| value.len() > 1024)
        {
            return Err(Error::Denied);
        }

        let company = auth
            .users
            .company(input.company_id)
            .await?
            .ok_or(Error::Denied)?;
        identify(company.id, None);
        let user = auth
            .users
            .login_user(input.company_id, username)
            .await?
            .ok_or(Error::Denied)?;
        let session = AuthSession {
            id: Uuid::new_v4(),
            user_id: user.id,
            company_id: input.company_id,
        };
        let recover = if let Some(url) = company.hris_url {
            if password.is_empty() {
                return Err(Error::Denied);
            }
            let (outcome, decision) = match auth
                .hris
                .verify_credentials(&url, username, &password)
                .await
            {
                Ok(HrisAuthResult::Accepted { .. }) => (AuthOutcome::Accepted, Ok(false)),
                Ok(HrisAuthResult::Rejected) => (AuthOutcome::Denied, Err(Error::Denied)),
                Err(HrisError::ServiceUnavailable) => (AuthOutcome::Unavailable, Ok(true)),
                Err(HrisError::UnsafeEndpoint) => (AuthOutcome::Blocked, Err(Error::UnsafeHris)),
                Err(HrisError::InvalidResponse) => (AuthOutcome::Blocked, Err(Error::Internal)),
            };
            auth.audit.login(session, AuthMethod::Hris, outcome).await?;
            decision?
        } else {
            true
        };

        if recover {
            let candidate = match recovery_password {
                Some(candidate) if candidate.is_empty() => {
                    return Ok(LoginResponse::RecoveryRequired {
                        notice: RECOVERY_NOTICE,
                        fallback_notice: true,
                        mfa_required: false,
                    });
                }
                Some(candidate) => candidate,
                None => password,
            };
            let valid = match user.backup_password_hash {
                Some(hash) if !candidate.is_empty() => {
                    auth.security.verify_password(hash, candidate).await?
                }
                _ => false,
            };
            let outcome = if valid {
                AuthOutcome::FallbackUsed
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

        identify(session.company_id, Some(session.user_id));
        let now = now()?;
        if user.mfa_secret_encrypted.is_some() {
            let exp = now + MFA_SECONDS;
            let challenge_token = auth.sign(
                session,
                TokenKind::Mfa,
                session.id,
                exp,
                recover,
                Vec::new(),
            )?;
            auth.sessions.create(session, None, exp).await?;
            return Ok(LoginResponse::MfaRequired {
                challenge_token,
                temp_session_id: session.id,
                notice: recover.then_some(RECOVERY_NOTICE),
                fallback_notice: recover,
                mfa_required: true,
            });
        }
        let exp = now + REFRESH_SECONDS;
        let refresh = Uuid::new_v4();
        let response = auth.tokens(session, refresh, exp, now, recover).await?;
        auth.sessions.create(session, Some(refresh), exp).await?;
        Ok(response)
    }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
