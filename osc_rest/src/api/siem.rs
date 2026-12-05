use crate::{
    domain::pam::vault::VaultKey,
    middleware::rbac::{authorize, Action, RbacState},
};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    middleware,
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub(crate) const INGEST_PATH: &str = "/api/v1/se/siem/ingest";

#[derive(Deserialize)]
struct Agent {
    id: String,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
    level: u8,
    description: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Event {
    Wazuh {
        agent: Agent,
        rule: Rule,
        full_log: String,
    },
    Syslog {
        hostname: String,
        facility: u8,
        severity: u8,
        message: String,
    },
}

#[derive(Clone)]
struct Collector {
    db: PgPool,
    key: Option<Arc<VaultKey>>,
}

pub fn router(db: PgPool, jwt: &str, key: Option<&str>) -> Result<Router, &'static str> {
    let policy = RbacState::new(db.clone(), jwt, "SE02", Action::Create)?.require_superadmin();
    let key = key
        .map(VaultKey::from_base64)
        .transpose()
        .map_err(|_| "invalid SIEM encryption key")?
        .map(Arc::new);
    Ok(Router::new()
        .route(INGEST_PATH, post(ingest))
        .layer(DefaultBodyLimit::max(128 * 1024))
        .route_layer(middleware::from_fn_with_state(policy, authorize))
        .with_state(Collector { db, key }))
}

async fn ingest(
    State(state): State<Collector>,
    Json(event): Json<Event>,
) -> Result<StatusCode, StatusCode> {
    let (agent, rule, level, description, log) = match event {
        Event::Wazuh {
            agent,
            rule,
            full_log,
        } if rule.level <= 16 => (agent.id, rule.id, rule.level, rule.description, full_log),
        Event::Syslog {
            hostname,
            facility,
            severity,
            message,
        } if facility <= 23 && severity <= 7 => (
            hostname,
            format!("syslog.{facility}.{severity}"),
            severity,
            "Syslog".into(),
            message,
        ),
        _ => return Err(StatusCode::UNPROCESSABLE_ENTITY),
    };
    let valid_id = |s: &str| {
        (1..=50).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".:_-".contains(&c))
    };
    if !valid_id(&agent)
        || !valid_id(&rule)
        || description.trim().is_empty()
        || description.len() > 4096
        || log.trim().is_empty()
        || log.len() > 65536
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let key = state.key.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let id = Uuid::new_v4();
    let encrypt = |field, text: &str| {
        key.seal(text, &format!("siem/{id}/{field}"))
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    };
    sqlx::query("INSERT INTO log_siem_event (id,agent_id,rule_id,rule_level,rule_description,full_log) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(agent).bind(rule).bind(i32::from(level)).bind(encrypt("rule_description", &description)?).bind(encrypt("full_log", &log)?)
        .execute(&state.db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(StatusCode::CREATED)
}
