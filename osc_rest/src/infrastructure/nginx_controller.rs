use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use reqwest::Url;
use serde::Deserialize;
use tokio::process::Command;
use uuid::Uuid;

use crate::{
    application::use_cases::nginx::{NginxController, NginxOperation},
    domain::entities::nginx::{NginxError, NginxStatusDTO, ProxyHostDTO},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalConfig {
    pub nginx: PathBuf,
    pub nginx_config: PathBuf,
    pub include_dir: PathBuf,
    pub certbot: PathBuf,
    pub certbot_config_dir: PathBuf,
    pub certbot_work_dir: PathBuf,
    pub certbot_logs_dir: PathBuf,
    pub acme_webroot: PathBuf,
    pub acme_email: String,
    pub ca_bundle: PathBuf,
    pub http_port: u16,
    pub https_port: u16,
    pub approvals: Vec<HostApproval>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostApproval {
    pub company_id: Uuid,
    pub domain_name: String,
    pub upstream_origins: HashSet<String>,
}

type Approvals = HashMap<String, (Uuid, HashSet<String>)>;

pub struct LocalNginx {
    config: Arc<LocalConfig>,
    approvals: Approvals,
}

struct LocalOperation {
    config: Arc<LocalConfig>,
    _lock: File,
    previous: Option<(PathBuf, Option<Vec<u8>>)>,
}

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && domain
            .rsplit_once('.')
            .is_some_and(|(_, tld)| tld.bytes().any(|b| b.is_ascii_alphabetic()))
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn upstream(raw: &str) -> Result<Url, NginxError> {
    if raw.len() > 2048
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/.-_~[]".contains(&b))
    {
        return Err(NginxError::Invalid);
    }
    let url = Url::parse(raw).map_err(|_| NginxError::Invalid)?;
    match url.scheme() {
        "http" if url.host().is_some() => Ok(url),
        "https" if url.domain().is_some_and(valid_domain) => Ok(url),
        _ => Err(NginxError::Invalid),
    }
}

fn valid_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
        && path.to_str().is_some_and(|path| {
            path.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        })
}

impl LocalNginx {
    pub fn new(mut config: LocalConfig) -> Result<Self, NginxError> {
        let paths = [
            &config.nginx,
            &config.nginx_config,
            &config.include_dir,
            &config.certbot,
            &config.certbot_config_dir,
            &config.certbot_work_dir,
            &config.certbot_logs_dir,
            &config.acme_webroot,
            &config.ca_bundle,
        ];
        if !paths.into_iter().all(|path| valid_path(path))
            || config.http_port == 0
            || config.https_port == 0
            || config.http_port == config.https_port
            || !config.acme_email.contains('@')
            || config.acme_email.starts_with('-')
            || !config
                .acme_email
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".@+_-".contains(&b))
        {
            return Err(NginxError::Invalid);
        }
        let mut approvals = HashMap::new();
        for approval in std::mem::take(&mut config.approvals) {
            let domain = approval.domain_name.to_ascii_lowercase();
            if !valid_domain(&domain) || approval.upstream_origins.is_empty() {
                return Err(NginxError::Invalid);
            }
            for origin in &approval.upstream_origins {
                if upstream(origin)?.origin().ascii_serialization() != *origin {
                    return Err(NginxError::Invalid);
                }
            }
            if approvals
                .insert(domain, (approval.company_id, approval.upstream_origins))
                .is_some()
            {
                return Err(NginxError::Invalid);
            }
        }
        Ok(Self {
            config: Arc::new(config),
            approvals,
        })
    }

    pub async fn renew(&self) -> Result<(), NginxError> {
        let operation = self.operation()?;
        let status = tokio::time::timeout(
            Duration::from_secs(600),
            command(&self.config.certbot)
                .args([
                    "renew",
                    "--non-interactive",
                    "--no-directory-hooks",
                    "--config-dir",
                ])
                .arg(&self.config.certbot_config_dir)
                .arg("--work-dir")
                .arg(&self.config.certbot_work_dir)
                .arg("--logs-dir")
                .arg(&self.config.certbot_logs_dir)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await
        .map_err(|_| NginxError::AcmeFailed)?
        .map_err(io_error)?;
        // Certbot can report a failed batch after renewing some lineages.
        operation.check(true).await?;
        if !status.success() {
            return Err(NginxError::AcmeFailed);
        }
        Ok(())
    }
}

impl NginxController for LocalNginx {
    fn operation(&self) -> Result<Box<dyn NginxOperation>, NginxError> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.config.include_dir.join(".nm01.lock"))
            .map_err(io_error)?;
        lock.try_lock().map_err(|_| NginxError::Conflict)?;
        Ok(Box::new(LocalOperation {
            config: self.config.clone(),
            _lock: lock,
            previous: None,
        }))
    }

    fn approve(&self, host: &mut ProxyHostDTO) -> Result<(), NginxError> {
        host.domain_name.make_ascii_lowercase();
        if !valid_domain(&host.domain_name) {
            return Err(NginxError::Invalid);
        }
        let urls = pool(host)?;
        let (company, allowed) = self
            .approvals
            .get(&host.domain_name)
            .ok_or(NginxError::Forbidden)?;
        if *company != host.company_id
            || urls
                .iter()
                .any(|url| !allowed.contains(&url.origin().ascii_serialization()))
        {
            return Err(NginxError::Forbidden);
        }
        let mut urls = urls.into_iter();
        host.upstream_url = urls.next().ok_or(NginxError::Invalid)?.into();
        host.upstreams = urls.map(Into::into).collect();
        Ok(())
    }
}

