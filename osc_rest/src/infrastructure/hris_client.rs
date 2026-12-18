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
    local_http: HashSet<Url>,
    asmx_get: HashSet<Url>,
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

fn is_asmx(url: &Url) -> bool {
    url.path()
        .split('/')
        .any(|segment| segment.to_ascii_lowercase().ends_with(".asmx"))
}

impl HrisClientImpl {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Self {
        let mut local_http = HashSet::new();
        let mut https = HashSet::new();
        let mut asmx_get = HashSet::new();
        for entry in hosts {
            let entry = entry.trim();
            if let Some(endpoint) = entry.strip_prefix("GET ") {
                if let Ok(url) = Url::parse(endpoint) {
                    if url.scheme() == "http"
                        && is_asmx(&url)
                        && url.query().is_none()
                        && url.fragment().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                    {
                        local_http.insert(url.clone());
                        asmx_get.insert(url);
                    }
                }
            } else if let Ok(url) = Url::parse(entry) {
                if url.scheme() == "http" {
                    local_http.insert(url);
                }
            } else {
                https.insert(entry.to_ascii_lowercase());
            }
        }
        Self {
            hosts: https,
            local_http,
            asmx_get,
        }
    }

    fn endpoint(&self, value: &str) -> Result<(Url, String), HrisError> {
        let (_, rest) = value.split_once("://").ok_or(HrisError::UnsafeEndpoint)?;
        let authority = rest.split('/').next().unwrap_or_default();
        if value.len() > 2048
            || authority.is_empty()
            || authority.contains('@')
            || value.contains('\\')
            || value.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(HrisError::UnsafeEndpoint);
        }
        let url = Url::parse(value).map_err(|_| HrisError::UnsafeEndpoint)?;
        let host = url.host_str().ok_or(HrisError::UnsafeEndpoint)?.to_owned();
        if !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
            || host.ends_with('.')
            || host == "localhost"
            || host.ends_with(".localhost")
        {
            return Err(HrisError::UnsafeEndpoint);
        }
        match url.scheme() {
            "https"
                if url.domain().is_some()
                    && url.port().is_none()
                    && host.contains('.')
                    && !host.ends_with(".local")
                    && self.hosts.contains(&host) => {}
            "http" if url.port() != Some(0) && self.local_http.contains(&url) => {
                if url.domain().is_none()
                    && !host
                        .parse::<std::net::Ipv4Addr>()
                        .is_ok_and(|ip| ip.is_private())
                {
                    return Err(HrisError::UnsafeEndpoint);
                }
            }
            _ => return Err(HrisError::UnsafeEndpoint),
        }
        Ok((url, host))
    }

    async fn call(
        &self,
        url: Url,
        host: String,
        credentials: Credentials<'_>,
    ) -> Result<HrisAuthResult, HrisError> {
        let local_http = url.scheme() == "http";
        let port = url
            .port_or_known_default()
            .ok_or(HrisError::UnsafeEndpoint)?;
        let addresses: Vec<_> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|_| HrisError::ServiceUnavailable)?
            .collect();
        validate_addresses(&addresses, local_http)?;

        let client = reqwest::Client::builder()
            .https_only(!local_http)
            .redirect(Policy::none())
            .no_proxy()
            .retry(reqwest::retry::never())
            .connect_timeout(DEADLINE)
            .read_timeout(DEADLINE)
            .timeout(DEADLINE)
            // Koneksi memakai jawaban DNS yang sudah diperiksa tanpa resolusi kedua.
            .resolve_to_addrs(&host, &addresses)
            .build()
            .map_err(|_| HrisError::InvalidResponse)?;

        let asmx = is_asmx(&url);
        let request = if asmx {
            let form = AsmxCredentials {
                username: credentials.username,
                password: credentials.password,
            };
            if self.asmx_get.contains(&url) {
                client
                    .get(url)
                    .header("Cache-Control", "no-store")
                    .query(&form)
            } else {
                client.post(url).form(&form)
            }
        } else {
            client.post(url).json(&credentials)
        };
        let mut response = request
            .send()
            .await
            .map_err(|error| transport_error(error.without_url()))?;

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

