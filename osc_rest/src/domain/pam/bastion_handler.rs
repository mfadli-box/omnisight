//! Setiap frame disegel dengan identitas sesi, urutan, dan arah sebagai AAD.
use super::vault::VaultKey;
use base64::{engine::general_purpose::STANDARD, Engine};
use uuid::Uuid;

pub(crate) struct Recording {
    pub prefix: String,
    sequence: u64,
}

impl Recording {
    pub fn new(company: Uuid, session: Uuid) -> Self {
        Self {
            prefix: format!("pam/{company}/{session}"),
            sequence: 0,
        }
    }

    pub fn frame(
        &mut self,
        key: &VaultKey,
        direction: &str,
        bytes: &[u8],
    ) -> Result<(String, String), &'static str> {
        let path = format!("{}/{:012}-{direction}", self.prefix, self.sequence);
        let envelope = key.seal(&STANDARD.encode(bytes), &path)?;
        self.sequence += 1;
        Ok((path, envelope))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::{SecureRandom, SystemRandom};

    #[test]
    fn replay_authenticates_frame_order_and_direction_without_losing_bytes() {
        let mut raw = [0; 32];
        SystemRandom::new().fill(&mut raw).unwrap();
        let key = VaultKey::from_base64(&STANDARD.encode(raw)).unwrap();
        let mut recording = Recording::new(Uuid::new_v4(), Uuid::new_v4());
        let (first, envelope) = recording.frame(&key, "in", &[0, 255, 27]).unwrap();
        let (second, _) = recording.frame(&key, "out", &[]).unwrap();
        assert!(first.ends_with("/000000000000-in"));
        assert!(second.ends_with("/000000000001-out"));
        assert_eq!(
            STANDARD
                .decode(key.open(&envelope, &first).unwrap())
                .unwrap(),
            [0, 255, 27]
        );
        assert!(key.open(&envelope, &second).is_err());
    }
}
