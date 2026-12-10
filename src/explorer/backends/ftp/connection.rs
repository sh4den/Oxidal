use std::net::IpAddr;

use secrecy::ExposeSecret as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

use crate::config::session::FtpSecurity;
use crate::explorer::backends::sftp::{CHUNK_SIZE, RECONNECT_ATTEMPTS, reconnect_delay};
use crate::explorer::{FileEntry, FileEvent, RemoteCommand, join_remote, parent_remote};
use crate::net::proxy::{self, ProxyConfig, Stream};
use crate::security::certs::{self};

use super::control::{Control, Features, parse_features};
use super::listing::{
    parse_epsv, parse_list_line, parse_listing, parse_mlsd_line, parse_pasv, parse_pwd,
    plain_absolute,
};
use super::tls::{Tls, UntrustedCertificate};
use super::worker::refresh;
use super::{CONNECT_TIMEOUT, DATA_TIMEOUT, DRAIN_TIMEOUT, FtpTarget, MAX_LISTING, QUIT_TIMEOUT};

pub(super) enum PendingData {
    Connected(Box<dyn Stream>),
    Listening(TcpListener),
}

pub(super) struct Connection {
    pub(super) control: Control,
    pub(super) tls: Option<Tls>,
    features: Features,
    host: String,
    proxy: Option<ProxyConfig>,
    active_mode: bool,
    local_ip: Option<IpAddr>,
}

pub(super) async fn connect(
    host: &str,
    port: u16,
    proxy: Option<&ProxyConfig>,
) -> anyhow::Result<(Box<dyn Stream>, Option<IpAddr>)> {
    if proxy.is_some() {
        let stream = proxy::open_stream(host, port, proxy, CONNECT_TIMEOUT).await?;
        return Ok((stream, None));
    }
    let stream = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port))).await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => anyhow::bail!("Could not reach {host}:{port}: {e}"),
        Err(_) => anyhow::bail!("Timed out connecting to {host}:{port}"),
    };
    let _ = stream.set_nodelay(true);
    let local_ip = stream.local_addr().ok().map(|addr| addr.ip());
    Ok((Box::new(stream), local_ip))
}

pub(super) async fn open(target: &FtpTarget) -> anyhow::Result<Connection> {
    match open_once(target).await {
        Err(err) => match err.downcast_ref::<UntrustedCertificate>() {
            Some(UntrustedCertificate(failure)) => {
                certs::confirm(&target.host, target.port, failure)
                    .await
                    .map_err(anyhow::Error::msg)?;
                open_once(target).await
            }
            None => Err(err),
        },
        ok => ok,
    }
}

pub(super) async fn open_once(target: &FtpTarget) -> anyhow::Result<Connection> {
    if target.active_mode && target.proxy.is_some() {
        anyhow::bail!(
            "Active mode needs the server to connect back to this computer, which can't \
             happen through a SOCKS5 proxy. Switch the session to passive mode."
        );
    }

    let (stream, local_ip) = connect(&target.host, target.port, target.proxy.as_ref()).await?;
    let tls = match target.security {
        FtpSecurity::None => None,
        FtpSecurity::Explicit | FtpSecurity::Implicit => Some(Tls::new(target)?),
    };

    let mut control = match (&tls, target.security) {
        (Some(tls), FtpSecurity::Implicit) => Control::new(tls.wrap(stream).await?),
        _ => Control::new(stream),
    };

    let mut greeting = control.read_reply().await?;
    while greeting.code == 120 {
        greeting = control.read_reply().await?;
    }
    greeting.expect(|code| code == 220)?;

    if let (Some(tls), FtpSecurity::Explicit) = (&tls, target.security) {
        let reply = control.command("AUTH TLS").await?;
        if reply.code != 234 {
            anyhow::bail!(
                "{}:{} doesn't offer TLS ({}). Use \"No encryption\" only if you accept that \
                 the password and files travel in the clear.",
                target.host,
                target.port,
                reply.message()
            );
        }
        control = control.upgrade(tls).await?;
    }

    if tls.is_some() {
        control.command("PBSZ 0").await?.completed()?;
        control.command("PROT P").await?.completed()?;
    }

    let user = control
        .command(&format!("USER {}", target.login_user()))
        .await?;
    match user.code {
        230 | 202 => {}
        331 => {
            let password = target.login_password();
            let reply = control
                .command(&Zeroizing::new(format!(
                    "PASS {}",
                    password.expose_secret()
                )))
                .await?;
            match reply.code {
                230 | 202 => {}
                332 => anyhow::bail!("The server asks for an account, which isn't supported"),
                _ => anyhow::bail!("Login refused: {}", reply.message()),
            }
        }
        332 => anyhow::bail!("The server asks for an account, which isn't supported"),
        _ => anyhow::bail!("Login refused: {}", user.message()),
    }

    let features = match control.command("FEAT").await? {
        reply if reply.code == 211 => parse_features(&reply),
        _ => Features::default(),
    };
    if features.utf8 {
        let _ = control.command("OPTS UTF8 ON").await?;
    }
    control.command("TYPE I").await?.completed()?;

    Ok(Connection {
        control,
        tls,
        features,
        host: target.host.clone(),
        proxy: target.proxy.clone(),
        active_mode: target.active_mode,
        local_ip,
    })
}

