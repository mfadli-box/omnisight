use std::sync::Arc;

use axum::{extract::Path, http::StatusCode, Extension, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{domain::AuthSession, infrastructure::security::hmac::AgentKeys};

use super::{ingest::valid_agent_id, telemetry_repository::PgTelemetryRepository};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    agent_id: String,
    server_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rotation {
    server_id: Uuid,
}

#[derive(Serialize)]
pub(super) struct IssuedCredential {
    agent_id: String,
    server_id: Uuid,
    hmac_key: Zeroizing<String>,
}

pub(super) async fn register(
    Extension(repository): Extension<Arc<PgTelemetryRepository>>,
    Extension(keys): Extension<Arc<AgentKeys>>,
    Extension(actor): Extension<AuthSession>,
    Json(input): Json<Registration>,
) -> Result<(StatusCode, Json<IssuedCredential>), StatusCode> {
    let credential = issue(
        &repository,
        &keys,
        actor,
        input.agent_id,
        input.server_id,
        "register",
    )
    .await?;
    Ok((StatusCode::CREATED, Json(credential)))
}

pub(super) async fn rotate(
    Extension(repository): Extension<Arc<PgTelemetryRepository>>,
    Extension(keys): Extension<Arc<AgentKeys>>,
    Extension(actor): Extension<AuthSession>,
    Path(agent_id): Path<String>,
    Json(input): Json<Rotation>,
) -> Result<Json<IssuedCredential>, StatusCode> {
    issue(
        &repository,
        &keys,
        actor,
        agent_id,
        input.server_id,
        "rotate",
    )
    .await
    .map(Json)
}

pub(super) async fn revoke(
    Extension(repository): Extension<Arc<PgTelemetryRepository>>,
    Extension(actor): Extension<AuthSession>,
    Path(agent_id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    change(&repository, actor, &agent_id, None, None, "revoke").await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn issue(
    repository: &PgTelemetryRepository,
    keys: &AgentKeys,
    actor: AuthSession,
    agent_id: String,
    server_id: Uuid,
    operation: &str,
) -> Result<IssuedCredential, StatusCode> {
    let version = Uuid::new_v4();
    change(
        repository,
        actor,
        &agent_id,
        Some(server_id),
        Some(version),
        operation,
    )
    .await?;
    let hmac_key = keys.derive(actor.company_id, version, &agent_id);
    Ok(IssuedCredential {
        agent_id,
        server_id,
        hmac_key,
    })
}

async fn change(
    repository: &PgTelemetryRepository,
    actor: AuthSession,
    agent_id: &str,
    server_id: Option<Uuid>,
    version: Option<Uuid>,
    operation: &str,
) -> Result<(), StatusCode> {
    if !valid_agent_id(agent_id) || server_id.is_some_and(|id| id.is_nil()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let changed = repository
        .change_identity(actor, agent_id, server_id, version, operation)
        .await
        .map_err(|error| {
            match error
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref()
            {
                Some("23505") => StatusCode::CONFLICT,
                Some("23503") => StatusCode::NOT_FOUND,
                Some("42501") => StatusCode::FORBIDDEN,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            }
        })?;
    changed.then_some(()).ok_or(StatusCode::NOT_FOUND)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EndpointPlan {
    primary: String,
    secondary: Option<String>,
}

pub(super) async fn plan_endpoints(
    Extension(repository): Extension<Arc<PgTelemetryRepository>>,
    Extension(actor): Extension<AuthSession>,
    Path(agent_id): Path<String>,
    Json(plan): Json<EndpointPlan>,
) -> Result<StatusCode, StatusCode> {
    use super::ingest::valid_origin;
    if !valid_agent_id(&agent_id)
        || !valid_origin(&plan.primary)
        || plan.secondary.as_ref().is_some_and(|url| {
            !valid_origin(url)
                || reqwest::Url::parse(url).ok() == reqwest::Url::parse(&plan.primary).ok()
        })
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let state = serde_json::to_value(plan).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !repository
        .record_endpoint_plan(actor, &agent_id, state)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn options(
    Extension(rbac): Extension<Arc<crate::application::rbac::RbacService>>,
    Extension(actor): Extension<AuthSession>,
) -> Result<Json<serde_json::Value>, crate::domain::entities::rbac::RbacError> {
    use crate::domain::entities::rbac::{Action, Section};
    let permission = |action| {
        rbac.store
            .has_permission(actor.user_id, actor.company_id, Section::Telemetry, action)
    };
    let (create, update, export, delete) = tokio::try_join!(
        permission(Action::Create),
        permission(Action::Update),
        permission(Action::Export),
        permission(Action::Delete)
    )?;
    Ok(Json(
        serde_json::json!({"can_create":create,"can_update":update,"can_export":export,"can_delete":delete}),
    ))
}

pub(super) async fn history(
    Extension(repository): Extension<Arc<PgTelemetryRepository>>,
    Extension(actor): Extension<AuthSession>,
    Path(agent_id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if !valid_agent_id(&agent_id) {
        return Err(StatusCode::BAD_REQUEST);
    }
    repository
        .agent_history(actor.company_id, &agent_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}
