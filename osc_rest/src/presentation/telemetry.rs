use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, OriginalUri, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Router,
};
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

const WINDOW_SECONDS: i64 = 300;

pub struct Receiver {
    pub pool: PgPool,
    pub agent_id: String,
    pub key: Zeroizing<Vec<u8>>,
}

pub fn router(receiver: Receiver) -> Router {
    Router::new()
        .route("/api/v1/agent/telemetry", post(receive))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(Arc::new(receiver))
}

fn header<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let all = headers.get_all(key);
    let mut entries = all.iter();
    let value = entries.next()?.to_str().ok()?;
    entries.next().is_none().then_some(value)
}

fn authenticate(
    receiver: &Receiver,
    headers: &HeaderMap,
    uri: &str,
    body: &[u8],
    now: i64,
) -> Option<(String, i64)> {
    let agent = header(headers, "x-agent-id")?;
    if agent != receiver.agent_id {
        return None;
    }
    if ["x-timestamp", "x-nonce", "x-signature"]
        .iter()
        .any(|name| headers.contains_key(*name))
    {
        let nonce = header(headers, "x-nonce")?;
        let parsed_nonce = Uuid::parse_str(nonce).ok()?;
        if parsed_nonce.get_version_num() != 4 || parsed_nonce.hyphenated().to_string() != nonce {
            return None;
        }
        let timestamp = header(headers, "x-timestamp")?;
        let sent = timestamp.parse::<i64>().ok()?;
        if sent.to_string() != timestamp || now.abs_diff(sent) > WINDOW_SECONDS as u64 {
            return None;
        }
        let signature = header(headers, "x-signature")?;
        let mut provided = [0; 32];
        hex::decode_to_slice(signature, &mut provided).ok()?;
        let body_hash = hex::encode(Sha256::digest(body));
        let mut mac = Hmac::<Sha256>::new_from_slice(&receiver.key).ok()?;
        mac.update(format!("{agent}:{timestamp}:{nonce}:{body_hash}").as_bytes());
        mac.verify_slice(&provided).ok()?;
        return Some((
            hex::encode(Sha256::digest(nonce.as_bytes())),
            sent + WINDOW_SECONDS + 1,
        ));
    }
    let nonce = header(headers, "x-agent-nonce")?;
    if nonce.len() != 64
        || !nonce
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let timestamp = header(headers, "x-agent-timestamp")?;
    let sent = timestamp.parse::<i64>().ok()?;
    if sent.to_string() != timestamp || now.abs_diff(sent) > WINDOW_SECONDS as u64 {
        return None;
    }
    let signature = header(headers, "authorization")?.strip_prefix("HMAC-SHA256 ")?;
    let mut provided = [0; 32];
    hex::decode_to_slice(signature, &mut provided).ok()?;
    let body_hash = hex::encode(Sha256::digest(body));
    let mut mac = Hmac::<Sha256>::new_from_slice(&receiver.key).ok()?;
    mac.update(format!("v1\n{agent}\nPOST\n{uri}\n{timestamp}\n{nonce}\n{body_hash}").as_bytes());
    mac.verify_slice(&provided).ok()?;
    Some((nonce.to_owned(), sent + WINDOW_SECONDS + 1))
}

