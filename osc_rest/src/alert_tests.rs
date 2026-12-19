use std::{env, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    Router,
};
use chrono::{DateTime, TimeDelta, Utc};
use osc_rest::{
    application::{rbac::RbacService, use_cases::alert::AlertService, AuthService},
    infrastructure::{
        connectors::webhook::WebhookConnector,
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::{alert_repo::AlertRepository, rbac_repo::RbacRepository},
        security::Crypto,
    },
    modules::monitoring::{
        ingest::{AuthenticatedSample, TelemetryRepository},
        telemetry_repository::PgTelemetryRepository,
    },
    presentation::router::alert_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const RULES: &str = "/api/v1/monitoring/alert-rules";
const INCIDENTS: &str = "/api/v1/monitoring/incidents";
const CHANNELS: &str = "/api/v1/monitoring/notification-channels";
const HOOK: &str = "https://hooks.example.test/alerts";

fn service(pool: &PgPool, key: Option<&[u8]>) -> Arc<AlertService> {
    Arc::new(AlertService::new(
        AlertRepository(pool.clone()),
        WebhookConnector::new(key, vec![(WEST, HOOK.into())]).unwrap(),
    ))
}

fn app(pool: &PgPool, service: Arc<AlertService>) -> (Router, Arc<Crypto>) {
    let repository = Arc::new(PgAuthRepository(pool.clone()));
    let security = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: repository.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: repository.clone(),
        sessions: repository,
        security: security.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool.clone())),
        passwords: security.clone(),
    });
    (alert_router(auth, rbac, service), security)
}

