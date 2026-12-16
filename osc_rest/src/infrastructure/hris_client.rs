use std::{
    collections::HashSet,
    error::Error as _,
    io,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use async_trait::async_trait;
use reqwest::{redirect::Policy, StatusCode, Url};
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;

use crate::domain::traits::hris_repository::{HrisAuthResult, HrisClient, HrisError};

const DEADLINE: Duration = Duration::from_secs(5);
const BODY_LIMIT: usize = 16 * 1024;

pub struct HrisClientImpl {
    hosts: HashSet<String>,
}

#[derive(Serialize)]
struct Credentials<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Serialize)]
struct AsmxCredentials<'a> {
    #[serde(rename = "uLogin")]
    username: &'a str,
    #[serde(rename = "uPaswd")]
    password: &'a str,
}

impl HrisClientImpl {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Self {
        Self {
            hosts: hosts.into_iter().collect(),
        }
    }

    fn endpoint(&self, value: &str) -> Result<(Url, String), HrisError> {
        if value.len() > 2048 {
            return Err(HrisError::UnsafeEndpoint);
        }
        let url = Url::parse(value).map_err(|_| HrisError::UnsafeEndpoint)?;
        let host = url.domain().ok_or(HrisError::UnsafeEndpoint)?.to_owned();
        if url.scheme() != "https"
            || url.port_or_known_default() != Some(443)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
            || !host.contains('.')
            || host.ends_with('.')
            || host.ends_with(".localhost")
            || host.ends_with(".local")
            || !self.hosts.contains(&host)
        {
            return Err(HrisError::UnsafeEndpoint);
        }
        Ok((url, host))
    }

    async fn call(
        &self,
        url: Url,
        host: String,
        credentials: Credentials<'_>,
    ) -> Result<HrisAuthResult, HrisError> {
        let addresses: Vec<_> = tokio::net::lookup_host((host.as_str(), 443))
            .await
            .map_err(|_| HrisError::ServiceUnavailable)?
            .collect();
        validate_addresses(&addresses)?;

        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .no_proxy()
            .retry(reqwest::retry::never())
            .connect_timeout(DEADLINE)
            .read_timeout(DEADLINE)
            .timeout(DEADLINE)
            // Koneksi memakai jawaban DNS yang sudah diperiksa, dengan TLS pada hostname.
            .resolve_to_addrs(&host, &addresses)
            .build()
            .map_err(|_| HrisError::InvalidResponse)?;

        let asmx = url
            .path()
            .split('/')
            .any(|segment| segment.to_ascii_lowercase().ends_with(".asmx"));
        let request = client.post(url);
        let request = if asmx {
            request.form(&AsmxCredentials {
                username: credentials.username,
                password: credentials.password,
            })
        } else {
            request.json(&credentials)
        };
        let mut response = request.send().await.map_err(transport_error)?;

        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                return Ok(HrisAuthResult::Rejected)
            }
            status if status.is_server_error() => return Err(HrisError::ServiceUnavailable),
            _ => return Err(HrisError::InvalidResponse),
        }

        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            if chunk.len() > BODY_LIMIT - body.len() {
                return Err(HrisError::InvalidResponse);
            }
            body.extend_from_slice(&chunk);
        }
        parse_response(&body, asmx)
    }
}

#[async_trait]
impl HrisClient for HrisClientImpl {
    fn endpoint_allowed(&self, url: &str) -> bool {
        self.endpoint(url).is_ok()
    }

    async fn verify_credentials(
        &self,
        hris_url: &str,
        username: &str,
        password: &str,
    ) -> Result<HrisAuthResult, HrisError> {
        let (url, host) = self.endpoint(hris_url)?;
        tokio::time::timeout(
            DEADLINE,
            self.call(url, host, Credentials { username, password }),
        )
        .await
        .map_err(|_| HrisError::ServiceUnavailable)?
    }
}

fn transport_error(error: reqwest::Error) -> HrisError {
    if error.is_timeout() {
        return HrisError::ServiceUnavailable;
    }

    let mut cause = error.source();
    let mut network_failure = error.is_connect();
    while let Some(source) = cause {
        if source.is::<rustls::Error>() {
            return HrisError::UnsafeEndpoint;
        }
        if let Some(io_error) = source.downcast_ref::<io::Error>() {
            if io_error.kind() == io::ErrorKind::InvalidData
                || io_error
                    .get_ref()
                    .is_some_and(|inner| inner.is::<rustls::Error>())
            {
                return HrisError::UnsafeEndpoint;
            }
            network_failure |= matches!(
                io_error.kind(),
                io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::ConnectionRefused
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::UnexpectedEof
            );
        }
        cause = source.source();
    }

    if network_failure {
        HrisError::ServiceUnavailable
    } else {
        HrisError::InvalidResponse
    }
}

