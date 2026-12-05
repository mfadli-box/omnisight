use crate::{
    api::siem::INGEST_PATH,
    domain::siem::waf_interceptor::{classify, inspect_json, sensitive},
};
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, MatchedPath, Query, Request, State},
    http::{header::CONTENT_TYPE, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::Value;
use sqlx::PgPool;
use std::{net::SocketAddr, time::Duration};

const MAX_INSPECTED_BODY: usize = 512 * 1024;

pub async fn inspect(State(db): State<PgPool>, request: Request, next: Next) -> Response {
    let (parts, body) = request.into_parts();
    let query = Query::<Vec<(String, String)>>::try_from_uri(&parts.uri);
    let mut threat = query.ok().and_then(|Query(values)| {
        values
            .iter()
            .find_map(|(key, value)| (!sensitive(key)).then(|| classify(value)).flatten())
    });
    let media_type = parts
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    let media_type = media_type.to_ascii_lowercase();
    let media_type = match media_type.as_str() {
        value if value.ends_with("+json") => "application/json",
        value if value.ends_with("+xml") => "application/xml",
        value => value,
    };
    let ingest = parts
        .extensions
        .get::<MatchedPath>()
        .is_some_and(|path| path.as_str() == INGEST_PATH);
    let body = if !ingest
        && threat.is_none()
        && matches!(
            media_type,
            "application/json"
                | "application/xml"
                | "text/xml"
                | "text/plain"
                | "application/x-www-form-urlencoded"
        ) {
        let bytes =
            match tokio::time::timeout(Duration::from_secs(10), to_bytes(body, MAX_INSPECTED_BODY))
                .await
            {
                Ok(Ok(bytes)) => bytes,
                Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
                Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
            };
        threat = match media_type {
            "application/json" => serde_json::from_slice::<Value>(&bytes)
                .ok()
                .as_ref()
                .and_then(inspect_json),
            "application/x-www-form-urlencoded" => {
                let query = std::str::from_utf8(&bytes)
                    .ok()
                    .and_then(|value| format!("/?{value}").parse::<axum::http::Uri>().ok())
                    .and_then(|uri| Query::<Vec<(String, String)>>::try_from_uri(&uri).ok());
                query.and_then(|Query(fields)| {
                    fields.iter().find_map(|(key, value)| {
                        (!sensitive(key)).then(|| classify(value)).flatten()
                    })
                })
            }
            _ => std::str::from_utf8(&bytes).ok().and_then(classify),
        };
        Body::from(bytes)
    } else {
        body
    };
    let Some((threat, pattern)) = threat else {
        return next.run(Request::from_parts(parts, body)).await;
    };
    let source = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|peer| peer.0.ip().to_string())
        .unwrap_or_else(|| "0.0.0.0".into());
    let route = parts
        .extensions
        .get::<MatchedPath>()
        .map(MatchedPath::as_str);
    let write = sqlx::query(
        "INSERT INTO log_security_guard (event_type,source_ip,request_uri,payload_dump)
         VALUES ($1,$2::text::inet,$3,$4)",
    )
    .bind(threat)
    .bind(source)
    .bind(route)
    .bind(pattern)
    .execute(&db);
    if !matches!(
        tokio::time::timeout(Duration::from_secs(2), write).await,
        Ok(Ok(_))
    ) {
        tracing::warn!(threat, "WAF audit insert failed");
    }
    StatusCode::FORBIDDEN.into_response()
}
