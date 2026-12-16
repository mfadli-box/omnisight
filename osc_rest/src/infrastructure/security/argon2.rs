use std::sync::Arc;

use ::argon2::{
    password_hash::{self, SaltString},
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

use crate::domain::Error;

pub struct PasswordRecovery {
    slots: Arc<Semaphore>,
}

impl PasswordRecovery {
    pub(super) fn new() -> Self {
        Self {
            slots: Arc::new(Semaphore::new(4)),
        }
    }

    pub(super) async fn hash(&self, password: Zeroizing<String>) -> Result<String, Error> {
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Unavailable)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            hash_password(password.as_bytes())
        })
        .await
        .map_err(|_| Error::Internal)?
    }

    pub async fn verify(&self, hash: String, password: Zeroizing<String>) -> Result<bool, Error> {
        let permit = self
            .slots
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
                Err(password_hash::Error::Password) => Ok(false),
                Err(_) => Err(Error::Internal),
            }
        })
        .await
        .map_err(|_| Error::Internal)?
    }
}

/// Creates a salted recovery hash for account provisioning.
pub fn hash_password(password: &[u8]) -> Result<String, Error> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Internal)?;
    let salt = SaltString::encode_b64(&bytes).map_err(|_| Error::Internal)?;
    Argon2::default()
        .hash_password(password, &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| Error::Internal)
}
