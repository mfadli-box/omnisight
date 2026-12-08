use std::{collections::HashSet, net::SocketAddr, time::Duration};

use async_trait::async_trait;
use reqwest::{
    header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    redirect::Policy,
    Client, Response, StatusCode, Url,
};
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::hris_client::public_address;
use crate::{
    application::use_cases::mcp::{McpTransport, HEALTH_TOOL},
    domain::entities::mcp::{AuthType, HealthStatus, McpError},
};

const VERSION: &str = "2025-11-25";
const SESSION: &str = "mcp-session-id";
const MAX_REPLY: usize = 64 * 1024;

pub struct HttpMcp {
    approved: HashSet<(Uuid, Url)>,
}

fn endpoint(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.domain()?;
    (raw.len() <= 2048
        && url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && host.contains('.')
        && !host.ends_with('.')
        && !host.ends_with(".localhost")
        && !host.ends_with(".local"))
    .then_some(url)
}

impl HttpMcp {
    pub fn new(approved: Vec<(Uuid, String)>) -> Result<Self, McpError> {
        let approved = approved
            .into_iter()
            .map(|(company, raw)| {
                endpoint(&raw)
                    .map(|url| (company, url))
                    .ok_or(McpError::Invalid)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { approved })
    }

    fn allowed(&self, company: Uuid, raw: &str) -> Option<Url> {
        let url = endpoint(raw)?;
        self.approved
            .contains(&(company, url.clone()))
            .then_some(url)
    }
}

#[async_trait]
impl McpTransport for HttpMcp {
    fn approved_endpoint(&self, company: Uuid, raw: &str) -> Option<String> {
        self.allowed(company, raw).map(Into::into)
    }

    async fn health(
        &self,
        company: Uuid,
        raw: &str,
        auth: AuthType,
        key: Option<&[u8]>,
    ) -> Result<HealthStatus, McpError> {
        let url = self.allowed(company, raw).ok_or(McpError::Unavailable)?;
        let host = url.domain().ok_or(McpError::Unavailable)?;
        let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, 443))
            .await
            .map_err(|_| McpError::Downstream)?
            .collect();
        if addresses.is_empty() || addresses.iter().any(|addr| !public_address(addr.ip())) {
            return Err(McpError::Downstream);
        }
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .no_proxy()
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(2))
            .resolve_to_addrs(host, &addresses)
            .build()
            .map_err(|_| McpError::Internal)?;
        exchange(&client, &url, auth, key).await
    }
}

fn headers(auth: AuthType, key: Option<&[u8]>) -> Result<HeaderMap, McpError> {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    if let Some(key) = key {
        let (header, bytes) = match auth {
            AuthType::Bearer => (AUTHORIZATION, Zeroizing::new([b"Bearer ", key].concat())),
            AuthType::ApiKey => (
                reqwest::header::HeaderName::from_static("x-api-key"),
                Zeroizing::new(key.to_vec()),
            ),
            AuthType::None => return Err(McpError::Internal),
        };
        let mut value = HeaderValue::from_bytes(&bytes).map_err(|_| McpError::Internal)?;
        value.set_sensitive(true);
        headers.insert(header, value);
    } else if !matches!(auth, AuthType::None) {
        return Err(McpError::Internal);
    }
    Ok(headers)
}

fn send_error(error: reqwest::Error) -> McpError {
    if error.is_timeout() {
        McpError::Timeout
    } else {
        McpError::Downstream
    }
}

async fn post(
    client: &Client,
    url: &Url,
    headers: &HeaderMap,
    payload: Value,
) -> Result<Response, McpError> {
    let send = || {
        client
            .post(url.clone())
            .headers(headers.clone())
            .json(&payload)
            .send()
    };
    match send().await {
        Err(error) if error.is_connect() => {
            tokio::time::sleep(Duration::from_millis(150)).await;
            send().await.map_err(send_error)
        }
        result => result.map_err(send_error),
    }
}

fn response_result(data: Value, id: u8) -> Result<Value, McpError> {
    if data["jsonrpc"] != "2.0" || data["id"] != id || data.get("error").is_some() {
        return Err(McpError::Downstream);
    }
    data.get("result")
        .filter(|result| result.is_object())
        .cloned()
        .ok_or(McpError::Downstream)
}

async fn rpc_result(mut response: Response, id: u8) -> Result<Value, McpError> {
    if response.status() != StatusCode::OK {
        return Err(McpError::Downstream);
    }
    let format = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next());
    let sse = match format {
        Some("application/json") => false,
        Some("text/event-stream") => true,
        _ => return Err(McpError::Downstream),
    };
    let mut body = Vec::new();
    let mut event = Vec::new();
    let mut total = 0;
    while let Some(chunk) = response.chunk().await.map_err(send_error)? {
        total += chunk.len();
        if total > MAX_REPLY {
            return Err(McpError::Downstream);
        }
        body.extend_from_slice(&chunk);
        if sse {
            let mut start = 0;
            while let Some(end) = body[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|offset| start + offset)
            {
                let line = &body[start..end];
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                start = end + 1;
                if let Some(fragment) = line.strip_prefix(b"data:") {
                    event.extend_from_slice(fragment.strip_prefix(b" ").unwrap_or(fragment));
                    event.push(b'\n');
                } else if line.is_empty() && !event.is_empty() {
                    let data: Value =
                        serde_json::from_slice(&event).map_err(|_| McpError::Downstream)?;
                    event.clear();
                    if data.get("id").is_some() {
                        return response_result(data, id);
                    }
                }
            }
            body.drain(..start);
        }
    }
    if sse {
        return Err(McpError::Downstream);
    }
    response_result(
        serde_json::from_slice(&body).map_err(|_| McpError::Downstream)?,
        id,
    )
}

