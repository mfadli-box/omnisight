use std::{env, sync::Arc};

use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
    Router,
};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use osc_rest::{
    application::{rbac::RbacService, use_cases::alert::AlertService, AuthService},
    infrastructure::{
        connectors::webhook::WebhookConnector,
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::alert_repo::AlertRepository,
        repositories::rbac_repo::RbacRepository,
        security::{hmac::AgentKeys, Crypto},
    },
    modules::monitoring::{
        ingest::IngestTelemetryUseCase,
        model::{CreateMonitorRequest, MonitorDTO, MonitorStats},
        monitoring_router,
        repository::MonitoringRepository,
        telemetry_metrics_router,
        telemetry_repository::PgTelemetryRepository,
        telemetry_router_with_monitoring, Receiver,
    },
    presentation::router::alert_router,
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
const METRICS: &str = "/api/v1/telemetry/metrics";
const REGISTRY: &str = "/api/v1/telemetry/agents";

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

fn machine_request(
    agent: &str,
    key: &str,
    path: &str,
    signed_path: &str,
    nonce: &str,
    body: &Value,
) -> Request<Body> {
    let body = body.to_string();
    let digest = hex::encode(Sha256::digest(body.as_bytes()));
    let timestamp = Utc::now().timestamp();
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
    mac.update(
        format!("v1\n{agent}\nPOST\n{signed_path}\n{timestamp}\n{nonce}\n{digest}").as_bytes(),
    );
    let signature = hex::encode(mac.finalize().into_bytes());
    Request::post(path)
        .header("x-agent-id", agent)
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

fn agent_router(runtime: &PgPool, keys: Arc<AgentKeys>) -> Router {
    telemetry_router_with_monitoring(
        Receiver {
            ingest: IngestTelemetryUseCase(Arc::new(PgTelemetryRepository(runtime.clone()))),
            keys,
        },
        Arc::new(MonitoringRepository(runtime.clone())),
    )
}

async fn check_telemetry_view_permission(admin: &PgPool, app: &Router, security: &Crypto) {
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO public.dat_user (username, display_name)
        VALUES ('monitoring-view-fixture', 'Monitoring View') RETURNING id",
    )
    .fetch_one(admin)
    .await
    .unwrap();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO public.dat_role (company_id, code, name)
        VALUES ($1, 'MONITORING_VIEW', 'Monitoring View') RETURNING id",
    )
    .bind(WEST)
    .fetch_one(admin)
    .await
    .unwrap();
    sqlx::query("INSERT INTO public.trx_user_company_access (user_id, company_id) VALUES ($1, $2)")
        .bind(user)
        .bind(WEST)
        .execute(admin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public.trx_user_company_role (user_id, company_id, role_id) VALUES ($1, $2, $3)")
        .bind(user).bind(WEST).bind(role).execute(admin).await.unwrap();
    sqlx::query(
        "INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view)
        SELECT $1, sub_module_id, true FROM public.dat_sub_module WHERE sub_code = 'MS02'",
    )
    .bind(role)
    .execute(admin)
    .await
    .unwrap();
    let session = token(admin, security, WEST, user).await;
    request(
        app,
        Method::GET,
        METRICS,
        &session,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        app,
        Method::GET,
        MONITORS,
        &session,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    sqlx::query(
        "UPDATE public.trx_role_permission SET sub_module_id = (
        SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = 'MS01'
    ) WHERE role_id = $1",
    )
    .bind(role)
    .execute(admin)
    .await
    .unwrap();
    request(
        app,
        Method::GET,
        METRICS,
        &session,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    request(
        app,
        Method::GET,
        MONITORS,
        &session,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        app,
        Method::POST,
        REGISTRY,
        &session,
        WEST,
        json!({"agent_id":"read-only", "server_id":Uuid::new_v4()}),
        StatusCode::FORBIDDEN,
    )
    .await;
}

async fn check_agent_identity(
    admin: &PgPool,
    app: &Router,
    agents: &Router,
    west: &str,
    hq: &str,
) -> String {
    let west_server = Uuid::new_v4();
    let hq_server = Uuid::new_v4();
    sqlx::query("INSERT INTO public.dat_server (server_id, company_id, hostname, ip_address)
                VALUES ($1, $2, 'west-agent-fixture', '192.0.2.1'), ($3, $4, 'hq-agent-fixture', '192.0.2.2')")
        .bind(west_server).bind(WEST).bind(hq_server).bind(HQ).execute(admin).await.unwrap();

    let rotate = format!("{REGISTRY}/{AGENT}/rotate");
    let hq_agent = "monitoring-hq-agent";
    let legacy = "/api/v1/agent/telemetry";
    request(
        app,
        Method::POST,
        REGISTRY,
        west,
        WEST,
        json!({"agent_id":AGENT, "server_id":hq_server}),
        StatusCode::NOT_FOUND,
    )
    .await;
    let a = request(
        app,
        Method::POST,
        REGISTRY,
        west,
        WEST,
        json!({"agent_id":AGENT, "server_id":west_server}),
        StatusCode::CREATED,
    )
    .await;
    let b = request(
        app,
        Method::POST,
        REGISTRY,
        hq,
        HQ,
        json!({"agent_id":hq_agent, "server_id":hq_server}),
        StatusCode::CREATED,
    )
    .await;
    let key_a = a["hmac_key"].as_str().unwrap();
    let key_b = b["hmac_key"].as_str().unwrap();
    assert!(key_a != key_b);
    assert_eq!(a["server_id"], west_server.to_string());

    let send = |id: &str, key: &str, nonce: &str| {
        machine_request(
            id,
            key,
            legacy,
            legacy,
            nonce,
            &json!({"agent_id":id, "company_id":HQ}),
        )
    };
    let plan_route = format!("{REGISTRY}/{AGENT}/endpoint-plan");
    let plan = json!({"primary":"https://main.example","secondary":"https://dr.example:8443"});
    request(
        app,
        Method::POST,
        &plan_route,
        hq,
        HQ,
        plan.clone(),
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        app,
        Method::POST,
        &plan_route,
        west,
        WEST,
        plan,
        StatusCode::NO_CONTENT,
    )
    .await;
    let author:Uuid=sqlx::query_scalar("SELECT user_id FROM log_audit_trail WHERE resource_id=$1 AND action_type='AGENT_ENDPOINT_PLANNED' AND company_id=$2")
        .bind(AGENT).bind(WEST).fetch_one(admin).await.unwrap();
    assert_eq!(author, ADMIN);
    let shared_nonce = nonce();
    tokio::join!(
        agent_request(
            agents,
            send(AGENT, key_a, &shared_nonce),
            StatusCode::NO_CONTENT
        ),
        agent_request(
            agents,
            send(hq_agent, key_b, &shared_nonce),
            StatusCode::NO_CONTENT
        ),
    );
    agent_request(
        agents,
        send(hq_agent, key_a, &nonce()),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let delivery = json!({"agent_id":AGENT, "sample_id":Uuid::new_v4(),
        "active_endpoint":"https://dr.example:8443","endpoint_role":"secondary","queue_depth":8640});
    for _ in 0..2 {
        agent_request(
            agents,
            machine_request(AGENT, key_a, legacy, legacy, &nonce(), &delivery),
            StatusCode::NO_CONTENT,
        )
        .await;
    }
    let old = json!({"agent_id":AGENT,"sample_id":Uuid::new_v4(),"buffered":true,
        "collected_at":Utc::now()-Duration::hours(23),"active_endpoint":"https://old.example","endpoint_role":"primary"});
    agent_request(
        agents,
        machine_request(AGENT, key_a, legacy, legacy, &nonce(), &old),
        StatusCode::NO_CONTENT,
    )
    .await;
    agent_request(
        agents,
        machine_request(AGENT, key_a, legacy, legacy, &nonce(), &old),
        StatusCode::NO_CONTENT,
    )
    .await;
    let mut expired = old.clone();
    expired["collected_at"] = json!(Utc::now() - Duration::hours(25));
    agent_request(
        agents,
        machine_request(AGENT, key_a, legacy, legacy, &nonce(), &expired),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let counts:(i64,i64,String)=sqlx::query_as("SELECT
        (SELECT count(*) FROM trx_agent_telemetry WHERE agent_id=$1 AND payload ? 'sample_id'),
        (SELECT count(*) FROM log_audit_trail WHERE resource_id=$1 AND action_type='AGENT_ENDPOINT_CHANGED'),
        (SELECT payload->>'active_endpoint' FROM trx_telemetry_latest WHERE agent_id=$1)")
        .bind(AGENT).fetch_one(admin).await.unwrap();
    assert_eq!(counts, (2, 1, "https://dr.example:8443".into()));
    let foreign = format!("{METRICS}?agent_id={hq_agent}");
    request(
        app,
        Method::GET,
        &foreign,
        west,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let inventory = request(
        app,
        Method::GET,
        METRICS,
        west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let listed = inventory["agents"].as_array().unwrap();
    assert!(listed.iter().any(|row| row["agent_id"] == AGENT
        && row["server_id"] == west_server.to_string()
        && row["endpoint_role"] == "secondary"
        && row["queue_depth"] == 8640
        && row["last_sync_at"].is_string()));
    assert!(listed
        .iter()
        .all(|row| row["agent_id"] != hq_agent && row.get("hmac_key").is_none()));
    request(
        app,
        Method::POST,
        &rotate,
        hq,
        HQ,
        json!({"server_id":hq_server}),
        StatusCode::NOT_FOUND,
    )
    .await;
    let rotated = request(
        app,
        Method::POST,
        &rotate,
        west,
        WEST,
        json!({"server_id":west_server}),
        StatusCode::OK,
    )
    .await;
    let key_rotated = rotated["hmac_key"].as_str().unwrap();
    assert!(key_rotated != key_a);
    agent_request(
        agents,
        send(AGENT, key_a, &nonce()),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    agent_request(
        agents,
        send(AGENT, key_rotated, &nonce()),
        StatusCode::NO_CONTENT,
    )
    .await;
    let revoke = format!("{REGISTRY}/{hq_agent}");
    request(
        app,
        Method::DELETE,
        &revoke,
        west,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        app,
        Method::DELETE,
        &revoke,
        hq,
        HQ,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    agent_request(
        agents,
        send(hq_agent, key_b, &nonce()),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let inventory = request(
        app,
        Method::GET,
        METRICS,
        hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(inventory["agents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["agent_id"] == hq_agent
            && row["status"] == "OFFLINE"
            && row["credential_active"] == false));
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM public.log_audit_trail
        WHERE module_code = 'MS01' AND resource_id IN ($1, $2)
        AND (new_state IS NULL OR new_state = jsonb_build_object('server_id', new_state->'server_id'))")
        .bind(AGENT).bind(hq_agent).fetch_one(admin).await.unwrap();
    assert_eq!(audit, 4);
    key_rotated.to_owned()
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
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(runtime.clone())),
        passwords: security.clone(),
    });
    let keys = Arc::new(AgentKeys(Zeroizing::new(KEY.to_vec())));
    let alerts = Arc::new(AlertService::new(
        AlertRepository(runtime.clone()),
        WebhookConnector::new(None, vec![]).unwrap(),
    ));
    let app = monitoring_router(
        auth.clone(),
        rbac.clone(),
        Arc::new(MonitoringRepository(runtime.clone())),
    )
    .merge(alert_router(auth.clone(), rbac.clone(), alerts.clone()))
    .merge(telemetry_metrics_router(
        auth,
        rbac,
        Arc::new(PgTelemetryRepository(runtime.clone())),
        Some(keys.clone()),
    ));
    let agents = agent_router(&runtime, keys);

    let west = token(&admin, &security, WEST, ADMIN).await;
    let hq = token(&admin, &security, HQ, ADMIN).await;
    check_telemetry_view_permission(&admin, &app, &security).await;
    let agent_key = check_agent_identity(&admin, &app, &agents, &west, &hq).await;
    let machine_request = |path: &str, signed_path: &str, nonce: &str, body: &Value| {
        machine_request(AGENT, &agent_key, path, signed_path, nonce, body)
    };
    agent_request(
        &agents,
        machine_request(TARGETS, INGEST, &nonce(), &json!({"allowed": []})),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    agent_request(
        &agents,
        machine_request(INGEST, INGEST, &nonce(), &json!({"checks": []})),
        StatusCode::BAD_REQUEST,
    )
    .await;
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
    assert!(metrics["publication"].is_null());
    let path = format!("{MONITORS}/{monitor}/publication");
    let body = json!({"publish":true,"label":"Kasir"});
    request(
        &app,
        Method::PUT,
        &path,
        &hq,
        HQ,
        body.clone(),
        StatusCode::NOT_FOUND,
    )
    .await;
    let publication = request(&app, Method::PUT, &path, &west, WEST, body, StatusCode::OK).await;
    let public = format!(
        "/api/v1/monitoring/status-page/{}",
        publication["slug"].as_str().unwrap()
    );
    let stale = agent_request(
        &app,
        Request::get(&public).body(Body::empty()).unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(stale, json!({"name":"Kasir","status":"UNKNOWN"}));
    let rule = request(&app, Method::POST, "/api/v1/monitoring/alert-rules", &west, WEST,
        json!({"monitor_id":monitor,"metric_type":"is_up","condition":"eq","threshold_value":0,"duration_sec":0}),
        StatusCode::CREATED).await;
    let worker = tokio::spawn(alerts.run());
    let mut incident_id = None;
    for (expected, incident_status) in [("DOWN", "TRIGGERED"), ("UP", "RESOLVED")] {
        let at = Utc::now();
        let fresh =
            json!({"checks":[check(json!(monitor),at,if expected=="DOWN" {503}else{200},50)]});
        agent_request(
            &agents,
            machine_request(INGEST, INGEST, &nonce(), &fresh),
            StatusCode::OK,
        )
        .await;
        let status = agent_request(
            &app,
            Request::get(&public).body(Body::empty()).unwrap(),
            StatusCode::OK,
        )
        .await;
        assert_eq!(status, json!({"name":"Kasir","status":expected}));
        let id = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                let page = request(
                    &app,
                    Method::GET,
                    "/api/v1/monitoring/incidents",
                    &west,
                    WEST,
                    Value::Null,
                    StatusCode::OK,
                )
                .await;
                if let Some(item) = page["items"].as_array().unwrap().iter().find(|item| {
                    item["rule_id"] == rule["rule_id"] && item["status"] == incident_status
                }) {
                    return item["incident_id"].as_str().unwrap().to_owned();
                }
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            }
        })
        .await
        .expect("expected alert transition for signed check");
        if let Some(previous) = &incident_id {
            assert_eq!(previous, &id);
        } else {
            let ack = request(
                &app,
                Method::POST,
                &format!("/api/v1/monitoring/incidents/{id}/acknowledge"),
                &west,
                WEST,
                Value::Null,
                StatusCode::OK,
            )
            .await;
            assert_eq!(ack["status"], "ACKNOWLEDGED");
            incident_id = Some(id);
        }
    }
    worker.abort();
    request(
        &app,
        Method::PUT,
        &path,
        &west,
        WEST,
        json!({"publish":false}),
        StatusCode::OK,
    )
    .await;
    agent_request(
        &app,
        Request::get(&public).body(Body::empty()).unwrap(),
        StatusCode::NOT_FOUND,
    )
    .await;

    for change in [
        json!({"target_url":"https://changed.example"}),
        json!({"is_active":false}),
    ] {
        let next = request(
            &app,
            Method::PUT,
            &path,
            &west,
            WEST,
            json!({"publish":true,"label":"Kasir"}),
            StatusCode::OK,
        )
        .await;
        assert_ne!(publication["slug"], next["slug"]);
        request(
            &app,
            Method::PUT,
            &format!("{MONITORS}/{monitor}"),
            &west,
            WEST,
            change,
            StatusCode::OK,
        )
        .await;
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
        assert!(metrics["publication"].is_null());
    }
}
