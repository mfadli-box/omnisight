use std::{env, fs, io, net::SocketAddr, path::PathBuf};

use axum::http::HeaderValue;
use base64::{engine::general_purpose::STANDARD, Engine};
use uuid::Uuid;
use zeroize::Zeroizing;

pub struct Config {
    pub bind_address: String,
    pub database: DatabaseConfig,
    pub platform_database: Option<DatabaseConfig>,
    pub jwt_secret: Zeroizing<Vec<u8>>,
    pub mfa_key: Zeroizing<Vec<u8>>,
    pub hris_allowed_hosts: Vec<String>,
    pub cors_allowed_origins: Vec<HeaderValue>,
    pub rustfs_storage_path: Option<PathBuf>,
    pub dms_rustfs: Option<DmsRustFsConfig>,
    pub reporting_rustfs: Option<DmsRustFsConfig>,
    pub telemetry: Option<TelemetryConfig>,
    pub alert_key: Option<Zeroizing<Vec<u8>>>,
    pub alert_approved_webhooks: Vec<(Uuid, String)>,
    pub mcp_key: Option<Zeroizing<Vec<u8>>>,
    pub mcp_approved_connectors: Vec<(Uuid, String)>,
}

pub struct DmsRustFsConfig {
    pub endpoint: String,
    pub region: String,
    pub access_key: Zeroizing<String>,
    pub secret_key: Zeroizing<String>,
}

pub enum DatabaseConfig {
    Url(Zeroizing<String>),
    Compose {
        host: String,
        password: Zeroizing<String>,
    },
    Platform {
        host: String,
        password: Zeroizing<String>,
    },
}

pub struct TelemetryConfig {
    pub bind: SocketAddr,
    pub agent_id: String,
    pub hmac_key: Zeroizing<Vec<u8>>,
    pub tls_cert_file: PathBuf,
    pub tls_key_file: PathBuf,
}

impl Config {
    pub fn load() -> io::Result<Self> {
        let jwt_secret = required_secret(
            "JWT_SECRET",
            Some("JWT_SIGNING_KEY"),
            "/run/secrets/jwt_secret",
        )?;
        let jwt_secret = decode_key(&jwt_secret, "JWT_SECRET", 32..)?;
        let mfa_key = mfa_encryption_key()?;
        let mcp_key = match explicit_secret("MCP_ENCRYPTION_KEY")? {
            Some(value) => Some(value),
            None => default_secret("/run/secrets/mcp_key", "MCP_ENCRYPTION_KEY")?,
        }
        .map(|value| decode_key(&value, "MCP_ENCRYPTION_KEY", 32..=32))
        .transpose()?;
        let mcp_approved_connectors = optional("MCP_APPROVED_CONNECTORS")?
            .map(|value| {
                serde_json::from_str(&value).map_err(|_| {
                    io::Error::other(
                        "MCP_APPROVED_CONNECTORS requires JSON pairs of company UUID and endpoint",
                    )
                })
            })
            .transpose()?
            .unwrap_or_default();

        let alert_key = match explicit_secret("ALERT_ENCRYPTION_KEY")? {
            Some(value) => Some(value),
            None => default_secret("/run/secrets/alert_key", "ALERT_ENCRYPTION_KEY")?,
        }
        .map(|value| decode_key(&value, "ALERT_ENCRYPTION_KEY", 32..=32))
        .transpose()?;
        let alert_approved_webhooks = optional("ALERT_APPROVED_WEBHOOKS")?
            .map(|value| {
                serde_json::from_str(&value).map_err(|_| {
                    io::Error::other(
                        "ALERT_APPROVED_WEBHOOKS requires JSON pairs of company UUID and endpoint",
                    )
                })
            })
            .transpose()?
            .unwrap_or_default();

        let platform_database = explicit_secret("DB_PLATFORM_PASSWORD")?
            .map(|password| {
                Ok::<_, io::Error>(DatabaseConfig::Platform {
                    host: required("DB_HOST")?,
                    password,
                })
            })
            .transpose()?;
        Ok(Self {
            bind_address: http_bind()?,
            database: database_config()?,
            platform_database,
            jwt_secret,
            mfa_key,
            hris_allowed_hosts: optional("HRIS_ALLOWED_HOSTS")?
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .map(str::to_ascii_lowercase)
                .collect(),
            cors_allowed_origins: cors_origins()?,
            rustfs_storage_path: optional("RUSTFS_STORAGE_PATH")?
                .filter(|path| !path.trim().is_empty())
                .map(PathBuf::from),
            dms_rustfs: DmsRustFsConfig::load("DMS_RUSTFS")?,
            reporting_rustfs: DmsRustFsConfig::load("REPORTING_RUSTFS")?,
            telemetry: load_telemetry()?,
            alert_key,
            alert_approved_webhooks,
            mcp_key,
            mcp_approved_connectors,
        })
    }
}

