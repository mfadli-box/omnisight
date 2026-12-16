use std::{env, sync::Arc};

use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
    Router,
};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use osc_rest::{
    application::{rbac::RbacService, AuthService},
    infrastructure::{
        hris_client::HrisClientImpl, postgres::PgAuthRepository,
        repositories::rbac_repo::RbacRepository, security::Crypto,
    },
    modules::monitoring::{
        ingest::IngestTelemetryUseCase,
        model::{CreateMonitorRequest, MonitorDTO, MonitorStats},
        monitoring_router,
        repository::MonitoringRepository,
        telemetry_repository::PgTelemetryRepository,
        telemetry_router_with_monitoring, Receiver,
    },
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const MONITORS: &str = "/api/v1/monitoring/monitors";
const TARGETS: &str = "/api/v1/monitoring/telemetry/targets";
const INGEST: &str = "/api/v1/monitoring/telemetry/ingest";
const AGENT: &str = "monitoring-test-agent";
const KEY: [u8; 32] = [37; 32];

fn definition() -> Value {
    json!({"name":"Status", "type":"https", "target_url":"https://status.example.test/health",
        "interval_sec":20, "timeout_sec":5})
}

#[test]
fn monitoring_validates_targets_and_empty_metrics() {
    let mut monitor = MonitorDTO {
        monitor_id: Uuid::new_v4(),
        company_id: HQ,
        name: "Status".to_owned(),
        kind: "https".to_owned(),
        target_url: "https://health.example.test/status".to_owned(),
        interval_sec: 30,
        timeout_sec: 5,
        is_active: true,
    };
    assert!(monitor.is_valid());
    for target in [
        "http://health.example.test",
        "https://user@health.example.test",
        "https://health.example.test/path#fragment",
        "https://health.example.test:0",
    ] {
        monitor.target_url = target.to_owned();
        assert!(!monitor.is_valid(), "{target}");
    }
    monitor.kind = "tcp".into();
    monitor.target_url = "[2001:db8::1]:443".into();
    assert!(monitor.is_valid());
    monitor.timeout_sec = 31;
    assert!(!monitor.is_valid());
    assert!(serde_json::from_value::<CreateMonitorRequest>(
        json!({"company_id": HQ, "name":"Status", "type":"icmp", "target_url":"192.0.2.1",
            "interval_sec":30, "timeout_sec":5})
    )
    .is_err());
    let stats = MonitorStats::from_totals(0, 0, 0);
    assert_eq!(stats.uptime_percentage, None);
    assert_eq!(stats.average_response_time_ms, None);
}

fn machine_request(path: &str, signed_path: &str, nonce: &str, body: &Value) -> Request<Body> {
    let body = body.to_string();
    let digest = hex::encode(Sha256::digest(body.as_bytes()));
    let timestamp = Utc::now().timestamp();
    let mut mac = Hmac::<Sha256>::new_from_slice(&KEY).unwrap();
    mac.update(
        format!("v1\n{AGENT}\nPOST\n{signed_path}\n{timestamp}\n{nonce}\n{digest}").as_bytes(),
    );
    let signature = hex::encode(mac.finalize().into_bytes());
    Request::post(path)
        .header("x-agent-id", AGENT)
        .header("x-agent-timestamp", timestamp)
        .header("x-agent-nonce", nonce)
        .header("authorization", format!("HMAC-SHA256 {signature}"))
        .body(Body::from(body))
        .unwrap()
}

fn nonce() -> String {
    hex::encode(Sha256::digest(Uuid::new_v4().as_bytes()))
}

async fn agent_request(app: &Router, req: Request<Body>, expected: StatusCode) -> Value {
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), expected);
    let bytes = to_bytes(response.into_body(), 512 * 1024).await.unwrap();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn agent_router(runtime: &PgPool) -> Router {
    telemetry_router_with_monitoring(
        Receiver {
            ingest: IngestTelemetryUseCase(Arc::new(PgTelemetryRepository(runtime.clone()))),
            agent_id: AGENT.to_owned(),
            key: Zeroizing::new(KEY.to_vec()),
        },
        Arc::new(MonitoringRepository(runtime.clone())),
    )
}

