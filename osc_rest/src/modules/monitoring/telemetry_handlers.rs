use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{OriginalUri, State},
    http::{HeaderMap, StatusCode, Uri},
};

use crate::{
    infrastructure::security::hmac::{AgentKeys, TelemetrySignature},
    modules::monitoring::ingest::{
        valid_agent_id, AuthenticatedSample, IngestError, IngestTelemetryUseCase,
    },
};

pub struct Receiver {
    pub ingest: IngestTelemetryUseCase,
    pub keys: Arc<AgentKeys>,
}

pub(super) fn header<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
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
    let new_headers_present = ["x-timestamp", "x-nonce", "x-signature"]
        .iter()
        .any(|name| headers.contains_key(*name));
    let sample = receiver
        .authenticate(headers, legacy_uri.filter(|_| !new_headers_present), body)
        .await?;
    receiver
        .ingest
        .run(sample, body, legacy_uri.is_none())
        .await
        .map_err(ingest_status)
}

fn ingest_status(error: IngestError) -> StatusCode {
    match error {
        IngestError::Unauthorized => StatusCode::UNAUTHORIZED,
        IngestError::InvalidPayload => StatusCode::BAD_REQUEST,
        IngestError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

impl Receiver {
    pub(super) async fn authenticate<'a>(
        &self,
        headers: &'a HeaderMap,
        signed_uri: Option<&Uri>,
        body: &[u8],
    ) -> Result<AuthenticatedSample<'a>, StatusCode> {
        let unauthorized = StatusCode::UNAUTHORIZED;
        let agent_id = header(headers, "x-agent-id")
            .filter(|id| valid_agent_id(id))
            .ok_or(unauthorized)?;
        let (timestamp, nonce, signature) = if signed_uri.is_some() {
            (
                header(headers, "x-agent-timestamp"),
                header(headers, "x-agent-nonce"),
                header(headers, "authorization")
                    .and_then(|value| value.strip_prefix("HMAC-SHA256 ")),
            )
        } else {
            (
                header(headers, "x-timestamp"),
                header(headers, "x-nonce"),
                header(headers, "x-signature"),
            )
        };
        let signed = TelemetrySignature {
            agent_id,
            timestamp: timestamp.ok_or(unauthorized)?,
            nonce: nonce.ok_or(unauthorized)?,
            signature: signature.ok_or(unauthorized)?,
        };
        let identity = self
            .ingest
            .0
            .identity(agent_id)
            .await
            .map_err(ingest_status)?
            .ok_or(unauthorized)?;
        let key = self
            .keys
            .derive(identity.company_id, identity.credential_version, agent_id);
        let now = chrono::Utc::now().timestamp();
        let nonce = match signed_uri {
            Some(uri) => {
                let path = uri
                    .path_and_query()
                    .map_or(uri.path(), |value| value.as_str());
                signed.verify_legacy(key.as_bytes(), path, body, now)
            }
            None => signed.verify(key.as_bytes(), body, now),
        }
        .ok_or(unauthorized)?;
        Ok(AuthenticatedSample {
            agent_id,
            identity,
            sent_at: signed.timestamp.parse().map_err(|_| unauthorized)?,
            nonce: nonce.key,
            expires_at: nonce.expires_at,
        })
    }
}

#[derive(serde::Deserialize)]
pub(crate) struct MetricsQuery {
    agent_id: Option<String>,
}

pub(crate) async fn metrics(
    axum::Extension(repository): axum::Extension<
        Arc<super::telemetry_repository::PgTelemetryRepository>,
    >,
    axum::Extension(tenant): axum::Extension<
        crate::presentation::middleware::tenant::TenantContext,
    >,
    axum::extract::Query(query): axum::extract::Query<MetricsQuery>,
) -> Result<axum::Json<super::telemetry_repository::TelemetryMetrics>, StatusCode> {
    let agent_id = query.agent_id.as_deref();
    if agent_id.is_some_and(|id| !valid_agent_id(id)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    repository
        .metrics(tenant.company_id, agent_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(axum::Json)
        .ok_or(StatusCode::NOT_FOUND)
}
