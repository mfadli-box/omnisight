use crate::{
    domain::container::{
        docker_engine::Error, image_handler::repository_tag, terminal_handler::InputAudit,
    },
    infrastructure::docker::{engine_error, local_engine, tenant_containers, COMPANY},
    middleware::rbac::{authorize, Action, RbacState, TenantContext, TokenExpiry},
};
use axum::{
    extract::{ws::Message, DefaultBodyLimit, Path, State, WebSocketUpgrade},
    middleware,
    response::Response,
    routing::{get, post},
    Extension, Json, Router,
};
use bollard::{
    exec::{StartExecOptions, StartExecResults},
    models::ExecConfig,
    query_parameters::{
        ListImagesOptionsBuilder, LogsOptionsBuilder, PruneImagesOptionsBuilder,
        ResizeExecOptionsBuilder,
    },
    Docker,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub fn router(db: PgPool, jwt: &str) -> Result<Router, &'static str> {
    let policy = |action| RbacState::new(db.clone(), jwt, "CT02", action);
    Ok(Router::new()
        .route("/api/v1/ct/images", get(inventory))
        .route("/ws/v1/containers/{id}/logs", get(logs))
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Read)?,
            authorize,
        ))
        .merge(
            Router::new()
                .route("/api/v1/ct/images/prune", post(prune))
                .route("/ws/v1/containers/{id}/exec", get(exec))
                .route_layer(middleware::from_fn_with_state(
                    policy(Action::Execute)?,
                    authorize,
                )),
        )
        .layer(DefaultBodyLimit::max(256))
        .with_state(db))
}

async fn local_host(db: &PgPool, company: Uuid) -> Result<Option<(Uuid, String)>, Error> {
    sqlx::query_as(
        "SELECT host_id,host_name FROM dat_docker_host
        WHERE company_id=$1 AND is_active AND docker_socket_path='/var/run/docker.sock'
        ORDER BY created_at,host_id LIMIT 1",
    )
    .bind(company)
    .fetch_optional(db)
    .await
    .map_err(|_| Error::Unavailable)
}

async fn inventory(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Value>, Error> {
    let Some((host_id, host_name)) = local_host(&db, t.company_id).await? else {
        return Ok(Json(json!({"hosts":[]})));
    };
    let docker = local_engine()?;
    let members = tenant_containers(&docker, t.company_id).await?;
    let filters = HashMap::from([("label", vec![format!("{COMPANY}={}", t.company_id)])]);
    let list = docker
        .list_images(Some(
            ListImagesOptionsBuilder::default()
                .all(true)
                .filters(&filters)
                .build(),
        ))
        .await
        .map_err(engine_error)?;
    let containers: Vec<_> = members
        .iter()
        .filter_map(|item| {
            let id = item.id.as_deref()?;
            let name = item.names.as_ref()?.first()?.trim_start_matches('/');
            Some(json!({"container_id":id,"name":name}))
        })
        .collect();
    let mut images = Vec::new();
    for image in list {
        let dangling = image.repo_tags.iter().all(|tag| tag == "<none>:<none>");
        for tag in image
            .repo_tags
            .iter()
            .map(String::as_str)
            .chain(dangling.then_some("<none>:<none>"))
            .take(if dangling { 1 } else { usize::MAX })
        {
            let (repository, tag) = repository_tag(tag);
            images.push(json!({"repository":repository,"tag":tag,"size_bytes":image.size.max(0),"is_dangling":dangling}));
        }
    }
    for member in &members {
        let Some(reference) = &member.image else {
            continue;
        };
        let (repository, tag) = repository_tag(reference);
        if !images
            .iter()
            .any(|image| image["repository"] == repository && image["tag"] == tag)
        {
            let size = docker
                .inspect_image(reference)
                .await
                .map(|image| image.size.unwrap_or(0))
                .unwrap_or(0);
            images.push(json!({"repository":repository,"tag":tag,"size_bytes":size.max(0),"is_dangling":false}));
        }
    }
    Ok(Json(
        json!({"hosts":[{"host_id":host_id,"host_name":host_name,"containers":containers,"images":images}]}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prune {
    host_id: Uuid,
}

async fn prune(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Json(input): Json<Prune>,
) -> Result<Json<Value>, Error> {
    if local_host(&db, t.company_id).await?.map(|host| host.0) != Some(input.host_id) {
        return Err(Error::Missing);
    }
    let docker = local_engine()?;
    let mut tx = db.begin().await.map_err(|_| Error::Unavailable)?;
    let locked: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("CT02/prune/{}", t.company_id))
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| Error::Unavailable)?;
    if !locked {
        return Err(Error::Conflict);
    }
    let filters = HashMap::from([
        ("label", vec![format!("{COMPANY}={}", t.company_id)]),
        ("dangling", vec!["true".into()]),
    ]);
    let result = docker
        .prune_images(Some(
            PruneImagesOptionsBuilder::default()
                .filters(&filters)
                .build(),
        ))
        .await
        .map_err(engine_error)?;
    let bytes = result.space_reclaimed.unwrap_or(0).max(0);
    let count = result
        .images_deleted
        .unwrap_or_default()
        .iter()
        .filter(|item| item.deleted.is_some())
        .count() as i32;
    sqlx::query("INSERT INTO trx_docker_prune_job(host_id,initiated_by,reclaimed_bytes,pruned_images) VALUES ($1,$2,$3,$4)")
        .bind(input.host_id).bind(t.user_id).bind(bytes).bind(count).execute(&mut *tx).await.map_err(|_| Error::Unavailable)?;
    tx.commit().await.map_err(|_| Error::Unavailable)?;
    Ok(Json(json!({"reclaimed_bytes":bytes})))
}

async fn member(db: &PgPool, t: &TenantContext, id: &str) -> Result<(Docker, String), Error> {
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Error::Missing);
    }
    local_host(db, t.company_id).await?.ok_or(Error::Missing)?;
    let docker = local_engine()?;
    let name = tenant_containers(&docker, t.company_id)
        .await?
        .into_iter()
        .find(|item| item.id.as_deref() == Some(id))
        .and_then(|item| item.names?.into_iter().next())
        .ok_or(Error::Missing)?;
    Ok((
        docker,
        name.trim_start_matches('/').chars().take(100).collect(),
    ))
}

fn lifetime(expiry: TokenExpiry) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    Duration::from_secs(expiry.0.saturating_sub(now).clamp(0, 300) as u64)
}