#[tokio::test]
async fn alert_routes_require_an_authenticated_session() {
    let pool = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    pool.close().await;
    let (router, _) = app(&pool, service(&pool, None));
    for (method, path) in [
        (Method::GET, RULES),
        (Method::POST, CHANNELS),
        (Method::GET, INCIDENTS),
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("x-company-id", WEST.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

async fn monitor_sample(pool: &PgPool, monitor: Uuid, at: DateTime<Utc>, millis: i32) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('omnisight.company_id', $1, true)")
        .bind(WEST.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO public.log_monitor_checks
        (company_id, monitor_id, check_id, status_code, response_time_ms, is_up, checked_at)
        VALUES ($1,$2,$3,200,$4,true,$5)",
    )
    .bind(WEST)
    .bind(monitor)
    .bind(Uuid::new_v4())
    .bind(millis)
    .bind(at)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn system_sample(pool: &PgPool, agent: &str, cpu: u64) {
    let nonce = Uuid::new_v4().simple().to_string().repeat(2);
    let repository = PgTelemetryRepository(pool.clone());
    let identity = repository
        .identity(agent)
        .await
        .ok()
        .flatten()
        .expect("agent fixture");
    repository
        .record(
            AuthenticatedSample {
                agent_id: agent,
                identity,
                nonce,
                sent_at: Utc::now().timestamp(),
                expires_at: Utc::now().timestamp() + 30,
            },
            &json!({"agent_id":agent, "cpu_percent":cpu, "memory_total_bytes":4096}),
        )
        .await
        .unwrap_or_else(|_| panic!("system telemetry write failed"));
}

async fn wait_until(mut ready: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(12), async {
        while !ready().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("worker did not complete within the verification window");
}

#[tokio::test]
#[ignore = "requires a freshly initialized disposable PostgreSQL instance"]
async fn alert_postgres_evaluates_both_sources_and_queues_tenant_scoped_notifications() {
    let admin = PgPool::connect(&env::var("ALERT_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("ALERT_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let key = [1; 32];
    let configured = service(&runtime, Some(&key));
    let (router, security) = app(&runtime, configured.clone());
    let west = token(&admin, &security, WEST, ADMIN).await;
    let hq = token(&admin, &security, HQ, ADMIN).await;

    let options = request(
        &router,
        Method::GET,
        "/api/v1/monitoring/alert-options",
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        options,
        json!({"can_create":true,"can_update":true,"can_export":true})
    );

    let monitor: Uuid = sqlx::query_scalar("INSERT INTO public.dat_monitors
        (company_id, name, type, target_url, interval_sec, timeout_sec)
        VALUES ($1,'Monitor alert','https','https://health.example.test',20,5) RETURNING monitor_id")
        .bind(WEST).fetch_one(&admin).await.unwrap();
    let agent = format!("alert-test-{}", Uuid::new_v4().simple());
    sqlx::query(
        "WITH server AS (
        INSERT INTO public.dat_server (company_id, hostname, ip_address)
        VALUES ($2, $1, '192.0.2.50') RETURNING server_id
    ) INSERT INTO public.dat_agent (agent_id, company_id, server_id, credential_version)
    SELECT $1, $2, server_id, gen_random_uuid() FROM server",
    )
    .bind(&agent)
    .bind(WEST)
    .execute(&admin)
    .await
    .unwrap();

    let rule = json!({"monitor_id":monitor,"metric_type":"response_time_ms","condition":"gt",
        "threshold_value":50,"duration_sec":2});
    request(
        &router,
        Method::POST,
        RULES,
        &hq,
        HQ,
        rule.clone(),
        StatusCode::NOT_FOUND,
    )
    .await;
    let rule = request(
        &router,
        Method::POST,
        RULES,
        &west,
        WEST,
        rule,
        StatusCode::CREATED,
    )
    .await;
    let rule_id = rule["rule_id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let system = request(
        &router,
        Method::POST,
        RULES,
        &west,
        WEST,
        json!({"agent_id":agent, "metric_type":"cpu_percent", "condition":"gte",
            "threshold_value":90, "duration_sec":0}),
        StatusCode::CREATED,
    )
    .await;
    let system_rule = system["rule_id"].as_str().unwrap().parse::<Uuid>().unwrap();

    let channel =
        json!({"type":"webhook","config":{"url":HOOK,"bearer_token":"synthetic-credential"}});
    request(
        &router,
        Method::POST,
        CHANNELS,
        &hq,
        HQ,
        channel.clone(),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let channel = request(
        &router,
        Method::POST,
        CHANNELS,
        &west,
        WEST,
        channel,
        StatusCode::CREATED,
    )
    .await;
    assert!(channel.get("config").is_none());
    let channel = channel["channel_id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let bytes: Vec<u8> = sqlx::query_scalar(
        "SELECT config_json_encrypted FROM public.dat_notification_channels WHERE channel_id = $1",
    )
    .bind(channel)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(!bytes
        .windows(b"synthetic-credential".len())
        .any(|window| window == b"synthetic-credential"));

    let evaluator = tokio::spawn(service(&runtime, None).run());
    let first = Utc::now() + TimeDelta::seconds(1);
    monitor_sample(&runtime, monitor, first, 70).await;
    wait_until(async || sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT FROM public.trx_alert_rule_state WHERE rule_id = $1 AND violating_since IS NOT NULL)",
    ).bind(rule_id).fetch_one(&admin).await.unwrap()).await;
    let empty = request(
        &router,
        Method::GET,
        INCIDENTS,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(empty["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["rule_id"] != rule_id.to_string()));
    monitor_sample(&runtime, monitor, first + TimeDelta::seconds(2), 80).await;
    wait_until(async || count_incidents(&admin, rule_id, "TRIGGERED").await == 1).await;

    let incidents = request(
        &router,
        Method::GET,
        INCIDENTS,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let item = incidents["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["rule_id"] == rule_id.to_string())
        .unwrap();
    let incident = item["incident_id"].as_str().unwrap();
    let rule_path = format!("{RULES}/{rule_id}/activation");
    let channel_path = format!("{CHANNELS}/{channel}/activation");
    for path in [&rule_path, &channel_path] {
        request(
            &router,
            Method::PUT,
            path,
            &hq,
            HQ,
            json!({"is_active":false}),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    request(
        &router,
        Method::PUT,
        &rule_path,
        &west,
        WEST,
        json!({"is_active":false}),
        StatusCode::CONFLICT,
    )
    .await;
    let ack_path = format!("{INCIDENTS}/{incident}/acknowledge");
    request(
        &router,
        Method::POST,
        &ack_path,
        &hq,
        HQ,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let ack = request(
        &router,
        Method::POST,
        &ack_path,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(ack["status"], "ACKNOWLEDGED");
    let ack_again = request(
        &router,
        Method::POST,
        &ack_path,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(ack_again["acknowledged_at"], ack["acknowledged_at"]);

    monitor_sample(&runtime, monitor, first + TimeDelta::seconds(3), 20).await;
    wait_until(async || count_incidents(&admin, rule_id, "RESOLVED").await == 1).await;
    request(
        &router,
        Method::POST,
        &ack_path,
        &west,
        WEST,
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    system_sample(&runtime, &agent, 99).await;
    wait_until(async || count_incidents(&admin, system_rule, "TRIGGERED").await == 1).await;
    system_sample(&runtime, &agent, 30).await;
    wait_until(async || count_incidents(&admin, system_rule, "RESOLVED").await == 1).await;
    evaluator.abort();

    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.trx_alert_deliveries WHERE channel_id = $1 AND finished_at IS NULL",
    ).bind(channel).fetch_one(&admin).await.unwrap();
    assert_eq!(queued, 4);

    // Nonaktifkan tujuan fixture supaya worker menguji antrean tanpa mengirim ke penyedia.
    sqlx::query(
        "UPDATE public.dat_notification_channels SET is_active = false WHERE channel_id = $1",
    )
    .bind(channel)
    .execute(&admin)
    .await
    .unwrap();
    let deliveries = tokio::spawn(configured.run());
    wait_until(async || sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM public.trx_alert_deliveries WHERE channel_id = $1 AND outcome = 'failed' AND attempts = 1",
    ).bind(channel).fetch_one(&admin).await.unwrap() == 4).await;
    let deliveries_order = sqlx::query_as::<_, (String, DateTime<Utc>)>(
        "SELECT event, finished_at FROM public.trx_alert_deliveries
         WHERE channel_id = $1 ORDER BY finished_at",
    )
    .bind(channel)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(deliveries_order.first().unwrap().0, "TRIGGERED");
    assert_eq!(deliveries_order.last().unwrap().0, "RESOLVED");
    assert!(deliveries_order
        .windows(2)
        .all(|pair| pair[1].1 - pair[0].1 >= TimeDelta::milliseconds(800)));
    deliveries.abort();
    for (path, resource) in [(&rule_path, rule_id), (&channel_path, channel)] {
        for active in [true, false, false, true] {
            request(
                &router,
                Method::PUT,
                path,
                &west,
                WEST,
                json!({"is_active":active}),
                StatusCode::NO_CONTENT,
            )
            .await;
        }
        let actions = sqlx::query_scalar::<_,i64>("SELECT count(*) FROM public.log_audit_trail
            WHERE company_id=$1 AND resource_id=$2 AND action_type IN ('ALERT_RULE_STATUS','ALERT_CHANNEL_STATUS')")
            .bind(WEST).bind(resource.to_string()).fetch_one(&admin).await.unwrap();
        assert_eq!(actions, if resource == rule_id { 2 } else { 3 });
    }
}

async fn count_incidents(pool: &PgPool, rule: Uuid, status: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM public.trx_incidents WHERE rule_id = $1 AND status = $2",
    )
    .bind(rule)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}