impl Connection {
    pub(super) async fn close(mut self) {
        let _ = tokio::time::timeout(QUIT_TIMEOUT, self.control.command("QUIT")).await;
        let _ = tokio::time::timeout(QUIT_TIMEOUT, self.control.reader.get_mut().shutdown()).await;
    }

    pub(super) async fn answers(&mut self) -> bool {
        !self.control.broken
            && matches!(self.control.command("NOOP").await, Ok(reply) if reply.class() == 2)
    }

    pub(super) async fn pwd(&mut self) -> anyhow::Result<String> {
        let reply = self.control.command("PWD").await?.expect(|c| c == 257)?;
        parse_pwd(&reply.text).ok_or_else(|| anyhow::anyhow!("Couldn't read the current folder"))
    }

    pub(super) async fn passive_port(&mut self) -> anyhow::Result<u16> {
        if !self.features.epsv_refused {
            let reply = self.control.command("EPSV").await?;
            if reply.code == 229 {
                return parse_epsv(&reply.text)
                    .ok_or_else(|| anyhow::anyhow!("Unexpected EPSV reply: {}", reply.text));
            }
            if self.control.broken {
                anyhow::bail!(reply.message());
            }
            self.features.epsv_refused = true;
        }
        let reply = self.control.command("PASV").await?.expect(|c| c == 227)?;
        parse_pasv(&reply.text)
            .ok_or_else(|| anyhow::anyhow!("Unexpected PASV reply: {}", reply.text))
    }

    pub(super) async fn announce_port(&mut self, listener: &TcpListener) -> anyhow::Result<()> {
        let addr = listener.local_addr()?;
        if !self.features.eprt_refused {
            let family = if addr.is_ipv4() { 1 } else { 2 };
            let reply = self
                .control
                .command(&format!("EPRT |{family}|{}|{}|", addr.ip(), addr.port()))
                .await?;
            if reply.class() == 2 {
                return Ok(());
            }
            if addr.is_ipv6() || self.control.broken {
                anyhow::bail!("The server refused active mode: {}", reply.message());
            }
            self.features.eprt_refused = true;
        }
        let IpAddr::V4(ip) = addr.ip() else {
            anyhow::bail!("Active mode over IPv6 needs EPRT, which the server refused");
        };
        let [a, b, c, d] = ip.octets();
        let port = addr.port();
        self.control
            .command(&format!(
                "PORT {a},{b},{c},{d},{},{}",
                port >> 8,
                port & 0xff
            ))
            .await?
            .completed()
            .map_err(|e| anyhow::anyhow!("The server refused active mode: {e}"))?;
        Ok(())
    }

    pub(super) async fn prepare_data(&mut self) -> anyhow::Result<PendingData> {
        if self.active_mode {
            let ip = self
                .local_ip
                .ok_or_else(|| anyhow::anyhow!("Couldn't tell which address to listen on"))?;
            let listener = TcpListener::bind((ip, 0)).await?;
            self.announce_port(&listener).await?;
            Ok(PendingData::Listening(listener))
        } else {
            let port = self.passive_port().await?;
            let (stream, _) = connect(&self.host, port, self.proxy.as_ref())
                .await
                .map_err(|e| anyhow::anyhow!("Couldn't open the data connection: {e}"))?;
            Ok(PendingData::Connected(stream))
        }
    }

