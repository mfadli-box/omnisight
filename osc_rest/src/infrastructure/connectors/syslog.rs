use std::{
    collections::{HashMap, VecDeque},
    io,
    net::IpAddr,
    os::unix::fs::MetadataExt,
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::Duration,
};

use regex_lite::Regex;
use serde::Deserialize;
use tokio::{
    fs::{self, File},
    io::{AsyncBufReadExt, AsyncSeekExt, BufReader, SeekFrom},
    time::{sleep, Instant},
};

use crate::{
    application::use_cases::siem::SiemService,
    domain::entities::siem::{Attack, Detection},
};

const MAX_LINE: usize = 16 * 1024;
const WINDOW: Duration = Duration::from_secs(60);
const MAX_BUCKETS: usize = 16_384;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    NginxAccess,
    NginxError,
    Syslog,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSource {
    pub kind: LogKind,
    pub path: PathBuf,
}

static SQLI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bunion\s+(?:all\s+)?select\b|\binformation_schema\b|\b(?:sleep|pg_sleep|benchmark)\s*\(")
        .expect("static SQLi expression")
});
static XSS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<\s*script\b|\bjavascript\s*:|<[^>]{0,256}\bon(?:error|load)\s*=")
        .expect("static XSS expression")
});
static SSH_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:<[0-9]{1,3}>)?(?:[A-Z][a-z]{2}\s+[0-9]{1,2}\s+[0-9:]{8}|[0-9]{4}-\S+|1\s+\S+)\s+\S+\s+sshd(?:\[[0-9]+\]:|\s+[0-9]+\s+-\s+-)\s+Failed (?:password|publickey) for .+ from ([0-9a-fA-F:.]+) port [0-9]+(?: ssh2)?(?:[: ].*)?$",
    ).expect("static SSH expression")
});
static NGINX_LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\d{4}/\d{2}/\d{2} \d{2}:\d{2}:\d{2} \[[a-z]+\] \d+#\d+: \*\d+ limiting requests, excess: [0-9.]+ by zone "[^"]+", client: ([0-9a-fA-F:.]+), server:"#)
        .expect("static Nginx error expression")
});

