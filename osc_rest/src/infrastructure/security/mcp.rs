use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use ring::rand::{SecureRandom, SystemRandom};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{application::use_cases::mcp::ConnectorSecrets, domain::entities::mcp::McpError};

pub struct McpCipher(Option<Aes256Gcm>);

impl McpCipher {
    pub fn new(key: Option<&[u8]>) -> Result<Self, McpError> {
        let cipher = key
            .map(Aes256Gcm::new_from_slice)
            .transpose()
            .map_err(|_| McpError::Internal)?;
        Ok(Self(cipher))
    }
}

fn context(company: Uuid, tool: Uuid) -> [u8; 32] {
    let mut aad = [0; 32];
    aad[..16].copy_from_slice(company.as_bytes());
    aad[16..].copy_from_slice(tool.as_bytes());
    aad
}

impl ConnectorSecrets for McpCipher {
    fn seal(&self, company: Uuid, tool: Uuid, key: &[u8]) -> Result<Vec<u8>, McpError> {
        let cipher = self.0.as_ref().ok_or(McpError::Unavailable)?;
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| McpError::Internal)?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: key,
                    aad: &context(company, tool),
                },
            )
            .map_err(|_| McpError::Internal)?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    fn open(
        &self,
        company: Uuid,
        tool: Uuid,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, McpError> {
        let cipher = self.0.as_ref().ok_or(McpError::Unavailable)?;
        let (nonce, ciphertext) = sealed.split_at_checked(12).ok_or(McpError::Internal)?;
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &context(company, tool),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| McpError::Internal)
    }
}