fn pool(host: &ProxyHostDTO) -> Result<Vec<Url>, NginxError> {
    if host.upstreams.len() > 16 {
        return Err(NginxError::Invalid);
    }
    let urls: Vec<_> = std::iter::once(&host.upstream_url)
        .chain(&host.upstreams)
        .map(|raw| upstream(raw))
        .collect::<Result<_, _>>()?;
    let primary = &urls[0];
    let mut seen = HashSet::new();
    if urls.iter().any(|url| {
        url.scheme() != primary.scheme()
            || url.path() != primary.path()
            || !seen.insert(url.origin().ascii_serialization())
    }) {
        return Err(NginxError::Invalid);
    }
    Ok(urls)
}

fn cert_paths(config: &LocalConfig, id: Uuid) -> (PathBuf, PathBuf) {
    let dir = config
        .certbot_config_dir
        .join("live")
        .join(format!("omnisight-{id}"));
    (dir.join("fullchain.pem"), dir.join("privkey.pem"))
}

fn render(config: &LocalConfig, host: &ProxyHostDTO) -> Result<String, NginxError> {
    if !valid_domain(&host.domain_name) {
        return Err(NginxError::Invalid);
    }
    let domain = &host.domain_name;
    let urls = pool(host)?;
    let primary = &urls[0];
    let pool_name = format!("nm01_{}", host.host_id.simple());
    let mut members = String::new();
    for url in &urls {
        let hostname = url.host_str().ok_or(NginxError::Invalid)?;
        let port = url.port_or_known_default().ok_or(NginxError::Invalid)?;
        members.push_str(&format!("    server {hostname}:{port};\n"));
    }
    let upstream_tls = if let Some(name) = primary.domain().filter(|_| primary.scheme() == "https")
    {
        format!("        proxy_ssl_server_name on;\n        proxy_ssl_name {name};\n        proxy_ssl_verify on;\n        proxy_ssl_trusted_certificate {};\n", config.ca_bundle.display())
    } else {
        String::new()
    };
    let proxy = format!(
        "    location / {{\n        proxy_set_header Host $host;\n        proxy_set_header X-Forwarded-Proto $scheme;\n{upstream_tls}        proxy_pass {}://{pool_name}{};\n    }}\n",
        primary.scheme(), primary.path()
    );
    let guard =
        format!("    server_name {domain};\n    if ($host != {domain}) {{ return 421; }}\n");
    let challenge = format!("    location ^~ /.well-known/acme-challenge/ {{\n        root {};\n        try_files $uri =404;\n    }}\n", config.acme_webroot.display());
    let mut output = format!(
        "upstream {pool_name} {{\n{members}}}\nserver {{\n    listen {};\n{guard}{challenge}",
        config.http_port
    );
    if host.ssl_enabled {
        let (cert, key) = cert_paths(config, host.host_id);
        if host.ssl_cert_path.as_deref() != cert.to_str()
            || host.ssl_key_path.as_deref() != key.to_str()
        {
            return Err(NginxError::Invalid);
        }
        let port = if config.https_port == 443 {
            String::new()
        } else {
            format!(":{}", config.https_port)
        };
        output.push_str(&format!("    location / {{ return 308 https://{domain}{port}$request_uri; }}\n}}\nserver {{\n    listen {} ssl;\n{guard}    ssl_certificate {};\n    ssl_certificate_key {};\n",
            config.https_port, cert.display(), key.display()));
    }
    output.push_str(&proxy);
    output.push_str("}\n");
    Ok(output)
}