fn validate_addresses(addresses: &[SocketAddr], local_http: bool) -> Result<(), HrisError> {
    if addresses.is_empty() {
        return Err(HrisError::ServiceUnavailable);
    }
    if addresses.iter().any(|address| {
        if local_http {
            !matches!(address.ip(), IpAddr::V4(ip) if ip.is_private())
        } else {
            !public_address(address.ip())
        }
    }) {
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
    fn local_http_requires_an_explicit_endpoint_and_private_addresses() {
        let client = HrisClientImpl::new(
            [
                "http://hris.local:8080/Login.asmx/CheckLogin",
                "http://10.0.1.3:80/auth",
                "public.test",
                "http://127.0.0.1",
                "http://169.254.169.254",
                "http://8.8.8.8",
                "http://hris.web/login",
                "http://hris",
                "http://192.168.0.2",
                "http://172.31.0.2",
            ]
            .map(String::from),
        );
        for url in [
            "http://hris.local:8080/Login.asmx/CheckLogin",
            "http://10.0.1.3/auth",
            "http://hris.web/login",
            "http://hris",
            "https://public.test",
            "http://192.168.0.2",
            "http://172.31.0.2",
        ] {
            assert!(client.endpoint_allowed(url), "{url}");
        }
        for url in [
            "http://public.test",
            "http://hris.local",
            "http://hris.local:8080/Login.asmx/Other",
            "http://hris.local:8080/login.asmx/checklogin",
            "http://hris:8080",
            "http://127.0.0.1",
            "http://169.254.169.254",
            "http://8.8.8.8",
            "http://10.0.1.4",
            "http://user:pw@hris",
            "http://hris/?user=name",
            "http://hris/#login",
            "ftp://hris",
            "https://hris.web",
            "http://hris.other",
        ] {
            assert!(!client.endpoint_allowed(url), "{url}");
        }
        let local = "192.168.1.1:80".parse().unwrap();
        assert_eq!(validate_addresses(&[local], true), Ok(()));
        for address in [
            "8.8.8.8:80",
            "[::1]:80",
            "127.0.0.1:80",
            "169.254.169.254:80",
            "172.99.6.2:80",
        ] {
            assert_eq!(
                validate_addresses(&[local, address.parse().unwrap()], true),
                Err(HrisError::UnsafeEndpoint)
            );
        }
    }

    #[test]
    fn get_is_limited_to_the_exact_asmx_method() {
        let client = HrisClientImpl::new(
            [
                "GET http://hris.local/Login.asmx/CheckLogin",
                "GET http://hris.local/other",
                "GET http://hris.local/Login.asmx/CheckLogin?bad=1",
            ]
            .map(String::from),
        );
        assert_eq!(client.asmx_get.len(), 1);
        assert!(client.endpoint_allowed("http://hris.local/Login.asmx/CheckLogin"));
        assert!(!client.endpoint_allowed("http://hris.local/Login.asmx/Other"));
        assert!(!client.endpoint_allowed("http://hris.local/other"));
        assert!(!client.endpoint_allowed("http://hris.local/Login.asmx/CheckLogin?bad=1"));
    }

    #[test]
    fn rejects_mixed_dns_answers() {
        let public = "8.8.8.8:443".parse().unwrap();
        let private = "172.16.0.1:443".parse().unwrap();
        assert_eq!(validate_addresses(&[public], false), Ok(()));
        assert_eq!(
            validate_addresses(&[public, private], false),
            Err(HrisError::UnsafeEndpoint)
        );
        assert_eq!(
            validate_addresses(&[], false),
            Err(HrisError::ServiceUnavailable)
        );
    }
}
