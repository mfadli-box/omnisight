use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use argon2::{
    password_hash::{PasswordHasher, SaltString},
    Argon2,
};
use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;
use crate::{
    domain::{
        traits::hris_repository::{HrisAuthResult, HrisClient, HrisError},
        ActivityAudit, AuditRepository, AuthMethod, AuthOutcome, Company, SessionRepository, User,
        UserRepository,
    },
    infrastructure::{
        hris_client::HrisClientImpl,
        security::{totp, Crypto},
    },
};

#[derive(Default)]
struct Store {
    hash: Option<String>,
    secret: Option<Vec<u8>>,
    member: AtomicBool,
    refresh: Mutex<Option<Uuid>>,
}

#[async_trait]
impl UserRepository for Store {
    async fn company(&self, id: Uuid) -> Result<Option<Company>, Error> {
        Ok(Some(Company {
            id,
            hris_url: Some("https://hris.example/login".into()),
        }))
    }
    async fn login_user(&self, _: Uuid, _: &str) -> Result<Option<User>, Error> {
        Ok(Some(User {
            id: Uuid::from_u128(3),
            local_password_hash: None,
            hris_recovery_hash: self.hash.clone(),
            is_hris_user: true,
            mfa_secret_encrypted: self.secret.clone(),
        }))
    }
    async fn member(&self, _: AuthSession) -> Result<bool, Error> {
        Ok(self.member.load(Ordering::Relaxed))
    }
    async fn roles(&self, _: AuthSession) -> Result<Vec<String>, Error> {
        Ok(Vec::new())
    }
    async fn role_ids(&self, _: AuthSession) -> Result<Vec<Uuid>, Error> {
        Ok(Vec::new())
    }

    async fn claim_mfa_attempt(&self, _: AuthSession) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .refresh
            .lock()
            .unwrap()
            .is_none()
            .then(|| self.secret.clone())
            .flatten())
    }
}

#[async_trait]
impl AuditRepository for Store {
    async fn activity(&self, _: ActivityAudit) -> Result<(), Error> {
        unreachable!("fixture ini hanya menguji rute autentikasi")
    }

    async fn login(&self, _: AuthSession, _: AuthMethod, _: AuthOutcome) -> Result<(), Error> {
        Ok(())
    }
}

#[async_trait]
impl SessionRepository for Store {
    async fn create(
        &self,
        _: AuthSession,
        refresh: Option<Uuid>,
        _: u64,
        _: Option<String>,
    ) -> Result<(), Error> {
        *self.refresh.lock().unwrap() = refresh;
        Ok(())
    }
    async fn finish_mfa(
        &self,
        _: AuthSession,
        _: i64,
        _: &[u8],
        next: Uuid,
        _: u64,
    ) -> Result<bool, Error> {
        let mut refresh = self.refresh.lock().unwrap();
        if refresh.is_some() {
            return Ok(false);
        }
        *refresh = Some(next);
        Ok(true)
    }
    async fn rotate(&self, _: AuthSession, old: Uuid, next: Uuid) -> Result<bool, Error> {
        let mut refresh = self.refresh.lock().unwrap();
        if *refresh != Some(old) {
            return Ok(false);
        }
        *refresh = Some(next);
        Ok(true)
    }
    async fn active(&self, _: AuthSession) -> Result<bool, Error> {
        Ok(self.refresh.lock().unwrap().is_some())
    }
    async fn revoke(&self, _: AuthSession) -> Result<(), Error> {
        *self.refresh.lock().unwrap() = None;
        Ok(())
    }
}

enum Gateway {
    Outage,
    Rejected,
    InvalidResponse,
}

