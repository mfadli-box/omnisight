use std::{
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::domain::entities::pam_recording::RecordingType;

const MAX_CLEAR_BYTES: u64 = 128 * 1024 * 1024;
// JSON may expand each terminal byte into an escape sequence.
const MAX_CHUNK: usize = 6 * (64 * 1024 + 3) + 512;
const CHUNK_OVERHEAD: u64 = 4 + 12 + 16;

#[derive(Clone)]
pub(crate) struct RecordingStore {
    root: PathBuf,
    key: Arc<Aes256Gcm>,
}

#[derive(Clone, Copy)]
pub(crate) struct ObjectIdentity {
    pub company: Uuid,
    pub session: Uuid,
    pub recording: Uuid,
}

impl ObjectIdentity {
    pub fn file_name(self) -> String {
        format!("{}.pam", self.recording)
    }

    fn aad(self, seq: u64) -> [u8; 64] {
        let mut aad = [0; 64];
        aad[..8].copy_from_slice(b"PAMREC01");
        aad[8..24].copy_from_slice(self.company.as_bytes());
        aad[24..40].copy_from_slice(self.session.as_bytes());
        aad[40..56].copy_from_slice(self.recording.as_bytes());
        aad[56..].copy_from_slice(&seq.to_be_bytes());
        aad
    }
}

pub(crate) struct Published {
    pub identity: ObjectIdentity,
    pub duration_sec: i32,
    pub plaintext_bytes: i64,
    pub encrypted_bytes: i64,
    pub format: RecordingType,
    pub complete: bool,
}

pub(crate) struct Capture {
    store: RecordingStore,
    identity: ObjectIdentity,
    temp: PathBuf,
    file: File,
    ordinal: u64,
    plaintext: u64,
    encrypted: u64,
    format: RecordingType,
    start: Instant,
    utf8_tail: Zeroizing<Vec<u8>>,
    failed: bool,
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
    }
}

impl RecordingStore {
    pub fn new(root: &Path, key_file: &Path) -> io::Result<Self> {
        if !root.is_absolute() || !key_file.is_absolute() {
            return Err(io::Error::other("PM01 recording paths must be absolute"));
        }
        let root = root.canonicalize()?;
        let metadata = root.metadata()?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other("PM01 recording directory must be private"));
        }
        let key = Zeroizing::new(std::fs::read(key_file)?);
        let key = Aes256Gcm::new_from_slice(&key)
            .map_err(|_| io::Error::other("invalid PM01 recording key"))?;
        Ok(Self {
            root,
            key: Arc::new(key),
        })
    }

    pub async fn begin(
        &self,
        company: Uuid,
        session: Uuid,
        format: RecordingType,
    ) -> io::Result<Capture> {
        let identity = ObjectIdentity {
            company,
            session,
            recording: Uuid::new_v4(),
        };
        let temp = self.root.join(format!(".{}.partial", identity.recording));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)
            .await?;
        let mut capture = Capture {
            store: self.clone(),
            identity,
            temp,
            file,
            ordinal: 0,
            plaintext: 0,
            encrypted: 0,
            format,
            start: Instant::now(),
            utf8_tail: Zeroizing::new(Vec::new()),
            failed: false,
        };
        let header = if format == RecordingType::Asciicast {
            serde_json::json!({"version":2,"width":100,"height":30})
        } else {
            serde_json::json!({"version":1,"type":format.code(),"encoding":"base64","time_unit":"seconds"})
        };
        capture.append_json(header).await?;
        Ok(capture)
    }

    pub async fn open_verified(
        &self,
        identity: ObjectIdentity,
        plaintext: i64,
        encrypted: i64,
    ) -> io::Result<Playback> {
        if plaintext <= 0 || plaintext as u64 > MAX_CLEAR_BYTES || encrypted <= plaintext {
            return Err(integrity_error());
        }
        let path = self.root.join(identity.file_name());
        if !tokio::fs::symlink_metadata(&path)
            .await?
            .file_type()
            .is_file()
        {
            return Err(integrity_error());
        }
        let file = File::open(path).await?;
        if file.metadata().await?.len() != encrypted as u64 {
            return Err(integrity_error());
        }
        let mut playback = Playback {
            file,
            identity,
            key: self.key.clone(),
            ordinal: 0,
            plaintext_remaining: plaintext as u64,
            encrypted_remaining: encrypted as u64,
        };
        while let Some(bytes) = playback.next().await? {
            drop(Zeroizing::new(bytes));
        }
        playback.file.seek(io::SeekFrom::Start(0)).await?;
        playback.ordinal = 0;
        playback.plaintext_remaining = plaintext as u64;
        playback.encrypted_remaining = encrypted as u64;
        Ok(playback)
    }
}

