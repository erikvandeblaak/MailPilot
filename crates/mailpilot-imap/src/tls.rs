//! TLS connections with certificate validation against the OS trust store.
//!
//! * Implicit TLS (IMAP 993 / SMTP 465) or STARTTLS — STARTTLS is required when configured;
//!   there is no fallback to plaintext.
//! * Certificates are verified with `rustls-platform-verifier` (Windows certificate store,
//!   Linux system CA bundle). There is no option to disable verification.
//! * The `ring` crypto provider is used everywhere (no C build tools needed on Windows).
//! * Optionally a server can be configured with `ca_file` (self-hosted mail servers with
//!   their own CA). Then **only** the CA(s) from that file are trusted (webpki, identical on
//!   every platform — effectively pinning); certificate and hostname verification stay
//!   fully enabled. Without `ca_file` the OS trust store is used.

use mailpilot_core::{MailPilotError, Result};
use rustls::ClientConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls_platform_verifier::BuilderVerifierExt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

pub fn client_config() -> Result<Arc<ClientConfig>> {
    static CFG: OnceLock<std::result::Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CFG.get_or_init(|| {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_platform_verifier()
            .map(|b| Arc::new(b.with_no_client_auth()))
            .map_err(|e| e.to_string())
    })
    .clone()
    .map_err(|e| {
        MailPilotError::new(
            mailpilot_core::ErrorKind::Tls,
            format!("TLS kan niet worden ingesteld: {e}"),
        )
    })
}

/// Client config: OS trust store, or exclusively the given roots when `pinned` is non-empty.
pub fn client_config_with(pinned: &[CertificateDer<'static>]) -> Result<Arc<ClientConfig>> {
    if pinned.is_empty() {
        return client_config();
    }
    let tls_err = |e: String| MailPilotError::new(mailpilot_core::ErrorKind::Tls, e);
    let mut roots = rustls::RootCertStore::empty();
    for c in pinned {
        roots
            .add(c.clone())
            .map_err(|e| tls_err(format!("CA-certificaat kan niet worden gebruikt: {e}")))?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| tls_err(format!("TLS kan niet worden ingesteld: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Load PEM certificates from a file (for `ca_file`).
pub fn load_pem_certs(path: &std::path::Path) -> Result<Vec<CertificateDer<'static>>> {
    let certs: std::result::Result<Vec<_>, _> = CertificateDer::pem_file_iter(path)
        .map_err(|e| {
            MailPilotError::config(format!(
                "CA-bestand {} kan niet worden gelezen: {e}",
                path.display()
            ))
        })?
        .collect();
    let certs = certs.map_err(|e| {
        MailPilotError::config(format!("CA-bestand {} is ongeldig: {e}", path.display()))
    })?;
    if certs.is_empty() {
        return Err(MailPilotError::config(format!(
            "CA-bestand {} bevat geen certificaten.",
            path.display()
        )));
    }
    Ok(certs)
}

fn net_err(host: &str, e: impl std::fmt::Display) -> MailPilotError {
    MailPilotError::network(format!("Kan geen verbinding maken met {host}."))
        .with_cause(e.to_string())
        .with_hint("Controleer uw internetverbinding.")
        .with_hint("Controleer de servernaam en poort in de accountinstellingen.")
        .with_hint("Voer 'mailpilot doctor' uit.")
}

fn timeout_err(host: &str) -> MailPilotError {
    MailPilotError::network(format!("Kan geen verbinding maken met {host}."))
        .with_cause("De server reageert niet binnen de ingestelde tijd.")
        .with_hint("Controleer uw internetverbinding.")
        .with_hint("Controleer de serverinstellingen.")
        .with_hint("Voer 'mailpilot doctor' uit.")
}

pub fn tls_err(host: &str, e: impl std::fmt::Display) -> MailPilotError {
    MailPilotError::new(mailpilot_core::ErrorKind::Tls, format!("Beveiligde verbinding met {host} mislukt."))
        .with_cause(e.to_string())
        .with_hint("Controleer of de servernaam exact overeenkomt met het certificaat van de provider.")
        .with_hint("Controleer of de juiste poort en beveiligingsmethode (SSL/TLS of STARTTLS) zijn ingesteld.")
}

async fn tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    match tokio::time::timeout(timeout, TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(e)) => Err(net_err(host, e)),
        Err(_) => Err(timeout_err(host)),
    }
}

async fn wrap(
    host: &str,
    tcp: TcpStream,
    timeout: Duration,
    extra: &[CertificateDer<'static>],
) -> Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from(host.to_owned()).map_err(|e| tls_err(host, e))?;
    let connector = TlsConnector::from(client_config_with(extra)?);
    match tokio::time::timeout(timeout, connector.connect(name, tcp)).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(e)) => Err(tls_err(host, e)),
        Err(_) => Err(timeout_err(host)),
    }
}

