use crate::domain::network::nginx_manager::{Vhost, HTTP_MAP, WEBROOT};
use base64::{engine::general_purpose::STANDARD, Engine};
use sqlx::{PgPool, Row};
use std::{
    collections::HashSet,
    error::Error,
    fs::{self, File},
    io::{self, Write},
    path::Path,
    process::Command,
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const CONFIG: &str = "/etc/nginx/conf.d/omnisight.conf";
const LIVE: &str = "/etc/letsencrypt/live";

fn install(config: &Path, contents: &[u8]) -> io::Result<()> {
    let mut staged = NamedTempFile::new_in(config.parent().unwrap())?;
    staged.write_all(contents)?;
    staged.as_file().sync_all()?;
    staged.persist(config)?;
    Ok(())
}

fn apply(
    config: &Path,
    contents: &str,
    mut nginx: impl FnMut(&[&str]) -> io::Result<()>,
) -> io::Result<()> {
    let previous = match fs::read(config) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    install(config, contents.as_bytes())?;
    if let Err(error) = nginx(&["-t"]).and_then(|()| nginx(&["-s", "reload"])) {
        match previous {
            Some(bytes) => install(config, &bytes)?,
            None => fs::remove_file(config)?,
        }
        return Err(error);
    }
    Ok(())
}

pub async fn sync(pool: &PgPool, allowed: &HashSet<String>, email: &str) -> Result<()> {
    let config = Path::new(CONFIG);
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(config.with_extension("lock"))?;
    lock.try_lock()?;
    let rows = sqlx::query(
        "SELECT vhost_id, domain_name, forward_scheme, forward_host, forward_port, ssl_forced, hsts_enabled,
                websocket_support, block_exploits, custom_nginx_config
         FROM dat_nginx_vhost WHERE is_active ORDER BY domain_name",
    )
    .fetch_all(pool)
    .await?;
    let mut contents = String::from(HTTP_MAP);
    let mut domains = Vec::new();
    for row in rows {
        let vhost = Vhost {
            domain: row.try_get("domain_name")?,
            scheme: row.try_get("forward_scheme")?,
            host: row.try_get("forward_host")?,
            port: row.try_get::<i32, _>("forward_port")?.try_into()?,
            redirect: row.try_get("ssl_forced")?,
            hsts: row.try_get("hsts_enabled")?,
            websocket: row.try_get("websocket_support")?,
            block_exploits: row.try_get("block_exploits")?,
        };
        let custom: Option<&str> = row.try_get("custom_nginx_config")?;
        if custom.is_some_and(|text| !text.trim().is_empty()) {
            return Err("custom nginx directives are unsupported".into());
        }
        contents.push_str(&vhost.render(allowed, Path::new(LIVE))?);
        domains.push((
            row.try_get::<uuid::Uuid, _>("vhost_id")?,
            vhost.domain.to_owned(),
        ));
    }
    let email = email.to_owned();
    let certificates = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let _lock = lock;
        let mut certificates = Vec::new();
        for (id, domain) in domains {
            command(
                "certbot",
                &[
                    "certonly",
                    "--webroot",
                    "--webroot-path",
                    WEBROOT,
                    "--non-interactive",
                    "--agree-tos",
                    "--email",
                    &email,
                    "--keep-until-expiring",
                    "--cert-name",
                    &domain,
                    "-d",
                    &domain,
                ],
            )?;
            let path = Path::new(LIVE).join(&domain).join("fullchain.pem");
            let pem = fs::read_to_string(path)?;
            let start = "-----BEGIN CERTIFICATE-----";
            let end = "-----END CERTIFICATE-----";
            let expiration = pem
                .split_once(start)
                .and_then(|(_, body)| body.split_once(end))
                .and_then(|(body, _)| {
                    STANDARD
                        .decode(body.split_whitespace().collect::<String>())
                        .ok()
                })
                .and_then(|cert| super::uptime_checker::certificate_expiry(&cert))
                .ok_or_else(|| io::Error::other("invalid generated certificate"))?;
            certificates.push((id, domain, expiration.as_secs() as f64));
        }
        apply(config, &contents, |args| command("nginx", args))?;
        Ok(certificates)
    })
    .await??;
    for (id, domain, timestamp) in certificates {
        sqlx::query("UPDATE dat_nginx_vhost SET certificate_valid_to=to_timestamp($3)
            WHERE vhost_id=$1 AND domain_name=$2 AND certificate_valid_to IS DISTINCT FROM to_timestamp($3)")
            .bind(id).bind(domain).bind(timestamp).execute(pool).await?;
    }
    Ok(())
}

