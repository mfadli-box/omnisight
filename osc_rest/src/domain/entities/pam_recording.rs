use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use super::pam::PamProtocol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordingType {
    Asciicast,
    GuacamoleFrames,
    RfbFrames,
}

impl From<PamProtocol> for RecordingType {
    fn from(protocol: PamProtocol) -> Self {
        match protocol {
            PamProtocol::Ssh => Self::Asciicast,
            PamProtocol::Rdp => Self::GuacamoleFrames,
            PamProtocol::Browser => Self::RfbFrames,
        }
    }
}

impl RecordingType {
    pub fn code(self) -> &'static str {
        match self {
            Self::Asciicast => "asciicast",
            Self::GuacamoleFrames => "guacamole_frames",
            Self::RfbFrames => "rfb_frames",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "asciicast" => Some(Self::Asciicast),
            "guacamole_frames" => Some(Self::GuacamoleFrames),
            "rfb_frames" => Some(Self::RfbFrames),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Asciicast => "cast",
            _ => "ndjson",
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Asciicast => "application/x-asciicast",
            _ => "application/x-ndjson",
        }
    }
}

#[derive(Serialize)]
pub struct PamRecordingDTO {
    pub recording_id: Uuid,
    pub session_id: Uuid,
    pub company_id: Uuid,
    pub file_size_bytes: i64,
    pub duration_sec: i32,
    pub is_complete: bool,
    pub recording_type: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct CommandLogDTO {
    pub command_id: Uuid,
    pub session_id: Uuid,
    pub company_id: Uuid,
    pub command_text: String,
    pub executed_at: DateTime<Utc>,
    pub is_flagged: bool,
}

#[derive(Serialize)]
pub struct AuditSummaryDTO {
    pub total_commands: i64,
    pub flagged_commands: i64,
}

pub struct PlaybackStreamResponse {
    pub metadata: PamRecordingDTO,
    pub content_type: &'static str,
}

#[derive(Serialize)]
pub struct CommandPage {
    pub items: Vec<CommandLogDTO>,
    pub page: u32,
    pub page_size: u32,
    pub summary: AuditSummaryDTO,
}

pub(crate) struct ObservedCommand {
    pub signature: &'static str,
    pub observed_at: DateTime<Utc>,
    pub flagged: bool,
}

#[derive(Default)]
pub(crate) struct CommandObserver {
    line: zeroize::Zeroizing<Vec<u8>>,
    unsupported: bool,
    observed: usize,
    pub entries: Vec<ObservedCommand>,
}

impl CommandObserver {
    pub fn input(&mut self, bytes: &[u8]) {
        use zeroize::Zeroize;
        for &byte in bytes {
            match byte {
                b'\r' | b'\n' => {
                    if !self.unsupported && self.observed < 4096 {
                        if let Some((signature, flagged)) = classify(&self.line) {
                            self.observed += 1;
                            self.entries.push(ObservedCommand {
                                signature,
                                flagged,
                                observed_at: Utc::now(),
                            });
                        }
                    }
                    self.line.zeroize();
                    self.unsupported = false;
                }
                3 => {
                    self.line.zeroize();
                    self.unsupported = false;
                }
                8 | 127 => {
                    if let Some(last) = self.line.last_mut() {
                        last.zeroize();
                        self.line.pop();
                    }
                }
                32..=126 if self.line.len() < 512 && !self.unsupported => self.line.push(byte),
                _ => {
                    self.line.zeroize();
                    self.unsupported = true;
                }
            }
        }
    }
}

fn classify(bytes: &[u8]) -> Option<(&'static str, bool)> {
    let line = std::str::from_utf8(bytes).ok()?;
    let mut words = line.split_ascii_whitespace();
    let name = words.next()?;
    let words: Vec<_> = words.collect();
    let signature = match (name, words.as_slice()) {
        ("rm", ["-rf" | "-fr", "/", ..]) => ("rm -rf /", true),
        ("sudo", ["su", ..]) => ("sudo su", true),
        ("chmod", ["777", ..]) | ("chmod", ["-R", "777", ..]) => ("chmod 777", true),
        ("ls", _) => ("ls", false),
        ("pwd", _) => ("pwd", false),
        ("cd", _) => ("cd", false),
        ("id", _) => ("id", false),
        ("whoami", _) => ("whoami", false),
        _ => return None,
    };
    Some(signature)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pam_recording_records_signatures_without_arguments_or_hidden_input() {
        let mut observer = CommandObserver::default();
        observer.input(b"opaque-input\rsudo ");
        observer.input(b"su\nls private-argument\n\x1b[A\n");
        assert_eq!(observer.entries.len(), 2);
        assert_eq!(observer.entries[0].signature, "sudo su");
        assert!(observer.entries[0].flagged);
        assert_eq!(observer.entries[1].signature, "ls");
    }
}