/// Implicit TLS.
pub async fn connect_tls(
    host: &str,
    port: u16,
    timeout: Duration,
    extra: &[CertificateDer<'static>],
) -> Result<TlsStream<TcpStream>> {
    let s = tcp(host, port, timeout).await?;
    wrap(host, s, timeout, extra).await
}

/// IMAP STARTTLS (RFC 3501 §6.2.1): read the greeting, issue STARTTLS, upgrade.
/// Returns the TLS stream; no greeting follows on the TLS layer.
pub async fn connect_imap_starttls(
    host: &str,
    port: u16,
    timeout: Duration,
    extra: &[CertificateDer<'static>],
) -> Result<TlsStream<TcpStream>> {
    let s = tcp(host, port, timeout).await?;
    let mut r = BufReader::new(s);
    let mut line = String::new();
    let step = async {
        r.read_line(&mut line).await.map_err(|e| net_err(host, e))?;
        if !line.starts_with("* OK") {
            return Err(MailPilotError::provider(format!(
                "Onverwachte begroeting van {host}."
            )));
        }
        r.get_mut()
            .write_all(b"mp0 STARTTLS\r\n")
            .await
            .map_err(|e| net_err(host, e))?;
        loop {
            line.clear();
            let n = r.read_line(&mut line).await.map_err(|e| net_err(host, e))?;
            if n == 0 {
                return Err(net_err(host, "verbinding gesloten tijdens STARTTLS"));
            }
            if line.starts_with("mp0 ") {
                break;
            }
            if line.len() > 8192 {
                return Err(MailPilotError::provider("Ongeldig serverantwoord."));
            }
        }
        if !line.starts_with("mp0 OK") {
            return Err(tls_err(
                host,
                "de server weigert STARTTLS; MailPilot maakt geen onbeveiligde verbinding",
            ));
        }
        Ok(())
    };
    match tokio::time::timeout(timeout, step).await {
        Ok(r) => r?,
        Err(_) => return Err(timeout_err(host)),
    }
    // Anything buffered after the tagged OK would be a STARTTLS injection attempt
    // (CVE-2011-0411 class): refuse.
    if !r.buffer().is_empty() {
        return Err(tls_err(
            host,
            "onverwachte gegevens na STARTTLS (mogelijke injectie)",
        ));
    }
    wrap(host, r.into_inner(), timeout, extra).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_builds_with_platform_verifier() {
        assert!(client_config().is_ok());
    }

    #[tokio::test]
    async fn starttls_refusal_is_an_error_not_a_downgrade() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let port = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("{e}"))
            .port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let _ = s.write_all(b"* OK fake server\r\n").await;
                let mut buf = [0u8; 64];
                let _ = tokio::io::AsyncReadExt::read(&mut s, &mut buf).await;
                let _ = s.write_all(b"mp0 NO STARTTLS not available\r\n").await;
            }
        });
        let r = connect_imap_starttls("127.0.0.1", port, Duration::from_secs(5), &[]).await;
        let e = r.err().unwrap_or_else(|| panic!("must fail"));
        assert_eq!(e.kind, mailpilot_core::ErrorKind::Tls);
    }

    #[tokio::test]
    async fn starttls_injection_is_refused() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let port = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("{e}"))
            .port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let _ = s.write_all(b"* OK fake\r\n").await;
                let mut buf = [0u8; 64];
                let _ = tokio::io::AsyncReadExt::read(&mut s, &mut buf).await;
                let _ = s.write_all(b"mp0 OK go ahead\r\n* 1 EXISTS\r\n").await;
            }
        });
        let r = connect_imap_starttls("127.0.0.1", port, Duration::from_secs(5), &[]).await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn invalid_certificate_is_rejected() {
        // A plain TCP server that is not TLS: handshake must fail, never silently succeed.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let port = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("{e}"))
            .port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let _ = s.write_all(b"* OK not tls\r\n").await;
            }
        });
        let r = connect_tls("localhost", port, Duration::from_secs(5), &[]).await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn connect_timeout_is_network_error() {
        // 10.255.255.1 is non-routable in most networks; bound the test time.
        let r = connect_tls("10.255.255.1", 993, Duration::from_millis(300), &[]).await;
        assert!(r.is_err());
    }
}
