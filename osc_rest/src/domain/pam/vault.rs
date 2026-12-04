use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    rand::{SecureRandom, SystemRandom},
};

pub struct VaultKey(LessSafeKey);

impl VaultKey {
    pub fn from_base64(value: &str) -> Result<Self, &'static str> {
        let bytes = STANDARD
            .decode(value)
            .map_err(|_| "invalid PAM key encoding")?;
        let key = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| "PAM key requires 32 bytes")?;
        Ok(Self(LessSafeKey::new(key)))
    }

    pub(crate) fn open(&self, envelope: &str, scope: &str) -> Result<Vec<u8>, &'static str> {
        let encoded = envelope.strip_prefix("v1:").ok_or("invalid envelope")?;
        let mut bytes = STANDARD.decode(encoded).map_err(|_| "invalid envelope")?;
        let (nonce, ciphertext) = bytes.split_at_mut_checked(12).ok_or("invalid envelope")?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| "invalid nonce")?;
        let plaintext = self
            .0
            .open_in_place(nonce, Aad::from(scope), ciphertext)
            .map_err(|_| "invalid envelope")?;
        Ok(plaintext.to_vec())
    }

    pub fn seal(&self, secret: &str, scope: &str) -> Result<String, &'static str> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| "nonce generation failed")?;
        let mut ciphertext = secret.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(scope),
                &mut ciphertext,
            )
            .map_err(|_| "PAM encryption failed")?;
        Ok(format!(
            "v1:{}",
            STANDARD.encode([nonce.as_slice(), &ciphertext].concat())
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_with_random_nonce_and_authenticated_scope() {
        let mut material = [0u8; 32];
        SystemRandom::new().fill(&mut material).unwrap();
        let key = VaultKey::from_base64(&STANDARD.encode(material)).unwrap();
        let secret = "fixture-only";
        let scope = "company/record/password";
        let envelope = key.seal(secret, scope).unwrap();
        assert_ne!(envelope, key.seal(secret, scope).unwrap());
        let bytes = STANDARD
            .decode(envelope.strip_prefix("v1:").unwrap())
            .unwrap();
        let (nonce, ciphertext) = bytes.split_at(12);
        let open = |context, data: &mut Vec<u8>| {
            key.0
                .open_in_place(
                    Nonce::assume_unique_for_key(nonce.try_into().unwrap()),
                    Aad::from(context),
                    data,
                )
                .map(|plaintext| plaintext.to_vec())
        };
        assert_eq!(
            open(scope, &mut ciphertext.to_vec()).unwrap(),
            secret.as_bytes()
        );
        assert!(open("other/record/password", &mut ciphertext.to_vec()).is_err());
        let mut tampered = ciphertext.to_vec();
        tampered[0] ^= 1;
        assert!(open(scope, &mut tampered).is_err());
    }
}
