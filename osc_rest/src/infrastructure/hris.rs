use std::{collections::HashSet, net::IpAddr, time::Duration};

use async_trait::async_trait;
use reqwest::{redirect::Policy, Url};
use roxmltree::{Document, NodeType, ParsingOptions};
use serde::Serialize;

use crate::domain::{HrisClient, HrisResult};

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

impl HrisClientImpl {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Self {
        Self {
            hosts: hosts.into_iter().collect(),
        }
    }

    fn endpoint(&self, value: &str) -> Option<(Url, String)> {
        let url = Url::parse(value).ok()?;
        let host = url.domain()?.to_owned();
        if url.scheme() != "https"
            || url.port_or_known_default() != Some(443)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
            || !self.hosts.contains(&host)
        {
            return None;
        }
        Some((url, host))
    }

    async fn call(&self, url: Url, host: String, credentials: Credentials<'_>) -> HrisResult {
        let addresses: Vec<_> = match tokio::net::lookup_host((host.as_str(), 443)).await {
            Ok(addresses) => addresses.collect(),
            Err(_) => return HrisResult::Unavailable,
        };
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|address| !public_address(address.ip()))
        {
            return HrisResult::Unsafe;
        }
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .no_proxy()
            .timeout(DEADLINE)
            .resolve_to_addrs(&host, &addresses)
            .build();
        let Ok(client) = client else {
            return HrisResult::InvalidResponse;
        };
        let mut response = match client.post(url).json(&credentials).send().await {
            Ok(response) => response,
            Err(error) if error.is_timeout() => return HrisResult::Unavailable,
            Err(_) => return HrisResult::InvalidResponse,
        };
        match response.status().as_u16() {
            200 => {}
            401 | 403 => return HrisResult::Rejected,
            500 | 502 | 503 | 504 => return HrisResult::Unavailable,
            _ => return HrisResult::InvalidResponse,
        }
        let mut body = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if chunk.len() <= BODY_LIMIT - body.len() => {
                    body.extend_from_slice(&chunk)
                }
                Ok(None) => break,
                Err(error) if error.is_timeout() => return HrisResult::Unavailable,
                _ => return HrisResult::InvalidResponse,
            }
        }
        parse_response(&body)
    }
}

#[async_trait]
impl HrisClient for HrisClientImpl {
    async fn authenticate(&self, url: &str, username: &str, password: &str) -> HrisResult {
        let Some((url, host)) = self.endpoint(url) else {
            return HrisResult::Unsafe;
        };
        tokio::time::timeout(
            DEADLINE,
            self.call(url, host, Credentials { username, password }),
        )
        .await
        .unwrap_or(HrisResult::Unavailable)
    }
}

fn public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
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

fn parse_response(body: &[u8]) -> HrisResult {
    let parsed = std::str::from_utf8(body).ok().and_then(|xml| {
        Document::parse_with_options(
            xml,
            ParsingOptions {
                allow_dtd: false,
                nodes_limit: 16,
                ..ParsingOptions::default()
            },
        )
        .ok()
    });
    let Some(document) = parsed else {
        return HrisResult::InvalidResponse;
    };
    let root = document.root_element();
    if root.tag_name().namespace().is_some()
        || !root.has_tag_name("auth")
        || root.attributes().len() != 0
        || root
            .children()
            .any(|node| node.node_type() != NodeType::Text)
    {
        return HrisResult::InvalidResponse;
    }
    match root.text().map(str::trim) {
        Some("allow") => HrisResult::Accepted,
        Some("deny") => HrisResult::Rejected,
        _ => HrisResult::InvalidResponse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_requires_exact_host_and_public_addresses() {
        let gateway = HrisClientImpl::new(["hris.example".into()]);
        assert!(gateway.endpoint("https://hris.example/login").is_some());
        assert!(gateway.endpoint("http://hris.example/login").is_none());
        assert!(gateway
            .endpoint("https://hris.example.other/login")
            .is_none());
        assert!(gateway
            .endpoint("https://hris.example:8443/login")
            .is_none());
        assert!(gateway.endpoint("https://127.0.0.1/login").is_none());
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
        ] {
            assert!(!public_address(address.parse().unwrap()), "{address}");
        }
        assert!(public_address("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn parser_rejects_doctype_and_unknown_shapes() {
        assert!(matches!(
            parse_response(b"<auth>allow</auth>"),
            HrisResult::Accepted
        ));
        assert!(matches!(
            parse_response(b"<auth>deny</auth>"),
            HrisResult::Rejected
        ));
        for body in [
            b"<!DOCTYPE auth><auth>allow</auth>".as_slice(),
            b"<auth><other>allow</other></auth>",
            b"<auth xmlns='urn:other'>allow</auth>",
        ] {
            assert!(matches!(parse_response(body), HrisResult::InvalidResponse));
        }
    }
}
