use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Bytes,
    extract::{OriginalUri, State},
    http::{HeaderMap, StatusCode, Uri},
};
use zeroize::Zeroizing;

use crate::{
    application::use_cases::ingest_telemetry::{
        AuthenticatedSample, IngestError, IngestTelemetryUseCase,
    },
    infrastructure::security::hmac::TelemetrySignature,
};

pub struct Receiver {
    pub ingest: IngestTelemetryUseCase,
    pub agent_id: String,
    pub key: Zeroizing<Vec<u8>>,
}

fn header<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let all = headers.get_all(key);
    let mut entries = all.iter();
    let value = entries.next()?.to_str().ok()?;
    entries.next().is_none().then_some(value)
}

pub(crate) async fn ingest(
    State(receiver): State<Arc<Receiver>>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    match receive(&receiver, &headers, &body, None).await {
        Ok(()) => StatusCode::OK,
        Err(status) => status,
    }
}

pub(crate) async fn legacy_ingest(
    State(receiver): State<Arc<Receiver>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    match receive(&receiver, &headers, &body, Some(&uri)).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(status) => status,
    }
}

async fn receive(
    receiver: &Receiver,
    headers: &HeaderMap,
    body: &[u8],
    legacy_uri: Option<&Uri>,
) -> Result<(), StatusCode> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|now| i64::try_from(now.as_secs()).ok())
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let unauthorized = StatusCode::UNAUTHORIZED;
    let agent_id = header(headers, "x-agent-id")
        .filter(|id| *id == receiver.agent_id)
        .ok_or(unauthorized)?;
    let new_headers_present = ["x-timestamp", "x-nonce", "x-signature"]
        .iter()
        .any(|name| headers.contains_key(*name));
    let verified = if let Some(uri) = legacy_uri.filter(|_| !new_headers_present) {
        let signed = TelemetrySignature {
            agent_id,
            timestamp: header(headers, "x-agent-timestamp").ok_or(unauthorized)?,
            nonce: header(headers, "x-agent-nonce").ok_or(unauthorized)?,
            signature: header(headers, "authorization")
                .and_then(|value| value.strip_prefix("HMAC-SHA256 "))
                .ok_or(unauthorized)?,
        };
        let path = uri
            .path_and_query()
            .map_or(uri.path(), |value| value.as_str());
        signed.verify_legacy(&receiver.key, path, body, now)
    } else {
        let signed = TelemetrySignature {
            agent_id,
            timestamp: header(headers, "x-timestamp").ok_or(unauthorized)?,
            nonce: header(headers, "x-nonce").ok_or(unauthorized)?,
            signature: header(headers, "x-signature").ok_or(unauthorized)?,
        };
        signed.verify(&receiver.key, body, now)
    }
    .ok_or(unauthorized)?;

    receiver
        .ingest
        .run(
            AuthenticatedSample {
                agent_id,
                nonce: &verified.key,
                expires_at: verified.expires_at,
                require_registration: legacy_uri.is_none(),
            },
            body,
        )
        .await
        .map_err(|error| match error {
            IngestError::Unauthorized => unauthorized,
            IngestError::InvalidPayload => StatusCode::BAD_REQUEST,
            IngestError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        })
}

#[derive(serde::Deserialize)]
pub(crate) struct MetricsQuery {
    agent_id: Option<String>,
}

pub(crate) async fn metrics(
    State(repository): State<Arc<crate::infrastructure::postgres_telemetry::PgTelemetryRepository>>,
    axum::Extension(tenant): axum::Extension<
        crate::presentation::middleware::tenant::TenantContext,
    >,
    axum::extract::Query(query): axum::extract::Query<MetricsQuery>,
) -> Result<axum::Json<crate::infrastructure::postgres_telemetry::TelemetryMetrics>, StatusCode> {
    let agent_id = query.agent_id.as_deref();
    if agent_id.is_some_and(|id| {
        id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    }) {
        return Err(StatusCode::BAD_REQUEST);
    }
    repository
        .metrics(tenant.company_id, agent_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(axum::Json)
        .ok_or(StatusCode::NOT_FOUND)
}
