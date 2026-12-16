use std::{
    collections::{HashMap, HashSet},
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Extension, Json,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    application::{rbac::RbacService, AuthService},
    domain::entities::{
        pam::{
            CreatePamAssetRequest, PamAssetDTO, PamCredential, PamError, PamProtocol,
            StartSessionRequest, StartSessionResponse,
        },
        pam_recording::CommandObserver,
        rbac::{Action, Section},
    },
    infrastructure::{
        connectors::pam_recording_store::{Capture, RecordingStore},
        repositories::{
            pam_recording_repo::PamRecordingRepository,
            pam_repo::{PamRepository, Vault},
        },
    },
    presentation::middleware::tenant::TenantContext,
};

const TICKET_TTL: Duration = Duration::from_secs(45);
const SUBPROTOCOL: &str = "omnisight-pam-v1";
const MAX_FRAME: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PamConfig {
    pub socket: PathBuf,
    pub key_file: PathBuf,
    pub allowed_origins: HashSet<String>,
}

pub struct PamService {
    repository: PamRepository,
    pub(crate) audit: PamRecordingRepository,
    pub(crate) recordings: Option<RecordingStore>,
    runtime: Option<Runtime>,
    tickets: Mutex<HashMap<Uuid, PendingTicket>>,
}

struct Runtime {
    client: reqwest::Client,
    vault: Vault,
    origins: HashSet<String>,
}

#[derive(Clone)]
pub(crate) struct PamState {
    pub service: Arc<PamService>,
    pub auth: Arc<AuthService>,
    pub rbac: Arc<RbacService>,
}

struct PendingTicket {
    code: Uuid,
    auth: HeaderValue,
    company: Uuid,
    expires: Instant,
    lease: Arc<AtomicU8>,
}

#[derive(Clone)]
pub(crate) struct Lease(Arc<AtomicU8>);

impl PamService {
    pub fn new(repository: PamRepository, config: Option<PamConfig>) -> io::Result<Self> {
        let runtime = config
            .map(|config| {
                let invalid = || io::Error::other("invalid PM01 configuration");
                if !config.socket.is_absolute()
                    || !config.key_file.is_absolute()
                    || config.allowed_origins.is_empty()
                    || !config.allowed_origins.iter().all(|origin| {
                        reqwest::Url::parse(origin).is_ok_and(|url| {
                            url.scheme() == "https" && url.origin().ascii_serialization() == *origin
                        })
                    })
                {
                    return Err(invalid());
                }
                let key = Zeroizing::new(std::fs::read(config.key_file)?);
                let vault = Vault::new(&key).map_err(|_| invalid())?;
                let client = reqwest::Client::builder()
                    .unix_socket(config.socket)
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .http1_only()
                    .connect_timeout(Duration::from_secs(2))
                    .build()
                    .map_err(|_| invalid())?;
                Ok(Runtime {
                    client,
                    vault,
                    origins: config.allowed_origins,
                })
            })
            .transpose()?;
        Ok(Self {
            audit: PamRecordingRepository(repository.0.clone()),
            recordings: None,
            repository,
            runtime,
            tickets: Mutex::default(),
        })
    }

    pub fn with_recording_storage(
        mut self,
        root: &std::path::Path,
        key_file: &std::path::Path,
    ) -> io::Result<Self> {
        self.recordings = Some(RecordingStore::new(root, key_file)?);
        Ok(self)
    }

    pub(crate) async fn terminate(
        &self,
        company: Uuid,
        owner: Uuid,
        id: Uuid,
    ) -> Result<(), PamError> {
        self.tickets
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&id);
        self.runtime()?.stop(id).await?;
        self.repository.finish(company, owner, id, false).await?;
        Ok(())
    }

    fn runtime(&self) -> Result<&Runtime, PamError> {
        self.runtime.as_ref().ok_or(PamError::Unavailable)
    }

    async fn cancel(&self, company: Uuid, user: Uuid, id: Uuid, failed: bool) {
        if let Ok(runtime) = self.runtime() {
            let _ = runtime.stop(id).await;
        }
        if self
            .repository
            .finish(company, user, id, failed)
            .await
            .is_err()
        {
            tracing::warn!("PM01 session close could not be persisted");
        }
    }
}

impl Runtime {
    async fn stop(&self, id: Uuid) -> Result<(), PamError> {
        self.client
            .delete(session_url(id))
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map(|_| ())
            .map_err(|_| PamError::Unavailable)
    }