impl Capture {
    pub async fn frame(&mut self, kind: u8, data: &[u8]) -> io::Result<()> {
        let elapsed = self.start.elapsed().as_secs_f64();
        let value = if self.format == RecordingType::Asciicast {
            self.utf8_tail.extend_from_slice(data);
            let prefix = match std::str::from_utf8(&self.utf8_tail) {
                Err(error) if error.error_len().is_none() => error.valid_up_to(),
                _ => self.utf8_tail.len(),
            };
            if prefix == 0 {
                return Ok(());
            }
            let value = serde_json::json!([
                elapsed,
                "o",
                String::from_utf8_lossy(&self.utf8_tail[..prefix])
            ]);
            let next = self.utf8_tail[prefix..].to_vec();
            self.utf8_tail = Zeroizing::new(next);
            value
        } else {
            serde_json::json!([elapsed, kind, STANDARD.encode(data)])
        };
        let result = self.append_json(value).await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    async fn append_json(&mut self, value: serde_json::Value) -> io::Result<()> {
        let mut clear = Zeroizing::new(serde_json::to_vec(&value)?);
        clear.push(b'\n');
        if clear.len() > MAX_CHUNK || self.plaintext + clear.len() as u64 > MAX_CLEAR_BYTES {
            return Err(io::Error::other("PM01 recording limit reached"));
        }
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| integrity_error())?;
        let cipher = self
            .store
            .key
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &clear,
                    aad: &self.identity.aad(self.ordinal),
                },
            )
            .map_err(|_| integrity_error())?;
        self.file.write_u32(cipher.len() as u32).await?;
        self.file.write_all(&nonce).await?;
        self.file.write_all(&cipher).await?;
        self.ordinal += 1;
        self.plaintext += clear.len() as u64;
        self.encrypted += CHUNK_OVERHEAD + clear.len() as u64;
        Ok(())
    }

    pub async fn publish(self, clean_end: bool) -> io::Result<Published> {
        // A cancelled frame write may have reached disk without being committed to the counters.
        let complete = clean_end
            && !self.failed
            && self.file.metadata().await?.len() == self.encrypted
            && self.utf8_tail.is_empty();
        self.file.set_len(self.encrypted).await?;
        self.file
            .set_permissions(std::fs::Permissions::from_mode(0o400))
            .await?;
        self.file.sync_all().await?;
        tokio::fs::hard_link(&self.temp, self.store.root.join(self.identity.file_name())).await?;
        File::open(&self.store.root).await?.sync_all().await?;
        Ok(Published {
            identity: self.identity,
            plaintext_bytes: self.plaintext as i64,
            encrypted_bytes: self.encrypted as i64,
            duration_sec: self.start.elapsed().as_secs().min(i32::MAX as u64) as i32,
            format: self.format,
            complete,
        })
    }
}

pub(crate) struct Playback {
    file: File,
    identity: ObjectIdentity,
    key: Arc<Aes256Gcm>,
    ordinal: u64,
    plaintext_remaining: u64,
    encrypted_remaining: u64,
}

impl Playback {
    pub async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        if self.plaintext_remaining == 0 {
            if self.encrypted_remaining != 0 {
                return Err(integrity_error());
            }
            return Ok(None);
        }
        let length = self.file.read_u32().await? as usize;
        if !(17..=MAX_CHUNK + 16).contains(&length) {
            return Err(integrity_error());
        }
        let clear_length = (length - 16) as u64;
        let encoded_length = clear_length + CHUNK_OVERHEAD;
        if clear_length > self.plaintext_remaining || encoded_length > self.encrypted_remaining {
            return Err(integrity_error());
        }
        let mut nonce = [0; 12];
        self.file.read_exact(&mut nonce).await?;
        let mut cipher = vec![0; length];
        self.file.read_exact(&mut cipher).await?;
        let bytes = self
            .key
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &cipher,
                    aad: &self.identity.aad(self.ordinal),
                },
            )
            .map_err(|_| integrity_error())?;
        self.ordinal += 1;
        self.plaintext_remaining -= clear_length;
        self.encrypted_remaining -= encoded_length;
        Ok(Some(bytes))
    }
}

fn integrity_error() -> io::Error {
    io::Error::other("PM01 recording integrity check failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;
    #[tokio::test]
    async fn pam_recording_visual_frames_preserve_payload_and_tampering_is_detected() {
        let root = std::env::temp_dir().join(format!("pam-capture-{}", Uuid::new_v4()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let key = root.join("key");
        std::fs::write(&key, [12; 32]).unwrap();
        let store = RecordingStore::new(&root, &key).unwrap();
        let mut recording = store
            .begin(Uuid::new_v4(), Uuid::new_v4(), RecordingType::RfbFrames)
            .await
            .unwrap();
        recording.frame(2, &[255, 0, 42]).await.unwrap();
        let record = recording.publish(true).await.unwrap();
        let mut playback = store
            .open_verified(
                record.identity,
                record.plaintext_bytes,
                record.encrypted_bytes,
            )
            .await
            .unwrap();
        let _ = playback.next().await.unwrap().unwrap();
        let frame: serde_json::Value =
            serde_json::from_slice(&playback.next().await.unwrap().unwrap()).unwrap();
        assert_eq!(
            STANDARD.decode(frame[2].as_str().unwrap()).unwrap(),
            [255, 0, 42]
        );
        let path = root.join(record.identity.file_name());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, bytes).unwrap();
        assert!(store
            .open_verified(
                record.identity,
                record.plaintext_bytes,
                record.encrypted_bytes
            )
            .await
            .is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