fn command(program: &str, args: &[&str]) -> io::Result<()> {
    let status = Command::new(program).args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} failed ({status})")))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn template(domain: &str, port: u16, live: &Path) -> Result<String> {
        Vhost {
            domain,
            scheme: "http",
            host: "::1",
            port,
            redirect: true,
            hsts: true,
            websocket: true,
            block_exploits: true,
        }
        .render(&HashSet::from(["[::1]:8080".to_owned()]), live)
        .map_err(Into::into)
    }

    #[test]
    fn tls_headers_and_acme_files() {
        let config = template("app.example.test", 8080, Path::new(LIVE)).unwrap();
        for directive in [
            "add_header X-Frame-Options SAMEORIGIN always;",
            "add_header X-Content-Type-Options nosniff always;",
            "add_header X-XSS-Protection \"1; mode=block\" always;",
            "ssl_protocols TLSv1.3;",
            "add_header Strict-Transport-Security \"max-age=31536000\" always;",
            "ssl_certificate /etc/letsencrypt/live/app.example.test/fullchain.pem;",
            "ssl_certificate_key /etc/letsencrypt/live/app.example.test/privkey.pem;",
            "proxy_pass http://[::1]:8080;",
        ] {
            assert!(config.lines().any(|line| line.trim() == directive));
        }
    }

    #[test]
    fn rejects_unsafe_identifiers_and_unapproved_targets() {
        for domain in [
            "",
            "../other",
            "x;include",
            "x\ny",
            "x..y",
            "*.test",
            "-bad",
        ] {
            assert!(template(domain, 8080, Path::new(LIVE)).is_err());
        }
        assert!(template("app.test", 8081, Path::new(LIVE)).is_err());
    }

    #[test]
    fn failed_validation_restores_previous_config_and_skips_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("managed.conf");
        fs::write(&path, "previous").unwrap();
        let result = apply(&path, "candidate", |args| {
            assert_eq!(args, ["-t"]);
            assert_eq!(fs::read_to_string(&path)?, "candidate");
            Err(io::Error::other("invalid configuration"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "previous");
    }

    #[test]
    fn successful_validation_precedes_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("managed.conf");
        let mut calls = Vec::new();
        apply(&path, "candidate", |args| {
            calls.push(args.join(" "));
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, ["-t", "-s reload"]);
        assert_eq!(fs::read_to_string(path).unwrap(), "candidate");
    }

    #[test]
    #[ignore = "requires nginx with SSL support and openssl"]
    fn nginx_accepts_generated_config() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("logs"))?;
        let cert = dir.path().join("app.example.test");
        fs::create_dir(&cert)?;
        let keypair = Command::new("openssl")
            .current_dir(&cert)
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=app.example.test",
                "-keyout",
                "privkey.pem",
                "-out",
                "fullchain.pem",
            ])
            .output()?;
        assert!(keypair.status.success());
        fs::write(
            dir.path().join("managed.conf"),
            format!(
                "{HTTP_MAP}{}",
                template("app.example.test", 8080, dir.path())?
            ),
        )?;
        fs::write(dir.path().join("nginx.conf"), "error_log stderr; pid nginx.pid; events {} http { access_log off; client_body_temp_path body; proxy_temp_path proxy; fastcgi_temp_path fastcgi; uwsgi_temp_path uwsgi; scgi_temp_path scgi; include managed.conf; }")?;
        let status = Command::new("nginx")
            .arg("-p")
            .arg(dir.path())
            .args(["-c", "nginx.conf", "-t"])
            .status()?;
        assert!(status.success());
        Ok(())
    }
}