async fn receive(
    State(receiver): State<Arc<Receiver>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let uri = uri
        .path_and_query()
        .map_or(uri.path(), |part| part.as_str());
    let Some((nonce, expiry)) = authenticate(&receiver, &headers, uri, &body, now.as_secs() as i64)
    else {
        return StatusCode::UNAUTHORIZED;
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    if payload.get("agent_id").and_then(Value::as_str) != Some(receiver.agent_id.as_str()) {
        return StatusCode::BAD_REQUEST;
    }
    match save(&receiver, &nonce, expiry, payload).await {
        Ok(true) => StatusCode::NO_CONTENT,
        Ok(false) => StatusCode::UNAUTHORIZED,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn save(
    receiver: &Receiver,
    nonce: &str,
    expiry: i64,
    payload: Value,
) -> Result<bool, sqlx::Error> {
    let mut tx = receiver.pool.begin().await?;
    sqlx::query(
        "DELETE FROM public.trx_telemetry_nonce WHERE agent_id = $1 AND expires_at <= now()",
    )
    .bind(&receiver.agent_id)
    .execute(&mut *tx)
    .await?;
    let reservation = sqlx::query(
        "INSERT INTO public.trx_telemetry_nonce (agent_id, nonce, expires_at)
         VALUES ($1, $2, to_timestamp($3::double precision)) ON CONFLICT DO NOTHING",
    )
    .bind(&receiver.agent_id)
    .bind(nonce)
    .bind(expiry as f64)
    .execute(&mut *tx)
    .await?;
    if reservation.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO public.trx_telemetry_latest (agent_id, received_at, payload)
         VALUES ($1, now(), $2::text::jsonb)
         ON CONFLICT (agent_id) DO UPDATE SET received_at = EXCLUDED.received_at,
                                            payload = EXCLUDED.payload",
    )
    .bind(&receiver.agent_id)
    .bind(payload.to_string())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    async fn uuid_hmac_rejects_tampering_expiry_and_partial_new_headers() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/test")
            .unwrap();
        let receiver = Receiver {
            pool,
            agent_id: "agent-1".into(),
            key: Zeroizing::new(b"0123456789abcdef0123456789abcdef".to_vec()),
        };
        let mut headers = HeaderMap::new();
        headers.insert("x-agent-id", HeaderValue::from_static("agent-1"));
        headers.insert("x-timestamp", HeaderValue::from_static("1700000000"));
        headers.insert(
            "x-nonce",
            HeaderValue::from_static("550e8400-e29b-41d4-a716-446655440000"),
        );
        headers.insert(
            "x-signature",
            HeaderValue::from_static(
                "45731342dd94896329842cce060d5f85758ec87988607665888a11f21fa4aae4",
            ),
        );
        let body = br#"{"temperature":21}"#;
        assert!(authenticate(
            &receiver,
            &headers,
            "/api/v1/agent/telemetry",
            body,
            1700000000
        )
        .is_some());
        assert!(authenticate(
            &receiver,
            &headers,
            "/api/v1/agent/telemetry",
            br#"{"temperature":22}"#,
            1700000000
        )
        .is_none());
        assert!(authenticate(
            &receiver,
            &headers,
            "/api/v1/agent/telemetry",
            body,
            1700000301
        )
        .is_none());
        let new_nonce = authenticate(
            &receiver,
            &headers,
            "/api/v1/agent/telemetry",
            body,
            1700000000,
        )
        .unwrap()
        .0;
        let legacy_nonce = hex::encode(Sha256::digest(b"550e8400-e29b-41d4-a716-446655440000"));
        let body_hash = hex::encode(Sha256::digest(body));
        let mut legacy_mac = Hmac::<Sha256>::new_from_slice(&receiver.key).unwrap();
        legacy_mac.update(format!("v1\nagent-1\nPOST\n/api/v1/agent/telemetry\n1700000000\n{legacy_nonce}\n{body_hash}").as_bytes());
        let mut legacy = HeaderMap::new();
        legacy.insert("x-agent-id", HeaderValue::from_static("agent-1"));
        legacy.insert("x-agent-timestamp", HeaderValue::from_static("1700000000"));
        legacy.insert(
            "x-agent-nonce",
            HeaderValue::from_str(&legacy_nonce).unwrap(),
        );
        legacy.insert(
            "authorization",
            HeaderValue::from_str(&format!(
                "HMAC-SHA256 {}",
                hex::encode(legacy_mac.finalize().into_bytes())
            ))
            .unwrap(),
        );
        let legacy_key = authenticate(
            &receiver,
            &legacy,
            "/api/v1/agent/telemetry",
            body,
            1700000000,
        )
        .unwrap()
        .0;
        assert_eq!(new_nonce, legacy_key);
        legacy.remove("x-agent-id");
        headers.extend(legacy);
        headers.remove("x-signature");
        assert!(authenticate(
            &receiver,
            &headers,
            "/api/v1/agent/telemetry",
            body,
            1700000000
        )
        .is_none());
    }
}
