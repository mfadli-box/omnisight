use crate::{
    domain::pam::vault::VaultKey,
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    middleware,
    routing::{get, post},
    Extension, Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone)]
struct PamState {
    db: PgPool,
    key: Option<Arc<VaultKey>>,
    tickets: Arc<Mutex<HashMap<Uuid, bastion::Ticket>>>,
    slots: Arc<tokio::sync::Semaphore>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CredentialInput {
    title: String,
    protocol: Protocol,
    host: IpAddr,
    port: u16,
    username: String,
    password: Option<String>,
    private_key: Option<String>,
}

#[derive(Deserialize)]
enum Protocol {
    #[serde(rename = "SSH")]
    Ssh,
    #[serde(rename = "RDP")]
    Rdp,
}

#[derive(Serialize)]
struct Credential {
    credential_id: Uuid,
    title: String,
    protocol: String,
    host: String,
    port: i32,
    username: String,
    has_password: bool,
    has_private_key: bool,
}

pub fn router(db: PgPool, jwt: &str, key: Option<&str>) -> Result<Router, &'static str> {
    let read = RbacState::new(db.clone(), jwt, "SE01", Action::Read)?;
    let create = RbacState::new(db.clone(), jwt, "SE01", Action::Create)?;
    let execute = RbacState::new(db.clone(), jwt, "SE01", Action::Execute)?;
    let key = key.map(VaultKey::from_base64).transpose()?.map(Arc::new);
    let state = PamState {
        db,
        key,
        slots: Arc::new(tokio::sync::Semaphore::new(32)),
        tickets: Default::default(),
    };
    let tunnel = get(bastion::upgrade)
        .route_layer(middleware::from_fn_with_state(execute.clone(), authorize));
    Ok(Router::new()
        .route(
            "/api/v1/se/pam/credentials",
            get(list)
                .route_layer(middleware::from_fn_with_state(read.clone(), authorize))
                .merge(post(save).route_layer(middleware::from_fn_with_state(create, authorize))),
        )
        .route(
            "/api/v1/se/pam/sessions",
            get(sessions::list).route_layer(middleware::from_fn_with_state(read, authorize)),
        )
        .route(
            "/api/v1/se/pam/sessions/{session}/recording",
            get(sessions::recording)
                .route_layer(middleware::from_fn_with_state(execute.clone(), authorize)),
        )
        .route(
            "/api/v1/se/pam/credentials/{credential}/rdp",
            post(sessions::rdp)
                .route_layer(middleware::from_fn_with_state(execute.clone(), authorize)),
        )
        .route("/ws/v1/pam/ssh", tunnel.clone())
        .route(
            "/api/v1/pam/ssh/ticket",
            post(bastion::ticket).route_layer(middleware::from_fn_with_state(execute, authorize)),
        )
        .route(
            "/api/v1/pam/ssh/tunnel",
            tunnel.route_layer(middleware::from_fn_with_state(
                state.clone(),
                bastion::redeem,
            )),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
        .with_state(state))
}

async fn list(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<Vec<Credential>>, StatusCode> {
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, i32, String, bool, bool)>(
        "SELECT credential_id, title, protocol, host(host_ip), port, username,
                password_enc IS NOT NULL, private_key_enc IS NOT NULL
         FROM dat_pam_credential WHERE company_id=$1 ORDER BY title, credential_id LIMIT 100",
    )
    .bind(tenant.company_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(
                    credential_id,
                    title,
                    protocol,
                    host,
                    port,
                    username,
                    has_password,
                    has_private_key,
                )| {
                    Credential {
                        credential_id,
                        title,
                        protocol,
                        host,
                        port,
                        username,
                        has_password,
                        has_private_key,
                    }
                },
            )
            .collect(),
    ))
}

async fn save(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
    input: Result<Json<CredentialInput>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, StatusCode> {
    let key = state.key.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let Json(input) = input.map_err(|rejection| rejection.status())?;
    let title = input.title.trim();
    let username = input.username.trim();
    if title.is_empty()
        || title.chars().count() > 100
        || username.is_empty()
        || username.chars().count() > 50
        || title.chars().chain(username.chars()).any(char::is_control)
        || input.port == 0
        || (input.password.is_none() && input.private_key.is_none())
        || input
            .password
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 1024)
        || input
            .private_key
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 16 * 1024)
        || (matches!(input.protocol, Protocol::Rdp) && input.private_key.is_some())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let protocol = match input.protocol {
        Protocol::Ssh => "SSH",
        Protocol::Rdp => "RDP",
    };
    let id = Uuid::new_v4();
    let encrypt = |secret: Option<String>, field| {
        secret
            .map(|secret| key.seal(&secret, &format!("{}/{id}/{field}", tenant.company_id)))
            .transpose()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    };
    let password = encrypt(input.password, "password")?;
    let private_key = encrypt(input.private_key, "private_key")?;
    sqlx::query(
        "INSERT INTO dat_pam_credential
         (credential_id,company_id,title,protocol,host_ip,port,username,password_enc,private_key_enc)
         VALUES ($1,$2,$3,$4,$5::text::inet,$6,$7,$8,$9)",
    ).bind(id).bind(tenant.company_id).bind(title).bind(protocol).bind(input.host.to_string())
        .bind(i32::from(input.port)).bind(username).bind(password).bind(private_key)
        .execute(&state.db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(StatusCode::CREATED)
}

mod bastion;

mod sessions;
