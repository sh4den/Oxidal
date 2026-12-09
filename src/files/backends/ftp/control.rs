use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use zeroize::Zeroizing;

use crate::net::proxy::Stream;

use super::tls::Tls;
use super::{MAX_LINE, REPLY_TIMEOUT};

pub(super) struct Reply {
    pub(super) code: u16,
    pub(super) text: String,
}

impl Reply {
    pub(super) fn class(&self) -> u16 {
        self.code / 100
    }

    pub(super) fn message(&self) -> String {
        let last = self.text.lines().last().unwrap_or_default();
        let message = last.get(4..).unwrap_or_default().trim();
        if message.is_empty() {
            self.code.to_string()
        } else {
            format!("{message} ({})", self.code)
        }
    }

    pub(super) fn expect(self, accepted: impl Fn(u16) -> bool) -> anyhow::Result<Reply> {
        if accepted(self.code) {
            Ok(self)
        } else {
            Err(anyhow::anyhow!(self.message()))
        }
    }

    pub(super) fn completed(self) -> anyhow::Result<Reply> {
        self.expect(|code| code / 100 == 2)
    }
}

pub(super) struct Control {
    pub(super) reader: BufReader<Box<dyn Stream>>,
    pub(super) broken: bool,
}

impl Control {
    pub(super) fn new(stream: Box<dyn Stream>) -> Self {
        Self {
            reader: BufReader::new(stream),
            broken: false,
        }
    }

    pub(super) async fn read_line(&mut self) -> anyhow::Result<String> {
        let mut line = Vec::new();
        let mut limited = (&mut self.reader).take(MAX_LINE);
        let read = limited.read_until(b'\n', &mut line);
        match tokio::time::timeout(REPLY_TIMEOUT, read).await {
            Ok(Ok(0)) => anyhow::bail!("The server closed the connection"),
            Ok(Ok(_)) => {}
            Ok(Err(err)) => return Err(err.into()),
            Err(_) => anyhow::bail!("The server stopped answering"),
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    pub(super) async fn read_reply_inner(&mut self) -> anyhow::Result<Reply> {
        let first = self.read_line().await?;
        let code = parse_code(&first)
            .ok_or_else(|| anyhow::anyhow!("Unexpected reply from the server: {first}"))?;
        let mut text = first.clone();
        if first.as_bytes().get(3) == Some(&b'-') {
            let terminator = format!("{code} ");
            loop {
                let line = self.read_line().await?;
                text.push('\n');
                text.push_str(&line);
                if line.starts_with(&terminator) || line == code.to_string() {
                    break;
                }
            }
        }
        Ok(Reply { code, text })
    }

    pub(super) async fn read_reply(&mut self) -> anyhow::Result<Reply> {
        let reply = self.read_reply_inner().await;
        match &reply {
            Err(_) => self.broken = true,
            Ok(reply) if reply.code == 421 => self.broken = true,
            Ok(_) => {}
        }
        reply
    }

    pub(super) async fn send(&mut self, command: &str) -> anyhow::Result<()> {
        if command.contains(['\r', '\n']) {
            anyhow::bail!("Names containing line breaks can't be used over FTP");
        }
        let line = Zeroizing::new(format!("{command}\r\n"));
        let write = async {
            let stream = self.reader.get_mut();
            stream.write_all(line.as_bytes()).await?;
            stream.flush().await
        };
        match tokio::time::timeout(REPLY_TIMEOUT, write).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(err)) => {
                self.broken = true;
                Err(err.into())
            }
            Err(_) => {
                self.broken = true;
                anyhow::bail!("The server stopped accepting commands")
            }
        }
    }

    pub(super) async fn command(&mut self, command: &str) -> anyhow::Result<Reply> {
        self.send(command).await?;
        self.read_reply().await
    }

    pub(super) async fn is_closed(&mut self) -> bool {
        if self.broken {
            return true;
        }
        match tokio::time::timeout(Duration::ZERO, self.reader.fill_buf()).await {
            Err(_) => false,
            Ok(Ok([])) | Ok(Err(_)) => {
                self.broken = true;
                true
            }
            Ok(Ok(_)) => {
                let _ = self.read_reply().await;
                self.broken = true;
                true
            }
        }
    }

    pub(super) async fn upgrade(self, tls: &Tls) -> anyhow::Result<Control> {
        if !self.reader.buffer().is_empty() {
            anyhow::bail!("The server sent unexpected data before the TLS handshake");
        }
        let stream = tls.wrap(self.reader.into_inner()).await?;
        Ok(Control::new(stream))
    }
}

pub(super) fn parse_code(line: &str) -> Option<u16> {
    let digits = line.get(..3)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match line.as_bytes().get(3) {
        None | Some(b' ' | b'-') => digits.parse().ok(),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Features {
    pub(super) mlsd: bool,
    pub(super) utf8: bool,
    pub(super) size: bool,
    pub(super) epsv_refused: bool,
    pub(super) eprt_refused: bool,
    pub(super) list_all_refused: bool,
}

pub(super) fn parse_features(reply: &Reply) -> Features {
    let mut features = Features::default();
    for line in reply.text.lines().skip(1) {
        let feature = line.trim().to_ascii_uppercase();
        let name = feature.split_whitespace().next().unwrap_or_default();
        match name {
            "MLSD" | "MLST" => features.mlsd = true,
            "UTF8" => features.utf8 = true,
            "SIZE" => features.size = true,
            _ => {}
        }
    }
    features
}
