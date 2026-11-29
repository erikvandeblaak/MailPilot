//! Wiring of provider adapters (ports & adapters). Tests inject a mock factory.

use crate::config::{AccountConfig, TlsMode};
use crate::credentials::{CredentialStore, SecretKind};
use mailpilot_core::ids::ProviderKind;
use mailpilot_core::provider::{MailProvider, MailSender};
use mailpilot_core::{AccountId, MailPilotError, Result};
use mailpilot_imap::{
    FolderHints, ImapProvider, ImapSettings, SecretSource, Security, SmtpSender, SmtpSettings,
};
use secrecy::SecretString;
use std::sync::Arc;
use std::time::Duration;

pub trait ProviderFactory: Send + Sync {
    fn provider(
        &self,
        id: &AccountId,
        cfg: &AccountConfig,
        timeout: Duration,
    ) -> Result<Arc<dyn MailProvider>>;
    fn sender(
        &self,
        id: &AccountId,
        cfg: &AccountConfig,
        timeout: Duration,
    ) -> Result<Arc<dyn MailSender>>;
}

/// Reads passwords from the credential store on demand (never cached by MailPilot).
struct StoreSecrets {
    store: Arc<dyn CredentialStore>,
    account: AccountId,
}

impl StoreSecrets {
    async fn get(&self, kind: SecretKind) -> Result<SecretString> {
        crate::credentials::get_blocking(self.store.clone(), self.account.clone(), kind)
            .await?
            .ok_or_else(|| {
                MailPilotError::auth(format!(
                    "Er is geen {} opgeslagen voor account '{}'.",
                    kind.label_nl(),
                    self.account
                ))
                .with_hint(format!(
                    "Stel het in met 'mailpilot accounts password {}'.",
                    self.account
                ))
            })
    }
}

#[async_trait::async_trait]
impl SecretSource for StoreSecrets {
    async fn imap_password(&self) -> Result<SecretString> {
        self.get(SecretKind::ImapPassword).await
    }
    async fn smtp_password(&self) -> Result<SecretString> {
        // Most providers use the same password for SMTP; fall back to the IMAP password.
        match self.get(SecretKind::SmtpPassword).await {
            Ok(p) => Ok(p),
            Err(_) => self.get(SecretKind::ImapPassword).await,
        }
    }
}

fn roots(
    s: &crate::config::ServerConfig,
) -> Result<Vec<rustls_pki_types::CertificateDer<'static>>> {
    match &s.ca_file {
        Some(f) => mailpilot_imap::tls::load_pem_certs(std::path::Path::new(f)),
        None => Ok(vec![]),
    }
}

fn sec(t: TlsMode) -> Security {
    match t {
        TlsMode::Tls => Security::Tls,
        TlsMode::Starttls => Security::Starttls,
    }
}

pub struct RealFactory {
    pub credentials: Arc<dyn CredentialStore>,
}

impl RealFactory {
    fn secrets(&self, id: &AccountId) -> Arc<dyn SecretSource> {
        Arc::new(StoreSecrets {
            store: self.credentials.clone(),
            account: id.clone(),
        })
    }
}

/// Refresh token from the OS keyring for the Gmail API.
struct KeyringRefresh {
    store: Arc<dyn CredentialStore>,
    account: AccountId,
}

#[async_trait::async_trait]
impl mailpilot_gmail::RefreshTokenSource for KeyringRefresh {
    async fn refresh_token(&self) -> Result<SecretString> {
        crate::credentials::get_blocking(
            self.store.clone(),
            self.account.clone(),
            SecretKind::GmailRefreshToken,
        )
        .await?
        .ok_or_else(|| {
            MailPilotError::auth(format!(
                "Gmail-account '{}' is nog niet geautoriseerd.",
                self.account
            ))
            .with_hint("Voer 'mailpilot accounts add-gmail' uit.")
        })
    }
}

