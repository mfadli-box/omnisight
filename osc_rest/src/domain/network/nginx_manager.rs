use std::{collections::HashSet, io, net::IpAddr, path::Path};

pub const WEBROOT: &str = "/var/lib/omnisight/acme";

pub fn allowed_upstreams() -> HashSet<String> {
    std::env::var("NP01_ALLOWED_UPSTREAMS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(String::from)
        .collect()
}

pub struct Vhost<'a> {
    pub domain: &'a str,
    pub scheme: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub redirect: bool,
    pub hsts: bool,
    pub websocket: bool,
    pub block_exploits: bool,
}

fn hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

impl Vhost<'_> {
    pub fn render(&self, allowed: &HashSet<String>, live: &Path) -> io::Result<String> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid vhost or unapproved upstream",
            )
        };
        let domain = self.domain;
        let scheme = self.scheme;
        if !hostname(domain)
            || !domain.contains('.')
            || domain.parse::<IpAddr>().is_ok()
            || !matches!(scheme, "http" | "https")
            || self.port == 0
        {
            return Err(invalid());
        }
        let host = match self.host.parse::<IpAddr>() {
            Ok(IpAddr::V6(ip)) => format!("[{ip}]"),
            Ok(ip) => ip.to_string(),
            Err(_) if hostname(self.host) => self.host.to_string(),
            Err(_) => return Err(invalid()),
        };
        let authority = format!("{host}:{}", self.port);
        if !allowed.contains(&authority) {
            return Err(invalid());
        }
        let mut proxy = format!("location / {{\n        proxy_pass {scheme}://{authority};\n");
        if scheme == "https" {
            proxy.push_str("        proxy_ssl_verify on;\n        proxy_ssl_server_name on;\n        proxy_ssl_trusted_certificate /etc/ssl/certs/ca-certificates.crt;\n");
        }
        if self.websocket {
            proxy.push_str("        proxy_http_version 1.1;\n        proxy_set_header Upgrade $http_upgrade;\n        proxy_set_header Connection $omnisight_connection;\n");
        }
        proxy.push_str("        proxy_set_header Host $host;\n        proxy_set_header X-Forwarded-For $remote_addr;\n        proxy_set_header X-Forwarded-Proto $scheme;\n        proxy_hide_header Strict-Transport-Security;\n        proxy_hide_header X-Frame-Options;\n        proxy_hide_header X-Content-Type-Options;\n        proxy_hide_header X-XSS-Protection;\n    }");
        let protected = if self.block_exploits {
            r"location ~ /\. { deny all; }"
        } else {
            ""
        };
        let headers = "add_header X-Frame-Options SAMEORIGIN always;\n    add_header X-Content-Type-Options nosniff always;\n    add_header X-XSS-Protection \"1; mode=block\" always;";
        let http = if self.redirect {
            format!("location / {{ return 308 https://{domain}$request_uri; }}")
        } else {
            proxy.clone()
        };
        let hsts = if self.hsts {
            "add_header Strict-Transport-Security \"max-age=31536000\" always;"
        } else {
            ""
        };
        let cert = live.join(domain);
        let cert = cert.display();
        Ok(format!(
            r#"server {{
    listen 80;
    server_name {domain};
    location ^~ /.well-known/acme-challenge/ {{ root {WEBROOT}; try_files $uri =404; }}
    {headers}
    {protected}
    {http}
}}
server {{
    listen 443 ssl;
    server_name {domain};
    ssl_certificate {cert}/fullchain.pem;
    ssl_certificate_key {cert}/privkey.pem;
    ssl_protocols TLSv1.3;
    {headers}
    {hsts}
    {protected}
    {proxy}
}}
"#
        ))
    }
}

pub const HTTP_MAP: &str =
    "map $http_upgrade $omnisight_connection { default upgrade; '' close; }\n";