impl DmsRustFsConfig {
    fn load(prefix: &str) -> io::Result<Option<Self>> {
        let Some(endpoint) = optional(&format!("{prefix}_ENDPOINT"))? else {
            return Ok(None);
        };
        let url = reqwest::Url::parse(&endpoint)
            .ok()
            .filter(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.path() == "/"
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
            .ok_or_else(|| {
                io::Error::other(format!("{prefix}_ENDPOINT requires an HTTP(S) origin"))
            })?;
        let region = optional(&format!("{prefix}_REGION"))?.unwrap_or_else(|| "us-east-1".into());
        let region = nonempty(region, &format!("{prefix}_REGION"))?;
        let secret = |name| {
            explicit_secret(name)?.ok_or_else(|| io::Error::other(format!("{name} is required")))
        };
        Ok(Some(Self {
            endpoint: url.origin().ascii_serialization(),
            region,
            access_key: secret(&format!("{prefix}_ACCESS_KEY"))?,
            secret_key: secret(&format!("{prefix}_SECRET_KEY"))?,
        }))
    }
}

pub fn http_bind() -> io::Result<String> {
    if let Some(bind) = optional("REST_BIND")? {
        return nonempty(bind, "REST_BIND");
    }
    let port = optional("PORT")?.map_or(Ok(8080), |value| {
        value
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| io::Error::other("PORT must be between 1 and 65535"))
    })?;
    Ok(format!("127.0.0.1:{port}"))
}

pub fn mfa_encryption_key() -> io::Result<Zeroizing<Vec<u8>>> {
    let secret = required_secret("MFA_ENCRYPTION_KEY", None, "/run/secrets/mfa_key")?;
    decode_key(&secret, "MFA_ENCRYPTION_KEY", 32..=32)
}

fn database_config() -> io::Result<DatabaseConfig> {
    let url = match explicit_secret("DATABASE_URL")? {
        Some(url) => Some(url),
        None => default_secret("/run/secrets/database_url", "DATABASE_URL")?,
    };
    if let Some(url) = url {
        return Ok(DatabaseConfig::Url(url));
    }

    // Compose menyediakan host dan kata sandi secara terpisah.
    let password_path =
        optional("DB_PASSWORD_FILE")?.unwrap_or_else(|| "/run/secrets/db_password".into());
    Ok(DatabaseConfig::Compose {
        host: required("DB_HOST")?,
        password: read_secret(&password_path, "DB_PASSWORD_FILE")?,
    })
}

