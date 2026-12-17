use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use hmac::{Hmac, Mac};
use osc_rest::{
    infrastructure::security::hmac::AgentKeys,
    modules::monitoring::{
        ingest::{
            AgentIdentity, AuthenticatedSample, IngestError, IngestTelemetryUseCase,
            TelemetryRepository,
        },
        telemetry_router, Receiver,
    },
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;
use zeroize::Zeroizing;

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";
const BODY: &str = r#"{"agent_id":"test-agent","cpu_percent":12,"memory_total_bytes":4096,"memory_used_bytes":1024,"disk_total_bytes":8192,"disk_used_bytes":512,"interfaces":[{"bytes_sent":100,"bytes_received":200}],"company_id":"ignored"}"#;
const INGEST: &str = "/api/v1/telemetry/ingest";
const LEGACY: &str = "/api/v1/agent/telemetry";
const COMPANY: Uuid = Uuid::from_u128(1);
const VERSION: Uuid = Uuid::from_u128(2);

#[derive(Default)]
struct Store {
    nonces: Mutex<HashSet<String>>,
    payloads: Mutex<Vec<Value>>,
}

#[async_trait]
impl TelemetryRepository for Store {
    async fn identity(&self, agent_id: &str) -> Result<Option<AgentIdentity>, IngestError> {
        Ok((agent_id == "test-agent").then_some(AgentIdentity {
            company_id: COMPANY,
            credential_version: VERSION,
        }))
    }

    async fn record(
        &self,
        sample: AuthenticatedSample<'_>,
        payload: &Value,
    ) -> Result<(), IngestError> {
        if !self.nonces.lock().unwrap().insert(sample.nonce) {
            return Err(IngestError::Unauthorized);
        }
        self.payloads.lock().unwrap().push(payload.clone());
        Ok(())
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn signature(message: String) -> String {
    let key = AgentKeys(Zeroizing::new(KEY.to_vec())).derive(COMPANY, VERSION, "test-agent");
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
    mac.update(message.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn request(uri: &str, body: &str, signed_body: &str, timestamp: i64, nonce: Uuid) -> Request<Body> {
    let digest = hex::encode(Sha256::digest(signed_body.as_bytes()));
    let mut request = Request::post(uri).header("x-agent-id", "test-agent");
    if uri == LEGACY {
        let nonce = hex::encode(Sha256::digest(nonce.to_string()));
        let signature = signature(format!(
            "v1\ntest-agent\nPOST\n{uri}\n{timestamp}\n{nonce}\n{digest}"
        ));
        request = request
            .header("x-agent-timestamp", timestamp)
            .header("x-agent-nonce", nonce)
            .header("authorization", format!("HMAC-SHA256 {signature}"));
    } else {
        let signature = signature(format!("test-agent:{timestamp}:{nonce}:{digest}"));
        request = request
            .header("x-timestamp", timestamp)
            .header("x-nonce", nonce.to_string())
            .header("x-signature", signature);
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

fn app(store: Arc<Store>) -> axum::Router {
    telemetry_router(Receiver {
        ingest: IngestTelemetryUseCase(store),
        keys: Arc::new(AgentKeys(Zeroizing::new(KEY.to_vec()))),
    })
}

#[tokio::test]
async fn ingest_telemetry_accepts_valid_payload_and_shares_replay_protection() {
    let store = Arc::new(Store::default());
    let app = app(store.clone());
    let nonce = Uuid::new_v4();
    assert_eq!(
        app.clone()
            .oneshot(request(INGEST, BODY, BODY, now(), nonce))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(request(LEGACY, BODY, BODY, now(), nonce))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.oneshot(request(LEGACY, BODY, BODY, now(), Uuid::new_v4()))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let payloads = store.payloads.lock().unwrap();
    assert_eq!(payloads.len(), 2);
    assert_eq!(payloads[0]["cpu_percent"], 12);
    assert!(payloads[0].get("company_id").is_none());
}

#[tokio::test]
async fn ingest_telemetry_rejects_invalid_signature_skew_and_payload_before_writing() {
    let store = Arc::new(Store::default());
    let app = app(store.clone());
    let tampered = BODY.replace("\"cpu_percent\":12", "\"cpu_percent\":13");
    let mut duplicate = request(INGEST, BODY, BODY, now(), Uuid::new_v4());
    duplicate
        .headers_mut()
        .append("x-agent-id", "another-agent".parse().unwrap());
    for (request, expected) in [
        (
            request(INGEST, &tampered, BODY, now(), Uuid::new_v4()),
            StatusCode::UNAUTHORIZED,
        ),
        (
            request(INGEST, BODY, BODY, now() - 301, Uuid::new_v4()),
            StatusCode::UNAUTHORIZED,
        ),
        (
            request(INGEST, BODY, BODY, now() + 302, Uuid::new_v4()),
            StatusCode::UNAUTHORIZED,
        ),
        (duplicate, StatusCode::UNAUTHORIZED),
        (
            request(INGEST, "{}", "{}", now(), Uuid::new_v4()),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected
        );
    }
    assert!(store.payloads.lock().unwrap().is_empty());
}
