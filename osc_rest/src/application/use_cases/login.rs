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
    pub async fn run(&self, input: LoginRequest) -> Result<LoginResponse, Error> {
        let auth = self.0;
        let password = Zeroizing::new(input.password);
        let username = input.username.trim();
        if username.is_empty()
            || username.len() > 256
            || password.is_empty()
            || password.len() > 1024
            || username.eq_ignore_ascii_case("root")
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
        let mut recover = false;
        let mut hris_hash = None;
        if let Some(url) = company.hris_url.filter(|_| user.is_hris_user) {
            let result = auth
                .hris
                .verify_credentials(&url, username, &password)
                .await;
            let outcome = match &result {
                Ok(HrisAuthResult::Accepted { .. }) => AuthOutcome::Accepted,
                Ok(HrisAuthResult::Rejected) => AuthOutcome::Denied,
                Err(HrisError::ServiceUnavailable | HrisError::InvalidResponse) => {
                    AuthOutcome::Unavailable
                }
                Err(HrisError::UnsafeEndpoint) => AuthOutcome::Blocked,
            };
            auth.audit.login(session, AuthMethod::Hris, outcome).await?;
            match result {
                Ok(HrisAuthResult::Accepted { .. }) => {
                    hris_hash = Some(auth.security.hash_password(password).await?);
                }
                Ok(HrisAuthResult::Rejected) => return Err(Error::Denied),
                Err(HrisError::UnsafeEndpoint) => return Err(Error::UnsafeHris),
                Err(HrisError::ServiceUnavailable | HrisError::InvalidResponse) => {
                    recover = true;
                    self.verify_stored(
                        session,
                        AuthMethod::Recovery,
                        user.hris_recovery_hash,
                        password,
                    )
                    .await?;
                }
            }
        } else {
            self.verify_stored(
                session,
                AuthMethod::Local,
                user.local_password_hash,
                password,
            )
            .await?;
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
            auth.sessions.create(session, None, exp, hris_hash).await?;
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
        auth.sessions
            .create(session, Some(refresh), exp, hris_hash)
            .await?;
        Ok(response)
    }

    async fn verify_stored(
        &self,
        session: AuthSession,
        method: AuthMethod,
        hash: Option<String>,
        password: Zeroizing<String>,
    ) -> Result<(), Error> {
        let valid = match hash {
            Some(hash) => self.0.security.verify_password(hash, password).await?,
            None => false,
        };
        let outcome = match (valid, method) {
            (false, _) => AuthOutcome::Denied,
            (true, AuthMethod::Recovery) => AuthOutcome::FallbackUsed,
            (true, _) => AuthOutcome::Accepted,
        };
        self.0.audit.login(session, method, outcome).await?;
        if valid {
            Ok(())
        } else {
            Err(Error::Denied)
        }
    }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
