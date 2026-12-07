use std::sync::Arc;

use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use async_trait::async_trait;
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use sha1::Sha1;
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    application::{Claims, Security, TokenKind},
    domain::Error,
};

pub struct Crypto {
    signing: EncodingKey,
    verification: DecodingKey,
    mfa_cipher: Aes256Gcm,
    hash_slots: Arc<Semaphore>,
}

impl Crypto {
    pub fn new(signing_key: &[u8], mfa_key: &[u8]) -> Result<Self, Error> {
        if signing_key.len() < 32 {
            return Err(Error::Internal);
        }
        Ok(Self {
            signing: EncodingKey::from_secret(signing_key),
            verification: DecodingKey::from_secret(signing_key),
            mfa_cipher: Aes256Gcm::new_from_slice(mfa_key).map_err(|_| Error::Internal)?,
            hash_slots: Arc::new(Semaphore::new(4)),
        })
    }
}

pub(crate) fn totp(secret: &[u8], step: u64) -> Result<u32, Error> {
    let mut hmac = <Hmac<Sha1> as Mac>::new_from_slice(secret).map_err(|_| Error::Internal)?;
    hmac.update(&step.to_be_bytes());
    let output = hmac.finalize().into_bytes();
    let offset = (output[19] & 15) as usize;
    let word = u32::from_be_bytes(
        output[offset..offset + 4]
            .try_into()
            .map_err(|_| Error::Internal)?,
    );
    Ok((word & 0x7fff_ffff) % 1_000_000)
}

#[async_trait]
impl Security for Crypto {
    async fn verify_password(
        &self,
        hash: String,
        password: Zeroizing<String>,
    ) -> Result<bool, Error> {
        let permit = self
            .hash_slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Unavailable)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let parsed = PasswordHash::new(&hash).map_err(|_| Error::Internal)?;
            if parsed.algorithm.as_str() != "argon2id"
                || parsed.version != Some(19)
                || !matches!(parsed.params.get_decimal("m"), Some(19_456..=65_536))
                || !matches!(parsed.params.get_decimal("t"), Some(2..=6))
                || !matches!(parsed.params.get_decimal("p"), Some(1..=4))
            {
                return Err(Error::Internal);
            }
            match Argon2::default().verify_password(password.as_bytes(), &parsed) {
                Ok(()) => Ok(true),
                Err(argon2::password_hash::Error::Password) => Ok(false),
                Err(_) => Err(Error::Internal),
            }
        })
        .await
        .map_err(|_| Error::Internal)?
    }

    fn verify_totp(
        &self,
        user: Uuid,
        encrypted: &[u8],
        code: &str,
        now: u64,
    ) -> Result<Option<i64>, Error> {
        if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
            return Ok(None);
        }
        let (nonce, ciphertext) = encrypted.split_at_checked(12).ok_or(Error::Internal)?;
        let secret = Zeroizing::new(
            self.mfa_cipher
                .decrypt(
                    Nonce::from_slice(nonce),
                    Payload {
                        msg: ciphertext,
                        aad: user.as_bytes(),
                    },
                )
                .map_err(|_| Error::Internal)?,
        );
        if secret.len() < 20 {
            return Err(Error::Internal);
        }
        let step = now / 30;
        for candidate in (step.saturating_sub(1)..=step + 1).rev() {
            let expected = format!("{:06}", totp(&secret, candidate)?);
            if bool::from(expected.as_bytes().ct_eq(code.as_bytes())) {
                return Ok(Some(candidate as i64));
            }
        }
        Ok(None)
    }

    fn sign(&self, claims: Claims) -> Result<String, Error> {
        encode(&Header::new(Algorithm::HS256), &claims, &self.signing).map_err(|_| Error::Internal)
    }

    fn decode(&self, token: &str, kind: TokenKind) -> Result<Claims, Error> {
        if token.len() > 4096 {
            return Err(Error::Denied);
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        validation.set_issuer(&["omnisight"]);
        validation.set_audience(&["omnisight-rest"]);
        let data =
            decode::<Claims>(token, &self.verification, &validation).map_err(|_| Error::Denied)?;
        if data.claims.kind != kind {
            return Err(Error::Denied);
        }
        Ok(data.claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_totp_requires_correct_user_and_code() {
        let crypto = Crypto::new(&[1; 32], &[2; 32]).unwrap();
        let user = Uuid::from_u128(1);
        let nonce = [3; 12];
        let ciphertext = crypto
            .mfa_cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: b"12345678901234567890",
                    aad: user.as_bytes(),
                },
            )
            .unwrap();
        let secret = [nonce.as_slice(), ciphertext.as_slice()].concat();

        assert_eq!(crypto.verify_totp(user, &secret, "287082", 59), Ok(Some(1)));
        assert_eq!(crypto.verify_totp(user, &secret, "000000", 59), Ok(None));
        assert_eq!(
            crypto.verify_totp(Uuid::from_u128(2), &secret, "287082", 59),
            Err(Error::Internal)
        );
    }

    #[test]
    fn totp_rfc_vector_truncated_to_six_digits() {
        assert_eq!(totp(b"12345678901234567890", 1).unwrap(), 287082);
    }
}
