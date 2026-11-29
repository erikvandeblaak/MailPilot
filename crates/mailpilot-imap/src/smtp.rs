//! SMTP submission with lettre (≥ 0.11.24, see RUSTSEC-2026-0561..0565).
//!
//! Outcome classification (the most important property — no double sending):
//! * Preparation or connection fails before any message data is sent → `Rejected`
//!   (nothing was sent; safe to try again later by a new, separately approved action).
//! * The server answers with an SMTP error code (4xx/5xx) → `Rejected` (not accepted).
//! * Anything else during the send (timeout, connection drop, TLS error mid-stream) →
//!   `Unknown`: the message may or may not have been accepted. MailPilot never retries
//!   this automatically; the action becomes `UnknownOutcome` and is reconciled by
//!   searching the Sent folder for the Message-ID.

use crate::imap::{SecretSource, Security};
use lettre::address::Envelope;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use mailpilot_core::provider::{MailSender, SendOutcome};
use secrecy::ExposeSecret;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    pub timeout: Duration,
    /// Pinned CA certificates (self-hosted servers); empty = OS trust store.
    pub extra_roots: Vec<rustls::pki_types::CertificateDer<'static>>,
}

pub struct SmtpSender {
    s: SmtpSettings,
    secrets: Arc<dyn SecretSource>,
}

impl SmtpSender {
    pub fn new(settings: SmtpSettings, secrets: Arc<dyn SecretSource>) -> Self {
        Self {
            s: settings,
            secrets,
        }
    }

    async fn transport(&self) -> std::result::Result<AsyncSmtpTransport<Tokio1Executor>, String> {
        let builder = if self.s.extra_roots.is_empty() {
            match self.s.security {
                Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&self.s.host),
                Security::Starttls => {
                    AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.s.host)
                }
            }
            .map_err(|e| format!("SMTP-verbinding kan niet worden ingesteld: {e}"))?
        } else {
            use lettre::transport::smtp::client::{
                Certificate, CertificateStore, Tls, TlsParameters,
            };
            // Pinned CA(s) only, verified with webpki (same semantics as IMAP).
            let mut p = TlsParameters::builder(self.s.host.clone())
                .certificate_store(CertificateStore::None);
            for c in &self.s.extra_roots {
                p = p.add_root_certificate(
                    Certificate::from_der(c.to_vec())
                        .map_err(|e| format!("Ongeldig CA-certificaat: {e}"))?,
                );
            }
            let params = p
                .build_rustls()
                .map_err(|e| format!("TLS kan niet worden ingesteld: {e}"))?;
            let tls = match self.s.security {
                Security::Tls => Tls::Wrapper(params),
                Security::Starttls => Tls::Required(params),
            };
            // `builder_dangerous` only means "no default TLS settings"; TLS is set explicitly
            // and verification stays enabled.
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(self.s.host.clone()).tls(tls)
        };
        let password = self.secrets.smtp_password().await.map_err(|e| e.message)?;
        let creds = Credentials::new(self.s.username.clone(), password.expose_secret().to_owned());
        drop(password);
        Ok(builder
            .port(self.s.port)
            .credentials(creds)
            .timeout(Some(self.s.timeout))
            .build())
    }

    /// Connect, TLS and authenticate without sending anything (for `doctor`).
    pub async fn check(&self) -> mailpilot_core::Result<()> {
        let t = self
            .transport()
            .await
            .map_err(mailpilot_core::MailPilotError::provider)?;
        match t.test_connection().await {
            Ok(true) => Ok(()),
            Ok(false) => Err(mailpilot_core::MailPilotError::network(format!(
                "SMTP-server {} reageert niet correct.",
                self.s.host
            ))),
            Err(e) => Err(classify_check_error(&self.s.host, &e)),
        }
    }
}

fn classify_check_error(
    host: &str,
    e: &lettre::transport::smtp::Error,
) -> mailpilot_core::MailPilotError {
    use mailpilot_core::{ErrorKind, MailPilotError};
    let text = mailpilot_core::redact::redact_secrets(&e.to_string()).into_owned();
    if e.is_permanent() && e.status().is_some_and(|c| c.to_string().starts_with("535")) {
        MailPilotError::auth(format!("Inloggen bij SMTP-server {host} is geweigerd.")).with_hint(
            "Controleer gebruikersnaam en wachtwoord ('mailpilot accounts password <account>').",
        )
    } else if e.is_tls() {
        MailPilotError::new(
            ErrorKind::Tls,
            format!("Beveiligde verbinding met {host} mislukt."),
        )
        .with_cause(text)
    } else if e.is_timeout() {
        MailPilotError::network(format!(
            "SMTP-server {host} reageert niet binnen de ingestelde tijd."
        ))
    } else {
        MailPilotError::network(format!("Kan geen verbinding maken met SMTP-server {host}."))
            .with_cause(text)
    }
}