fn load_telemetry() -> io::Result<Option<TelemetryConfig>> {
    let Some(bind) = optional("TELEMETRY_BIND")? else {
        return Ok(None);
    };
    let key = match optional("HMAC_SECRET_KEY_FILE")? {
        Some(path) => {
            let value = read_secret(&path, "HMAC_SECRET_KEY_FILE")?;
            Zeroizing::new(value.trim().as_bytes().to_vec())
        }
        None => match explicit_secret("HMAC_SECRET_KEY")? {
            Some(value) => Zeroizing::new(value.as_bytes().to_vec()),
            None => {
                let value = required_secret("TELEMETRY_HMAC_KEY", None, "/run/secrets/hmac_key")?;
                Zeroizing::new(value.trim().as_bytes().to_vec())
            }
        },
    };
    if !(32..=4096).contains(&key.len()) {
        return Err(io::Error::other("invalid telemetry key length"));
    }

    Ok(Some(TelemetryConfig {
        bind: bind
            .parse()
            .map_err(|_| io::Error::other("invalid TELEMETRY_BIND"))?,
        agent_id: required("TELEMETRY_AGENT_ID")?,
        hmac_key: key,
        tls_cert_file: required("TELEMETRY_TLS_CERT_FILE")?.into(),
        tls_key_file: required("TELEMETRY_TLS_KEY_FILE")?.into(),
    }))
}

fn cors_origins() -> io::Result<Vec<HeaderValue>> {
    optional("CORS_ALLOWED_ORIGINS")?
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            let error = || io::Error::other("CORS_ALLOWED_ORIGINS requires HTTP(S) origins");
            let url = reqwest::Url::parse(origin).map_err(|_| error())?;
            if !matches!(url.scheme(), "http" | "https")
                || url.origin().ascii_serialization() != origin
            {
                return Err(error());
            }
            origin.parse().map_err(|_| error())
        })
        .collect()
}

fn optional(name: &str) -> io::Result<Option<String>> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(env::VarError::NotUnicode(_)) => Err(io::Error::other(format!("{name} must be UTF-8"))),
    }
}

fn required(name: &str) -> io::Result<String> {
    nonempty(
        optional(name)?.ok_or_else(|| io::Error::other(format!("{name} is required")))?,
        name,
    )
}

fn nonempty(value: String, name: &str) -> io::Result<String> {
    if value.trim().is_empty() {
        return Err(io::Error::other(format!("{name} is empty")));
    }
    Ok(value)
}

fn explicit_secret(name: &str) -> io::Result<Option<Zeroizing<String>>> {
    let file_name = format!("{name}_FILE");
    if let Some(path) = optional(&file_name)? {
        return read_secret(&path, &file_name).map(Some);
    }
    optional(name)?
        .map(|value| validate_secret(Zeroizing::new(value), name))
        .transpose()
}

fn read_secret(path: &str, name: &str) -> io::Result<Zeroizing<String>> {
    let value = Zeroizing::new(
        fs::read_to_string(path).map_err(|_| io::Error::other(format!("cannot read {name}")))?,
    );
    validate_secret(value, name)
}

fn default_secret(path: &str, name: &str) -> io::Result<Option<Zeroizing<String>>> {
    match fs::read_to_string(path) {
        Ok(value) => validate_secret(Zeroizing::new(value), name).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(io::Error::other(format!("cannot read {name}"))),
    }
}

fn validate_secret(value: Zeroizing<String>, name: &str) -> io::Result<Zeroizing<String>> {
    if value.trim().is_empty() {
        return Err(io::Error::other(format!("{name} is empty")));
    }
    Ok(value)
}

fn decode_key(
    value: &str,
    name: &str,
    size: impl std::ops::RangeBounds<usize>,
) -> io::Result<Zeroizing<Vec<u8>>> {
    let key = Zeroizing::new(
        STANDARD
            .decode(value.trim())
            .map_err(|_| io::Error::other(format!("{name} must be base64")))?,
    );
    if !size.contains(&key.len()) {
        return Err(io::Error::other(format!("invalid {name} length")));
    }
    Ok(key)
}

fn required_secret(
    name: &str,
    alias: Option<&str>,
    default_path: &str,
) -> io::Result<Zeroizing<String>> {
    if let Some(value) = explicit_secret(name)? {
        return Ok(value);
    }
    if let Some(alias) = alias {
        if let Some(value) = explicit_secret(alias)? {
            return Ok(value);
        }
    }
    default_secret(default_path, name)?
        .ok_or_else(|| io::Error::other(format!("{name} is required")))
}