#[tokio::test]
async fn monitoring_agent_signature_is_bound_to_request_path() {
    let runtime = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    runtime.close().await;
    let app = agent_router(&runtime);
    agent_request(
        &app,
        machine_request(TARGETS, INGEST, &nonce(), &json!({"allowed": []})),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    agent_request(
        &app,
        machine_request(INGEST, INGEST, &nonce(), &json!({"checks": []})),
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a freshly initialized disposable PostgreSQL instance"]
async fn monitoring_postgres_routes_ingestion_metrics_and_retention() {
    let admin = PgPool::connect(&env::var("MONITORING_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("MONITORING_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let auth_repo = Arc::new(PgAuthRepository(runtime.clone()));
    let security = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: auth_repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: auth_repo.clone(),
        sessions: auth_repo,
        security: security.clone(),
    });
    let app = monitoring_router(
        auth,
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(runtime.clone())),
            passwords: security.clone(),
        }),
        Arc::new(MonitoringRepository(runtime.clone())),
    );
    let agents = agent_router(&runtime);
    sqlx::query(
        "INSERT INTO public.dat_agent (agent_id, company_id) VALUES ($1, $2)
        ON CONFLICT (agent_id) DO NOTHING",
    )
    .bind(AGENT)
    .bind(WEST)
    .execute(&admin)
    .await
    .unwrap();

    let west = token(&admin, &security, WEST, ADMIN).await;
    let hq = token(&admin, &security, HQ, ADMIN).await;
    let input = definition();
    let model = request(
        &app,
        Method::POST,
        MONITORS,
        &west,
        WEST,
        input.clone(),
        StatusCode::CREATED,
    )
    .await;
    let monitor = model["monitor_id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let other = request(
        &app,
        Method::POST,
        MONITORS,
        &hq,
        HQ,
        input.clone(),
        StatusCode::CREATED,
    )
    .await;
    let list = request(
        &app,
        Method::GET,
        &format!("{MONITORS}?page=1&page_size=1"),
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(list["items"][0]["company_id"], WEST.to_string());
    request(
        &app,
        Method::PUT,
        &format!("{MONITORS}/{monitor}"),
        &hq,
        HQ,
        json!({"timeout_sec":10}),
        StatusCode::NOT_FOUND,
    )
    .await;
    let updated = request(
        &app,
        Method::PUT,
        &format!("{MONITORS}/{monitor}"),
        &west,
        WEST,
        json!({"timeout_sec":6}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(updated["timeout_sec"], 6);
    let allowed = json!({"allowed":[{"type": "https", "target_url":input["target_url"]}]});
    let next = agent_request(
        &agents,
        machine_request(TARGETS, TARGETS, &nonce(), &allowed),
        StatusCode::OK,
    )
    .await;
    assert!(next["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["monitor_id"] == monitor.to_string()));
    assert!(next["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["company_id"] == WEST.to_string()));

    let day_one = Utc::now() - Duration::days(2);
    let day_two = day_one + Duration::days(1);
    let check = |monitor_id: Value, at, code, response_time| {
        json!({
            "check_id": Uuid::new_v4(), "monitor_id": monitor_id,
            "checked_at": at, "status_code": code, "is_up": code == 200, "response_time_ms": response_time
        })
    };
    let first = check(json!(monitor), day_one, 200, 100);
    let batch = json!({"checks":[first.clone(), check(json!(monitor), day_one, 503, 300),
        check(json!(monitor), day_two, 200, 900)]});
    let mixed = json!({"checks":[first, check(other["monitor_id"].clone(), day_two, 200, 1)]});
    agent_request(
        &agents,
        machine_request(INGEST, INGEST, &nonce(), &mixed),
        StatusCode::NOT_FOUND,
    )
    .await;
    let first_nonce = nonce();
    let result = agent_request(
        &agents,
        machine_request(INGEST, INGEST, &first_nonce, &batch),
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["inserted"], 3);
    agent_request(
        &agents,
        machine_request(INGEST, INGEST, &first_nonce, &batch),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let retry = agent_request(
        &agents,
        machine_request(INGEST, INGEST, &nonce(), &batch),
        StatusCode::OK,
    )
    .await;
    assert_eq!(retry["inserted"], 0);

    let metrics_url = format!("{MONITORS}/{monitor}/metrics");
    let metrics = request(
        &app,
        Method::GET,
        &metrics_url,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(metrics["check_count"], 3);
    assert_eq!(metrics["up_count"], 2);
    assert_eq!(metrics["history"][0]["uptime_percentage"], 50.0);
    assert_eq!(metrics["latest_check"]["response_time_ms"], 900);
    assert!((metrics["average_response_time_ms"].as_f64().unwrap() - 1300.0 / 3.0).abs() < 1e-9);
    assert!((metrics["uptime_percentage"].as_f64().unwrap() - 200.0 / 3.0).abs() < 1e-9);
    request(
        &app,
        Method::GET,
        &metrics_url,
        &hq,
        HQ,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;

    let stale = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.log_monitor_checks
        (company_id, monitor_id, check_id, checked_at, response_time_ms, is_up)
        VALUES ($1,$2,$3,now() - interval '31 days',12,true)",
    )
    .bind(WEST)
    .bind(monitor)
    .bind(stale)
    .execute(&admin)
    .await
    .unwrap();
    let system_id: i64 = sqlx::query_scalar(
        "INSERT INTO public.trx_agent_telemetry
        (company_id, agent_id, received_at, payload) VALUES ($1,$2,now() - interval '31 days','{}')
        RETURNING id",
    )
    .bind(WEST)
    .bind(AGENT)
    .fetch_one(&admin)
    .await
    .unwrap();
    sqlx::query("SELECT public.monitoring_purge_expired()")
        .execute(&runtime)
        .await
        .unwrap();
    let remains: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM public.log_monitor_checks WHERE check_id = $1)
                OR EXISTS (SELECT FROM public.trx_agent_telemetry WHERE id = $2)",
    )
    .bind(stale)
    .bind(system_id)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(!remains);
    let metrics = request(
        &app,
        Method::GET,
        &metrics_url,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(metrics["check_count"], 3);
}
