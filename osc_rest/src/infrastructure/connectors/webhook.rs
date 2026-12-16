use std::{collections::HashSet, time::Duration};

use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use async_trait::async_trait;
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, RETRY_AFTER},
    redirect::Policy,
    Client, RequestBuilder, StatusCode, Url,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    application::use_cases::alert::{AlertConnector, Delivery, Dispatch},
    domain::entities::alert::{AlertError, ChannelType, Event, WebhookPayloadDTO},
    infrastructure::hris_client::public_address,
};

pub struct WebhookConnector {
    cipher: Option<Aes256Gcm>,
    approved: HashSet<(Uuid, Url)>,
}

impl Dispatch {
    fn retry() -> Self {
        Self::Retry { after_sec: 0 }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TelegramConfig {
    bot_token: String,
    chat_id: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WhatsappConfig {
    access_token: String,
    phone_number_id: String,
    to: String,
    api_version: String,
    language: String,
    triggered_template: String,
    resolved_template: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct GenericConfig {
    url: String,
    bearer_token: Option<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ChannelConfig {
    Telegram(TelegramConfig),
    Whatsapp(WhatsappConfig),
    Generic(GenericConfig),
}

impl Drop for ChannelConfig {
    fn drop(&mut self) {
        match self {
            Self::Telegram(config) => config.bot_token.zeroize(),
            Self::Whatsapp(config) => config.access_token.zeroize(),
            Self::Generic(config) => {
                config.url.zeroize();
                config.bearer_token.zeroize();
            }
        }
    }
}

impl WebhookConnector {
    pub fn new(key: Option<&[u8]>, approved: Vec<(Uuid, String)>) -> Result<Self, AlertError> {
        let cipher = key
            .map(Aes256Gcm::new_from_slice)
            .transpose()
            .map_err(|_| AlertError::Invalid)?;
        let approved = approved
            .into_iter()
            .map(|(company, raw)| {
                endpoint(&raw)
                    .map(|url| (company, url))
                    .ok_or(AlertError::Invalid)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { cipher, approved })
    }

    fn open(&self, delivery: &Delivery) -> Option<ChannelConfig> {
        let cipher = self.cipher.as_ref()?;
        let (nonce, sealed) = delivery.sealed.split_at_checked(12)?;
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    Nonce::from_slice(nonce),
                    Payload {
                        msg: sealed,
                        aad: &associated_data(delivery.company, delivery.channel, delivery.kind),
                    },
                )
                .ok()?,
        );
        let config = parse_config(delivery.kind, serde_json::from_slice(&plain).ok()?).ok()?;
        self.valid(delivery.company, &config).then_some(config)
    }

    fn valid(&self, company: Uuid, config: &ChannelConfig) -> bool {
        match config {
            ChannelConfig::Telegram(c) => {
                c.chat_id != 0
                    && c.bot_token.split_once(':').is_some_and(|(id, secret)| {
                        digits(id, 20) && word(secret, 128, |byte| byte == b'-' || byte == b'_')
                    })
            }
            ChannelConfig::Whatsapp(c) => {
                secret(&c.access_token)
                    && digits(&c.phone_number_id, 30)
                    && digits(c.to.strip_prefix('+').unwrap_or(&c.to), 15)
                    && c.api_version
                        .strip_prefix('v')
                        .and_then(|v| v.split_once('.'))
                        .is_some_and(|(major, minor)| digits(major, 3) && digits(minor, 2))
                    && word(&c.language, 12, |byte| byte == b'_')
                    && word(&c.triggered_template, 128, |byte| byte == b'_')
                    && word(&c.resolved_template, 128, |byte| byte == b'_')
            }
            ChannelConfig::Generic(c) => {
                c.bearer_token.as_deref().is_none_or(secret)
                    && endpoint(&c.url).is_some_and(|url| self.approved.contains(&(company, url)))
            }
        }
    }
}

#[async_trait]
impl AlertConnector for WebhookConnector {
    fn configured(&self) -> bool {
        self.cipher.is_some()
    }

    fn seal(
        &self,
        company: Uuid,
        channel: Uuid,
        kind: ChannelType,
        config: Value,
    ) -> Result<Vec<u8>, AlertError> {
        let cipher = self.cipher.as_ref().ok_or(AlertError::Unavailable)?;
        let config = parse_config(kind, config).map_err(|_| AlertError::Invalid)?;
        let allowed = self.valid(company, &config);
        if !allowed {
            return Err(AlertError::Invalid);
        }
        let plain =
            Zeroizing::new(serde_json::to_vec(&config).map_err(|_| AlertError::Unavailable)?);
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| AlertError::Unavailable)?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: &associated_data(company, channel, kind),
                },
            )
            .map_err(|_| AlertError::Unavailable)?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    async fn send(&self, delivery: &Delivery) -> Dispatch {
        if !delivery.is_active {
            return Dispatch::Failed;
        }
        let Some(config) = self.open(delivery) else {
            return Dispatch::Failed;
        };
        let Some(prepared) = prepare(&config, &delivery.payload) else {
            return Dispatch::Failed;
        };
        let Some(host) = prepared.url.domain() else {
            return Dispatch::Failed;
        };
        let addresses = match tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::lookup_host((host, 443)),
        )
        .await
        {
            Ok(Ok(addresses)) => addresses.collect::<Vec<_>>(),
            _ => return Dispatch::retry(),
        };
        if addresses.is_empty() {
            return Dispatch::retry();
        }
        if addresses
            .iter()
            .any(|address| !public_address(address.ip()))
        {
            return Dispatch::Failed;
        }

        let Ok(client) = client_builder().resolve_to_addrs(host, &addresses).build() else {
            return Dispatch::Failed;
        };
        let request = client.post(prepared.url);
        let Some(request) = add_headers(request, delivery.id, prepared.bearer) else {
            return Dispatch::Failed;
        };
        exchange(request.json(&prepared.body), delivery.kind).await
    }
}

fn parse_config(kind: ChannelType, value: Value) -> Result<ChannelConfig, serde_json::Error> {
    match kind {
        ChannelType::Telegram => serde_json::from_value(value).map(ChannelConfig::Telegram),
        ChannelType::Whatsapp => serde_json::from_value(value).map(ChannelConfig::Whatsapp),
        ChannelType::Webhook => serde_json::from_value(value).map(ChannelConfig::Generic),
    }
}

fn associated_data(company: Uuid, channel: Uuid, kind: ChannelType) -> Vec<u8> {
    [
        b"omnisight:alert-channel:v1:".as_slice(),
        company.as_bytes(),
        channel.as_bytes(),
        kind.as_str().as_bytes(),
    ]
    .concat()
}

fn secret(value: &str) -> bool {
    (1..=4096).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic())
}

