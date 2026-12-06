use crate::domain::container::docker_engine::{Compose, Error};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::Deserialize;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deploy {
    pub compose_yaml: Option<String>,
    pub compose_content: Option<String>,
    pub host_id: Option<Uuid>,
    pub stack_name: Option<String>,
    pub env_vars_encrypted: Option<String>,
}

impl Deploy {
    pub fn content(&self, name: &str) -> Result<&str, Error> {
        match (
            &self.compose_content,
            &self.compose_yaml,
            self.host_id,
            self.stack_name.as_deref(),
        ) {
            (Some(content), None, Some(_), Some(stack)) if stack == name => Ok(content),
            (None, Some(yaml), None, None) => Ok(yaml),
            _ => Err(Error::Invalid),
        }
    }

    pub fn prepare(
        &self,
        company: Uuid,
        name: &str,
        content: &str,
    ) -> Result<(Compose, Vec<String>), Error> {
        let spec = Compose::parse(content)?;
        let Some(envelope) = &self.env_vars_encrypted else {
            return Ok((spec, vec![]));
        };
        let key = std::env::var("CT01_ENV_KEY")
            .ok()
            .and_then(|v| STANDARD.decode(v).ok())
            .and_then(|v| UnboundKey::new(&AES_256_GCM, &v).ok())
            .ok_or(Error::Unavailable)?;
        let aad = format!("CT01/{company}/{name}");
        Ok((
            spec,
            decrypt_env(envelope, &LessSafeKey::new(key), aad.as_bytes())?,
        ))
    }
}

fn decrypt_env(encoded: &str, key: &LessSafeKey, aad: &[u8]) -> Result<Vec<String>, Error> {
    let mut data = STANDARD.decode(encoded).map_err(|_| Error::Invalid)?;
    if data.len() < 28 || data.len() > 16384 {
        return Err(Error::Invalid);
    }
    let (nonce, sealed) = data.split_at_mut(12);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Invalid)?;
    let plaintext = key
        .open_in_place(nonce, Aad::from(aad), sealed)
        .map_err(|_| Error::Invalid)?;
    let vars: BTreeMap<String, String> =
        serde_json::from_slice(plaintext).map_err(|_| Error::Invalid)?;
    vars.into_iter()
        .map(|(name, value)| {
            if name.is_empty()
                || name.len() > 128
                || name.as_bytes()[0].is_ascii_digit()
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || value.contains('\0')
            {
                return Err(Error::Invalid);
            }
            Ok(format!("{name}={value}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::{SecureRandom, SystemRandom};

    #[test]
    fn env_binds_ciphertext_to_scope_and_validates_keys() {
        let rng = SystemRandom::new();
        let mut bytes = [0; 32];
        rng.fill(&mut bytes).unwrap();
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).unwrap());
        for (payload, valid) in [
            (br#"{"APP_MODE":"worker"}"#.as_slice(), true),
            (br#"{"BAD=NAME":"worker"}"#.as_slice(), false),
        ] {
            let mut nonce = [0; 12];
            rng.fill(&mut nonce).unwrap();
            let mut sealed = payload.to_vec();
            key.seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(b"scope"),
                &mut sealed,
            )
            .unwrap();
            let encoded = STANDARD.encode([nonce.as_slice(), &sealed].concat());
            assert_eq!(decrypt_env(&encoded, &key, b"scope").is_ok(), valid);
            assert!(decrypt_env(&encoded, &key, b"other").is_err());
        }
    }
}