impl RealFactory {
    fn gmail(
        &self,
        id: &AccountId,
        cfg: &AccountConfig,
        timeout: Duration,
    ) -> Result<Arc<mailpilot_gmail::GmailProvider>> {
        let file = cfg
            .oauth_client_file
            .as_deref()
            .ok_or_else(|| MailPilotError::config("Geen OAuth-clientbestand ingesteld."))?;
        let client = mailpilot_gmail::OAuthClient::load(std::path::Path::new(file))?;
        let access = cfg
            .gmail_access
            .ok_or_else(|| MailPilotError::config("Gmail-toegangsniveau ontbreekt."))?;
        let http = mailpilot_gmail::api::http_client(timeout)?;
        let api = mailpilot_gmail::GmailApi::new(
            http,
            client,
            Arc::new(KeyringRefresh {
                store: self.credentials.clone(),
                account: id.clone(),
            }),
        );
        Ok(Arc::new(mailpilot_gmail::GmailProvider::new(
            id.clone(),
            api,
            access,
        )))
    }
}

impl ProviderFactory for RealFactory {
    fn provider(
        &self,
        id: &AccountId,
        cfg: &AccountConfig,
        timeout: Duration,
    ) -> Result<Arc<dyn MailProvider>> {
        match cfg.provider {
            ProviderKind::ImapSmtp => {
                let imap = cfg.imap.as_ref().ok_or_else(|| {
                    MailPilotError::config(format!("Account '{id}' mist [imap]-instellingen."))
                })?;
                Ok(Arc::new(ImapProvider::new(
                    ImapSettings {
                        account: id.clone(),
                        email: cfg.email.clone(),
                        host: imap.host.clone(),
                        port: imap.port,
                        security: sec(imap.security),
                        username: imap.username.clone(),
                        timeout,
                        extra_roots: roots(imap)?,
                        folders: FolderHints {
                            drafts: cfg.folders.drafts.clone(),
                            sent: cfg.folders.sent.clone(),
                            trash: cfg.folders.trash.clone(),
                            archive: cfg.folders.archive.clone(),
                            junk: cfg.folders.junk.clone(),
                        },
                    },
                    self.secrets(id),
                )))
            }
            ProviderKind::Gmail => Ok(self.gmail(id, cfg, timeout)?),
        }
    }

    fn sender(
        &self,
        id: &AccountId,
        cfg: &AccountConfig,
        timeout: Duration,
    ) -> Result<Arc<dyn MailSender>> {
        match cfg.provider {
            ProviderKind::ImapSmtp => {
                let smtp = cfg.smtp.as_ref().ok_or_else(|| {
                    MailPilotError::config(format!("Account '{id}' mist [smtp]-instellingen."))
                })?;
                Ok(Arc::new(SmtpSender::new(
                    SmtpSettings {
                        host: smtp.host.clone(),
                        port: smtp.port,
                        security: sec(smtp.security),
                        username: smtp.username.clone(),
                        timeout,
                        extra_roots: roots(smtp)?,
                    },
                    self.secrets(id),
                )))
            }
            ProviderKind::Gmail => Ok(self.gmail(id, cfg, timeout)?),
        }
    }
}

/// SMTP connection check without sending (used by `doctor`).
pub async fn smtp_check(
    cfg: &AccountConfig,
    id: &AccountId,
    credentials: Arc<dyn CredentialStore>,
    timeout: Duration,
) -> Result<()> {
    let smtp = cfg
        .smtp
        .as_ref()
        .ok_or_else(|| MailPilotError::config("Geen SMTP-instellingen."))?;
    SmtpSender::new(
        SmtpSettings {
            host: smtp.host.clone(),
            port: smtp.port,
            security: sec(smtp.security),
            username: smtp.username.clone(),
            timeout,
            extra_roots: roots(smtp)?,
        },
        Arc::new(StoreSecrets {
            store: credentials,
            account: id.clone(),
        }),
    )
    .check()
    .await
}