    async fn bridge(&self, id: Uuid) -> Result<reqwest::Upgraded, PamError> {
        let response = self
            .client
            .get(format!("{}/bridge", session_url(id)))
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "omnisight-pam")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|_| PamError::Unavailable)?;
        if response.status() != StatusCode::SWITCHING_PROTOCOLS
            || response
                .headers()
                .get(header::UPGRADE)
                .is_none_or(|value| value != "omnisight-pam")
        {
            return Err(PamError::Unavailable);
        }
        response.upgrade().await.map_err(|_| PamError::Unavailable)
    }
}

fn session_url(id: Uuid) -> String {
    format!("http://localhost/sessions/{id}")
}

impl IntoResponse for PamError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "permission_denied"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "session_capacity"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "workspace_unavailable"),
        };
        (status, Json(serde_json::json!({ "error": code }))).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssetsQuery {
    after: Option<Uuid>,
    limit: Option<u32>,
}

#[derive(Serialize)]
pub(crate) struct AssetsPage {
    items: Vec<PamAssetDTO>,
    next: Option<Uuid>,
}

pub(crate) async fn assets(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<AssetsQuery>,
) -> Result<Json<AssetsPage>, PamError> {
    let limit = query.limit.unwrap_or(25);
    if !(1..=100).contains(&limit) {
        return Err(PamError::Invalid);
    }
    let mut items = state
        .service
        .repository
        .assets(
            tenant.company_id,
            query.after.unwrap_or(Uuid::nil()),
            limit + 1,
        )
        .await?;
    let next = if items.len() > limit as usize {
        items.pop();
        items.last().map(|asset| asset.asset_id)
    } else {
        None
    };
    Ok(Json(AssetsPage { items, next }))
}

fn valid_asset(input: &CreatePamAssetRequest) -> bool {
    let ip = input.host_ip.to_canonical();
    let valid_credential = input.credential.as_ref().is_some_and(|value| {
        !value.username.is_empty()
            && value.username.len() <= 256
            && !value.username.chars().any(char::is_control)
            && !value.password.is_empty()
            && value.password.len() <= 2048
    });
    let compatible = match input.protocol {
        PamProtocol::Ssh => input.asset_type == "server" && valid_credential,
        PamProtocol::Rdp => input.asset_type == "desktop" && valid_credential,
        PamProtocol::Browser => input.asset_type == "application" && input.credential.is_none(),
    };
    compatible
        && (1..=120).contains(&input.name.trim().chars().count())
        && !input.name.chars().any(char::is_control)
        && input.port > 0
        && !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_multicast()
}

pub(crate) async fn create(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Json(input): Json<CreatePamAssetRequest>,
) -> Result<(StatusCode, Json<PamAssetDTO>), PamError> {
    if !valid_asset(&input) {
        return Err(PamError::Invalid);
    }
    let runtime = state.service.runtime()?;
    Ok((
        StatusCode::CREATED,
        Json(
            state
                .service
                .repository
                .create(tenant.company_id, input, &runtime.vault)
                .await?,
        ),
    ))
}

#[derive(Serialize)]
struct Provision<'a> {
    company_id: Uuid,
    session_id: Uuid,
    protocol: PamProtocol,
    host_ip: std::net::IpAddr,
    port: u16,
    credential: Option<&'a PamCredential>,
}
#[derive(Deserialize)]
struct Provisioned {
    container_id: String,
}

pub(crate) async fn start(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    headers: HeaderMap,
    Json(input): Json<StartSessionRequest>,
) -> Result<(StatusCode, Json<StartSessionResponse>), PamError> {
    let mut auth = headers
        .get(header::AUTHORIZATION)
        .ok_or(PamError::Forbidden)?
        .clone();
    auth.set_sensitive(true);
    // Finish provisioning and install its expiration task even if the HTTP client disconnects.
    tokio::spawn(start_session(state.service, tenant, input, auth))
        .await
        .map_err(|_| PamError::Unavailable)?
}