async fn logs(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Extension(expiry): Extension<TokenExpiry>,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, Error> {
    let (docker, _) = member(&db, &t, &id).await?;
    Ok(ws.max_message_size(16384).on_upgrade(move |mut socket| async move {
        let _ = tokio::time::timeout(lifetime(expiry), async {
            let options = LogsOptionsBuilder::default().follow(true).stdout(true).stderr(true).tail("100").build();
            let mut stream = docker.logs(&id, Some(options));
            loop {
                tokio::select! {
                    output = stream.next() => match output {
                        Some(Ok(output)) => if socket.send(Message::Binary(output.into_bytes())).await.is_err() { break; },
                        _ => break,
                    },
                    input = socket.recv() => if matches!(input, None | Some(Err(_)) | Some(Ok(Message::Close(_)))) { break; },
                }
            }
        }).await;
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Size {
    cols: i32,
    rows: i32,
}

async fn exec(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Extension(expiry): Extension<TokenExpiry>,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, Error> {
    let (docker, name) = member(&db, &t, &id).await?;
    let username: String = sqlx::query_scalar("SELECT username FROM dat_user WHERE user_id=$1")
        .bind(t.user_id)
        .fetch_one(&db)
        .await
        .map_err(|_| Error::Unavailable)?;
    let id_exec = docker
        .create_exec(
            &id,
            ExecConfig {
                attach_stdin: Some(true),
                attach_stdout: Some(true),
                attach_stderr: Some(true),
                tty: Some(true),
                privileged: Some(false),
                user: Some("65534:65534".into()),
                cmd: Some(vec!["/bin/sh".into()]),
                ..Default::default()
            },
        )
        .await
        .map_err(engine_error)?
        .id;
    Ok(ws.max_frame_size(16384).max_message_size(16384).on_upgrade(move |socket| async move {
        let _ = tokio::time::timeout(lifetime(expiry), async {
            let options = StartExecOptions { tty: true, ..Default::default() };
            let Ok(StartExecResults::Attached { mut input, mut output }) = docker.start_exec(&id_exec, Some(options)).await else { return };
            let (mut sender, mut receiver) = socket.split();
            let session = Uuid::new_v4();
            let audit = async {
                let mut audit = InputAudit::default();
                while let Some(Ok(message)) = receiver.next().await {
                    let bytes = match message {
                        Message::Text(data) => data.as_bytes().to_vec(),
                        Message::Binary(data) => {
                            if let Ok(size) = serde_json::from_slice::<Size>(&data) {
                                if (1..=500).contains(&size.cols) && (1..=300).contains(&size.rows) {
                                    let options = ResizeExecOptionsBuilder::default().w(size.cols).h(size.rows).build();
                                    let _ = docker.resize_exec(&id_exec, options).await;
                                }
                            }
                            continue;
                        }
                        Message::Close(_) => break,
                        _ => continue,
                    };
                    for byte in &bytes {
                        let label = audit.observe(*byte).map_err(|_| Error::Invalid)?;
                        if let Some(label) = label {
                            let reason = (label != "REDACTED").then_some(label);
                            sqlx::query("INSERT INTO log_container_exec_audit
                                (session_id,container_id,container_name,user_id,username,executed_command,is_flagged_danger,danger_reason)
                                VALUES ($1,$2,$3,$4,$5,'[REDACTED]',$6,$7)")
                                .bind(session).bind(&id).bind(&name).bind(t.user_id).bind(&username)
                                .bind(reason.is_some()).bind(reason).execute(&db).await.map_err(|_| Error::Unavailable)?;
                        }
                    }
                    input.write_all(&bytes).await.map_err(|_| Error::Unavailable)?;
                }
                Ok::<_, Error>(())
            };
            let stream = async {
                while let Some(Ok(chunk)) = output.next().await {
                    if sender.send(Message::Binary(chunk.into_bytes())).await.is_err() { break; }
                }
            };
            tokio::select! { _ = audit => {}, _ = stream => {} }
            let _ = input.shutdown().await;
        }).await;
    }))
}
