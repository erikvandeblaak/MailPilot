//! Account-bound identifiers.
//!
//! Every message, thread and folder reference carries the [`AccountId`] it belongs to and a
//! provider-specific part. The textual form is what the CLI and the MCP tools expose:
//!
//! * Gmail message: `<account>:g:<gmail-message-id>`
//! * IMAP message:  `<account>:i:<uidvalidity>:<uid>:<base64url(folder)>`
//! * Gmail thread:  `<account>:gt:<gmail-thread-id>`
//! * IMAP thread:   `<account>:it:<hex-sha256-prefix-of-root-message-id>`
//!
//! Parsing is strict. Because the account is part of the key, a key from one account can
//! never be applied to another account: the application services compare the key's account
//! and provider kind with the account they are about to use (see `ensure_account`).

use crate::error::{MailPilotError, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Maximum length of an account id.
pub const MAX_ACCOUNT_ID_LEN: usize = 32;

/// A short, user-chosen account name such as `gmail` or `protagonist`.
///
/// Allowed: lowercase ASCII letters, digits, `-` and `_`, starting with a letter, at most
/// [`MAX_ACCOUNT_ID_LEN`] characters. This keeps ids safe in keyring service names, file
/// names, TOML table names and the `:`-separated key format.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountId(String);

impl AccountId {
    pub fn new(s: &str) -> Result<Self> {
        let ok = !s.is_empty()
            && s.len() <= MAX_ACCOUNT_ID_LEN
            && s.as_bytes()[0].is_ascii_lowercase()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(MailPilotError::validation(format!(
                "Ongeldige account-id '{}'. Gebruik 1-{MAX_ACCOUNT_ID_LEN} kleine letters, cijfers, '-' of '_', beginnend met een letter.",
                crate::sanitize::for_terminal_line(s, 40)
            )))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AccountId {
    type Error = MailPilotError;
    fn try_from(s: String) -> Result<Self> {
        Self::new(&s)
    }
}

impl From<AccountId> for String {
    fn from(a: AccountId) -> String {
        a.0
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which provider family an identifier belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Gmail,
    ImapSmtp,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Gmail => "gmail",
            ProviderKind::ImapSmtp => "imap_smtp",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "gmail" => Ok(ProviderKind::Gmail),
            "imap_smtp" | "imap" => Ok(ProviderKind::ImapSmtp),
            other => Err(MailPilotError::config(format!(
                "Onbekend providertype '{}'. Toegestaan: gmail, imap_smtp.",
                crate::sanitize::for_terminal_line(other, 40)
            ))),
        }
    }
}

/// Provider-specific part of a message reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderMessageId {
    Gmail {
        id: String,
    },
    Imap {
        folder: String,
        uid_validity: u32,
        uid: u32,
    },
}

/// An account-bound message reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MessageKey {
    pub account: AccountId,
    pub id: ProviderMessageId,
}

/// Gmail ids are hex-ish; accept a conservative alphabet only.
fn valid_gmail_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Longest folder name accepted (IMAP mailbox names are not length-limited by RFC, but no
/// real server uses anything near this).
const MAX_FOLDER_LEN: usize = 512;

impl MessageKey {
    pub fn gmail(account: AccountId, id: &str) -> Result<Self> {
        if !valid_gmail_id(id) {
            return Err(MailPilotError::validation("Ongeldige Gmail-bericht-id."));
        }
        Ok(Self {
            account,
            id: ProviderMessageId::Gmail { id: id.to_owned() },
        })
    }

    pub fn imap(account: AccountId, folder: &str, uid_validity: u32, uid: u32) -> Result<Self> {
        if folder.is_empty()
            || folder.len() > MAX_FOLDER_LEN
            || uid == 0
            || folder
                .chars()
                .any(|c| c.is_control() || crate::sanitize::is_suspicious(c))
        {
            return Err(MailPilotError::validation(
                "Ongeldige IMAP-berichtverwijzing.",
            ));
        }
        Ok(Self {
            account,
            id: ProviderMessageId::Imap {
                folder: folder.to_owned(),
                uid_validity,
                uid,
            },
        })
    }

    pub fn provider_kind(&self) -> ProviderKind {
        match self.id {
            ProviderMessageId::Gmail { .. } => ProviderKind::Gmail,
            ProviderMessageId::Imap { .. } => ProviderKind::ImapSmtp,
        }
    }

    /// Fail unless this key belongs to `account` with provider `kind`.
    pub fn ensure_account(&self, account: &AccountId, kind: ProviderKind) -> Result<()> {
        if &self.account != account || self.provider_kind() != kind {
            return Err(MailPilotError::policy(format!(
                "Berichtverwijzing hoort bij account '{}', niet bij '{}'. De actie is geblokkeerd.",
                self.account, account
            )));
        }
        Ok(())
    }

    pub fn parse(s: &str) -> Result<Self> {
        let bad = || {
            MailPilotError::validation(
                "Ongeldige bericht-id. Gebruik de id zoals MailPilot die toont.",
            )
        };
        if s.len() > 1024 {
            return Err(bad());
        }
        let mut parts = s.split(':');
        let account = AccountId::new(parts.next().ok_or_else(bad)?).map_err(|_| bad())?;
        match parts.next() {
            Some("g") => {
                let id = parts.next().ok_or_else(bad)?;
                if parts.next().is_some() {
                    return Err(bad());
                }
                Self::gmail(account, id).map_err(|_| bad())
            }
            Some("i") => {
                let uv: u32 = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
                let uid: u32 = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
                let folder_b64 = parts.next().ok_or_else(bad)?;
                if parts.next().is_some() {
                    return Err(bad());
                }
                let raw = URL_SAFE_NO_PAD.decode(folder_b64).map_err(|_| bad())?;
                let folder = String::from_utf8(raw).map_err(|_| bad())?;
                Self::imap(account, &folder, uv, uid).map_err(|_| bad())
            }
            _ => Err(bad()),
        }
    }
}

impl fmt::Display for MessageKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.id {
            ProviderMessageId::Gmail { id } => write!(f, "{}:g:{id}", self.account),
            ProviderMessageId::Imap {
                folder,
                uid_validity,
                uid,
            } => write!(
                f,
                "{}:i:{uid_validity}:{uid}:{}",
                self.account,
                URL_SAFE_NO_PAD.encode(folder.as_bytes())
            ),
        }
    }
}

