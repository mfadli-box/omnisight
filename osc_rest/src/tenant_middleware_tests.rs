use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    Router,
};
use osc_rest::{
    application::{AuthService, Claims, TokenKind},
    domain::{
        traits::hris_repository::{HrisAuthResult, HrisClient, HrisError},
        ActivityAudit, AuditRepository, AuthMethod, AuthOutcome, AuthSession, Company, Error,
        SessionRepository, User, UserRepository,
    },
    infrastructure::security::{jwt::Jwt, Crypto},
    presentation,
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

const COMPANY: Uuid = Uuid::from_u128(1);
const OTHER_COMPANY: Uuid = Uuid::from_u128(2);
const USER: Uuid = Uuid::from_u128(3);
const ROLE: Uuid = Uuid::from_u128(4);
const KEY: &[u8; 32] = &[1; 32];

#[derive(Default)]
struct Store {
    member: AtomicBool,
    active: AtomicBool,
    audit: Mutex<Vec<ActivityAudit>>,
}

#[async_trait]
impl UserRepository for Store {
    async fn company(&self, _: Uuid) -> Result<Option<Company>, Error> {
        unreachable!()
    }

    async fn login_user(&self, _: Uuid, _: &str) -> Result<Option<User>, Error> {
        unreachable!()
    }

    async fn member(&self, session: AuthSession) -> Result<bool, Error> {
        assert_eq!((session.user_id, session.company_id), (USER, COMPANY));
        Ok(self.member.load(Ordering::Relaxed))
    }

    async fn roles(&self, _: AuthSession) -> Result<Vec<String>, Error> {
        unreachable!()
    }

    async fn role_ids(&self, session: AuthSession) -> Result<Vec<Uuid>, Error> {
        assert_eq!((session.user_id, session.company_id), (USER, COMPANY));
        Ok(vec![ROLE])
    }

    async fn claim_mfa_attempt(&self, _: AuthSession) -> Result<Option<Vec<u8>>, Error> {
        unreachable!()
    }
}

#[async_trait]
impl AuditRepository for Store {
    async fn activity(&self, event: ActivityAudit) -> Result<(), Error> {
        self.audit.lock().unwrap().push(event);
        Ok(())
    }

    async fn login(&self, _: AuthSession, _: AuthMethod, _: AuthOutcome) -> Result<(), Error> {
        unreachable!()
    }
}

#[async_trait]
impl SessionRepository for Store {
    async fn create(
        &self,
        _: AuthSession,
        _: Option<Uuid>,
        _: u64,
        _: Option<String>,
    ) -> Result<(), Error> {
        unreachable!()
    }

    async fn finish_mfa(
        &self,
        _: AuthSession,
        _: i64,
        _: &[u8],
        _: Uuid,
        _: u64,
    ) -> Result<bool, Error> {
        unreachable!()
    }

    async fn rotate(&self, _: AuthSession, _: Uuid, _: Uuid) -> Result<bool, Error> {
        unreachable!()
    }

    async fn active(&self, _: AuthSession) -> Result<bool, Error> {
        Ok(self.active.load(Ordering::Relaxed))
    }

    async fn revoke(&self, _: AuthSession) -> Result<(), Error> {
        unreachable!()
    }
}

#[async_trait]
impl HrisClient for Store {
    async fn verify_credentials(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<HrisAuthResult, HrisError> {
        unreachable!()
    }
}

fn fixture() -> (Router, Arc<Store>) {
    let store = Arc::new(Store {
        active: AtomicBool::new(true),
        member: AtomicBool::new(true),
        ..Store::default()
    });
    let app = presentation::router(Arc::new(AuthService {
        users: store.clone(),
        hris: store.clone(),
        audit: store.clone(),
        sessions: store.clone(),
        security: Arc::new(Crypto::new(KEY, &[2; 32]).unwrap()),
    }));
    (app, store)
}

fn token(kind: TokenKind) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    Jwt::new(KEY)
        .unwrap()
        .sign(Claims {
            sub: USER,
            company_id: COMPANY,
            sid: Uuid::from_u128(5),
            jti: Uuid::new_v4(),
            kind,
            exp: now + 120,
            iss: "omnisight".into(),
            aud: "omnisight-rest".into(),
            recovery: false,
            roles: vec!["UNUSED_SNAPSHOT".into()],
        })
        .unwrap()
}

async fn protected_request(
    app: &Router,
    companies: &[&str],
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::get("/api/v1/protected/context?private_query=fixture-query")
        .header(header::CONTENT_TYPE, "application/json");
    for company in companies {
        request = request.header("x-company-id", *company);
    }
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn tenant_middleware_rejects_wrong_company_and_revoked_membership() {
    let (app, store) = fixture();
    let valid_token = token(TokenKind::Access);
    let other_company = OTHER_COMPANY.to_string();
    let company = COMPANY.to_string();
    for headers in [
        vec![],
        vec!["not-a-uuid"],
        vec![company.as_str(), company.as_str()],
        vec![other_company.as_str()],
    ] {
        let (status, _) = protected_request(&app, &headers, Some(&valid_token), Value::Null).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    store.member.store(false, Ordering::Relaxed);
    assert_eq!(
        protected_request(&app, &[&company], Some(&valid_token), Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert!(store.audit.lock().unwrap().is_empty());
}

#[tokio::test]
async fn tenant_middleware_requires_an_active_access_session() {
    let (app, store) = fixture();
    let company = COMPANY.to_string();
    let refresh = token(TokenKind::Refresh);
    for token in [None, Some("invalid-token"), Some(refresh.as_str())] {
        let (status, _) = protected_request(&app, &[&company], token, Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    store.active.store(false, Ordering::Relaxed);
    let access = token(TokenKind::Access);
    assert_eq!(
        protected_request(&app, &[&company], Some(&access), Value::Null)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert!(store.audit.lock().unwrap().is_empty());
}

#[tokio::test]
async fn tenant_middleware_passes_context_and_audits_only_redacted_data() {
    let (app, store) = fixture();
    let access = token(TokenKind::Access);
    let body = json!({
        "password": "fixture-password",
        "data": [{"backup_password": "fixture-backup", "jwt": access, "totp_code": "987654"}],
        "private-property": "fixture-unknown"
    });
    let (status, response) =
        protected_request(&app, &[&COMPANY.to_string()], Some(&access), body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        response,
        json!({"user_id": USER, "company_id": COMPANY, "role_ids": [ROLE]})
    );

    let audit = store.audit.lock().unwrap();
    assert_eq!(audit.len(), 1);
    let event = &audit[0];
    assert_eq!(
        (event.user_id, event.company_id, event.status),
        (USER, COMPANY, 200)
    );
    assert_eq!(event.payload["route"], "/api/v1/protected/context");
    assert_eq!(event.payload["request"]["password"], "[REDACTED]");
    assert_eq!(event.payload["request"]["data"][0]["jwt"], "[REDACTED]");
    assert_eq!(event.payload["response"]["role_ids"][0], "[REDACTED]");
    let serialized = event.payload.to_string();
    assert!(!serialized.contains(&access));
    assert!(!serialized.contains("fixture-"));
    assert!(!serialized.contains("987654"));
}