#[async_trait]
impl HrisClient for Gateway {
    async fn verify_credentials(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<HrisAuthResult, HrisError> {
        match self {
            Self::Outage => Err(HrisError::ServiceUnavailable),
            Self::Rejected => Ok(HrisAuthResult::Rejected),
            Self::InvalidResponse => Err(HrisError::InvalidResponse),
        }
    }
}

fn test_app(store: Arc<Store>, hris: Arc<dyn HrisClient>) -> Router {
    router(Arc::new(AuthService {
        users: store.clone(),
        sessions: store.clone(),
        audit: store,
        hris,
        security: Arc::new(Crypto::new(&[1; 32], &[2; 32]).unwrap()),
    }))
}

async fn request(
    app: &Router,
    path: &str,
    company: Option<Uuid>,
    bearer: Option<&str>,
    payload: Value,
) -> (StatusCode, Value) {
    let mut request = Request::post(format!("/api/v1/auth{path}"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(company) = company {
        request = request.header("x-company-id", company.to_string());
    }
    if let Some(token) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(payload.to_string())).unwrap())
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let status = response.status();
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn fallback_tenant_rotation_and_logout() {
    let salt = SaltString::encode_b64(b"test-fixture-only").unwrap();
    let hash = Argon2::default()
        .hash_password(b"test-recovery", &salt)
        .unwrap()
        .to_string();
    let store = Arc::new(Store {
        hash: Some(hash),
        member: AtomicBool::new(true),
        ..Store::default()
    });
    let company = Uuid::from_u128(1);
    let app = test_app(store.clone(), Arc::new(Gateway::Outage));
    let (status, _) = request(
        &app,
        "/login",
        Some(company),
        None,
        json!({
            "username": "tester", "password": "test-primary"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, session) = request(
        &app,
        "/login",
        Some(company),
        None,
        json!({
            "username": "tester", "password": "test-recovery"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session["notice"], "recovery_mode");
    assert_eq!(session["fallback_notice"], true);
    let access = session["access_token"].as_str().unwrap();
    assert_eq!(
        request(&app, "/logout", None, Some(access), Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(
            &app,
            "/logout",
            Some(Uuid::from_u128(2)),
            Some(access),
            Value::Null
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    store.member.store(false, Ordering::Relaxed);
    assert_eq!(
        request(&app, "/logout", Some(company), Some(access), Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    store.member.store(true, Ordering::Relaxed);

    let old = json!({"refresh_token": session["refresh_token"]});
    assert_eq!(
        request(
            &app,
            "/mfa/verify",
            Some(company),
            None,
            json!({"challenge_token": session["refresh_token"], "code": "123456"})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, rotated) = request(&app, "/refresh", Some(company), None, old.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(rotated["refresh_token"], session["refresh_token"]);
    assert_eq!(
        request(&app, "/refresh", Some(company), None, old).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(&app, "/logout", Some(company), Some(access), Value::Null)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(
            &app,
            "/refresh",
            Some(company),
            None,
            json!({"refresh_token": rotated["refresh_token"]})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn hris_denial_and_host_policy_do_not_start_recovery() {
    let store = Arc::new(Store::default());
    let company = Some(Uuid::from_u128(1));
    let input = json!({"username": "tester", "password": "test-recovery"});
    let app = test_app(store.clone(), Arc::new(Gateway::Rejected));
    assert_eq!(
        request(&app, "/login", company, None, input.clone())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let app = test_app(store.clone(), Arc::new(Gateway::InvalidResponse));
    assert_eq!(
        request(&app, "/login", company, None, input.clone())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let app = test_app(store, Arc::new(HrisClientImpl::new([])));
    assert_eq!(
        request(&app, "/login", company, None, input).await.0,
        StatusCode::FORBIDDEN
    );
}

struct AcceptedGateway;

#[async_trait]
impl HrisClient for AcceptedGateway {
    async fn verify_credentials(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<HrisAuthResult, HrisError> {
        Ok(HrisAuthResult::Accepted { employee_id: None })
    }
}

#[tokio::test]
async fn mfa_challenge_issues_tokens_only_after_verification() {
    let user = Uuid::from_u128(3);
    let secret = b"12345678901234567890";
    let nonce = [3; 12];
    let encrypted = Aes256Gcm::new_from_slice(&[2; 32])
        .unwrap()
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: secret,
                aad: user.as_bytes(),
            },
        )
        .unwrap();
    let app = test_app(
        Arc::new(Store {
            secret: Some([nonce.as_slice(), encrypted.as_slice()].concat()),
            member: AtomicBool::new(true),
            ..Store::default()
        }),
        Arc::new(AcceptedGateway),
    );
    let company = Some(Uuid::from_u128(1));
    let (status, challenge) = request(
        &app,
        "/login",
        company,
        None,
        json!({
            "username": "tester", "password": "test-primary"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(challenge["status"], "mfa_required");
    assert_eq!(challenge["mfa_required"], true);
    let temporary = Uuid::parse_str(challenge["temp_session_id"].as_str().unwrap()).unwrap();
    let temporary_claims = crate::infrastructure::security::jwt::Jwt::new(&[1; 32])
        .unwrap()
        .decode(
            challenge["challenge_token"].as_str().unwrap(),
            crate::application::TokenKind::Mfa,
        )
        .unwrap();
    assert_eq!(temporary, temporary_claims.sid);
    assert!(challenge.get("access_token").is_none());
    let step = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 30;
    let payload = json!({
        "challenge_token": challenge["challenge_token"], "code": format!("{:06}", totp(secret, step).unwrap())
    });
    let (status, session) = request(&app, "/mfa/verify", company, None, payload.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session["status"], "authenticated");
    assert_eq!(
        request(&app, "/mfa/verify", company, None, payload).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn invalid_json_returns_only_generic_error() {
    let app = test_app(Arc::new(Store::default()), Arc::new(Gateway::Rejected));
    let (status, body) = request(
        &app,
        "/login",
        Some(Uuid::from_u128(1)),
        None,
        json!("test-secret"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body, json!({"error": "invalid_request"}));
}
