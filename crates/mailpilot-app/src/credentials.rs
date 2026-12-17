//! Credential storage in the OS keyring (Windows Credential Manager / macOS Keychain /
//! Secret Service).
//!
//! * Secrets are held in [`SecretString`] and never logged, serialised or shown.
//! * There is **no plaintext fallback**. If no keyring is available, MailPilot reports
//!   that clearly. ([`SessionStore`] keeps secrets in memory only; it is used by tests, and a
//!   per-session password prompt for systems without a keyring is planned.)
//! * Keyring errors are mapped without their payload: some keyring error variants carry the
//!   raw (possibly secret) bytes.
//! * With `MAILPILOT_HOME` set, a separate keyring service name is used so development and
//!   test runs never read or overwrite the real credentials.

use mailpilot_core::ids::AccountId;
use mailpilot_core::{MailPilotError, Result};
use secrecy::{ExposeSecret, SecretString};
use std::collections::HashMap;
use std::sync::Mutex;

/// Which secret of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKind {
    ImapPassword,
    SmtpPassword,
    GmailRefreshToken,
}

impl SecretKind {
    fn key(self) -> &'static str {
        match self {
            SecretKind::ImapPassword => "imap-password",
            SecretKind::SmtpPassword => "smtp-password",
            SecretKind::GmailRefreshToken => "gmail-refresh-token",
        }
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            SecretKind::ImapPassword => "IMAP-wachtwoord",
            SecretKind::SmtpPassword => "SMTP-wachtwoord",
            SecretKind::GmailRefreshToken => "Gmail-autorisatie",
        }
    }
}

/// Availability of the credential backend, for `doctor` and the Security Center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreStatus {
    Available { backend: &'static str },
    Unavailable { reason: String },
}

pub trait CredentialStore: Send + Sync {
    fn status(&self) -> StoreStatus;
    fn get(&self, account: &AccountId, kind: SecretKind) -> Result<Option<SecretString>>;
    fn set(&self, account: &AccountId, kind: SecretKind, secret: &SecretString) -> Result<()>;
    fn delete(&self, account: &AccountId, kind: SecretKind) -> Result<()>;
}

/// OS keyring via the `keyring` crate (v4, default store per platform).
pub struct KeyringStore {
    service: String,
}

impl KeyringStore {
    pub fn new(isolated_home: Option<&std::path::Path>) -> Self {
        let service = match isolated_home {
            None => "MailPilot".to_owned(),
            Some(h) => {
                use std::hash::{Hash, Hasher};
                let mut s = std::collections::hash_map::DefaultHasher::new();
                h.hash(&mut s);
                format!("MailPilot-isolated-{:08x}", s.finish() as u32)
            }
        };
        Self { service }
    }

    fn entry(&self, account: &AccountId, kind: SecretKind) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, &format!("{account}/{}", kind.key())).map_err(map_err)
    }

    fn backend() -> &'static str {
        if cfg!(windows) {
            "Windows Credential Manager"
        } else if cfg!(target_os = "macos") {
            "macOS Keychain"
        } else {
            "Secret Service (bijv. GNOME Keyring)"
        }
    }
}

fn map_err(e: keyring::Error) -> MailPilotError {
    use keyring::Error as E;
    let (msg, hint) = match &e {
        E::NoDefaultStore => (
            "Er is geen beveiligde opslag voor wachtwoorden beschikbaar.".to_owned(),
            if cfg!(windows) {
                "Controleer of Windows Credential Manager werkt."
            } else if cfg!(target_os = "macos") {
                "Controleer in de app Sleutelhangertoegang of uw inlogsleutelhanger werkt."
            } else {
                "Installeer en start een Secret Service, bijvoorbeeld gnome-keyring, en log opnieuw in."
            },
        ),
        E::NoStorageAccess(_) => (
            "Geen toegang tot de beveiligde opslag (vergrendeld of geweigerd).".to_owned(),
            if cfg!(target_os = "macos") {
                "Ontgrendel uw sleutelhanger, kies 'Sta altijd toe' als macOS om toegang voor \
                 MailPilot vraagt, en probeer het opnieuw."
            } else {
                "Ontgrendel uw sleutelbos en probeer het opnieuw."
            },
        ),
        E::PlatformFailure(p) => (
            format!(
                "De beveiligde opslag meldt een fout: {}",
                mailpilot_core::redact::redact_secrets(&p.to_string())
            ),
            // A refused or cancelled keychain prompt on macOS arrives here, not as
            // `NoStorageAccess` (apple-native-keyring-store, `decode_error`).
            if cfg!(target_os = "macos") {
                "Vraagt macOS of 'mailpilot' de sleutelhanger mag gebruiken, kies dan 'Sta altijd \
                 toe'. Voer anders 'mailpilot doctor' uit."
            } else {
                "Voer 'mailpilot doctor' uit."
            },
        ),
        // These variants may carry secret bytes: never format them.
        E::BadEncoding(_) | E::BadDataFormat(..) => (
            "Het opgeslagen gegeven is onleesbaar.".to_owned(),
            "Stel het wachtwoord opnieuw in.",
        ),
        _ => (
            "Onverwachte fout in de beveiligde opslag.".to_owned(),
            "Voer 'mailpilot doctor' uit.",
        ),
    };
    MailPilotError::credential_store(msg).with_hint(hint)
}

impl CredentialStore for KeyringStore {
    fn status(&self) -> StoreStatus {
        match keyring::Entry::store_status() {
            Ok(()) => StoreStatus::Available {
                backend: Self::backend(),
            },
            Err(e) => StoreStatus::Unavailable {
                reason: map_err_ref(e),
            },
        }
    }

