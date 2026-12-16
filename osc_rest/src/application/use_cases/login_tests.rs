use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use osc_rest::{
    application::{
        use_cases::login::{LoginRequest, LoginUseCase},
        AuthService, LoginResponse, TokenKind,
    },
    domain::{
        traits::hris_repository::{HrisAuthResult, HrisClient, HrisError},
        ActivityAudit, AuditRepository, AuthMethod, AuthOutcome, AuthSession, Company, Error,
        SessionRepository, User, UserRepository,
    },
    infrastructure::security::{argon2::hash_password, jwt::Jwt, Crypto},
    presentation,
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const COMPANY: Uuid = Uuid::from_u128(1);
const USER: Uuid = Uuid::from_u128(2);
const KEY: &[u8; 32] = &[1; 32];

struct Store {
    hash: Option<String>,
    saved: Mutex<Option<String>>,
    audit: Mutex<Vec<(AuthMethod, AuthOutcome)>>,
    session: Mutex<Option<AuthSession>>,
}

#[async_trait]
impl UserRepository for Store {
    async fn company(&self, id: Uuid) -> Result<Option<Company>, Error> {
        assert_eq!(id, COMPANY);
        Ok(Some(Company {
            id,
            hris_url: Some("https://hris.example/login".into()),
        }))
    }

    async fn login_user(&self, company: Uuid, username: &str) -> Result<Option<User>, Error> {
        assert_eq!(company, COMPANY);
        assert_eq!(username, "fixture");
        Ok(Some(User {
            id: USER,
            local_password_hash: None,
            hris_recovery_hash: self.hash.clone(),
            is_hris_user: true,
            mfa_secret_encrypted: None,
        }))
    }

    async fn member(&self, _: AuthSession) -> Result<bool, Error> {
        Ok(true)
    }

    async fn roles(&self, session: AuthSession) -> Result<Vec<String>, Error> {
        assert_eq!((session.company_id, session.user_id), (COMPANY, USER));
        Ok(vec!["QA_VIEWER".into()])
    }

    async fn role_ids(&self, _: AuthSession) -> Result<Vec<Uuid>, Error> {
        Ok(Vec::new())
    }

    async fn claim_mfa_attempt(&self, _: AuthSession) -> Result<Option<Vec<u8>>, Error> {
        unreachable!("fixture tidak memakai MFA")
    }
}

#[async_trait]
impl AuditRepository for Store {
    async fn activity(&self, _: ActivityAudit) -> Result<(), Error> {
        unreachable!("fixture ini hanya menguji rute autentikasi")
    }

    async fn login(
        &self,
        _: AuthSession,
        method: AuthMethod,
        outcome: AuthOutcome,
    ) -> Result<(), Error> {
        self.audit.lock().unwrap().push((method, outcome));
        Ok(())
    }
}

#[async_trait]
impl SessionRepository for Store {
    async fn create(
        &self,
        session: AuthSession,
        refresh: Option<Uuid>,
        _: u64,
        hash: Option<String>,
    ) -> Result<(), Error> {
        assert!(refresh.is_some());
        *self.saved.lock().unwrap() = hash;
        *self.session.lock().unwrap() = Some(session);
        Ok(())
    }
    async fn finish_mfa(
        &self,
        _: AuthSession,
        _: i64,
        _: &[u8],
        _: Uuid,
        _: u64,
    ) -> Result<bool, Error> {
        unreachable!("fixture hanya menguji login")
    }
    async fn rotate(&self, _: AuthSession, _: Uuid, _: Uuid) -> Result<bool, Error> {
        unreachable!("fixture hanya menguji login")
    }
    async fn active(&self, _: AuthSession) -> Result<bool, Error> {
        unreachable!("fixture hanya menguji login")
    }
    async fn revoke(&self, _: AuthSession) -> Result<(), Error> {
        unreachable!("fixture hanya menguji login")
    }
}

struct Gateway {
    available: bool,
    password: &'static str,
}

#[async_trait]
impl HrisClient for Gateway {
    async fn verify_credentials(
        &self,
        url: &str,
        username: &str,
        password: &str,
    ) -> Result<HrisAuthResult, HrisError> {
        assert_eq!(url, "https://hris.example/login");
        assert_eq!(username, "fixture");
        assert_eq!(password, self.password);
        if self.available {
            Ok(HrisAuthResult::Accepted {
                employee_id: Some("QA-1".into()),
            })
        } else {
            Err(HrisError::ServiceUnavailable)
        }
    }
}

fn fixture(available: bool, password: &'static str) -> (Arc<AuthService>, Arc<Store>) {
    let store = Arc::new(Store {
        hash: (!available).then(|| hash_password(b"fixture-recovery").unwrap()),
        audit: Mutex::new(Vec::new()),
        saved: Mutex::new(None),
        session: Mutex::new(None),
    });
    let auth = Arc::new(AuthService {
        users: store.clone(),
        hris: Arc::new(Gateway {
            available,
            password,
        }),
        audit: store.clone(),
        sessions: store.clone(),
        security: Arc::new(Crypto::new(KEY, &[2; 32]).unwrap()),
    });
    (auth, store)
}

async fn post_login(auth: Arc<AuthService>, password: &str) -> (StatusCode, Value) {
    let request = Request::post("/api/v1/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "username": "fixture", "password": password, "company_id": COMPANY,
            })
            .to_string(),
        ))
        .unwrap();
    let response = presentation::router(auth).oneshot(request).await.unwrap();
    let status = response.status();
    let json =
        serde_json::from_slice(&to_bytes(response.into_body(), 16 * 1024).await.unwrap()).unwrap();
    (status, json)
}

