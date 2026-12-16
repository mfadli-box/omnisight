pub mod argon2;
pub mod hmac;
pub mod jwt;
pub mod mcp;

use ::hmac::{Hmac, Mac};
use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use async_trait::async_trait;
use sha1::Sha1;
use subtle::ConstantTimeEq;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    application::{Claims, Security, TokenKind},
    domain::Error,
};

pub struct Crypto {
    jwt: jwt::Jwt,
    mfa_cipher: Aes256Gcm,
    passwords: argon2::PasswordRecovery,
}

impl Crypto {
    pub fn new(signing_key: &[u8], mfa_key: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            jwt: jwt::Jwt::new(signing_key)?,
            mfa_cipher: Aes256Gcm::new_from_slice(mfa_key).map_err(|_| Error::Internal)?,
            passwords: argon2::PasswordRecovery::new(),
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
    async fn hash_password(&self, password: Zeroizing<String>) -> Result<String, Error> {
        self.passwords.hash(password).await
    }

    async fn verify_password(
        &self,
        hash: String,
        password: Zeroizing<String>,
    ) -> Result<bool, Error> {
        self.passwords.verify(hash, password).await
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
        self.jwt.sign(claims)
    }

    fn decode(&self, token: &str, kind: TokenKind) -> Result<Claims, Error> {
        self.jwt.decode(token, kind)
    }
}

#[async_trait]
impl crate::application::rbac::RecoveryHasher for Crypto {
    async fn hash_recovery(
        &self,
        password: Zeroizing<String>,
    ) -> Result<String, crate::domain::entities::rbac::RbacError> {
        use crate::domain::entities::rbac::RbacError;
        self.passwords
            .hash(password)
            .await
            .map_err(|error| match error {
                Error::Unavailable => RbacError::Unavailable,
                _ => RbacError::Internal,
            })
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
