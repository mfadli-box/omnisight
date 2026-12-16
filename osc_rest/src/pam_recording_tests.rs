use std::{env, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};

use axum::{
    body::{to_bytes, Body},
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
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};
use tower::ServiceExt;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const SECRET: &str = "pam-fixture-credential-only";
const ORIGIN: &str = "https://pam.example.test";

fn app(pool: PgPool, config: Option<PamConfig>, dir: Option<&Path>) -> (Router, Arc<Crypto>) {
    let repo = Arc::new(PgAuthRepository(pool.clone()));
    let crypto = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: repo.clone(),
        sessions: repo,
        security: crypto.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool.clone())),
        passwords: crypto.clone(),
    });
    let mut pam = PamService::new(PamRepository(pool), config).unwrap();
    if let Some(dir) = dir {
        pam = pam
            .with_recording_storage(&dir.join("objects"), &dir.join("recording.key"))
            .unwrap();
    }
    (pam_router(auth, rbac, Arc::new(pam)), crypto)
}

#[tokio::test]
async fn pam_recording_routes_require_authentication() {
    let pool = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    pool.close().await;
    let (app, _) = app(pool, None, None);
    for (method, action) in [
        (Method::GET, "recording"),
        (Method::GET, "commands"),
        (Method::POST, "terminate"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(format!("/api/v1/pam/sessions/{}/{action}", Uuid::new_v4()))
                    .header("X-Company-ID", HQ.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

struct Fixture {
    app: Router,
    admin: PgPool,
    runtime: PgPool,
    hq: String,
    west: String,
    address: std::net::SocketAddr,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
    orchestrator: tokio::task::JoinHandle<()>,
    root: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
        self.orchestrator.abort();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    async fn new() -> Self {
        let admin = PgPool::connect(&env::var("PAM_TEST_ADMIN_URL").unwrap())
            .await
            .unwrap();
        let runtime = PgPool::connect(&env::var("PAM_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let root = std::env::temp_dir().join(format!("pam-guard-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::create_dir(root.join("objects")).unwrap();
        std::fs::set_permissions(root.join("objects"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        let vault = root.join("vault.key");
        std::fs::write(&vault, [50; 32]).unwrap();
        std::fs::write(root.join("recording.key"), [60; 32]).unwrap();
        let socket = root.join("control.sock");
        let unix = UnixListener::bind(&socket).unwrap();
        let orchestrator = tokio::spawn(async move {
            let (stop, _) = tokio::sync::watch::channel(false);
            while let Ok((socket, _)) = unix.accept().await {
                tokio::spawn(peer(socket, stop.clone()));
            }
        });
        let (app, crypto) = app(
            runtime.clone(),
            Some(PamConfig {
                socket,
                key_file: vault,
                allowed_origins: [ORIGIN.into()].into_iter().collect(),
            }),
            Some(&root),
        );
        let hq = token(&admin, &crypto, HQ, ADMIN).await;
        let west = token(&admin, &crypto, WEST, ADMIN).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let cloned = app.clone();
        let server = tokio::spawn(async move { axum::serve(listener, cloned).await });
        Self {
            app,
            admin,
            runtime,
            hq,
            west,
            address,
            server,
            orchestrator,
            root,
        }
    }

    async fn start(&self) -> (Uuid, Value) {
        let asset = request(&self.app, Method::POST, "/api/v1/pam/assets", &self.hq, HQ, json!({
            "name":"Fixture PM01", "asset_type":"server", "host_ip":"192.0.2.10", "port":22, "protocol":"ssh",
            "credential":{"username":"fixture-pam","password":SECRET}
        }), StatusCode::CREATED).await;
        verify_no_secret(&asset.to_string());
        let started = request(
            &self.app,
            Method::POST,
            "/api/v1/pam/sessions/start",
            &self.hq,
            HQ,
            json!({"asset_id":asset["asset_id"]}),
            StatusCode::CREATED,
        )
        .await;
        verify_no_secret(&started.to_string());
        (
            started["session"]["session_id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
            started,
        )
    }

    fn ws_request(&self, started: &Value, ticket: Option<&str>, origin: &str) -> Request<()> {
        let url = format!(
            "ws://{}{}",
            self.address,
            started["websocket_path"].as_str().unwrap()
        );
        let mut request = url.into_client_request().unwrap();
        request
            .headers_mut()
            .insert("Origin", origin.parse().unwrap());
        if let Some(ticket) = ticket {
            request.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                format!("omnisight-pam-v1, {ticket}").parse().unwrap(),
            );
        }
        request
    }

    async fn join(&self, started: &Value) -> WebSocketStream<MaybeTlsStream<TcpStream>> {
        let (ws, response) =
            connect_async(self.ws_request(started, started["websocket_ticket"].as_str(), ORIGIN))
                .await
                .unwrap();
        assert_eq!(
            response.headers()["Sec-WebSocket-Protocol"],
            "omnisight-pam-v1"
        );
        ws
    }

    async fn read_recording(&self, id: Uuid) -> axum::response::Response {
        self.app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/pam/sessions/{id}/recording"))
                    .header("Authorization", format!("Bearer {}", self.hq))
                    .header("X-Company-ID", HQ.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    async fn wait_recording(&self, id: Uuid) -> (Uuid, Vec<u8>) {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let row: Option<Uuid> = sqlx::query_scalar(
                    "SELECT recording_id FROM public.log_pam_recordings WHERE session_id = $1",
                )
                .bind(id)
                .fetch_optional(&self.admin)
                .await
                .unwrap();
                if let Some(recording) = row {
                    let response = self.read_recording(id).await;
                    assert_eq!(response.status(), StatusCode::OK);
                    assert_eq!(
                        response.headers()["Content-Type"],
                        "application/x-asciicast"
                    );
                    return (
                        recording,
                        to_bytes(response.into_body(), 64 * 1024)
                            .await
                            .unwrap()
                            .to_vec(),
                    );
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap()
    }
}

fn verify_no_secret(text: &str) {
    assert!(!text.contains(SECRET));
    assert!(!text.contains("fixture-pam"));
}

// This workspace fixture verifies bootstrap bytes on the private socket only.
async fn peer(socket: UnixStream, stop: tokio::sync::watch::Sender<bool>) -> std::io::Result<()> {
    let mut stream = BufReader::new(socket);
    let mut line = String::new();
    stream.read_line(&mut line).await?;
    let method = line.split_whitespace().next().unwrap_or("").to_owned();
    let mut length = 0;
    loop {
        line.clear();
        if stream.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    match method.as_str() {
        "POST" => {
            let mut body = zeroize::Zeroizing::new(vec![0; length]);
            stream.read_exact(&mut body).await?;
            let expected = body
                .windows(SECRET.len())
                .any(|bytes| bytes == SECRET.as_bytes())
                && body
                    .windows("fixture-pam".len())
                    .any(|bytes| bytes == b"fixture-pam");
            if !expected {
                stream
                    .get_mut()
                    .write_all(
                        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                return Ok(());
            }
            let payload = format!("{{\"container_id\":\"{}\"}}", "a".repeat(64));
            stream.get_mut().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes()).await?;
        }
        "DELETE" => {
            stop.send_replace(true);
            stream
                .get_mut()
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await?;
        }
        "GET" => {
            let mut terminated = stop.subscribe();
            stream.get_mut().write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: omnisight-pam\r\n\r\n").await?;
            loop {
                tokio::select! {
                    _ = terminated.wait_for(|stopped| *stopped) => break,
                    frame = stream.read_u8() => { frame?; }
                }
                let length = stream.read_u32().await? as usize;
                if length > 64 * 1024 {
                    return Err(std::io::Error::other("fixture input too large"));
                }
                let mut received = vec![0; length];
                stream.read_exact(&mut received).await?;
                let output = "fixture stdout 🛡\r\n".as_bytes();
                let split = "fixture stdout ".len() + 2;
                for part in [&output[..split], &output[split..]] {
                    stream.get_mut().write_u8(2).await?;
                    stream.get_mut().write_u32(part.len() as u32).await?;
                    stream.get_mut().write_all(part).await?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

async fn send_marker(ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>, input: &str) -> String {
    ws.send(Message::Text(input.into())).await.unwrap();
    let mut reply = Vec::new();
    for _ in 0..2 {
        reply.extend_from_slice(
            &tokio::time::timeout(Duration::from_secs(4), ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap()
                .into_data(),
        );
    }
    String::from_utf8(reply).unwrap()
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL fixture, run by osc_test/test_pam_security_guard.py"]
async fn pam_recording_zero_exposure() {
    let f = Fixture::new().await;
    let (id, session) = f.start().await;
    let mut ws = f.join(&session).await;
    let output = send_marker(&mut ws, "sudo su\r").await;
    verify_no_secret(&output);
    assert!(output.contains('🛡'));
    let commands = request(
        &f.app,
        Method::GET,
        &format!("/api/v1/pam/sessions/{id}/commands"),
        &f.hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    verify_no_secret(&commands.to_string());
    assert_eq!(commands["items"][0]["command_text"], "sudo su");
    assert_eq!(commands["summary"]["flagged_commands"], 1);
    ws.close(None).await.unwrap();
    let (_, playback) = f.wait_recording(id).await;
    let decoded = String::from_utf8(playback).unwrap();
    verify_no_secret(&decoded);
    let values: Vec<Value> = decoded
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(values[0]["version"], 2);
    assert!(values[1..].iter().all(|event| event[1] == "o"));
    let recorded: String = values[1..]
        .iter()
        .map(|event| event[2].as_str().unwrap())
        .collect();
    assert_eq!(recorded, output);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL fixture, run by osc_test/test_pam_security_guard.py"]
async fn pam_recording_immutability() {
    let f = Fixture::new().await;
    let (id, session) = f.start().await;
    let mut ws = f.join(&session).await;
    let _ = send_marker(&mut ws, "ls opaque-argument\r").await;
    ws.close(None).await.unwrap();
    let (record, first) = f.wait_recording(id).await;
    let path = f.root.join("objects").join(format!("{record}.pam"));
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o400);
    let encrypted = std::fs::read(&path).unwrap();
    assert!(!encrypted
        .windows(b"fixture stdout".len())
        .any(|data| data == b"fixture stdout"));
    for sql in [
        "UPDATE public.log_pam_recordings SET file_size_bytes = 0 WHERE session_id = $1",
        "DELETE FROM public.log_pam_recordings WHERE session_id = $1",
        "DELETE FROM public.log_pam_commands WHERE session_id = $1",
    ] {
        let denied = sqlx::query(sql)
            .bind(id)
            .execute(&f.runtime)
            .await
            .unwrap_err();
        assert_eq!(
            denied.as_database_error().unwrap().code().as_deref(),
            Some("42501")
        );
        let append_only = sqlx::query(sql)
            .bind(id)
            .execute(&f.admin)
            .await
            .unwrap_err();
        assert_eq!(
            append_only.as_database_error().unwrap().code().as_deref(),
            Some("55000")
        );
    }
    let response = f.read_recording(id).await;
    assert_eq!(
        to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .as_ref(),
        first
    );
    // Simulate privileged storage tampering. Playback must fail on authentication.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut changed = encrypted;
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(&path, changed).unwrap();
    assert_eq!(
        f.read_recording(id).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL fixture, run by osc_test/test_pam_security_guard.py"]
async fn pam_recording_unauthorized_session() {
    let f = Fixture::new().await;
    let (id, session) = f.start().await;
    let ticket = session["websocket_ticket"].as_str();
    assert!(connect_async(f.ws_request(&session, None, ORIGIN))
        .await
        .is_err());
    assert!(
        connect_async(f.ws_request(&session, ticket, "https://unapproved.example.test"))
            .await
            .is_err()
    );
    let mut ws = f.join(&session).await;
    assert!(connect_async(f.ws_request(&session, ticket, ORIGIN))
        .await
        .is_err());
    let _ = send_marker(&mut ws, "pwd\r").await;
    let base = format!("/api/v1/pam/sessions/{id}");
    request(
        &f.app,
        Method::POST,
        &format!("{base}/terminate"),
        &f.west,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &f.app,
        Method::POST,
        &format!("{base}/terminate"),
        &f.hq,
        HQ,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let _ = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap();
    f.wait_recording(id).await;
    for item in ["recording", "commands"] {
        request(
            &f.app,
            Method::GET,
            &format!("{base}/{item}"),
            &f.west,
            WEST,
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    }
}
