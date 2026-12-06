use crate::{
    application::stacks::Deploy,
    domain::container::docker_engine::{valid_name, Error},
    infrastructure::docker::{local_engine, Stack},
    middleware::rbac::{authorize, Action, RbacState, TenantContext},
};
use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use ring::digest::{Context, SHA256};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid => StatusCode::BAD_REQUEST,
            Self::Missing => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
        .into_response()
    }
}

pub fn router(pool: PgPool, secret: &str) -> Result<Router, &'static str> {
    let policy = |action| RbacState::new(pool.clone(), secret, "CT01", action);
    let read = Router::new()
        .route("/api/v1/ct/stacks/{name}", get(status))
        .route("/api/v1/ct/hosts", get(hosts))
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Read)?,
            authorize,
        ));
    let execute = Router::new()
        .route("/api/v1/ct/stacks/{name}/deploy", post(deploy))
        .route("/api/v1/ct/stacks/{name}/{action}", post(lifecycle))
        .route_layer(middleware::from_fn_with_state(
            policy(Action::Execute)?,
            authorize,
        ));
    Ok(read
        .merge(execute)
        .layer(DefaultBodyLimit::max(128 * 1024))
        .with_state(pool))
}

fn stack(company: Uuid, name: &str) -> Result<Stack, Error> {
    if !valid_name(name) {
        return Err(Error::Invalid);
    }
    Stack::connect(company, name.into())
}

// PostgreSQL melepas kunci transaksi saat permintaan berakhir.
async fn lock(
    db: &PgPool,
    company: Uuid,
    name: &str,
) -> Result<Transaction<'static, Postgres>, Error> {
    let mut tx = db.begin().await.map_err(|_| Error::Unavailable)?;
    let granted: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("CT01/{company}/{name}"))
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| Error::Unavailable)?;
    if !granted {
        return Err(Error::Conflict);
    }
    Ok(tx)
}

async fn deploy(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path(name): Path<String>,
    Json(input): Json<Deploy>,
) -> Result<StatusCode, Response> {
    if !valid_name(&name) {
        return Err(Error::Invalid.into_response());
    }
    let content = input.content(&name).map_err(IntoResponse::into_response)?;
    let (spec, env) = input
        .prepare(t.company_id, &name, content)
        .map_err(IntoResponse::into_response)?;
    let stack = stack(t.company_id, &name).map_err(IntoResponse::into_response)?;
    let mut tx = lock(&db, t.company_id, &name)
        .await
        .map_err(IntoResponse::into_response)?;
    let target = local_target(&mut tx, t.company_id, input.host_id).await?;
    if target && !daemon_online().await {
        return Err(StatusCode::PRECONDITION_FAILED.into_response());
    }
    let mut hash = Context::new(&SHA256);
    hash.update(content.as_bytes());
    hash.update(&[0]);
    hash.update(
        input
            .env_vars_encrypted
            .as_deref()
            .unwrap_or_default()
            .as_bytes(),
    );
    let digest = data_encoding::HEXLOWER.encode(hash.finish().as_ref());
    stack
        .deploy(spec, env, &digest)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Host {
    host_id: Uuid,
    host_name: String,
    host_ip: Option<String>,
    status: &'static str,
    can_deploy: bool,
}

const LOCAL_TARGET: &str = "SELECT host_id FROM dat_docker_host
    WHERE company_id=$1 AND is_active AND docker_socket_path='/var/run/docker.sock'
    ORDER BY created_at,host_id LIMIT 1";

async fn daemon_online() -> bool {
    match local_engine() {
        Ok(engine) => matches!(
            tokio::time::timeout(std::time::Duration::from_secs(2), engine.ping()).await,
            Ok(Ok(_))
        ),
        Err(_) => false,
    }
}

async fn hosts(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
) -> Result<Json<Vec<Host>>, Error> {
    let query = format!(
        "WITH target AS ({LOCAL_TARGET})
        SELECT h.host_id,h.host_name,host(h.host_ip),upper(h.status)='ONLINE',
               EXISTS (SELECT FROM target WHERE target.host_id=h.host_id)
        FROM dat_docker_host h WHERE h.company_id=$1 AND h.is_active
        ORDER BY h.host_name,h.host_id"
    );
    let rows: Vec<(Uuid, String, Option<String>, bool, bool)> = sqlx::query_as(&query)
        .bind(t.company_id)
        .fetch_all(&db)
        .await
        .map_err(|_| Error::Unavailable)?;
    let local_online = if rows.iter().any(|row| row.3 && row.4) {
        daemon_online().await
    } else {
        false
    };
    Ok(Json(
        rows.into_iter()
            .map(|(host_id, host_name, host_ip, online, local)| Host {
                host_id,
                host_name,
                host_ip,
                status: if online && (!local || local_online) {
                    "ONLINE"
                } else {
                    "OFFLINE"
                },
                can_deploy: local && online && local_online,
            })
            .collect(),
    ))
}

// Cocokkan pilihan UI dengan socket yang benar-benar dipakai Stack::connect.
async fn local_target(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    requested: Option<Uuid>,
) -> Result<bool, Response> {
    let query = format!(
        "SELECT host_id, upper(status)='ONLINE' FROM dat_docker_host
        WHERE host_id=({LOCAL_TARGET}) FOR SHARE"
    );
    let target: Option<(Uuid, bool)> = sqlx::query_as(&query)
        .bind(company)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable.into_response())?;
    let Some((id, online)) = target else {
        // Pertahankan kontrak klien lama yang menggunakan socket lokal tanpa registri host.
        return if requested.is_some() {
            Err(Error::Missing.into_response())
        } else {
            Ok(false)
        };
    };
    if requested.is_some_and(|requested| requested != id) {
        return Err(Error::Missing.into_response());
    }
    if !online {
        return Err(StatusCode::PRECONDITION_FAILED.into_response());
    }
    Ok(true)
}

async fn lifecycle(
    State(db): State<PgPool>,
    Extension(t): Extension<TenantContext>,
    Path((name, action)): Path<(String, String)>,
) -> Result<StatusCode, Error> {
    if !matches!(action.as_str(), "start" | "stop" | "restart") {
        return Err(Error::Missing);
    }
    let stack = stack(t.company_id, &name)?;
    let _lock = lock(&db, t.company_id, &name).await?;
    stack.lifecycle(&action).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn status(
    Extension(t): Extension<TenantContext>,
    Path(name): Path<String>,
) -> Result<Json<Value>, Error> {
    Ok(Json(
        json!({"services": stack(t.company_id, &name)?.status().await?}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ring::rand::{SecureRandom, SystemRandom};
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    #[tokio::test]
    async fn ct01_routes_require_credentials() {
        let db = PgPoolOptions::new()
            .connect_lazy("postgres://localhost")
            .unwrap();
        db.close().await;
        let mut key = [0; 32];
        SystemRandom::new().fill(&mut key).unwrap();
        let app = router(db, &STANDARD.encode(key)).unwrap();
        for action in ["", "/deploy", "/start", "/stop", "/restart"] {
            let method = if action.is_empty() { "GET" } else { "POST" };
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/ct/stacks/worker{action}"))
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(req).await.unwrap().status(),
                StatusCode::FORBIDDEN
            );
        }
    }
}
