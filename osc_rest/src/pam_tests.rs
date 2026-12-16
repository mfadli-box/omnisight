use std::{env, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    Router,
};
use futures_util::{SinkExt, StreamExt};
use osc_rest::{
    application::{rbac::RbacService, AuthService},
    infrastructure::{
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::{pam_repo::PamRepository, rbac_repo::RbacRepository},
        security::Crypto,
    },
    presentation::{
        handlers::pam::{PamConfig, PamService},
        router::pam_router,
    },
};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
};
use tower::ServiceExt;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const ASSETS: &str = "/api/v1/pam/assets";
const START: &str = "/api/v1/pam/sessions/start";

fn router(pool: PgPool, config: Option<PamConfig>) -> (Router, Arc<Crypto>) {
    let auth_repo = Arc::new(PgAuthRepository(pool.clone()));
    let crypto = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: auth_repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: auth_repo.clone(),
        sessions: auth_repo,
        security: crypto.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool.clone())),
        passwords: crypto.clone(),
    });
    let service = Arc::new(PamService::new(PamRepository(pool), config).unwrap());
    (pam_router(auth, rbac, service), crypto)
}

#[tokio::test]
async fn pam_assets_and_start_require_jwt() {
    let pool = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    pool.close().await;
    let (app, _) = router(pool, None);
    for (method, uri) in [
        (Method::GET, ASSETS),
        (Method::POST, ASSETS),
        (Method::POST, START),
    ] {
        let result = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("x-company-id", HQ.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(result.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL and a PAM Docker workspace fixture"]
async fn pam_postgres_docker_and_websocket() {
    let admin = PgPool::connect(&env::var("PAM_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("PAM_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let (app, crypto) = router(
        runtime,
        Some(PamConfig {
            socket: env::var("PAM_TEST_CONTROL_SOCKET").unwrap().into(),
            key_file: env::var("PAM_TEST_KEY_FILE").unwrap().into(),
            allowed_origins: ["https://pam.example.test".to_owned()]
                .into_iter()
                .collect(),
        }),
    );
    let hq = token(&admin, &crypto, HQ, ADMIN).await;
    let west = token(&admin, &crypto, WEST, ADMIN).await;
    let target = env::var("PAM_TEST_TARGET_IP").unwrap_or_else(|_| "192.0.2.10".into());
    let port = env::var("PAM_TEST_TARGET_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or(22);
    let model = request(&app, Method::POST, ASSETS, &hq, HQ, json!({
        "name":"PM01 Workspace Fixture", "asset_type":"server", "host_ip":target,
        "port":port, "protocol":"ssh", "credential":{"username":"fixture","password":"ephemeral-value"}
    }), StatusCode::CREATED).await;
    assert!(!model.to_string().contains("ephemeral-value"));
    let asset_id = model["asset_id"].clone();
    let foreign = request(
        &app,
        Method::GET,
        ASSETS,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(foreign["items"], json!([]));
    request(
        &app,
        Method::POST,
        START,
        &west,
        WEST,
        json!({"asset_id":asset_id}),
        StatusCode::NOT_FOUND,
    )
    .await;

    let started = request(
        &app,
        Method::POST,
        START,
        &hq,
        HQ,
        json!({"asset_id":asset_id}),
        StatusCode::CREATED,
    )
    .await;
    assert!(!started.to_string().contains("ephemeral-value"));
    assert!(started["session"].get("container_id").is_none());
    let id = started["session"]["session_id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let url = format!(
        "ws://{address}{}",
        started["websocket_path"].as_str().unwrap()
    );
    let protocols = format!(
        "{}, {}",
        started["websocket_protocol"].as_str().unwrap(),
        started["websocket_ticket"].as_str().unwrap()
    );
    let make_request = |origin: &'static str| {
        let mut request = url.as_str().into_client_request().unwrap();
        request
            .headers_mut()
            .insert("Origin", origin.parse().unwrap());
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", protocols.parse().unwrap());
        request
    };
    assert!(connect_async(make_request("https://other.example.test"))
        .await
        .is_err());
    let (mut ws, response) = connect_async(make_request("https://pam.example.test"))
        .await
        .unwrap();
    assert_eq!(
        response.headers()["Sec-WebSocket-Protocol"],
        "omnisight-pam-v1"
    );
    ws.send(Message::Binary(b"interactive".as_slice().into()))
        .await
        .unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reply, Message::Binary(b"interactive".as_slice().into()));
    assert!(connect_async(make_request("https://pam.example.test"))
        .await
        .is_err());
    ws.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let status: String = sqlx::query_scalar(
                "SELECT status FROM public.trx_pam_sessions WHERE session_id = $1",
            )
            .bind(id)
            .fetch_one(&admin)
            .await
            .unwrap();
            if status == "closed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    server.abort();
}