fn io_error(error: io::Error) -> NginxError {
    tracing::error!(kind = ?error.kind(), "NM01 file operation failed");
    NginxError::Unavailable
}

fn replace(path: &Path, contents: Option<&[u8]>) -> Result<(), NginxError> {
    let Some(contents) = contents else {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error(error)),
        };
    };
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o640)
        .open(&temp)
        .map_err(io_error)?;
    let result = file
        .write_all(contents)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(io_error)
}

fn command(binary: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .kill_on_drop(true)
        .stdin(Stdio::null());
    command
}

impl LocalOperation {
    async fn nginx(&self, test: bool) -> Result<(), NginxError> {
        let args = if test {
            &["-t"][..]
        } else {
            &["-s", "reload"][..]
        };
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            command(&self.config.nginx)
                .arg("-c")
                .arg(&self.config.nginx_config)
                .args(args)
                .output(),
        )
        .await
        .map_err(|_| NginxError::Unavailable)?
        .map_err(io_error)?;
        if !output.status.success()
            || test && output.stderr.windows(6).any(|part| part == b"[warn]")
        {
            tracing::warn!(
                test,
                code = output.status.code(),
                "NM01 nginx command rejected"
            );
            return Err(if test {
                NginxError::ConfigRejected
            } else {
                NginxError::Unavailable
            });
        }
        Ok(())
    }

    fn restore_file(&mut self) -> Result<(), NginxError> {
        if let Some((path, previous)) = self.previous.as_ref() {
            replace(path, previous.as_deref())?;
            self.previous = None;
        }
        Ok(())
    }
}

#[async_trait]
impl NginxOperation for LocalOperation {
    async fn apply(&mut self, host: &ProxyHostDTO, remove: bool) -> Result<(), NginxError> {
        let path = self
            .config
            .include_dir
            .join(format!("omnisight-{}.conf", host.host_id));
        let previous = match fs::symlink_metadata(&path) {
            Ok(info) if info.is_file() && info.len() <= 65_536 => {
                Some(fs::read(&path).map_err(io_error)?)
            }
            Ok(_) => return Err(NginxError::Conflict),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error(error)),
        };
        let contents = (!remove && host.is_active)
            .then(|| render(&self.config, host))
            .transpose()?;
        replace(&path, contents.as_deref().map(str::as_bytes))?;
        self.previous = Some((path, previous));
        if let Err(error) = self.nginx(true).await {
            self.restore_file()?;
            return Err(error);
        }
        if let Err(error) = self.nginx(false).await {
            self.rollback().await?;
            return Err(error);
        }
        Ok(())
    }

    async fn rollback(&mut self) -> Result<(), NginxError> {
        self.restore_file()?;
        self.check(true).await?;
        Ok(())
    }

    async fn check(&self, reload: bool) -> Result<NginxStatusDTO, NginxError> {
        self.nginx(true).await?;
        if reload {
            self.nginx(false).await?;
        }
        Ok(NginxStatusDTO {
            config_valid: true,
            reload_requested: reload,
        })
    }

    async fn obtain_cert(&self, host: &ProxyHostDTO) -> Result<(String, String), NginxError> {
        if !valid_domain(&host.domain_name) {
            return Err(NginxError::Invalid);
        }
        self.nginx(true).await?;
        let status = tokio::time::timeout(
            Duration::from_secs(180),
            command(&self.config.certbot)
                .args([
                    "certonly",
                    "--webroot",
                    "--non-interactive",
                    "--agree-tos",
                    "--keep-until-expiring",
                    "--no-directory-hooks",
                    "--email",
                ])
                .arg(&self.config.acme_email)
                .arg("--config-dir")
                .arg(&self.config.certbot_config_dir)
                .arg("--work-dir")
                .arg(&self.config.certbot_work_dir)
                .arg("--logs-dir")
                .arg(&self.config.certbot_logs_dir)
                .arg("--webroot-path")
                .arg(&self.config.acme_webroot)
                .arg("--cert-name")
                .arg(format!("omnisight-{}", host.host_id))
                .arg("--domains")
                .arg(&host.domain_name)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await
        .map_err(|_| NginxError::AcmeFailed)?
        .map_err(io_error)?;
        let (cert, key) = cert_paths(&self.config, host.host_id);
        if !status.success() || !cert.is_file() || !key.is_file() {
            return Err(NginxError::AcmeFailed);
        }
        Ok((cert.display().to_string(), key.display().to_string()))
    }
}
