mod connection;
mod control;
mod listing;
mod tls;
mod worker;

use std::time::Duration;

use jiff::civil::Date;
use secrecy::{ExposeSecret as _, SecretString};

use crate::config::session::FtpSecurity;
use crate::explorer::{FileEvent, RemoteClient, RemoteCommand};
use crate::net::proxy::ProxyConfig;

use connection::open;
use worker::run;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
const DATA_TIMEOUT: Duration = Duration::from_secs(60);
const HEALTH_INTERVAL: Duration = Duration::from_secs(30);
const KEEPALIVE_AFTER: Duration = Duration::from_secs(60);
const IDLE_PROBE_AFTER: Duration = Duration::from_secs(20);
const QUIT_TIMEOUT: Duration = Duration::from_secs(2);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_LINE: u64 = 64 * 1024;
const MAX_LISTING: usize = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct FtpTarget {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: SecretString,
    pub security: FtpSecurity,
    pub active_mode: bool,
    pub proxy: Option<ProxyConfig>,
}

impl FtpTarget {
    pub fn label(&self) -> String {
        if self.username.is_empty() {
            format!("{}:{}", self.host, self.port)
        } else {
            format!("{}@{}:{}", self.username, self.host, self.port)
        }
    }

    fn login_user(&self) -> &str {
        if self.username.is_empty() {
            "anonymous"
        } else {
            &self.username
        }
    }

    fn login_password(&self) -> SecretString {
        if self.username.is_empty() && self.password.expose_secret().is_empty() {
            SecretString::from("anonymous@")
        } else {
            self.password.clone()
        }
    }
}

pub fn spawn(target: FtpTarget) -> RemoteClient {
    let (out_tx, out_rx) = async_channel::unbounded::<FileEvent>();
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<RemoteCommand>();

    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = out_tx.send_blocking(FileEvent::Closed(Some(e.to_string())));
                return;
            }
        };
        let result = runtime.block_on(run(target, out_tx.clone(), cmd_rx));
        let _ = out_tx.send_blocking(FileEvent::Closed(result.err().map(|e| e.to_string())));
    });

    RemoteClient {
        events: out_rx,
        commands: cmd_tx,
    }
}

pub fn check(target: FtpTarget) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let connection = open(&target).await.map_err(|e| e.to_string())?;
        let secured = connection.tls.is_some();
        connection.close().await;
        Ok(format!(
            "Logged in to {}:{}{}",
            target.host,
            target.port,
            if secured { " over TLS" } else { "" }
        ))
    })
}

#[cfg(test)]
#[path = "../../../../tests/explorer/backends/ftp.rs"]
mod tests;
