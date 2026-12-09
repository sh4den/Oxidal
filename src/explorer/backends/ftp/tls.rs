use std::sync::Arc;

use rustls::pki_types::ServerName;
use tokio_rustls::TlsConnector;

use crate::net::proxy::Stream;
use crate::security::certs::{self, CertificateFailure, PinningVerifier};

use super::{CONNECT_TIMEOUT, FtpTarget};

#[derive(Debug)]
pub(super) struct UntrustedCertificate(pub(super) CertificateFailure);

impl std::fmt::Display for UntrustedCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "The server's TLS certificate is not trusted. {}",
            self.0.reason
        )
    }
}

impl std::error::Error for UntrustedCertificate {}

#[derive(Clone)]
pub(super) struct Tls {
    connector: TlsConnector,
    verifier: Arc<PinningVerifier>,
    name: ServerName<'static>,
}

impl Tls {
    pub(super) fn new(target: &FtpTarget) -> anyhow::Result<Self> {
        let (config, verifier) = certs::client_config(&target.host, target.port)?;
        let name = ServerName::try_from(target.host.clone())
            .map_err(|_| anyhow::anyhow!("{} is not a valid TLS server name", target.host))?;
        Ok(Self {
            connector: TlsConnector::from(config),
            verifier,
            name,
        })
    }

    pub(super) async fn wrap(&self, stream: Box<dyn Stream>) -> anyhow::Result<Box<dyn Stream>> {
        let _ = self.verifier.take_failure();
        let handshake = self.connector.connect(self.name.clone(), stream);
        match tokio::time::timeout(CONNECT_TIMEOUT, handshake).await {
            Ok(Ok(stream)) => Ok(Box::new(stream)),
            Ok(Err(err)) => match self.verifier.take_failure() {
                Some(failure) => Err(UntrustedCertificate(failure).into()),
                None => Err(anyhow::anyhow!("TLS handshake failed: {err}")),
            },
            Err(_) => Err(anyhow::anyhow!("Timed out during the TLS handshake")),
        }
    }
}