async fn start_session(
    service: Arc<PamService>,
    tenant: TenantContext,
    input: StartSessionRequest,
    auth: HeaderValue,
) -> Result<(StatusCode, Json<StartSessionResponse>), PamError> {
    let runtime = service.runtime()?;
    let (asset, mut session, credential) = service
        .repository
        .reserve(
            tenant.company_id,
            tenant.user_id,
            input.asset_id,
            &runtime.vault,
        )
        .await?;
    let id = session.session_id;
    let provision = async {
        let result = runtime
            .client
            .post("http://localhost/sessions")
            .timeout(Duration::from_secs(30))
            .json(&Provision {
                company_id: tenant.company_id,
                session_id: id,
                protocol: asset.protocol,
                host_ip: asset.host_ip,
                port: asset.port,
                credential: credential.as_ref(),
            })
            .send()
            .await
            .map_err(|_| PamError::Unavailable)?;
        if result.status() == StatusCode::FORBIDDEN {
            return Err(PamError::Forbidden);
        }
        if result.status() == StatusCode::CONFLICT {
            return Err(PamError::Conflict);
        }
        let container = result
            .error_for_status()
            .map_err(|_| PamError::Unavailable)?
            .json::<Provisioned>()
            .await
            .map_err(|_| PamError::Unavailable)?;
        if container.container_id.len() != 64
            || !container
                .container_id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(PamError::Unavailable);
        }
        service
            .repository
            .ready(&session, &container.container_id)
            .await
    }
    .await;
    drop(credential);
    if let Err(error) = provision {
        service
            .cancel(tenant.company_id, tenant.user_id, id, true)
            .await;
        return Err(error);
    }
    session.status = "ready";
    let code = Uuid::new_v4();
    let lease = Arc::new(AtomicU8::new(0));
    let expires = Instant::now() + TICKET_TTL;
    service
        .tickets
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(
            id,
            PendingTicket {
                code,
                auth,
                company: tenant.company_id,
                expires,
                lease: lease.clone(),
            },
        );
    tokio::spawn(async move {
        tokio::time::sleep_until(expires.into()).await;
        service
            .tickets
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&id);
        if lease
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            service
                .cancel(tenant.company_id, tenant.user_id, id, false)
                .await;
        }
    });
    Ok((
        StatusCode::CREATED,
        Json(StartSessionResponse {
            session,
            websocket_path: format!("/api/v1/pam/sessions/{id}/ws"),
            websocket_protocol: SUBPROTOCOL,
            websocket_ticket: format!("ticket.{code}"),
            ticket_expires_in_sec: TICKET_TTL.as_secs(),
        }),
    ))
}

pub(crate) async fn ticket_auth(
    State(state): State<PamState>,
    Path(id): Path<Uuid>,
    mut request: Request,
    next: Next,
) -> Result<Response, PamError> {
    let runtime = state.service.runtime()?;
    let headers = request.headers();
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .ok_or(PamError::Forbidden)?;
    if headers.get_all(header::ORIGIN).iter().count() != 1 || !runtime.origins.contains(origin) {
        return Err(PamError::Forbidden);
    }
    let values = headers
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .ok_or(PamError::Forbidden)?;
    let (protocol, code) = values.split_once(',').ok_or(PamError::Forbidden)?;
    if protocol.trim() != SUBPROTOCOL {
        return Err(PamError::Forbidden);
    }
    let code = code
        .trim()
        .strip_prefix("ticket.")
        .and_then(|value| value.parse::<Uuid>().ok())
        .ok_or(PamError::Forbidden)?;
    let ticket = {
        let mut tickets = state
            .service
            .tickets
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let pending = tickets.get(&id).ok_or(PamError::Forbidden)?;
        if pending.code != code || Instant::now() >= pending.expires {
            return Err(PamError::Forbidden);
        }
        tickets.remove(&id).ok_or(PamError::Forbidden)?
    };
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, ticket.auth);
    request.headers_mut().insert(
        "x-company-id",
        ticket
            .company
            .to_string()
            .parse()
            .map_err(|_| PamError::Unavailable)?,
    );
    request.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static(SUBPROTOCOL),
    );
    request.extensions_mut().insert(Lease(ticket.lease));
    Ok(next.run(request).await)
}