impl Serialize for MessageKey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MessageKey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        MessageKey::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// An account-bound conversation reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThreadKey {
    pub account: AccountId,
    pub kind: ProviderKind,
    /// Gmail thread id, or for IMAP a hex digest identifying the conversation root.
    pub id: String,
}

impl ThreadKey {
    pub fn new(account: AccountId, kind: ProviderKind, id: &str) -> Result<Self> {
        let ok = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric());
        if !ok {
            return Err(MailPilotError::validation("Ongeldige conversatie-id."));
        }
        Ok(Self {
            account,
            kind,
            id: id.to_owned(),
        })
    }

    pub fn parse(s: &str) -> Result<Self> {
        let bad = || MailPilotError::validation("Ongeldige conversatie-id.");
        let mut parts = s.split(':');
        let account = AccountId::new(parts.next().ok_or_else(bad)?).map_err(|_| bad())?;
        let kind = match parts.next() {
            Some("gt") => ProviderKind::Gmail,
            Some("it") => ProviderKind::ImapSmtp,
            _ => return Err(bad()),
        };
        let id = parts.next().ok_or_else(bad)?;
        if parts.next().is_some() {
            return Err(bad());
        }
        Self::new(account, kind, id)
    }
}

impl fmt::Display for ThreadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.kind {
            ProviderKind::Gmail => "gt",
            ProviderKind::ImapSmtp => "it",
        };
        write!(f, "{}:{tag}:{}", self.account, self.id)
    }
}

impl Serialize for ThreadKey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ThreadKey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        ThreadKey::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// An account-bound folder (IMAP mailbox) or label (Gmail) reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FolderRef {
    pub account: AccountId,
    /// IMAP mailbox name or Gmail label id.
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(s: &str) -> AccountId {
        AccountId::new(s).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn account_id_validation() {
        assert!(AccountId::new("gmail").is_ok());
        assert!(AccountId::new("protagonist_2").is_ok());
        for bad in [
            "",
            "Gmail",
            "1abc",
            "a:b",
            "a b",
            "a/b",
            "ä",
            &"a".repeat(33),
        ] {
            assert!(AccountId::new(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn message_key_roundtrip() {
        let g = MessageKey::gmail(acct("gmail"), "18c2f0a9b").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(g.to_string(), "gmail:g:18c2f0a9b");
        assert_eq!(MessageKey::parse(&g.to_string()).ok(), Some(g));

        let i = MessageKey::imap(acct("prot"), "INBOX/Facturen:2026 ü", 1_700_000_000, 42)
            .unwrap_or_else(|e| panic!("{e}"));
        let s = i.to_string();
        assert!(!s.contains(' '));
        assert_eq!(MessageKey::parse(&s).ok(), Some(i));
    }

    #[test]
    fn message_key_rejects_garbage() {
        for bad in [
            "",
            "gmail",
            "gmail:g:",
            "gmail:g:abc:extra",
            "gmail:g:ab$c",
            "prot:i:1:0:SU5CT1g",
            "prot:i:x:1:SU5CT1g",
            "prot:i:1:1:!!",
            "prot:z:1",
            "Bad:g:abc",
        ] {
            assert!(
                MessageKey::parse(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn folder_with_any_control_character_is_refused() {
        for f in [
            "INBOX\nX",
            "INBOX\tX",
            "INBOX\r",
            "IN\u{1b}BOX",
            "IN\u{202e}BOX",
        ] {
            assert!(MessageKey::imap(acct("p"), f, 1, 1).is_err(), "{f:?}");
        }
        assert!(MessageKey::imap(acct("p"), "INBOX/Facturen 2026", 1, 1).is_ok());
    }

    #[test]
    fn cross_account_is_refused() {
        let g = MessageKey::gmail(acct("gmail"), "abc").unwrap_or_else(|e| panic!("{e}"));
        assert!(
            g.ensure_account(&acct("gmail"), ProviderKind::Gmail)
                .is_ok()
        );
        assert!(
            g.ensure_account(&acct("prot"), ProviderKind::Gmail)
                .is_err()
        );
        assert!(
            g.ensure_account(&acct("gmail"), ProviderKind::ImapSmtp)
                .is_err()
        );
    }

    #[test]
    fn thread_key_roundtrip() {
        let t = ThreadKey::new(acct("gmail"), ProviderKind::Gmail, "18c2")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(ThreadKey::parse(&t.to_string()).ok(), Some(t));
        assert!(ThreadKey::parse("gmail:gt:a:b").is_err());
    }
}
