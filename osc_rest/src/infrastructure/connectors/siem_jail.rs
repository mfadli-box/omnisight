use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::IpAddr,
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Deserialize;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JailConfig {
    pub nginx_binary: PathBuf,
    pub nginx_config: PathBuf,
    pub deny_file: PathBuf,
    // Share NM01's lock if it manages the same instance.
    pub nginx_lock: Option<PathBuf>,
    pub firewall: Option<FirewallConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallConfig {
    pub binary: PathBuf,
    pub table: String,
    pub ipv4_set: String,
    pub ipv6_set: String,
}

pub(crate) struct Jail {
    config: JailConfig,
    _owner: File,
    nginx_applied: Option<Vec<IpAddr>>,
    firewall_applied: Option<Vec<IpAddr>>,
}

pub(crate) fn absolute_path(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
}

fn identifier(value: &str) -> bool {
    value.len() <= 48
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

impl Jail {
    pub fn new(config: JailConfig) -> io::Result<Self> {
        let mut paths = HashSet::new();
        let valid_paths = [
            &config.nginx_binary,
            &config.nginx_config,
            &config.deny_file,
        ]
        .into_iter()
        .chain(config.nginx_lock.iter())
        .all(|path| absolute_path(path) && paths.insert(path));
        if !valid_paths
            || config.deny_file.file_name().and_then(|name| name.to_str())
                != Some("banned_ips.conf")
            || config.firewall.as_ref().is_some_and(|nft| {
                !absolute_path(&nft.binary)
                    || !identifier(&nft.table)
                    || !identifier(&nft.ipv4_set)
                    || !identifier(&nft.ipv6_set)
                    || nft.ipv4_set == nft.ipv6_set
            })
        {
            return Err(io::Error::other("invalid SC01 jail configuration"));
        }
        let owner = lock(&config.deny_file.with_extension("sc01.lock"))?;
        Ok(Self {
            config,
            _owner: owner,
            nginx_applied: None,
            firewall_applied: None,
        })
    }

    pub async fn apply(&mut self, ips: &[IpAddr]) -> io::Result<()> {
        if self.nginx_applied.as_deref() != Some(ips) {
            let _nginx_lock = self.config.nginx_lock.as_deref().map(lock).transpose()?;
            let path = &self.config.deny_file;
            let previous = match fs::read(path) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            let rendered = render_nginx(ips);
            if previous.as_deref() != Some(rendered.as_bytes()) {
                replace(path, rendered.as_bytes())?;
            }
            if let Err(error) = self.reload_nginx().await {
                // A failed check or signal must leave the previous file on disk.
                match previous {
                    Some(bytes) => replace(path, &bytes)?,
                    None => fs::remove_file(path)?,
                }
                self.nginx_applied = None;
                return Err(error);
            }
            self.nginx_applied = Some(ips.to_vec());
        }
        if let Some(firewall) = &self.config.firewall {
            if self.firewall_applied.as_deref() != Some(ips) {
                run(
                    &firewall.binary,
                    &["-f", "-"],
                    Some(&render_firewall(firewall, ips)),
                )
                .await?;
                self.firewall_applied = Some(ips.to_vec());
            }
        }
        Ok(())
    }

    async fn reload_nginx(&self) -> io::Result<()> {
        let config = self
            .config
            .nginx_config
            .to_str()
            .ok_or_else(|| io::Error::other("invalid Nginx path"))?;
        run(&self.config.nginx_binary, &["-c", config, "-t"], None).await?;
        run(
            &self.config.nginx_binary,
            &["-c", config, "-s", "reload"],
            None,
        )
        .await
    }
}

fn render_nginx(ips: &[IpAddr]) -> String {
    let mut config = String::from("# Managed by OmniSight SC01\n");
    for ip in ips {
        config.push_str(&format!("deny {ip};\n"));
    }
    config
}

fn render_firewall(config: &FirewallConfig, ips: &[IpAddr]) -> String {
    let mut batch = String::new();
    for (name, ipv4) in [(&config.ipv4_set, true), (&config.ipv6_set, false)] {
        let set = format!("inet {} {name}", config.table);
        batch.push_str(&format!("flush set {set}\n"));
        let entries = ips
            .iter()
            .filter(|ip| ip.is_ipv4() == ipv4)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if !entries.is_empty() {
            batch.push_str(&format!("add element {set} {{ {entries} }}\n"));
        }
    }
    batch
}

fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    let tmp = path.with_file_name(format!(".sc01-{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o640)
        .open(&tmp)?;
    let result = file
        .write_all(content)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

async fn run(binary: &Path, args: &[&str], input: Option<&str>) -> io::Result<()> {
    timeout(Duration::from_secs(10), async {
        let mut child = Command::new(binary)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .kill_on_drop(true)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let (Some(content), Some(mut stdin)) = (input, child.stdin.take()) {
            stdin.write_all(content.as_bytes()).await?;
        }
        if child.wait().await?.success() {
            Ok(())
        } else {
            Err(io::Error::other("SC01 command failed"))
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siem_render_separates_firewall_address_families_and_clears_unbanned_ips() {
        let config = FirewallConfig {
            binary: "/usr/sbin/nft".into(),
            table: "sc01".into(),
            ipv4_set: "jail4".into(),
            ipv6_set: "jail6".into(),
        };
        let ips = [
            "192.0.2.10".parse().unwrap(),
            "2001:db8::10".parse().unwrap(),
        ];
        assert_eq!(
            render_nginx(&ips),
            "# Managed by OmniSight SC01\ndeny 192.0.2.10;\ndeny 2001:db8::10;\n"
        );
        assert_eq!(render_firewall(&config, &ips), "flush set inet sc01 jail4\nadd element inet sc01 jail4 { 192.0.2.10 }\nflush set inet sc01 jail6\nadd element inet sc01 jail6 { 2001:db8::10 }\n");
        assert_eq!(
            render_firewall(&config, &[]),
            "flush set inet sc01 jail4\nflush set inet sc01 jail6\n"
        );
        assert!(!identifier("jail;flush"));
    }

    #[tokio::test]
    async fn siem_failed_nginx_test_restores_previous_file() {
        let dir = std::env::temp_dir().join(format!("sc01-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let deny_file = dir.join("banned_ips.conf");
        fs::write(&deny_file, "deny 192.0.2.1;\n").unwrap();
        let mut jail = Jail::new(JailConfig {
            nginx_binary: "/bin/false".into(),
            nginx_config: dir.join("nginx.conf"),
            deny_file: deny_file.clone(),
            nginx_lock: None,
            firewall: None,
        })
        .unwrap();
        assert!(jail.apply(&["192.0.2.2".parse().unwrap()]).await.is_err());
        assert_eq!(fs::read_to_string(&deny_file).unwrap(), "deny 192.0.2.1;\n");
        drop(jail);
        fs::remove_dir_all(dir).unwrap();
    }
}