fn decode_target(target: &str) -> String {
    let mut bytes = target.bytes().peekable();
    let mut decoded = Vec::with_capacity(target.len());
    while let Some(byte) = bytes.next() {
        let hex = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
        if byte == b'%' {
            let mut lookahead = bytes.clone();
            if let (Some(high), Some(low)) = (
                lookahead.next().and_then(hex),
                lookahead.next().and_then(hex),
            ) {
                bytes = lookahead;
                decoded.push(high * 16 + low);
                continue;
            }
        }
        decoded.push(if byte == b'+' { b' ' } else { byte });
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn access(line: &str) -> Option<(IpAddr, &str, u16)> {
    let ip = line.split_whitespace().next()?.parse::<IpAddr>().ok()?;
    let (_, request) = line.split_once("] \"")?;
    let (request, fields) = request.split_once("\" ")?;
    let mut parts = request.split_whitespace();
    parts.next()?;
    let target = parts.next()?;
    let status = fields.split_whitespace().next()?.parse().ok()?;
    Some((ip.to_canonical(), target, status))
}

fn observations(kind: LogKind, line: &str) -> Vec<Detection> {
    match kind {
        LogKind::NginxAccess => {
            let Some((ip, target, status)) = access(line) else {
                return Vec::new();
            };
            let target = decode_target(target);
            let path = target.split(['?', '#']).next().unwrap_or_default();
            let matches = [
                (SQLI.is_match(&target), Attack::SqlInjection),
                (XSS.is_match(&target), Attack::Xss),
                (
                    matches!(
                        path,
                        "/login"
                            | "/api/v1/auth/login"
                            | "/api/v1/login"
                            | "/api/proxy/auth/login"
                            | "/api/login"
                    ) && matches!(status, 401 | 403),
                    Attack::BruteForce,
                ),
                (status == 429, Attack::RateLimitAbuse),
                ((400..600).contains(&status), Attack::HttpErrorBurst),
            ];
            matches
                .into_iter()
                .filter(|(matched, _)| *matched)
                .map(|(_, attack)| Detection {
                    ip,
                    attack,
                    evidence: format!("source=nginx_access status={status}"),
                })
                .collect()
        }
        LogKind::Syslog | LogKind::NginxError => {
            let (regex, attack, evidence) = match kind {
                LogKind::Syslog => (
                    &*SSH_FAILURE,
                    Attack::BruteForce,
                    "source=syslog service=sshd result=failed_auth",
                ),
                _ => (
                    &*NGINX_LIMIT,
                    Attack::RateLimitAbuse,
                    "source=nginx_error result=rate_limited",
                ),
            };
            regex
                .captures(line)
                .and_then(|captures| {
                    let ip = captures
                        .get(1)?
                        .as_str()
                        .parse::<IpAddr>()
                        .ok()?
                        .to_canonical();
                    Some(Detection {
                        ip,
                        attack,
                        evidence: evidence.into(),
                    })
                })
                .into_iter()
                .collect()
        }
    }
}

#[derive(Default)]
struct Detector {
    buckets: HashMap<(IpAddr, Attack), Bucket>,
    last_cleanup: Option<Instant>,
}

#[derive(Default)]
struct Bucket {
    hits: VecDeque<Instant>,
    emitted: Option<Instant>,
}

impl Detector {
    fn observe(&mut self, ip: IpAddr, attack: Attack, now: Instant) -> bool {
        if self.last_cleanup.is_none_or(|last| now - last >= WINDOW) {
            self.buckets.retain(|_, bucket| {
                bucket
                    .hits
                    .back()
                    .or(bucket.emitted.as_ref())
                    .is_some_and(|&time| now - time < WINDOW)
            });
            self.last_cleanup = Some(now);
        }
        if self.buckets.len() >= MAX_BUCKETS && !self.buckets.contains_key(&(ip, attack)) {
            return false;
        }
        let bucket = self.buckets.entry((ip, attack)).or_default();
        if bucket.emitted.is_some_and(|last| now - last < WINDOW) {
            return false;
        }
        while bucket.hits.front().is_some_and(|&hit| now - hit >= WINDOW) {
            bucket.hits.pop_front();
        }
        bucket.hits.push_back(now);
        if bucket.hits.len() < attack.threshold() {
            return false;
        }
        bucket.hits.clear();
        bucket.emitted = Some(now);
        true
    }
}

struct Tail {
    reader: BufReader<File>,
    identity: (u64, u64),
    offset: u64,
    pending: Vec<u8>,
    oversized: bool,
}

impl Tail {
    async fn open(path: &PathBuf, from_end: bool) -> io::Result<Self> {
        let file = File::open(path).await?;
        let metadata = file.metadata().await?;
        if !metadata.is_file() {
            return Err(io::Error::other("SC01 source must be a regular file"));
        }
        let mut reader = BufReader::new(file);
        let offset = if from_end {
            reader.seek(SeekFrom::End(0)).await?
        } else {
            0
        };
        Ok(Self {
            reader,
            identity: (metadata.dev(), metadata.ino()),
            offset,
            pending: Vec::new(),
            oversized: false,
        })
    }

    async fn consume(
        &mut self,
        service: &SiemService,
        kind: LogKind,
        detector: &mut Detector,
    ) -> io::Result<bool> {
        // Bound each pass even when a writer keeps appending without a newline.
        for _ in 0..128 {
            let bytes = self.reader.fill_buf().await?;
            if bytes.is_empty() {
                return Ok(true);
            }
            let newline = bytes.iter().position(|&byte| byte == b'\n');
            let length = newline.unwrap_or(bytes.len());
            if self.pending.len() + length > MAX_LINE {
                self.oversized = true;
            }
            if !self.oversized {
                self.pending.extend_from_slice(&bytes[..length]);
            }
            let consumed = length + usize::from(newline.is_some());
            self.reader.consume(consumed);
            self.offset += consumed as u64;
            if newline.is_some() {
                if !self.oversized {
                    if let Ok(line) = std::str::from_utf8(&self.pending) {
                        for detection in observations(kind, line.trim_end_matches('\r')) {
                            if detector.observe(detection.ip, detection.attack, Instant::now())
                                && service.record(detection).await.is_err()
                            {
                                tracing::warn!("SC01 detection persistence failed");
                            }
                        }
                    }
                }
                self.pending.clear();
                self.oversized = false;
            }
        }
        Ok(false)
    }
}

pub async fn collect(service: Arc<SiemService>, source: LogSource) {
    let mut tail = None;
    let mut initial = true;
    let mut detector = Detector::default();
    let mut reported = false;
    loop {
        let result = async {
            if tail.is_none() {
                let metadata = fs::metadata(&source.path).await?;
                if !metadata.is_file() {
                    return Err(io::Error::other("SC01 source must be a regular file"));
                }
                tail = Some(Tail::open(&source.path, initial).await?);
                initial = false;
            }
            let current = tail.as_mut().expect("tail initialized");
            let at_end = current
                .consume(&service, source.kind, &mut detector)
                .await?;
            if at_end {
                let metadata = fs::metadata(&source.path).await?;
                if metadata.is_file()
                    && (current.identity != (metadata.dev(), metadata.ino())
                        || metadata.len() < current.offset)
                {
                    service.rotated.notify_one();
                    tail = Some(Tail::open(&source.path, false).await?);
                }
            }
            Ok::<_, io::Error>(at_end)
        }
        .await;
        match result {
            Ok(false) => {
                reported = false;
                tokio::task::yield_now().await;
            }
            Ok(true) => {
                reported = false;
                sleep(Duration::from_millis(500)).await;
            }
            Err(_) => {
                if !reported {
                    tracing::warn!("SC01 log source temporarily unavailable");
                    reported = true;
                }
                sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siem_access_classifies_signatures_and_omits_query_and_credentials() {
        let line = r#"192.0.2.10 - - [08/Dec/2026:08:00:00 +0000] "GET /?q=information_schema&secret=private HTTP/1.1" 403 10 "-" "agent""#;
        let findings = observations(LogKind::NginxAccess, line);
        assert_eq!(findings[0].attack, Attack::SqlInjection);
        assert_eq!(findings[0].evidence, "source=nginx_access status=403");
        assert_eq!(findings.len(), 2);
    }

    #[test]
    fn siem_verifies_syslog_app_and_nginx_limit_source() {
        let ssh = "Dec  8 08:00:00 srv sshd[409]: Failed password for user from 2001:db8::10 port 2222 ssh2";
        assert_eq!(
            observations(LogKind::Syslog, ssh)[0].attack,
            Attack::BruteForce
        );
        assert!(observations(LogKind::Syslog, &ssh.replace("sshd[409]", "logger[100]")).is_empty());
        let nginx = r#"2026/12/08 08:00:00 [error] 9#9: *1 limiting requests, excess: 1.000 by zone "login", client: 192.0.2.10, server: service"#;
        assert_eq!(
            observations(LogKind::NginxError, nginx)[0].attack,
            Attack::RateLimitAbuse
        );
    }

    #[test]
    fn siem_threshold_is_per_source_and_expires() {
        let mut detector = Detector::default();
        let ip = "192.0.2.10".parse().unwrap();
        let another = "192.0.2.11".parse().unwrap();
        let now = Instant::now();
        for _ in 0..4 {
            assert!(!detector.observe(ip, Attack::BruteForce, now));
        }
        assert!(!detector.observe(another, Attack::BruteForce, now));
        assert!(detector.observe(ip, Attack::BruteForce, now));
        assert!(!detector.observe(ip, Attack::BruteForce, now));
        assert!(!detector.observe(ip, Attack::BruteForce, now + WINDOW));
    }
}