    pub(super) async fn start_transfer(&mut self, command: &str) -> anyhow::Result<DataStream> {
        let pending = self.prepare_data().await?;
        self.control.send(command).await?;

        let tls = self.tls.clone();
        let task = tokio::spawn(async move {
            let stream: Box<dyn Stream> = match pending {
                PendingData::Connected(stream) => stream,
                PendingData::Listening(listener) => {
                    match tokio::time::timeout(DATA_TIMEOUT, listener.accept()).await {
                        Ok(Ok((stream, _))) => Box::new(stream),
                        Ok(Err(err)) => return Err(anyhow::Error::from(err)),
                        Err(_) => anyhow::bail!(
                            "The server never connected back. Active mode doesn't work \
                             behind most routers and firewalls; try passive mode."
                        ),
                    }
                }
            };
            match tls {
                Some(tls) => tls.wrap(stream).await.map_err(|err| {
                    if err.is::<UntrustedCertificate>() {
                        anyhow::anyhow!("The data connection presented an untrusted certificate")
                    } else {
                        err
                    }
                }),
                None => Ok(stream),
            }
        });

        let reply = match self.control.read_reply().await {
            Ok(reply) => reply,
            Err(err) => {
                task.abort();
                return Err(err);
            }
        };
        let finished = match reply.class() {
            1 => false,
            2 => true,
            _ => {
                task.abort();
                return Err(anyhow::anyhow!(reply.message()));
            }
        };
        let stream = match task.await {
            Ok(result) => result?,
            Err(err) => anyhow::bail!("The data connection failed: {err}"),
        };
        Ok(DataStream { stream, finished })
    }

    pub(super) async fn finish(&mut self, data: DataStream) -> anyhow::Result<()> {
        let DataStream {
            mut stream,
            finished,
        } = data;
        let _ = tokio::time::timeout(DATA_TIMEOUT, stream.shutdown()).await;
        let drain = async {
            let mut sink = [0u8; 4096];
            while matches!(stream.read(&mut sink).await, Ok(n) if n > 0) {}
        };
        let _ = tokio::time::timeout(DRAIN_TIMEOUT, drain).await;
        drop(stream);
        if !finished {
            self.control.read_reply().await?.completed()?;
        }
        Ok(())
    }

    pub(super) async fn abandon(&mut self, data: DataStream) {
        drop(data.stream);
        if !data.finished {
            let _ = self.control.read_reply().await;
        }
    }

