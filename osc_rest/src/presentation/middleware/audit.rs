use std::{sync::Arc, time::Duration};

use axum::{
    body::{to_bytes, Body, HttpBody},
    extract::{MatchedPath, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    application::AuthService,
    domain::{ActivityAudit, Error},
    infrastructure::{logging::redaction::redact_json, middleware::audit::AuditQueue},
    presentation::ApiError,
};

use super::{method_label, tenant::TenantContext};

const BODY_LIMIT: usize = 16 * 1024;

#[derive(Clone)]
pub(crate) struct MetadataOnly;

pub async fn audit_logging_middleware(
    State(auth): State<Arc<AuthService>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(context) = request.extensions().get::<TenantContext>().cloned() else {
        return ApiError(Error::Forbidden).into_response();
    };
    let method = method_label(request.method());
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .unwrap_or("protected")
        .to_owned();

    let queue = request.extensions().get::<AuditQueue>().cloned();
    let capture_body = request.extensions().get::<MetadataOnly>().is_none();
    let (request_json, response) = if capture_body && is_json(request.headers()) {
        let (parts, body) = request.into_parts();
        match to_bytes(body, BODY_LIMIT).await {
            Ok(bytes) => {
                let request_json = sanitized_body(&bytes);
                (
                    request_json,
                    next.run(Request::from_parts(parts, Body::from(bytes)))
                        .await,
                )
            }
            Err(error) if is_length_limit(&error) => (
                Value::Null,
                (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(json!({"error": "body_too_large"})),
                )
                    .into_response(),
            ),
            Err(_) => (
                Value::Null,
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": "invalid_request"})),
                )
                    .into_response(),
            ),
        }
    } else {
        (Value::Null, next.run(request).await)
    };

    let (response, response_json) = if capture_body {
        capture_response(response).await
    } else {
        (response, Value::Null)
    };
    let correlation_id = Uuid::new_v4();
    let event = ActivityAudit {
        user_id: context.user_id,
        company_id: context.company_id,
        correlation_id,
        status: response.status().as_u16(),
        payload: json!({
            "method": method,
            "route": route,
            "request": request_json,
            "response": response_json,
        }),
    };

    if let Some(queue) = queue {
        queue.activity(auth.audit.clone(), event);
    } else if !matches!(
        tokio::time::timeout(Duration::from_secs(2), auth.audit.activity(event)).await,
        Ok(Ok(()))
    ) {
        // Pertahankan respons handler bila pencatatan audit gagal setelah handler berjalan.
        tracing::error!(%correlation_id, "audit activity could not be recorded");
    }
    response
}

fn is_length_limit(error: &axum::Error) -> bool {
    std::error::Error::source(error)
        .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or_default().trim())
        .is_some_and(|mime| {
            let mime = mime.to_ascii_lowercase();
            mime == "application/json"
                || (mime.starts_with("application/") && mime.ends_with("+json"))
        })
}

fn sanitized_body(body: &[u8]) -> Value {
    serde_json::from_slice(body)
        .map(redact_json)
        .unwrap_or(Value::Null)
}

async fn capture_response(response: Response) -> (Response, Value) {
    if !is_json(response.headers())
        || !response
            .body()
            .size_hint()
            .upper()
            .is_some_and(|len| len <= BODY_LIMIT as u64)
    {
        // Abaikan streaming dan body yang ukurannya tidak diketahui.
        return (response, Value::Null);
    }

    let (parts, body) = response.into_parts();
    match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => {
            let sanitized = sanitized_body(&bytes);
            (Response::from_parts(parts, Body::from(bytes)), sanitized)
        }
        Err(_) => (ApiError(Error::Internal).into_response(), Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn response_audit_uses_a_redacted_copy() {
        let body = json!({"token": "fixture-response-token"});
        let (forwarded, audit) =
            capture_response((StatusCode::CREATED, Json(body.clone())).into_response()).await;
        assert_eq!(forwarded.status(), StatusCode::CREATED);
        let bytes = to_bytes(forwarded.into_body(), BODY_LIMIT).await.unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), body);
        assert_eq!(audit, json!({"token": "[REDACTED]"}));
    }
}