fn validate_addresses(addresses: &[SocketAddr]) -> Result<(), HrisError> {
    if addresses.is_empty() {
        return Err(HrisError::ServiceUnavailable);
    }
    if addresses
        .iter()
        .any(|address| !public_address(address.ip()))
    {
        return Err(HrisError::UnsafeEndpoint);
    }
    Ok(())
}

pub(super) fn public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (172, 99, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!((a, b), (0x2001, 0..=0x01ff | 0x0db8) | (0x2002 | 0x3fff, _))
        }
    }
}

/// Reads a bounded ASMX or legacy authentication response without DTD processing.
pub fn parse_hris_response(body: &[u8]) -> Result<HrisAuthResult, HrisError> {
    parse_response(body, false)
}

fn parse_response(body: &[u8], asmx_only: bool) -> Result<HrisAuthResult, HrisError> {
    if body.len() > BODY_LIMIT {
        return Err(HrisError::InvalidResponse);
    }
    let xml = std::str::from_utf8(body).map_err(|_| HrisError::InvalidResponse)?;
    // Parser dapat menerima deklarasi DTD kosong. Kontrak HRIS menolak semua DOCTYPE.
    if xml.contains("<!DOCTYPE") {
        return Err(HrisError::InvalidResponse);
    }
    let document = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 32,
            entity_resolver: None,
        },
    )
    .map_err(|_| HrisError::InvalidResponse)?;
    let root = document.root_element();

    if root.tag_name().name() == "string" && root.attributes().len() == 0 {
        return match leaf_text(root)?.split_once("|---|") {
            Some(("0", "NONE")) => Ok(HrisAuthResult::Rejected),
            Some(("1", info)) if !info.trim().is_empty() && info.trim() != "NONE" => {
                Ok(HrisAuthResult::Accepted { employee_id: None })
            }
            _ => Err(HrisError::InvalidResponse),
        };
    }
    if asmx_only || !plain_element(root) {
        return Err(HrisError::InvalidResponse);
    }

    match root.tag_name().name() {
        "auth" => match leaf_text(root)? {
            "allow" => Ok(HrisAuthResult::Accepted { employee_id: None }),
            "deny" => Ok(HrisAuthResult::Rejected),
            _ => Err(HrisError::InvalidResponse),
        },
        "auth_response" => parse_auth_response(root),
        _ => Err(HrisError::InvalidResponse),
    }
}

fn plain_element(node: Node<'_, '_>) -> bool {
    node.is_element() && node.tag_name().namespace().is_none() && node.attributes().len() == 0
}

fn leaf_text<'doc, 'input>(node: Node<'doc, 'input>) -> Result<&'doc str, HrisError> {
    let mut children = node.children();
    let text = children
        .next()
        .filter(Node::is_text)
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or(HrisError::InvalidResponse)?;

    if children.next().is_some() {
        return Err(HrisError::InvalidResponse);
    }
    Ok(text)
}

fn parse_auth_response(root: Node<'_, '_>) -> Result<HrisAuthResult, HrisError> {
    let mut status = None;
    let mut employee_id = None;
    for child in root.children() {
        if child.is_text() && child.text().is_some_and(|text| text.trim().is_empty()) {
            continue;
        }
        if !plain_element(child) {
            return Err(HrisError::InvalidResponse);
        }
        match child.tag_name().name() {
            "status" if status.is_none() => status = Some(leaf_text(child)?),
            "employee_id" if employee_id.is_none() => employee_id = Some(leaf_text(child)?),
            _ => return Err(HrisError::InvalidResponse),
        }
    }

    match (status, employee_id) {
        (Some("success"), Some(id)) if id.len() <= 256 && !id.chars().any(char::is_control) => {
            Ok(HrisAuthResult::Accepted {
                employee_id: Some(id.to_owned()),
            })
        }
        (Some("failure" | "denied"), _) => Ok(HrisAuthResult::Rejected),
        _ => Err(HrisError::InvalidResponse),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asmx_uses_only_the_asmx_response_contract() {
        assert_eq!(
            parse_response(b"<auth>allow</auth>", true),
            Err(HrisError::InvalidResponse)
        );
        assert_eq!(
            parse_response(b"<string>0|---|NONE</string>", true),
            Ok(HrisAuthResult::Rejected)
        );
    }

    #[test]
    fn rejects_mixed_dns_answers() {
        let public = "8.8.8.8:443".parse().unwrap();
        let private = "172.16.0.1:443".parse().unwrap();
        assert_eq!(validate_addresses(&[public]), Ok(()));
        assert_eq!(
            validate_addresses(&[public, private]),
            Err(HrisError::UnsafeEndpoint)
        );
        assert_eq!(validate_addresses(&[]), Err(HrisError::ServiceUnavailable));
    }
}