/// Decide the outcome of a failed `send_raw` (after a successful pre-flight connection).
pub fn classify_send_error(e: &lettre::transport::smtp::Error) -> SendOutcome {
    let text = mailpilot_core::redact::redact_secrets(&e.to_string()).into_owned();
    if e.is_permanent() || e.is_transient() {
        SendOutcome::Rejected {
            reason: format!("De server weigerde het bericht: {text}"),
        }
    } else {
        SendOutcome::Unknown {
            reason: format!("Verbinding verbroken tijdens verzenden: {text}"),
        }
    }
}

#[async_trait::async_trait]
impl MailSender for SmtpSender {
    async fn send_raw(
        &self,
        envelope_from: &str,
        recipients: &[String],
        rfc5322: &[u8],
    ) -> SendOutcome {
        let rejected = |reason: String| SendOutcome::Rejected { reason };
        let from: Address = match envelope_from.parse() {
            Ok(a) => a,
            Err(e) => return rejected(format!("Ongeldig afzenderadres: {e}")),
        };
        let mut to = Vec::with_capacity(recipients.len());
        for r in recipients {
            match r.parse::<Address>() {
                Ok(a) => to.push(a),
                Err(e) => return rejected(format!("Ongeldig ontvangeradres: {e}")),
            }
        }
        let envelope = match Envelope::new(Some(from), to) {
            Ok(e) => e,
            Err(e) => return rejected(format!("Ongeldige envelop: {e}")),
        };
        // Defence in depth for RUSTSEC-2026-0561: the raw message must only contain CRLF.
        if has_bare_cr_or_lf(rfc5322) {
            return rejected(
                "Het bericht bevat ongeldige regeleinden; verzending geweigerd.".into(),
            );
        }
        let transport = match self.transport().await {
            Ok(t) => t,
            Err(e) => return rejected(e),
        };
        // Pre-flight: connect + TLS + AUTH before any message data leaves the machine.
        match transport.test_connection().await {
            Ok(true) => {}
            Ok(false) => return rejected("De SMTP-server is niet bereikbaar.".into()),
            Err(e) => return rejected(classify_check_error(&self.s.host, &e).render_nl()),
        }
        match transport.send_raw(&envelope, rfc5322).await {
            Ok(resp) => SendOutcome::Accepted {
                provider_id: resp
                    .message()
                    .next()
                    .map(|m| mailpilot_core::sanitize::for_terminal_line(m, 200)),
            },
            Err(e) => classify_send_error(&e),
        }
    }
}

/// True if the bytes contain a CR not followed by LF or an LF not preceded by CR.
pub fn has_bare_cr_or_lf(b: &[u8]) -> bool {
    b.iter().enumerate().any(|(i, c)| match c {
        b'\r' => b.get(i + 1) != Some(&b'\n'),
        b'\n' => i == 0 || b[i - 1] != b'\r',
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_line_endings_detected() {
        assert!(!has_bare_cr_or_lf(b"a\r\nb\r\n"));
        assert!(has_bare_cr_or_lf(b"a\nb"));
        assert!(has_bare_cr_or_lf(b"a\rb"));
        assert!(has_bare_cr_or_lf(b"\n"));
        assert!(has_bare_cr_or_lf(b"a\r\n.\rMAIL FROM:<x>"));
    }

    struct NoSecrets;
    #[async_trait::async_trait]
    impl SecretSource for NoSecrets {
        async fn imap_password(&self) -> mailpilot_core::Result<secrecy::SecretString> {
            Err(mailpilot_core::MailPilotError::credential_store("geen"))
        }
        async fn smtp_password(&self) -> mailpilot_core::Result<secrecy::SecretString> {
            Err(mailpilot_core::MailPilotError::credential_store(
                "Geen wachtwoord opgeslagen.",
            ))
        }
    }

    fn sender(port: u16) -> SmtpSender {
        SmtpSender::new(
            SmtpSettings {
                host: "127.0.0.1".into(),
                port,
                security: Security::Tls,
                username: "u".into(),
                timeout: Duration::from_secs(3),
                extra_roots: vec![],
            },
            Arc::new(NoSecrets),
        )
    }

    #[tokio::test]
    async fn missing_password_is_rejected_not_unknown() {
        let out = sender(1)
            .send_raw(
                "erik@example.nl",
                &["a@example.org".into()],
                b"Subject: x\r\n\r\nhoi\r\n",
            )
            .await;
        assert!(matches!(out, SendOutcome::Rejected { .. }), "{out:?}");
    }

    #[tokio::test]
    async fn invalid_addresses_and_bare_lf_are_rejected() {
        let s = sender(1);
        assert!(matches!(
            s.send_raw("not an address", &["a@example.org".into()], b"x\r\n")
                .await,
            SendOutcome::Rejected { .. }
        ));
        assert!(matches!(
            s.send_raw("e@example.nl", &["bad".into()], b"x\r\n").await,
            SendOutcome::Rejected { .. }
        ));
        assert!(matches!(
            s.send_raw("e@example.nl", &["a@example.org".into()], b"x\n.\nRSET\n")
                .await,
            SendOutcome::Rejected { .. }
        ));
    }
}