    fn get(&self, account: &AccountId, kind: SecretKind) -> Result<Option<SecretString>> {
        match self.entry(account, kind)?.get_password() {
            Ok(p) => Ok(Some(SecretString::from(p))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set(&self, account: &AccountId, kind: SecretKind, secret: &SecretString) -> Result<()> {
        if secret.expose_secret().is_empty() {
            return Err(MailPilotError::validation(
                "Een leeg wachtwoord wordt niet opgeslagen.",
            ));
        }
        self.entry(account, kind)?
            .set_password(secret.expose_secret())
            .map_err(map_err)
    }

    fn delete(&self, account: &AccountId, kind: SecretKind) -> Result<()> {
        match self.entry(account, kind)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

fn map_err_ref(e: &keyring::Error) -> String {
    match e {
        keyring::Error::NoDefaultStore => "geen standaardopslag beschikbaar".into(),
        keyring::Error::PlatformFailure(p) | keyring::Error::NoStorageAccess(p) => {
            mailpilot_core::redact::redact_secrets(&p.to_string()).into_owned()
        }
        _ => "onbekende fout".into(),
    }
}

/// In-memory store: per-session passwords (when no keyring is available) and tests.
#[derive(Default)]
pub struct SessionStore {
    inner: Mutex<HashMap<(String, SecretKind), SecretString>>,
}

impl CredentialStore for SessionStore {
    fn status(&self) -> StoreStatus {
        StoreStatus::Available {
            backend: "Alleen deze sessie (geheugen)",
        }
    }

    fn get(&self, account: &AccountId, kind: SecretKind) -> Result<Option<SecretString>> {
        let g = self
            .inner
            .lock()
            .map_err(|_| MailPilotError::internal("Sessieopslag onbruikbaar."))?;
        Ok(g.get(&(account.to_string(), kind)).cloned())
    }

    fn set(&self, account: &AccountId, kind: SecretKind, secret: &SecretString) -> Result<()> {
        let mut g = self
            .inner
            .lock()
            .map_err(|_| MailPilotError::internal("Sessieopslag onbruikbaar."))?;
        g.insert((account.to_string(), kind), secret.clone());
        Ok(())
    }

    fn delete(&self, account: &AccountId, kind: SecretKind) -> Result<()> {
        let mut g = self
            .inner
            .lock()
            .map_err(|_| MailPilotError::internal("Sessieopslag onbruikbaar."))?;
        g.remove(&(account.to_string(), kind));
        Ok(())
    }
}

/// Run a blocking keyring call off the async runtime.
pub async fn get_blocking(
    store: std::sync::Arc<dyn CredentialStore>,
    account: AccountId,
    kind: SecretKind,
) -> Result<Option<SecretString>> {
    tokio::task::spawn_blocking(move || store.get(&account, kind))
        .await
        .map_err(|_| MailPilotError::internal("Keyring-taak afgebroken."))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_store_roundtrip() {
        let s = SessionStore::default();
        let a = AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"));
        assert!(
            s.get(&a, SecretKind::ImapPassword)
                .unwrap_or_else(|e| panic!("{e}"))
                .is_none()
        );
        s.set(
            &a,
            SecretKind::ImapPassword,
            &SecretString::from("fictief-wachtwoord".to_owned()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let got = s
            .get(&a, SecretKind::ImapPassword)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            got.map(|g| g.expose_secret().to_owned()).as_deref(),
            Some("fictief-wachtwoord")
        );
        assert!(
            s.get(&a, SecretKind::SmtpPassword)
                .unwrap_or_else(|e| panic!("{e}"))
                .is_none()
        );
        s.delete(&a, SecretKind::ImapPassword)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            s.get(&a, SecretKind::ImapPassword)
                .unwrap_or_else(|e| panic!("{e}"))
                .is_none()
        );
    }

    #[test]
    fn secret_debug_does_not_leak() {
        let s = SecretString::from("fictief-wachtwoord".to_owned());
        assert!(!format!("{s:?}").contains("fictief"));
    }

    /// The real keyring of this machine, under an isolated service name. Ignored by default: it
    /// needs an unlocked keyring (the macOS job in .github/workflows/macos.yml runs it).
    #[test]
    #[ignore = "needs an unlocked OS keyring"]
    fn os_keyring_roundtrip() {
        let home = std::env::temp_dir().join(format!("mp-keyring-{}", std::process::id()));
        let s = KeyringStore::new(Some(&home));
        assert!(matches!(s.status(), StoreStatus::Available { .. }));
        let a = AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"));
        let kind = SecretKind::ImapPassword;
        let read = |s: &KeyringStore| {
            s.get(&a, kind)
                .unwrap_or_else(|e| panic!("{e}"))
                .map(|g| g.expose_secret().to_owned())
        };
        assert_eq!(read(&s), None);
        for secret in ["fictief-wachtwoord", "gewijzigd-fictief-€"] {
            s.set(&a, kind, &SecretString::from(secret.to_owned()))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(read(&s).as_deref(), Some(secret));
        }
        s.delete(&a, kind).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read(&s), None);
        // Deleting what is not there is not an error.
        s.delete(&a, kind).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn isolated_service_name_differs() {
        let real = KeyringStore::new(None);
        let iso = KeyringStore::new(Some(std::path::Path::new("/tmp/x")));
        assert_eq!(real.service, "MailPilot");
        assert!(iso.service.starts_with("MailPilot-isolated-"));
    }
}