#[tokio::test]
async fn login_hris_issues_scoped_roles_and_expected_lifetimes() {
    let (auth, store) = fixture(true, "fixture-primary");
    let result = LoginUseCase(&auth)
        .run(LoginRequest {
            username: "fixture".into(),
            password: "fixture-primary".into(),
            company_id: COMPANY,
        })
        .await
        .unwrap();
    let LoginResponse::Authenticated {
        access_token,
        refresh_token,
        fallback_notice,
        mfa_required,
        ..
    } = result
    else {
        panic!("HRIS fixture harus menghasilkan sesi lengkap");
    };
    assert!(!fallback_notice && !mfa_required);
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert!(auth
        .security
        .verify_password(saved, "fixture-primary".to_owned().into())
        .await
        .unwrap());
    let jwt = Jwt::new(KEY).unwrap();
    let access = jwt.decode(&access_token, TokenKind::Access).unwrap();
    let refresh = jwt.decode(&refresh_token, TokenKind::Refresh).unwrap();
    assert_eq!((access.sub, access.company_id), (USER, COMPANY));
    assert_eq!(access.roles, ["QA_VIEWER"]);
    assert_eq!(refresh.exp - access.exp, 604_800 - 900);
    assert_eq!(store.session.lock().unwrap().unwrap().id, access.sid);
    assert_eq!(
        *store.audit.lock().unwrap(),
        [(AuthMethod::Hris, AuthOutcome::Accepted)]
    );
}

#[tokio::test]
async fn login_fallback_checks_password_and_returns_notice() {
    let (auth, store) = fixture(false, "fixture-recovery");
    let (status, response) = post_login(auth, "fixture-recovery").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["status"], "authenticated");
    assert_eq!(response["fallback_notice"], true);
    assert_eq!(response["notice"], "recovery_mode");
    let jwt = Jwt::new(KEY).unwrap();
    assert!(
        jwt.decode(
            response["access_token"].as_str().unwrap(),
            TokenKind::Access
        )
        .unwrap()
        .recovery
    );
    assert_eq!(
        *store.audit.lock().unwrap(),
        [
            (AuthMethod::Hris, AuthOutcome::Unavailable),
            (AuthMethod::Recovery, AuthOutcome::FallbackUsed),
        ]
    );
}

#[tokio::test]
async fn login_wrong_password_returns_generic_401_without_session() {
    let (auth, store) = fixture(false, "fixture-wrong");
    let (status, response) = post_login(auth, "fixture-wrong").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(response, json!({"error": "authentication_failed"}));
    assert!(store.session.lock().unwrap().is_none());
    assert_eq!(
        *store.audit.lock().unwrap(),
        [
            (AuthMethod::Hris, AuthOutcome::Unavailable),
            (AuthMethod::Recovery, AuthOutcome::Denied),
        ]
    );
}
