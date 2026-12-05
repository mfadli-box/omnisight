use crate::domain::pam::vault::VaultKey;
use russh::{
    client,
    keys::{self, PrivateKeyWithHashAlg},
    ChannelMsg,
};
use std::{error::Error, net::SocketAddr, sync::Arc, time::Duration};
type Failure = Box<dyn Error + Send + Sync>;
pub(crate) type CredentialRow = (String, i32, String, Option<String>, Option<String>);

pub(crate) struct Pin(String);

impl client::Handler for Pin {
    type Error = russh::Error;
    async fn check_server_key(&mut self, key: &keys::PublicKey) -> Result<bool, Self::Error> {
        Ok(key.fingerprint(keys::HashAlg::Sha256).to_string() == self.0)
    }
}

pub(crate) async fn connect(
    target: SocketAddr,
    pin: String,
    row: CredentialRow,
    key: &VaultKey,
    scope: &str,
) -> Result<(client::Handle<Pin>, russh::Channel<client::Msg>), Failure> {
    let config = client::Config {
        inactivity_timeout: Some(Duration::from_secs(300)),
        ..Default::default()
    };
    let mut ssh = client::connect(Arc::new(config), target, Pin(pin)).await?;
    let open = |enc: &str, field| -> Result<String, Failure> {
        Ok(String::from_utf8(
            key.open(enc, &format!("{scope}/{field}"))?,
        )?)
    };
    let password = row.3.as_deref().map(|s| open(s, "password")).transpose()?;
    let auth = if let Some(enc) = row.4 {
        let private = keys::decode_secret_key(&open(&enc, "private_key")?, password.as_deref())?;
        let alg = ssh.best_supported_rsa_hash().await?.flatten();
        ssh.authenticate_publickey(row.2, PrivateKeyWithHashAlg::new(Arc::new(private), alg))
            .await?
    } else {
        ssh.authenticate_password(row.2, password.ok_or("missing credential")?)
            .await?
    };
    if !auth.success() {
        return Err("SSH authentication rejected".into());
    }
    let mut channel = ssh.channel_open_session().await?;
    channel
        .request_pty(true, "xterm-256color", 80, 24, 0, 0, &[])
        .await?;
    if !matches!(channel.wait().await, Some(ChannelMsg::Success)) {
        return Err("PTY rejected".into());
    }
    Ok((ssh, channel))
}
