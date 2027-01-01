//! Single-purpose HTTPS client. Trust only the configured relay certificate/CA.
use super::{Kind, Registration};
use axum::http::StatusCode;
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, ServerName},
};
use serde_json::json;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use tokio_rustls::TlsConnector;
use url::{Position, Url};

const ENDPOINT: &str = "RPI_WORK_PUSH_ORIGIN";
const CREDENTIAL: &str = "RPI_WORK_PUSH_SECRET";
const CA: &str = "RPI_WORK_PUSH_CA_DER";
const CONFIG_ERROR: &str = "push.invalidConfig";
const RESOLVE_TTL: &str = "RPI_WORK_PUSH_RESOLVE_TTL_SECONDS";
const MAX_RESOLVE_SECONDS: u64 = 15 * 60;
const TIMEOUT: Duration = Duration::from_secs(8);

pub(crate) struct Relay {
    host: String,
    port: u16,
    authority: String,
    credential: String,
    tls: TlsConnector,
    pub(super) resolve_ttl: Duration,
}

fn resolve_ttl(value: &str) -> Option<Duration> {
    value
        .parse::<u64>()
        .ok()
        .filter(|s| (1..=MAX_RESOLVE_SECONDS).contains(s))
        .map(Duration::from_secs)
}

impl Relay {
    pub(crate) fn configured() -> Result<Option<Self>, String> {
        if std::env::var_os(ENDPOINT).is_none() {
            return Ok(None);
        }
        let read = |key: &str| std::env::var(key).map_err(|_| CONFIG_ERROR.to_owned());
        let path = std::path::PathBuf::from(read(CA)?);
        if !path.is_absolute() {
            return Err(CONFIG_ERROR.into());
        }
        let der = std::fs::read(path).map_err(|_| CONFIG_ERROR.to_owned())?;
        let mut relay = Self::new(&read(ENDPOINT)?, read(CREDENTIAL)?, der)
            .ok_or_else(|| CONFIG_ERROR.to_owned())?;
        if std::env::var_os(RESOLVE_TTL).is_some() {
            relay.resolve_ttl =
                resolve_ttl(&read(RESOLVE_TTL)?).ok_or_else(|| CONFIG_ERROR.to_owned())?;
        }
        Ok(Some(relay))
    }

    pub(super) fn new(origin: &str, credential: String, der: Vec<u8>) -> Option<Self> {
        let url = Url::parse(origin).ok()?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
            || credential.len() != 64
            || !credential.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let host = url.host()?.to_string().trim_matches(['[', ']']).to_owned();
        ServerName::try_from(host.as_str()).ok()?;
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(der)).ok()?;
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_protocol_versions(&[&rustls::version::TLS13])
                .ok()?
                .with_root_certificates(roots)
                .with_no_client_auth();
        Some(Self {
            host,
            port: url.port_or_known_default()?,
            authority: url[Position::BeforeHost..Position::AfterPort].to_owned(),
            credential,
            tls: TlsConnector::from(Arc::new(config)),
            resolve_ttl: Duration::from_secs(MAX_RESOLVE_SECONDS),
        })
    }

    pub(super) async fn deliver(
        &self,
        device: &Registration,
        kind: Kind,
        event_id: &str,
    ) -> StatusCode {
        // Ambiguous failures must not replay an alert. 410 retires this token only.
        tokio::time::timeout(TIMEOUT, self.post(device, kind, event_id))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(StatusCode::BAD_GATEWAY)
    }

    async fn post(
        &self,
        device: &Registration,
        kind: Kind,
        event_id: &str,
    ) -> io::Result<StatusCode> {
        let tcp = TcpStream::connect((self.host.as_str(), self.port)).await?;
        let name =
            ServerName::try_from(self.host.clone()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut tls = self.tls.connect(name, tcp).await?;
        let body = json!({"provider":device.provider,"token":device.token,"kind":kind,
            "eventId":event_id,
            "language":device.language,"sound":device.sound})
        .to_string();
        let wire = format!(
            "POST /v1/push HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.authority,
            self.credential,
            body.len()
        );
        tls.write_all(wire.as_bytes()).await?;
        tls.flush().await?;
        // The relay returns an empty HTTP/1.1 response. Never read/log arbitrary bodies.
        let mut prefix = [0; 13];
        tls.read_exact(&mut prefix).await?;
        if !prefix.starts_with(b"HTTP/1.1 ") || prefix[12] != b' ' {
            return Err(io::ErrorKind::InvalidData.into());
        }
        StatusCode::from_bytes(&prefix[9..12]).map_err(|_| io::ErrorKind::InvalidData.into())
    }
}

#[test]
fn resolve_ttl_can_only_shorten_the_retention_limit() {
    assert_eq!(resolve_ttl("1"), Some(Duration::from_secs(1)));
    assert_eq!(resolve_ttl("900"), Some(Duration::from_secs(900)));
    for invalid in ["", "0", "-1", "901", "unknown"] {
        assert_eq!(resolve_ttl(invalid), None);
    }
}
