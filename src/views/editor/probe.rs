use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use gpui_kit::Context;
use secrecy::SecretString;

use crate::config::session::{SessionKind, default_proxy_port};
use crate::net::proxy::ProxyConfig;
use crate::net::ssh::SshCredentials;

use super::SessionWindow;

#[derive(Clone)]
pub(super) enum TestState {
    Idle,
    Testing,
    Success(String),
    Failed(String),
}

impl SessionWindow {
    pub(super) fn run_test(&mut self, cx: &mut Context<Self>) {
        if matches!(self.test_state, TestState::Testing) {
            return;
        }
        let kind = self.kind;
        if matches!(kind, SessionKind::S3) {
            self.test_state = TestState::Testing;
            cx.notify();
            let target = self.s3_target(cx);
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(crate::explorer::check_s3(target));
            });
            self.await_test(rx, cx);
            return;
        }
        let host_value = if matches!(kind, SessionKind::Serial) {
            self.serial_port
                .read(cx)
                .selected_value()
                .map(|v| v.to_string())
                .unwrap_or_default()
        } else {
            self.host.read(cx).value().to_string()
        };
        if host_value.trim().is_empty() {
            let msg = if matches!(kind, SessionKind::Serial) {
                "Select a serial port first"
            } else {
                "Enter a host first"
            };
            self.test_state = TestState::Failed(msg.to_string());
            cx.notify();
            return;
        }
        let port_value = self
            .port
            .read(cx)
            .value()
            .to_string()
            .parse()
            .unwrap_or_else(|_| kind.default_port());
        let credentials = SshCredentials::new(
            self.username.read(cx).value().to_string(),
            SecretString::from(self.password.read(cx).value().to_string()),
            self.private_key
                .read(cx)
                .selected_value()
                .map(|v| v.to_string())
                .filter(|v| !v.trim().is_empty()),
            SecretString::from(self.passphrase.read(cx).value().to_string()),
        )
        .with_legacy_algorithms(self.legacy_algorithms)
        .with_post_quantum_only(self.post_quantum_only);
        let proxy = proxy_config(
            kind,
            self.proxy_host.read(cx).value().trim(),
            self.proxy_port.read(cx).value().trim(),
            self.proxy_username.read(cx).value().trim(),
            &self.proxy_password.read(cx).value(),
        );
        let baud_value = self
            .baud
            .read(cx)
            .value()
            .to_string()
            .parse()
            .unwrap_or(115_200);

        let ftp = matches!(kind, SessionKind::Ftp).then(|| self.ftp_target(cx));

        self.test_state = TestState::Testing;
        cx.notify();
        let rx = run_connection_test(
            kind,
            host_value,
            port_value,
            credentials,
            proxy,
            baud_value,
            ftp,
        );
        self.await_test(rx, cx);
    }

    pub(super) fn await_test(
        &mut self,
        rx: async_channel::Receiver<Result<String, String>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let outcome = match rx.recv().await {
                Ok(Ok(msg)) => TestState::Success(msg),
                Ok(Err(err)) => TestState::Failed(err),
                Err(_) => TestState::Failed("Connection test aborted".to_string()),
            };
            let _ = this.update(cx, |view, cx| {
                view.test_state = outcome;
                cx.notify();
            });
        })
        .detach();
    }
}

pub(super) fn proxy_config(
    kind: SessionKind,
    host: &str,
    port: &str,
    username: &str,
    password: &str,
) -> Option<ProxyConfig> {
    if host.is_empty()
        || !matches!(
            kind,
            SessionKind::Ssh | SessionKind::Sftp | SessionKind::Ftp | SessionKind::Telnet
        )
    {
        return None;
    }
    Some(ProxyConfig {
        host: host.to_string(),
        port: port.parse().unwrap_or_else(|_| default_proxy_port()),
        username: username.to_string(),
        password: SecretString::from(password),
    })
}

pub(super) fn run_connection_test(
    kind: SessionKind,
    host: String,
    port: u16,
    credentials: SshCredentials,
    proxy: Option<ProxyConfig>,
    baud_rate: u32,
    ftp: Option<crate::explorer::FtpTarget>,
) -> async_channel::Receiver<Result<String, String>> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let result = match kind {
            SessionKind::Local => Ok("Local shell needs no connection".to_string()),
            SessionKind::Serial => serialport::new(host.as_str(), baud_rate)
                .timeout(Duration::from_millis(1500))
                .open()
                .map(|_| format!("Opened {host} at {baud_rate} baud"))
                .map_err(|e| format!("Could not open {host}: {e}")),
            SessionKind::Telnet => stream_check(host, port, proxy),
            SessionKind::Rdp => tcp_check(&host, port),
            SessionKind::Ssh | SessionKind::Sftp => ssh_check(host, port, credentials, proxy),
            SessionKind::Ftp => match ftp {
                Some(target) => crate::explorer::check_ftp(target),
                None => Err("Missing FTP settings".to_string()),
            },
            SessionKind::S3 => Err("Missing S3 settings".to_string()),
        };
        let _ = tx.send_blocking(result);
    });
    rx
}

pub(super) fn stream_check(
    host: String,
    port: u16,
    proxy: Option<ProxyConfig>,
) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        crate::net::proxy::open_stream(&host, port, proxy.as_ref(), Duration::from_secs(5))
            .await
            .map_err(|e| e.to_string())?;
        Ok(match proxy {
            Some(proxy) => format!(
                "{host}:{port} is reachable through {}:{}",
                proxy.host, proxy.port
            ),
            None => format!("{host}:{port} is reachable"),
        })
    })
}

pub(super) fn tcp_check(host: &str, port: u16) -> Result<String, String> {
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Could not resolve {host}: {e}"))?
        .collect();
    let mut last_err = format!("Could not resolve {host}");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(5)) {
            Ok(_) => return Ok(format!("{host}:{port} is reachable")),
            Err(e) => last_err = format!("{host}:{port} unreachable: {e}"),
        }
    }
    Err(last_err)
}

pub(super) fn ssh_check(
    host: String,
    port: u16,
    credentials: SshCredentials,
    proxy: Option<ProxyConfig>,
) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let connect = crate::net::ssh::connect(host.clone(), port, credentials, proxy);
        match connect.await {
            Err(e) => Err(e.to_string()),
            Ok(handle) => {
                let _ = handle
                    .disconnect(russh::Disconnect::ByApplication, "", "")
                    .await;
                Ok(format!("Authenticated to {host}:{port}"))
            }
        }
    })
}
