use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant};
use zeroize::Zeroizing;

const WINDOW_SECONDS: u64 = 300;

pub struct AgentKeys(pub Zeroizing<Vec<u8>>);

impl AgentKeys {
    pub fn derive(&self, company: Uuid, version: Uuid, agent_id: &str) -> Zeroizing<String> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).expect("HMAC accepts any key length");
        mac.update(b"omnisight.telemetry.agent.v1\0");
        mac.update(company.as_bytes());
        mac.update(version.as_bytes());
        mac.update(agent_id.as_bytes());
        Zeroizing::new(hex::encode(mac.finalize().into_bytes()))
    }
}

pub struct TelemetrySignature<'a> {
    pub agent_id: &'a str,
    pub timestamp: &'a str,
    pub nonce: &'a str,
    pub signature: &'a str,
}

pub struct VerifiedNonce {
    pub key: String,
    pub expires_at: i64,
}

impl TelemetrySignature<'_> {
    pub fn verify(&self, key: &[u8], body: &[u8], now: i64) -> Option<VerifiedNonce> {
        let uuid = Uuid::parse_str(self.nonce).ok()?;
        if uuid.get_version_num() != 4
            || uuid.get_variant() != Variant::RFC4122
            || uuid.hyphenated().to_string() != self.nonce
        {
            return None;
        }
        let body_hash = hex::encode(Sha256::digest(body));
        let canonical = format!(
            "{}:{}:{}:{body_hash}",
            self.agent_id, self.timestamp, self.nonce
        );
        let expires_at = self.verify_canonical(key, &canonical, now)?;
        Some(VerifiedNonce {
            key: hex::encode(Sha256::digest(self.nonce.as_bytes())),
            expires_at,
        })
    }

    pub fn verify_legacy(
        &self,
        key: &[u8],
        uri: &str,
        body: &[u8],
        now: i64,
    ) -> Option<VerifiedNonce> {
        if self.nonce.len() != 64
            || !self
                .nonce
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return None;
        }
        let body_hash = hex::encode(Sha256::digest(body));
        let canonical = format!(
            "v1\n{}\nPOST\n{uri}\n{}\n{}\n{body_hash}",
            self.agent_id, self.timestamp, self.nonce
        );
        let expires_at = self.verify_canonical(key, &canonical, now)?;
        Some(VerifiedNonce {
            key: self.nonce.to_owned(),
            expires_at,
        })
    }

    fn verify_canonical(&self, key: &[u8], canonical: &str, now: i64) -> Option<i64> {
        let sent: i64 = self.timestamp.parse().ok()?;
        if sent.to_string() != self.timestamp || now.abs_diff(sent) > WINDOW_SECONDS {
            return None;
        }
        let mut provided = [0; 32];
        hex::decode_to_slice(self.signature, &mut provided).ok()?;
        let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
        mac.update(canonical.as_bytes());
        mac.verify_slice(&provided).ok()?;
        sent.checked_add(WINDOW_SECONDS as i64 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_signature_vector_and_inclusive_skew() {
        let key = b"0123456789abcdef0123456789abcdef";
        let signed = TelemetrySignature {
            agent_id: "agent-1",
            timestamp: "1700000000",
            nonce: "550e8400-e29b-41d4-a716-446655440000",
            signature: "45731342dd94896329842cce060d5f85758ec87988607665888a11f21fa4aae4",
        };
        let body = br#"{"temperature":21}"#;
        for now in [1699999700, 1700000300] {
            assert!(signed.verify(key, body, now).is_some());
        }
        for now in [1699999699, 1700000301] {
            assert!(signed.verify(key, body, now).is_none());
        }
        assert!(signed
            .verify(key, br#"{"temperature":22}"#, 1700000000)
            .is_none());
    }
}