    pub(super) async fn retrieve_all(
        &mut self,
        command: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<u8>> {
        let mut data = self.start_transfer(command).await?;
        let mut bytes = Vec::new();
        let mut chunk = vec![0u8; CHUNK_SIZE];
        loop {
            match read_data(&mut data.stream, &mut chunk).await {
                Ok(0) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&chunk[..n]);
                    if bytes.len() > limit {
                        self.abandon(data).await;
                        anyhow::bail!("The listing is too large");
                    }
                }
                Err(err) => {
                    self.abandon(data).await;
                    return Err(err);
                }
            }
        }
        self.finish(data).await?;
        Ok(bytes)
    }

    pub(super) async fn read_dir(
        &mut self,
        path: &str,
    ) -> anyhow::Result<(String, Vec<FileEntry>)> {
        let (dir, mut entries) = self.read_dir_unsorted(path).await?;
        crate::explorer::sort_entries(&mut entries);
        entries.shrink_to_fit();
        Ok((dir, entries))
    }

    pub(super) async fn read_dir_unsorted(
        &mut self,
        path: &str,
    ) -> anyhow::Result<(String, Vec<FileEntry>)> {
        let direct = if self.features.mlsd {
            plain_absolute(path)
        } else {
            None
        };
        let is_direct = direct.is_some();
        let dir = match direct {
            Some(dir) => dir,
            None => {
                self.control
                    .command(&format!("CWD {path}"))
                    .await?
                    .completed()?;
                self.pwd().await.unwrap_or_else(|_| path.to_string())
            }
        };

        let entries = if self.features.mlsd {
            let command = if is_direct {
                format!("MLSD {dir}")
            } else {
                "MLSD".to_string()
            };
            let raw = self.retrieve_all(&command, MAX_LISTING).await?;
            parse_listing(&raw, parse_mlsd_line)
        } else {
            let raw = if self.features.list_all_refused {
                self.retrieve_all("LIST", MAX_LISTING).await?
            } else {
                match self.retrieve_all("LIST -a", MAX_LISTING).await {
                    Ok(raw) => raw,
                    Err(_) if !self.control.broken => {
                        self.features.list_all_refused = true;
                        self.retrieve_all("LIST", MAX_LISTING).await?
                    }
                    Err(err) => return Err(err),
                }
            };
            let today = jiff::Timestamp::now()
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .date();
            parse_listing(&raw, |line| parse_list_line(line, today))
        };

        let entries: Vec<FileEntry> = entries
            .into_iter()
            .filter(|entry| entry.name != "." && entry.name != "..")
            .map(|mut entry| {
                entry.path = join_remote(&dir, &entry.name);
                entry
            })
            .collect();
        Ok((dir, entries))
    }

    pub(super) async fn exists(&mut self, path: &str) -> anyhow::Result<bool> {
        if self.features.mlsd {
            let reply = self.control.command(&format!("MLST {path}")).await?;
            match reply.code {
                250 => return Ok(true),
                550 => return Ok(false),
                _ => {}
            }
        }
        let parent = parent_remote(path);
        let name = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(path);
        let (_, entries) = self.read_dir_unsorted(&parent).await?;
        Ok(entries.iter().any(|entry| entry.name == name))
    }

    pub(super) async fn size(&mut self, path: &str) -> Option<u64> {
        if !self.features.size {
            return None;
        }
        let reply = self.control.command(&format!("SIZE {path}")).await.ok()?;
        if reply.code != 213 {
            return None;
        }
        reply.text.get(4..)?.trim().parse().ok()
    }

    pub(super) async fn rename(&mut self, from: &str, to: &str) -> anyhow::Result<()> {
        self.control
            .command(&format!("RNFR {from}"))
            .await?
            .expect(|c| c == 350)?;
        self.control
            .command(&format!("RNTO {to}"))
            .await?
            .completed()?;
        Ok(())
    }

    pub(super) async fn simple(&mut self, command: String) -> anyhow::Result<()> {
        self.control.command(&command).await?.completed()?;
        Ok(())
    }
}

pub(super) struct DataStream {
    pub(super) stream: Box<dyn Stream>,
    finished: bool,
}

pub(super) async fn read_data(
    stream: &mut Box<dyn Stream>,
    buf: &mut [u8],
) -> anyhow::Result<usize> {
    match tokio::time::timeout(DATA_TIMEOUT, stream.read(buf)).await {
        Ok(Ok(n)) => Ok(n),
        Ok(Err(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => Ok(0),
        Ok(Err(err)) => Err(err.into()),
        Err(_) => anyhow::bail!("The data connection stalled"),
    }
}

pub(super) async fn write_data(stream: &mut Box<dyn Stream>, buf: &[u8]) -> anyhow::Result<()> {
    match tokio::time::timeout(DATA_TIMEOUT, stream.write_all(buf)).await {
        Ok(result) => Ok(result?),
        Err(_) => anyhow::bail!("The data connection stalled"),
    }
}

pub(super) async fn reconnect(
    target: &FtpTarget,
    current_dir: &mut String,
    out_tx: &async_channel::Sender<FileEvent>,
    cmd_rx: &async_channel::Receiver<RemoteCommand>,
) -> anyhow::Result<Connection> {
    let mut last_err = anyhow::anyhow!("the connection was lost");
    for attempt in 0..RECONNECT_ATTEMPTS {
        let _ = out_tx
            .send(FileEvent::Reconnecting(format!(
                "Connection lost, reconnecting (attempt {} of {RECONNECT_ATTEMPTS})...",
                attempt + 1
            )))
            .await;
        match open(target).await {
            Ok(mut connection) => {
                refresh(&mut connection, current_dir, out_tx).await;
                return Ok(connection);
            }
            Err(err) => last_err = err,
        }
        if cmd_rx.is_closed() {
            break;
        }
        tokio::time::sleep(reconnect_delay(attempt)).await;
    }
    Err(anyhow::anyhow!(
        "Lost the connection to {}:{} and couldn't reconnect: {last_err}",
        target.host,
        target.port
    ))
}