fn digits(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn word(value: &str, max: usize, extra: impl Fn(u8) -> bool) -> bool {
    (1..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra(byte))
}

fn endpoint(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.domain()?;
    let authority = raw.strip_prefix("https://")?.split('/').next()?;
    (raw.len() <= 2048
        && !raw.contains('\\')
        && !raw
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        && !authority.is_empty()
        && !authority.contains('@')
        && url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.query().is_none()
        && url.fragment().is_none()
        && host.contains('.')
        && !host.ends_with('.')
        && !host.ends_with(".localhost")
        && !host.ends_with(".local"))
    .then_some(url)
}

struct Prepared<'a> {
    url: Url,
    bearer: Option<&'a str>,
    body: Value,
}

fn prepare<'a>(config: &'a ChannelConfig, payload: &WebhookPayloadDTO) -> Option<Prepared<'a>> {
    let status = payload.status.as_str();
    let incident = payload.incident_id.to_string();
    let summary = format!(
        "{}: {} (threshold {})",
        payload.metric_type, payload.observed_value, payload.threshold_value
    );
    match config {
        ChannelConfig::Telegram(c) => {
            let path = Zeroizing::new(format!(
                "https://api.telegram.org/bot{}/sendMessage",
                c.bot_token
            ));
            Some(Prepared {
                url: Url::parse(&path).ok()?,
                bearer: None,
                body: json!({
                    "chat_id": c.chat_id, "parse_mode": "HTML",
                    "text": format!("<b>OmniSight {status}</b>\n<code>{incident}</code>\n{}", html_escape(&summary))
                }),
            })
        }
        ChannelConfig::Whatsapp(c) => {
            let url = Url::parse(&format!(
                "https://graph.facebook.com/{}/{}/messages",
                c.api_version, c.phone_number_id
            ))
            .ok()?;
            let template = match payload.status {
                Event::Triggered => &c.triggered_template,
                Event::Resolved => &c.resolved_template,
            };
            Some(Prepared {
                url,
                bearer: Some(&c.access_token),
                body: json!({
                    "messaging_product": "whatsapp",
                    "to": c.to.strip_prefix('+').unwrap_or(&c.to),
                    "type": "template",
                    "template": {
                        "name": template, "language": {"code": c.language},
                        "components": [{"type":"body", "parameters":[
                            {"type":"text", "text":incident}, {"type":"text", "text":summary}
                        ]}]
                    }
                }),
            })
        }
        ChannelConfig::Generic(c) => Some(Prepared {
            url: endpoint(&c.url)?,
            bearer: c.bearer_token.as_deref(),
            body: serde_json::to_value(payload).ok()?,
        }),
    }
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(8))
}