async fn exchange(
    client: &Client,
    url: &Url,
    auth: AuthType,
    key: Option<&[u8]>,
) -> Result<HealthStatus, McpError> {
    let mut headers = headers(auth, key)?;
    let response = post(
        client,
        url,
        &headers,
        json!({
            "jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
                "protocolVersion":VERSION, "capabilities":{},
                "clientInfo":{"name":"OmniSight GW01","version":env!("CARGO_PKG_VERSION")}
            }
        }),
    )
    .await?;
    let session = response.headers().get(SESSION).cloned();
    let init = rpc_result(response, 1).await?;
    if init["protocolVersion"] != VERSION || !init["capabilities"]["tools"].is_object() {
        return Err(McpError::Downstream);
    }
    headers.insert("mcp-protocol-version", HeaderValue::from_static(VERSION));
    if let Some(mut session) = session {
        if !(1..=256).contains(&session.len())
            || !session.as_bytes().iter().all(u8::is_ascii_graphic)
        {
            return Err(McpError::Downstream);
        }
        session.set_sensitive(true);
        headers.insert(SESSION, session);
    }

    let result = call_health(client, url, &headers).await;
    if headers.contains_key(SESSION) {
        let _ = client
            .delete(url.clone())
            .headers(headers)
            .timeout(Duration::from_millis(250))
            .send()
            .await;
    }
    result
}

async fn call_health(
    client: &Client,
    url: &Url,
    headers: &HeaderMap,
) -> Result<HealthStatus, McpError> {
    let response = post(
        client,
        url,
        headers,
        json!({"jsonrpc":"2.0", "method":"notifications/initialized"}),
    )
    .await?;
    if response.status() != StatusCode::ACCEPTED {
        return Err(McpError::Downstream);
    }
    let response = post(client, url, headers, json!({
        "jsonrpc":"2.0", "id":2, "method":"tools/call", "params":{"name":HEALTH_TOOL,"arguments":{}}
    })).await?;
    let result = rpc_result(response, 2).await?;
    if result.get("isError").is_some_and(|flag| flag != false) {
        return Err(McpError::Downstream);
    }
    serde_json::from_value(result["structuredContent"]["status"].clone())
        .map_err(|_| McpError::Downstream)
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::{
        http::Method,
        response::{IntoResponse, Response},
        routing::post,
        Json, Router,
    };

    async fn stub(method: Method, headers: HeaderMap, payload: Option<Json<Value>>) -> Response {
        assert_eq!(headers[AUTHORIZATION], "Bearer synthetic-test-value");
        if method == Method::DELETE {
            assert_eq!(headers[SESSION], "fixture-session");
            return StatusCode::NO_CONTENT.into_response();
        }
        let Json(payload) = payload.unwrap();
        if payload["method"] == "initialize" {
            assert!(headers.get(SESSION).is_none());
            assert_eq!(payload["params"]["capabilities"], json!({}));
            return ([(SESSION, "fixture-session")], Json(json!({
                "jsonrpc":"2.0", "id":1, "result":{"capabilities":{"tools":{}},"protocolVersion":VERSION}
            }))).into_response();
        }
        assert_eq!(headers[SESSION], "fixture-session");
        assert_eq!(headers["mcp-protocol-version"], VERSION);
        if payload["method"] == "notifications/initialized" {
            return StatusCode::ACCEPTED.into_response();
        }
        assert_eq!(
            payload,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"health_check","arguments":{}}})
        );
        ([(CONTENT_TYPE, "text/event-stream")], concat!(
            "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\"}\r\n\r\n",
            "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{",
            "\"structuredContent\":{\"status\":\"ok\",\"ignored\":\"fixture\"}}}\r\n\r\n"
        )).into_response()
    }

    #[tokio::test]
    async fn mcp_negotiates_session_and_returns_only_health_status() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/mcp", listener.local_addr().unwrap())).unwrap();
        let task = tokio::spawn(async move {
            let app = Router::new().route("/mcp", post(stub).delete(stub));
            axum::serve(listener, app).await.unwrap();
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let result = exchange(
            &client,
            &url,
            AuthType::Bearer,
            Some(b"synthetic-test-value"),
        )
        .await;
        task.abort();
        assert_eq!(result.unwrap(), HealthStatus::Ok);
    }

    #[test]
    fn mcp_rejects_mismatched_response_and_error() {
        assert!(response_result(json!({"jsonrpc":"2.0","id":1,"result":{}}), 2).is_err());
        assert!(response_result(json!({"jsonrpc":"2.0","id":2,"error":{}}), 2).is_err());
    }
}
