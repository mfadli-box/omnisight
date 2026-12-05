use super::{PamState, VaultKey};
use crate::{
    domain::pam::bastion_handler::Recording,
    infrastructure::{
        pam_audit::Audit,
        pam_ssh::{connect, CredentialRow},
        rustfs,
    },
    middleware::rbac::{TenantContext, TokenExpiry},
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, State,
    },
    http::{
        header::{AUTHORIZATION, SEC_WEBSOCKET_PROTOCOL},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::Response,
    Extension, Json,
};
use russh::{client, ChannelMsg};
use serde::Deserialize;
use std::{
    collections::HashMap,
    env,
    error::Error,
    net::SocketAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

type Failure = Box<dyn Error + Send + Sync>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    credential_id: Uuid,
}

pub(super) struct Ticket {
    authorization: HeaderValue,
    credential: Uuid,
    expires: std::time::Instant,
}

pub(super) async fn ticket(
    State(state): State<PamState>,
    headers: HeaderMap,
    Json(selector): Json<Selector>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    let authorization = headers
        .get(AUTHORIZATION)
        .ok_or(StatusCode::FORBIDDEN)?
        .clone();
    let mut tickets = state
        .tickets
        .lock()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let now = std::time::Instant::now();
    tickets.retain(|_, ticket| ticket.expires > now);
    if tickets.len() >= 1024 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let id = Uuid::new_v4();
    tickets.insert(
        id,
        Ticket {
            authorization,
            credential: selector.credential_id,
            expires: now + Duration::from_secs(30),
        },
    );
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"ticket":id})),
    ))
}

pub(super) async fn redeem(
    State(state): State<PamState>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<Response, StatusCode> {
    if req.uri().query().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (protocol, bearer) = req
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(','))
        .ok_or(StatusCode::FORBIDDEN)?;
    if protocol.trim() != "pam.ssh.v1" {
        return Err(StatusCode::FORBIDDEN);
    }
    let id = bearer
        .trim()
        .strip_prefix("ticket.")
        .and_then(|s| s.parse::<Uuid>().ok())
        .ok_or(StatusCode::FORBIDDEN)?;
    let ticket = state
        .tickets
        .lock()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .remove(&id)
        .filter(|ticket| ticket.expires > std::time::Instant::now())
        .ok_or(StatusCode::FORBIDDEN)?;
    req.headers_mut()
        .insert(AUTHORIZATION, ticket.authorization);
    *req.uri_mut() = format!("/api/v1/pam/ssh/tunnel?credential_id={}", ticket.credential)
        .parse()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(next.run(req).await)
}

pub(super) async fn upgrade(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Extension(expiry): Extension<TokenExpiry>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(selector): Query<Selector>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let permit = state
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let key = state.key.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let bucket = env::var("RUSTFS_BUCKET").map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let row = sqlx::query_as::<_, CredentialRow>("SELECT host(host_ip),port,username,password_enc,private_key_enc FROM dat_pam_credential WHERE credential_id=$1 AND company_id=$2 AND protocol='SSH'")
        .bind(selector.credential_id).bind(tenant.company_id).fetch_optional(&state.db).await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?.ok_or(StatusCode::NOT_FOUND)?;
    let target = SocketAddr::new(
        row.0.parse().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
        row.1
            .try_into()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
    );
    let session = Uuid::new_v4();
    let pins: HashMap<Uuid, HashMap<SocketAddr, String>> =
        serde_json::from_str(&env::var("PAM_SSH_HOST_PINS").unwrap_or_default())
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let pin = pins
        .get(&tenant.company_id)
        .and_then(|entries| entries.get(&target))
        .cloned();
    let audit = Audit {
        db: state.db,
        session,
        user: tenant.user_id,
        host: row.0.clone(),
    };
    let Some(pin) = pin else {
        audit
            .event("REJECTED")
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        return Err(StatusCode::FORBIDDEN);
    };
    Ok(ws
        .max_frame_size(16384)
        .max_message_size(16384)
        .protocols(["pam.ssh.v1"])
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            let mut recording = Recording::new(tenant.company_id, session);
            let path = format!("s3://{bucket}/{}/", recording.prefix);
            let scope = format!("{}/{}", tenant.company_id, selector.credential_id);
            let ttl = (expiry.0
                - SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64)
                .clamp(0, 3600);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(ttl as u64);
            let setup = async {
                store(&mut recording, &key, &bucket, "start", &[]).await?;
                connect(target, pin, row, &key, &scope).await
            };
            let Ok(Ok((ssh, channel))) = tokio::time::timeout_at(
                deadline.min(tokio::time::Instant::now() + Duration::from_secs(15)),
                setup,
            )
            .await
            else {
                if audit.event("REJECTED").await.is_err() {
                    tracing::error!(%session,"PAM rejection audit failed");
                }
                return;
            };
            if audit
                .start(selector.credential_id, peer, &path)
                .await
                .is_err()
            {
                tracing::error!(%session,"PAM session audit unavailable");
                drop(channel);
                drop(ssh);
                audit.finish("INTERRUPTED").await;
                return;
            }
            let outcome = tokio::time::timeout_at(
                deadline,
                relay(socket, channel, &mut recording, &key, &bucket),
            )
            .await;
            drop(ssh);
            let complete = matches!(outcome, Ok(Ok(())));
            let marker = if complete { "end" } else { "interrupted" };
            let recorded = store(&mut recording, &key, &bucket, marker, &[])
                .await
                .is_ok();
            audit
                .finish(if complete && recorded {
                    "DISCONNECTED"
                } else {
                    "INTERRUPTED"
                })
                .await;
        }))
}

async fn store(
    recording: &mut Recording,
    key: &VaultKey,
    bucket: &str,
    direction: &str,
    bytes: &[u8],
) -> Result<(), Failure> {
    let (path, envelope) = recording.frame(key, direction, bytes)?;
    let hash = data_encoding::HEXLOWER
        .encode(ring::digest::digest(&ring::digest::SHA256, envelope.as_bytes()).as_ref());
    let size = envelope.len() as u64;
    rustfs::put(
        bucket,
        &path.split('/').collect::<Vec<_>>(),
        &hash,
        envelope.into(),
        size,
        Duration::from_secs(5),
    )
    .await
}

async fn relay(
    mut socket: WebSocket,
    mut channel: russh::Channel<client::Msg>,
    recording: &mut Recording,
    key: &VaultKey,
    bucket: &str,
) -> Result<(), Failure> {
    channel.request_shell(true).await?;
    if !matches!(channel.wait().await, Some(ChannelMsg::Success)) {
        return Err("shell rejected".into());
    }
    loop {
        tokio::select! {
            message = socket.recv() => {
                let data = match message.transpose()? {
                    Some(Message::Text(text)) => text.as_bytes().to_vec(),
                    Some(Message::Binary(bytes)) => bytes.to_vec(),
                    Some(Message::Close(_)) | None => break,
                    _ => continue,
                };
                store(recording, key, bucket, "in", &data).await?;
                channel.data(data.as_slice()).await?;
            }
            message = channel.wait() => {
                let (direction, data) = match message {
                    Some(ChannelMsg::Data { data }) => ("out", data),
                    Some(ChannelMsg::ExtendedData { data, .. }) => ("err", data),
                    Some(ChannelMsg::Close | ChannelMsg::Eof) | None => break,
                    _ => continue,
                };
                store(recording, key, bucket, direction, &data).await?;
                socket.send(Message::Binary(data.to_vec().into())).await?;
            }
        }
    }
    Ok(())
}
