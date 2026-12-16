use std::{env, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    Router,
};
use osc_rest::{
    application::{
        rbac::RbacService,
        use_cases::siem::{SiemConfig, SiemService, SiemWorker},
        AuthService,
    },
    infrastructure::{
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::{rbac_repo::RbacRepository, siem_repo::SiemRepository},
        security::Crypto,
    },
    presentation::router::siem_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::{
    fs,
    io::AsyncWriteExt,
    time::{sleep, timeout},
};
use tower::ServiceExt;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const EVENTS: &str = "/api/v1/siem/events";
const BANS: &str = "/api/v1/siem/banned-ips";

fn app(
    runtime: PgPool,
    config: Option<SiemConfig>,
) -> (Router, Arc<Crypto>, Arc<SiemService>, SiemWorker) {
    let auth_repo = Arc::new(PgAuthRepository(runtime.clone()));
    let security = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: auth_repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: auth_repo.clone(),
        sessions: auth_repo,
        security: security.clone(),
    });
    let (service, worker) = SiemService::new(SiemRepository(runtime.clone()), config).unwrap();
    let router = siem_router(
        auth,
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(runtime)),
            passwords: security.clone(),
        }),
        service.clone(),
    );
    (router, security, service, worker)
}

#[tokio::test]
async fn siem_routes_require_jwt_before_database_access() {
    let runtime = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    runtime.close().await;
    let (app, _, _, _) = app(runtime, None);
    for (method, path) in [
        (Method::GET, EVENTS),
        (Method::GET, BANS),
        (Method::POST, BANS),
        (Method::DELETE, "/api/v1/siem/banned-ips/192.0.2.10"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("x-company-id", HQ.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

async fn wait_for_rule(path: &std::path::Path, rule: &str, present: bool) {
    timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(config) = fs::read_to_string(path).await {
                if config.contains(rule) == present {
                    break;
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("jail should reconcile");
}

#[tokio::test]
#[ignore = "requires a freshly initialized disposable PostgreSQL instance"]
async fn siem_postgres_automatic_jail_manual_unban_and_tenant_isolation() {
    let admin = PgPool::connect(&env::var("SIEM_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("SIEM_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let work = env::temp_dir().join(format!("siem-integration-{}", Uuid::new_v4()));
    fs::create_dir(&work).await.unwrap();
    let source = work.join("access.log");
    let deny = work.join("banned_ips.conf");
    fs::write(&source, []).await.unwrap();
    let config = serde_json::from_value(json!({
        "company_id": HQ, "protected_ips": [],
        "sources": [{"kind":"nginx_access","path":source}],
        "jail": {"nginx_binary":"/bin/true","nginx_config":work.join("nginx.conf"),"deny_file":deny}
    }))
    .unwrap();
    let (app, security, service, worker) = app(runtime.clone(), Some(config));
    let hq = token(&admin, &security, HQ, ADMIN).await;
    let west = token(&admin, &security, WEST, ADMIN).await;
    let worker = tokio::spawn(worker.run(service));
    wait_for_rule(&deny, "deny ", false).await;

    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(&source)
        .await
        .unwrap();
    for _ in 0..5 {
        log.write_all(b"192.0.2.10 - - [08/Dec/2026:08:00:00 +0000] \"POST /login HTTP/1.1\" 401 10 \"-\" \"fixture\"\n")
            .await.unwrap();
    }
    log.flush().await.unwrap();
    wait_for_rule(&deny, "deny 192.0.2.10;", true).await;

    let events = request(
        &app,
        Method::GET,
        EVENTS,
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(events["items"][0]["attack_pattern"], "brute_force");
    assert_eq!(
        events["items"][0]["raw_log"],
        "source=nginx_access status=401"
    );
    let list = request(
        &app,
        Method::GET,
        BANS,
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(list["items"][0]["ip_address"], "192.0.2.10");
    for endpoint in [EVENTS, BANS] {
        let other = request(
            &app,
            Method::GET,
            endpoint,
            &west,
            WEST,
            Value::Null,
            StatusCode::OK,
        )
        .await;
        assert_eq!(other["total"], 0);
    }
    request(
        &app,
        Method::GET,
        EVENTS,
        &hq,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::DELETE,
        &format!("{BANS}/192.0.2.10"),
        &hq,
        HQ,
        Value::Null,
        StatusCode::ACCEPTED,
    )
    .await;
    wait_for_rule(&deny, "deny 192.0.2.10;", false).await;

    let ban = request(
        &app,
        Method::POST,
        BANS,
        &hq,
        HQ,
        json!({"ip_address":"2001:db8::10","duration_sec":60,"reason":"Verifikasi operasi manual"}),
        StatusCode::ACCEPTED,
    )
    .await;
    assert_eq!(ban["ip_address"], "2001:db8::10");
    wait_for_rule(&deny, "deny 2001:db8::10;", true).await;
    sqlx::query("UPDATE public.dat_banned_ips SET jail_expires_at = now() WHERE ban_id = $1")
        .bind(ban["ban_id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .execute(&admin)
        .await
        .unwrap();
    wait_for_rule(&deny, "deny 2001:db8::10;", false).await;
    // Rotasi berkas harus tetap memproses baris pertama dari inode pengganti.
    fs::rename(&source, work.join("access.log.1"))
        .await
        .unwrap();
    let line = b"192.0.2.20 - - [08/Dec/2026:08:00:00 +0000] \"GET /search?q=information_schema HTTP/1.1\" 403 10 \"-\" \"fixture\"\n";
    fs::write(&source, line.repeat(2)).await.unwrap();
    wait_for_rule(&deny, "deny 192.0.2.20;", true).await;
    let rls_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.log_security_events")
        .fetch_one(&runtime)
        .await
        .unwrap();
    assert_eq!(rls_count, 0);
    worker.abort();
    let _ = worker.await;
    fs::remove_dir_all(&work).await.unwrap();
}