pub(crate) async fn websocket(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Extension(lease): Extension<Lease>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, PamError> {
    let company = tenant.company_id;
    let user = tenant.user_id;
    let protocol = state
        .service
        .repository
        .active_protocol(company, user, id)
        .await?
        .ok_or(PamError::NotFound)?;
    let mut capture = match &state.service.recordings {
        Some(store) => Some(
            store
                .begin(company, id, protocol.into())
                .await
                .map_err(|_| PamError::Unavailable)?,
        ),
        None => None,
    };
    let token = Zeroizing::new(
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
            .map(|(_, value)| value.to_owned())
            .ok_or(PamError::Forbidden)?,
    );
    let upstream = state.service.runtime()?.bridge(id).await?;
    if lease
        .0
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(PamError::Forbidden);
    }
    let failure_state = state.clone();
    Ok(upgrade
        .protocols([SUBPROTOCOL])
        .max_frame_size(MAX_FRAME)
        .max_message_size(MAX_FRAME)
        .on_failed_upgrade(move |_| {
            tokio::spawn(async move {
                failure_state.service.cancel(company, user, id, true).await;
            });
        })
        .on_upgrade(move |socket| async move {
            let inspection = (protocol == PamProtocol::Ssh && capture.is_some()).then_some((
                &state.service.audit,
                company,
                id,
            ));
            let clean_end = tokio::select! {
                result = forward(socket, upstream, capture.as_mut(), inspection) => result.is_ok(),
                _ = reauthorize(&state, &tenant, id, &token) => true,
            };
            state.service.cancel(company, user, id, !clean_end).await;
            if let Some(capture) = capture {
                let result = async {
                    let record = capture
                        .publish(clean_end)
                        .await
                        .map_err(|_| PamError::Unavailable)?;
                    state.service.audit.insert(&record).await
                }
                .await;
                if result.is_err() {
                    tracing::warn!(session_id = %id, "PM01 failed to publish recording");
                }
            }
        }))
}

async fn reauthorize(state: &PamState, tenant: &TenantContext, id: Uuid, token: &str) {
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        if state
            .auth
            .authorize(tenant.company_id, token)
            .await
            .is_err()
            || !matches!(
                state
                    .rbac
                    .store
                    .has_permission(
                        tenant.user_id,
                        tenant.company_id,
                        Section::Pam,
                        Action::View
                    )
                    .await,
                Ok(true)
            )
            || !matches!(
                state
                    .service
                    .repository
                    .active(tenant.company_id, tenant.user_id, id)
                    .await,
                Ok(true)
            )
        {
            return;
        }
    }
}

async fn forward(
    socket: WebSocket,
    upstream: reqwest::Upgraded,
    mut capture: Option<&mut Capture>,
    inspection: Option<(&PamRecordingRepository, Uuid, Uuid)>,
) -> io::Result<()> {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (mut peer_rx, mut peer_tx) = tokio::io::split(upstream);
    let from_ws = async {
        let mut observer = CommandObserver::default();
        let mut prior = 0;
        while let Some(Ok(message)) = ws_rx.next().await {
            let (kind, bytes): (u8, &[u8]) = match &message {
                Message::Text(text) => (1, text.as_bytes()),
                Message::Binary(bytes) => (2, bytes),
                Message::Close(_) => break,
                _ => continue,
            };
            if let Some((repository, company, session)) = inspection {
                observer.input(bytes);
                if !observer.entries.is_empty() {
                    let commands = std::mem::take(&mut observer.entries);
                    repository
                        .append_commands(company, session, prior, &commands)
                        .await
                        .map_err(|_| io::Error::other("could not persist PAM command audit"))?;
                    prior += commands.len() as i32;
                }
            }
            peer_tx.write_u8(kind).await?;
            peer_tx.write_u32(bytes.len() as u32).await?;
            peer_tx.write_all(bytes).await?;
        }
        Ok(())
    };
    let to_ws = async {
        loop {
            let kind = match peer_rx.read_u8().await {
                Ok(kind) => kind,
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(error) => return Err(error),
            };
            let size = peer_rx.read_u32().await? as usize;
            if size > MAX_FRAME {
                return Err(io::Error::other("PAM frame too large"));
            }
            let mut bytes = vec![0; size];
            peer_rx.read_exact(&mut bytes).await?;
            if !matches!(kind, 1 | 2) {
                return Err(io::Error::other("invalid PAM frame"));
            }
            if let Some(recorder) = &mut capture {
                recorder.frame(kind, &bytes).await?;
            }
            let message = match kind {
                1 => Message::Text(String::from_utf8(bytes).map_err(io::Error::other)?.into()),
                2 => Message::Binary(bytes.into()),
                _ => return Err(io::Error::other("invalid PAM frame")),
            };
            ws_tx.send(message).await.map_err(io::Error::other)?;
        }
    };
    tokio::select! { result = from_ws => result, result = to_ws => result }
}

pub(crate) async fn end(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, PamError> {
    let runtime = state.service.runtime()?;
    if !state
        .service
        .repository
        .active(tenant.company_id, tenant.user_id, id)
        .await?
    {
        return Err(PamError::NotFound);
    }
    runtime.stop(id).await?;
    state
        .service
        .repository
        .finish(tenant.company_id, tenant.user_id, id, false)
        .await?;
    state
        .service
        .tickets
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&id);
    Ok(StatusCode::NO_CONTENT)
}
