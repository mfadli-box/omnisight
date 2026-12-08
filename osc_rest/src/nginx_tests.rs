use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::http::{Method, StatusCode};
use osc_rest::{
    application::{
        rbac::RbacService,
        use_cases::nginx::{NginxController, NginxService},
        AuthService,
    },
    domain::entities::nginx::{NginxError, ProxyHostDTO},
    infrastructure::{
        hris_client::HrisClientImpl,
        nginx_controller::{HostApproval, LocalConfig, LocalNginx},
        postgres::PgAuthRepository,
        repositories::{nginx_repo::NginxRepository, rbac_repo::RbacRepository},
        security::Crypto,
    },
    presentation::router::nginx_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const LOCAL_ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const HOSTS: &str = "/api/v1/gateway/nginx/hosts";
const RELOAD: &str = "/api/v1/gateway/nginx/reload";
const DOMAIN: &str = "proxy.example.test";
const PRIMARY: &str = "http://127.0.0.1:28090/service/";
const SECONDARY: &str = "http://127.0.0.1:28091/service/";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = env::temp_dir().join(format!("nm01-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("hosts")).unwrap();
        Self(dir)
    }

    fn script(&self, filename: &str, body: &str) -> PathBuf {
        let path = self.0.join(filename);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn simulated(&self) -> LocalNginx {
        let dir = self.0.display();
        let nginx = self.script("nginx", &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$3\" >> {dir}/commands\nif [ \"$3\" = -t ] && [ -f {dir}/reject ]; then exit 1; fi\n"
        ));
        let certbot = self.script("certbot", &format!(
            "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = --cert-name ]; then\n    base={dir}/certs/live/$2\n    mkdir -p \"$base\"\n    touch \"$base/fullchain.pem\" \"$base/privkey.pem\"\n    exit 0\n  fi\n  shift\ndone\nexit 1\n"
        ));
        config(&self.0, nginx, certbot)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn config(dir: &Path, nginx: PathBuf, certbot: PathBuf) -> LocalNginx {
    LocalNginx::new(LocalConfig {
        nginx,
        certbot,
        nginx_config: dir.join("nginx.conf"),
        include_dir: dir.join("hosts"),
        certbot_config_dir: dir.join("certs"),
        certbot_work_dir: dir.join("work"),
        certbot_logs_dir: dir.join("logs"),
        acme_webroot: dir.join("acme"),
        acme_email: "ops@example.test".into(),
        ca_bundle: dir.join("ca.pem"),
        http_port: 28080,
        https_port: 28443,
        approvals: vec![HostApproval {
            company_id: WEST,
            domain_name: DOMAIN.into(),
            upstream_origins: [
                "http://127.0.0.1:28090".into(),
                "http://127.0.0.1:28091".into(),
            ]
            .into(),
        }],
    })
    .unwrap()
}

fn host() -> ProxyHostDTO {
    ProxyHostDTO {
        host_id: Uuid::new_v4(),
        company_id: WEST,
        domain_name: DOMAIN.into(),
        upstream_url: PRIMARY.into(),
        upstreams: vec![SECONDARY.into()],
        ssl_enabled: false,
        ssl_cert_path: None,
        ssl_key_path: None,
        is_active: true,
    }
}

#[tokio::test]
async fn nginx_validates_template_and_restores_file_before_any_invalid_reload() {
    let fixture = Fixture::new();
    let controller = fixture.simulated();
    let mut host = host();
    controller.approve(&mut host).unwrap();
    let mut operation = controller.operation().unwrap();
    assert!(matches!(controller.operation(), Err(NginxError::Conflict)));
    operation.apply(&host, false).await.unwrap();
    let path = fixture
        .0
        .join("hosts")
        .join(format!("omnisight-{}.conf", host.host_id));
    let before = fs::read_to_string(&path).unwrap();
    assert!(before.contains("server 127.0.0.1:28091;"));
    assert!(before.contains("/.well-known/acme-challenge/"));
    fs::write(fixture.0.join("reject"), "").unwrap();
    host.is_active = false;
    assert_eq!(
        operation.apply(&host, false).await,
        Err(NginxError::ConfigRejected)
    );
    assert_eq!(fs::read_to_string(path).unwrap(), before);
    assert_eq!(
        fs::read_to_string(fixture.0.join("commands")).unwrap(),
        "-t\n-s\n-t\n"
    );

    host.upstream_url = "http://127.0.0.1:28090/a;include".into();
    assert_eq!(controller.approve(&mut host), Err(NginxError::Invalid));
    host.upstream_url = PRIMARY.into();
    host.company_id = HQ;
    assert_eq!(controller.approve(&mut host), Err(NginxError::Forbidden));
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL instance and Nginx test fixture"]
async fn nginx_postgres_http_host_lifecycle() {
    let admin = PgPool::connect(&env::var("NGINX_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("NGINX_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let fixture = Fixture::new();
    let actual = env::var_os("NGINX_TEST_FIXTURE").map(PathBuf::from);
    let base = actual.as_deref().unwrap_or(&fixture.0);
    let engine = match actual.as_ref() {
        Some(dir) => config(dir, dir.join("nginx"), dir.join("certbot")),
        None => fixture.simulated(),
    };
    let security = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth_repo = Arc::new(PgAuthRepository(runtime.clone()));
    let auth = Arc::new(AuthService {
        users: auth_repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: auth_repo.clone(),
        sessions: auth_repo,
        security: security.clone(),
    });
    let app = nginx_router(
        auth,
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(runtime.clone())),
            passwords: security.clone(),
        }),
        Arc::new(NginxService {
            store: Box::new(NginxRepository(runtime.clone())),
            controller: Some(Box::new(engine)),
        }),
    );
    let west = token(&admin, &security, WEST, ADMIN).await;
    let east = token(&admin, &security, HQ, ADMIN).await;
    let local = token(&admin, &security, WEST, LOCAL_ADMIN).await;
    let input = json!({"domain_name":DOMAIN,"upstream_url":PRIMARY,"upstreams":[SECONDARY]});
    request(
        &app,
        Method::POST,
        HOSTS,
        &east,
        HQ,
        input.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::POST,
        RELOAD,
        &local,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let data = request(
        &app,
        Method::POST,
        HOSTS,
        &west,
        WEST,
        input.clone(),
        StatusCode::CREATED,
    )
    .await;
    request(
        &app,
        Method::POST,
        HOSTS,
        &west,
        WEST,
        input,
        StatusCode::CONFLICT,
    )
    .await;
    let id = data["host_id"].as_str().unwrap();
    let path = format!("{HOSTS}/{id}");
    request(
        &app,
        Method::PUT,
        &path,
        &east,
        HQ,
        json!({"is_active":false}),
        StatusCode::NOT_FOUND,
    )
    .await;
    let other = request(
        &app,
        Method::GET,
        HOSTS,
        &east,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(other["total"], 0);
    let unscoped: i64 = sqlx::query_scalar("SELECT count(*) FROM public.dat_nginx_hosts")
        .fetch_one(&runtime)
        .await
        .unwrap();
    assert_eq!(unscoped, 0);

    if actual.is_some() {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let url = env::var("NGINX_TEST_PROXY_URL").unwrap();
        let mut ready = false;
        for _ in 0..20 {
            if let Ok(response) = client.get(&url).header("Host", DOMAIN).send().await {
                if response.status() == StatusCode::OK {
                    assert_eq!(response.text().await.unwrap().trim(), "upstream-ok");
                    ready = true;
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(ready, "Nginx never served the published host");
        let checks = tokio::spawn(async move {
            for _ in 0..25 {
                let response = client
                    .get(&url)
                    .header("Host", DOMAIN)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::OK);
                assert_eq!(response.text().await.unwrap().trim(), "upstream-ok");
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        });
        request(
            &app,
            Method::PUT,
            &path,
            &west,
            WEST,
            json!({"upstream_url":SECONDARY,"upstreams":[PRIMARY]}),
            StatusCode::OK,
        )
        .await;
        checks.await.unwrap();
        fs::write(base.join("hosts/reject.conf"), "invalid_directive;").unwrap();
    } else {
        fs::write(base.join("reject"), "").unwrap();
    }
    request(
        &app,
        Method::PUT,
        &path,
        &west,
        WEST,
        json!({"is_active":false}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let listed = request(
        &app,
        Method::GET,
        HOSTS,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(listed["items"][0]["is_active"], true);
    assert!(base
        .join("hosts")
        .join(format!("omnisight-{id}.conf"))
        .exists());
    fs::remove_file(if actual.is_some() {
        base.join("hosts/reject.conf")
    } else {
        base.join("reject")
    })
    .unwrap();
    let ssl = request(
        &app,
        Method::POST,
        &format!("{path}/ssl"),
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(ssl["ssl_enabled"], true);
    let reload = request(
        &app,
        Method::POST,
        RELOAD,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reload["reload_requested"], true);
    request(
        &app,
        Method::DELETE,
        &path,
        &west,
        WEST,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(!base
        .join("hosts")
        .join(format!("omnisight-{id}.conf"))
        .exists());
}