fn add_headers(request: RequestBuilder, id: Uuid, bearer: Option<&str>) -> Option<RequestBuilder> {
    let request = request.header("idempotency-key", id.to_string());
    if let Some(token) = bearer {
        let text = Zeroizing::new(format!("Bearer {token}"));
        let mut header = HeaderValue::from_str(&text).ok()?;
        header.set_sensitive(true);
        Some(request.header(AUTHORIZATION, header))
    } else {
        Some(request)
    }
}

async fn bounded_json(mut response: reqwest::Response) -> Result<Option<Value>, reqwest::Error> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 32 * 1024 {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes).ok())
}

async fn exchange(request: RequestBuilder, kind: ChannelType) -> Dispatch {
    let Ok(response) = request.send().await else {
        return Dispatch::retry();
    };
    let status = response.status();
    if status.is_server_error()
        || matches!(
            status,
            StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
        )
    {
        let delay = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or_default();
        let delay =
            if status == StatusCode::TOO_MANY_REQUESTS && matches!(kind, ChannelType::Telegram) {
                let body_delay = bounded_json(response)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|body| body["parameters"]["retry_after"].as_u64())
                    .unwrap_or_default();
                u64::from(delay).max(body_delay)
            } else {
                u64::from(delay)
            };
        return Dispatch::Retry {
            after_sec: delay.min(300) as i32,
        };
    }
    if !status.is_success() {
        return Dispatch::Failed;
    }
    if matches!(kind, ChannelType::Webhook) {
        return Dispatch::Delivered;
    }
    let body = match bounded_json(response).await {
        Ok(Some(body)) => body,
        Ok(None) => return Dispatch::Failed,
        Err(_) => return Dispatch::retry(),
    };
    let accepted = match kind {
        ChannelType::Telegram => body["ok"] == true,
        ChannelType::Whatsapp => body["messages"][0]["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        ChannelType::Webhook => true,
    };
    if accepted {
        Dispatch::Delivered
    } else {
        Dispatch::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::Path, http::HeaderMap, response::IntoResponse, routing::post, Json, Router,
    };

    fn event(company: Uuid) -> WebhookPayloadDTO {
        WebhookPayloadDTO {
            company_id: company,
            incident_id: Uuid::new_v4(),
            rule_id: Uuid::new_v4(),
            monitor_id: None,
            agent_id: Some("fixture".into()),
            status: Event::Resolved,
            metric_type: "<metric&>".into(),
            observed_value: 22.0,
            threshold_value: 50.0,
            occurred_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn alert_channel_cipher_is_bound_to_the_tenant_channel_and_type() {
        let company = Uuid::new_v4();
        let endpoint = "https://hooks.example.test/alerts";
        let connector =
            WebhookConnector::new(Some(&[2; 32]), vec![(company, endpoint.into())]).unwrap();
        let config = json!({"url":endpoint, "bearer_token":"fixture-key"});
        assert!(connector
            .seal(
                Uuid::new_v4(),
                Uuid::new_v4(),
                ChannelType::Webhook,
                config.clone()
            )
            .is_err());
        assert!(WebhookConnector::new(None, vec![(company, "https://127.0.0.1/".into())]).is_err());
        let channel = Uuid::new_v4();
        let sealed = connector
            .seal(company, channel, ChannelType::Webhook, config.clone())
            .unwrap();
        assert_ne!(
            sealed,
            connector
                .seal(company, channel, ChannelType::Webhook, config)
                .unwrap()
        );
        assert!(!sealed
            .windows(b"fixture-key".len())
            .any(|bytes| bytes == b"fixture-key"));
        let mut delivery = Delivery {
            id: Uuid::new_v4(),
            company,
            channel,
            kind: ChannelType::Webhook,
            sealed,
            is_active: true,
            payload: event(company),
            attempt: 1,
        };
        assert!(connector.open(&delivery).is_some());
        delivery.channel = Uuid::new_v4();
        assert!(connector.open(&delivery).is_none());
        delivery.channel = channel;
        delivery.kind = ChannelType::Telegram;
        assert!(connector.open(&delivery).is_none());
        delivery.kind = ChannelType::Webhook;
        delivery.company = Uuid::new_v4();
        assert!(connector.open(&delivery).is_none());
        delivery.company = company;
        delivery.sealed[16] ^= 1;
        assert!(connector.open(&delivery).is_none());
    }

    async fn provider(
        Path(kind): Path<String>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> axum::response::Response {
        assert!(headers.contains_key("idempotency-key"));
        match kind.as_str() {
            "telegram" => {
                assert_eq!(body["parse_mode"], "HTML");
                assert!(body["text"]
                    .as_str()
                    .unwrap()
                    .contains("&lt;metric&amp;&gt;"));
                Json(json!({"ok":true})).into_response()
            }
            "whatsapp" => {
                assert_eq!(headers[AUTHORIZATION], "Bearer fixture-key");
                assert_eq!(body["template"]["name"], "alert_resolved");
                assert_eq!(
                    body["template"]["components"][0]["parameters"]
                        .as_array()
                        .unwrap()
                        .len(),
                    2
                );
                Json(json!({"messages":[{"id":"fixture-id"}]})).into_response()
            }
            "webhook" => {
                assert_eq!(body["status"], "RESOLVED");
                assert_eq!(body["metric_type"], "<metric&>");
                StatusCode::NO_CONTENT.into_response()
            }
            "rate-limit" => (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({"parameters":{"retry_after":17}})),
            )
                .into_response(),
            "server-error" => StatusCode::BAD_GATEWAY.into_response(),
            "redirect" => (
                StatusCode::TEMPORARY_REDIRECT,
                [("location", "/server-error")],
            )
                .into_response(),
            _ => StatusCode::BAD_REQUEST.into_response(),
        }
    }

    #[tokio::test]
    async fn alert_connector_formats_channels_and_classifies_provider_replies() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let app = Router::new().route("/{kind}", post(provider));
            axum::serve(listener, app).await.unwrap();
        });
        let client = client_builder().https_only(false).build().unwrap();
        let event = event(Uuid::new_v4());
        let id = Uuid::new_v4();
        let samples = [
            (
                ChannelType::Telegram,
                "telegram",
                json!({"bot_token":"123:synthetic", "chat_id":-23}),
            ),
            (
                ChannelType::Whatsapp,
                "whatsapp",
                json!({"access_token":"fixture-key",
                "phone_number_id":"123", "to":"+12025550100", "api_version":"v23.0", "language":"en_US",
                "triggered_template":"alert_triggered", "resolved_template":"alert_resolved"}),
            ),
            (
                ChannelType::Webhook,
                "webhook",
                json!({"url":"https://hooks.example.test/alerts"}),
            ),
        ];
        for (kind, path, config) in samples {
            let config = parse_config(kind, config).unwrap();
            let prepared = prepare(&config, &event).unwrap();
            assert_eq!(prepared.url.scheme(), "https");
            let request = add_headers(client.post(format!("{origin}/{path}")), id, prepared.bearer)
                .unwrap()
                .json(&prepared.body);
            assert_eq!(exchange(request, kind).await, Dispatch::Delivered);
        }
        for (path, expected) in [
            ("rate-limit", Dispatch::Retry { after_sec: 17 }),
            ("server-error", Dispatch::retry()),
            ("redirect", Dispatch::Failed),
            ("bad-request", Dispatch::Failed),
        ] {
            let request = add_headers(client.post(format!("{origin}/{path}")), id, None)
                .unwrap()
                .json(&json!({}));
            assert_eq!(exchange(request, ChannelType::Telegram).await, expected);
        }
        task.abort();
    }
}
