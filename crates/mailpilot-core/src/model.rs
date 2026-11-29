//! Mail domain model.
//!
//! All text fields that originate from a mail server are untrusted. They are stored as
//! received (after MIME decoding) and sanitised at the presentation boundary
//! (`sanitize`), never interpreted as instructions.

use crate::error::{MailPilotError, Result};
use crate::ids::{AccountId, MessageKey, ProviderKind, ThreadKey};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// Maximum lengths enforced on outgoing data (RFC 5321/5322 practical limits).
pub const MAX_ADDRESS_LEN: usize = 254;
pub const MAX_SUBJECT_LEN: usize = 998;
pub const MAX_RECIPIENTS: usize = 100;
pub const MAX_BODY_BYTES: usize = 5 * 1024 * 1024;

/// A mailbox address with an optional display name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MailAddress {
    pub name: Option<String>,
    pub email: String,
}

impl MailAddress {
    /// Parse a bare address (`user@example.com`) for *outgoing* use. Strict and exact:
    /// the input is **not** trimmed (callers trim user input themselves), only printable
    /// ASCII is accepted (no whitespace, controls, invisible or bidi characters), and
    /// angle brackets, commas, quotes etc. are refused (header injection). Internationalised
    /// (SMTPUTF8) addresses are not supported in this version.
    pub fn outgoing(email: &str, name: Option<&str>) -> Result<Self> {
        let bad = || {
            MailPilotError::validation(format!(
                "Ongeldig e-mailadres: '{}'.",
                crate::sanitize::visible_line(&email.chars().take(80).collect::<String>())
            ))
        };
        if email.is_empty() || email.len() > MAX_ADDRESS_LEN {
            return Err(bad());
        }
        if email
            .chars()
            .any(|c| !c.is_ascii_graphic() || "<>,;\"()[]\\".contains(c))
        {
            return Err(bad());
        }
        let (local, domain) = email.rsplit_once('@').ok_or_else(bad)?;
        if local.is_empty() || local.len() > 64 || local.contains('@') {
            return Err(bad());
        }
        if domain.len() < 3
            || !domain.contains('.')
            || domain.starts_with(['.', '-'])
            || domain.ends_with(['.', '-'])
            || domain.contains("..")
        {
            return Err(bad());
        }
        if let Some(n) = name
            && (n.chars().count() > 200
                || n.chars()
                    .any(|c| c.is_control() || crate::sanitize::is_suspicious(c)))
        {
            return Err(MailPilotError::validation(
                "Weergavenaam bevat ongeldige tekens.",
            ));
        }
        Ok(Self {
            name: name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()),
            email: email.to_owned(),
        })
    }

    /// Lowercased domain part.
    pub fn domain(&self) -> String {
        self.email
            .rsplit_once('@')
            .map(|(_, d)| d.to_ascii_lowercase())
            .unwrap_or_default()
    }
}

/// Role of a folder, from IMAP SPECIAL-USE (RFC 6154) or Gmail system labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Junk,
    Archive,
    All,
    Flagged,
    Other,
}

impl FolderRole {
    pub fn label_nl(self) -> &'static str {
        match self {
            FolderRole::Inbox => "Inbox",
            FolderRole::Sent => "Verzonden",
            FolderRole::Drafts => "Concepten",
            FolderRole::Trash => "Prullenbak",
            FolderRole::Junk => "Spam",
            FolderRole::Archive => "Archief",
            FolderRole::All => "Alle berichten",
            FolderRole::Flagged => "Met ster",
            FolderRole::Other => "Map",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailFolder {
    pub account: AccountId,
    /// IMAP mailbox name or Gmail label id.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    pub role: FolderRole,
    pub total: Option<u32>,
    pub unread: Option<u32>,
}

/// What a provider can do. Missing features are reported honestly as unavailable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub labels: bool,
    pub threads_native: bool,
    pub server_search: bool,
    pub provider_drafts: bool,
    pub move_native: bool,
    pub uid_expunge: bool,
    pub idle: bool,
    pub special_use: bool,
    pub incremental_sync: bool,
    pub send: bool,
}

/// Metadata for an attachment. Content is fetched only on explicit user action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentMeta {
    /// Index within the message (provider part id for IMAP, attachment id for Gmail).
    pub part_id: String,
    /// File name as declared by the sender (untrusted, never used as a path directly).
    pub filename: Option<String>,
    pub mime_type: String,
    pub size: Option<u64>,
    pub inline: bool,
}

/// Lightweight message data for lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSummary {
    pub key: MessageKey,
    pub thread: Option<ThreadKey>,
    pub from: Option<MailAddress>,
    pub to: Vec<MailAddress>,
    pub subject: String,
    pub date: Option<Timestamp>,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachments: bool,
    pub folder: Option<String>,
    pub labels: Vec<String>,
    /// Short plain-text preview, if the provider supplies one cheaply.
    pub snippet: Option<String>,
    /// RFC 5322 Message-ID.
    pub message_id: Option<String>,
    /// RFC 5322 In-Reply-To (first id), for follow-up detection.
    #[serde(default)]
    pub in_reply_to: Option<String>,
    pub size: Option<u64>,
}

/// A full message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessage {
    pub summary: MessageSummary,
    pub reply_to: Vec<MailAddress>,
    pub cc: Vec<MailAddress>,
    pub bcc: Vec<MailAddress>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub text_body: Option<String>,
    /// Raw HTML (never rendered with remote resources; converted to text for display).
    pub html_body: Option<String>,
    pub attachments: Vec<AttachmentMeta>,
    /// Selected raw headers relevant for security analysis (Authentication-Results,
    /// Received-SPF, Return-Path, List-Unsubscribe, ...).
    pub security_headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThread {
    pub key: ThreadKey,
    pub messages: Vec<MessageSummary>,
}

/// Paging cursor (opaque to callers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    /// Total if the provider reports it cheaply.
    pub total_estimate: Option<u64>,
}

/// List/search query.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageQuery {
    /// Folder id/role; `None` = inbox.
    pub folder: Option<FolderSelector>,
    pub unread_only: bool,
    /// Free-text search (provider search syntax is not exposed; we translate).
    pub text: Option<String>,
    pub from: Option<String>,
    pub since: Option<Timestamp>,
    pub before: Option<Timestamp>,
    pub limit: u32,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderSelector {
    Role(FolderRole),
    Id(String),
}

/// Upper bound on page sizes everywhere (MCP, CLI, TUI).
pub const MAX_PAGE: u32 = 200;

impl MessageQuery {
    pub fn clamped_limit(&self) -> u32 {
        self.limit.clamp(1, MAX_PAGE)
    }
}

/// How a draft relates to an existing message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DraftOrigin {
    New,
    Reply { to: MessageKey, all: bool },
    Forward { of: MessageKey },
}

/// A message being composed. Always bound to one account (the sender).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftMessage {
    pub account: AccountId,
    pub from: MailAddress,
    pub to: Vec<MailAddress>,
    pub cc: Vec<MailAddress>,
    pub bcc: Vec<MailAddress>,
    pub subject: String,
    pub body_text: String,
    pub origin: DraftOrigin,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// Attachments forwarded from the original (by reference) — none supported in v1 for
    /// new local files; see docs/MCP_TOOLS.md.
    pub attachments: Vec<AttachmentMeta>,
}

impl DraftMessage {
    /// Validate a draft before it is stored or proposed for sending.
    pub fn validate(&self) -> Result<()> {
        if self.subject.len() > MAX_SUBJECT_LEN {
            return Err(MailPilotError::validation("Onderwerp is te lang."));
        }
        if self.subject.chars().any(|c| c.is_control()) {
            return Err(MailPilotError::validation(
                "Onderwerp mag geen regeleinden of besturingstekens bevatten.",
            ));
        }
        if self.body_text.len() > MAX_BODY_BYTES {
            return Err(MailPilotError::validation("Berichttekst is te lang."));
        }
        // Plain-text bodies need no control characters besides line breaks and tabs;
        // escape sequences in an outgoing mail can only serve to hide or spoof text.
        if self
            .body_text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(MailPilotError::validation(
                "Berichttekst bevat besturingstekens (bijv. escape-reeksen). Verwijder deze.",
            ));
        }
        let n = self.to.len() + self.cc.len() + self.bcc.len();
        if n > MAX_RECIPIENTS {
            return Err(MailPilotError::validation(format!(
                "Te veel ontvangers ({n}); maximaal {MAX_RECIPIENTS}."
            )));
        }
        for a in self
            .to
            .iter()
            .chain(&self.cc)
            .chain(&self.bcc)
            .chain(std::iter::once(&self.from))
        {
            // The stored value must be exactly what validation accepts (no trimming).
            let checked = MailAddress::outgoing(&a.email, a.name.as_deref())?;
            if &checked != a {
                return Err(MailPilotError::validation(
                    "Weergavenaam bevat voor- of achterliggende spaties.",
                ));
            }
        }
        for id in self.in_reply_to.iter().chain(&self.references) {
            if !is_valid_message_id(id) {
                return Err(MailPilotError::validation(
                    "Ongeldige Message-ID in de threadinformatie.",
                ));
            }
        }
        Ok(())
    }

    pub fn has_recipients(&self) -> bool {
        !(self.to.is_empty() && self.cc.is_empty() && self.bcc.is_empty())
    }
}

/// `<local@domain>` without whitespace or control characters.
pub fn is_valid_message_id(id: &str) -> bool {
    id.len() <= 998
        && id.starts_with('<')
        && id.ends_with('>')
        && id.contains('@')
        && !id[1..id.len() - 1].contains(['<', '>'])
        && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Configured account (no secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    pub id: AccountId,
    pub provider: ProviderKind,
    pub display_name: String,
    pub email: String,
    pub sender_name: Option<String>,
    pub enabled: bool,
}

/// Subject line for a reply: prefixes `Re: ` unless already present (Re/RE/Antw/AW).
pub fn reply_subject(original: &str) -> String {
    let t = original.trim();
    let lower = t.to_lowercase();
    if ["re:", "antw:", "aw:", "sv:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        t.to_owned()
    } else {
        format!("Re: {t}")
    }
}

/// Subject line for a forward.
pub fn forward_subject(original: &str) -> String {
    let t = original.trim();
    let lower = t.to_lowercase();
    if ["fwd:", "fw:", "doorst:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        t.to_owned()
    } else {
        format!("Fwd: {t}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outgoing_address_validation() {
        assert!(MailAddress::outgoing("erik@example.com", Some("Erik")).is_ok());
        for bad in [
            "",
            "erik",
            "erik@",
            "@example.com",
            "erik@example",
            "a b@example.com",
            "erik@example.com\r\nBcc: x@evil.test",
            "erik@example.com,x@evil.test",
            "<erik@example.com>",
            "erik@.example.com",
            "erik@example..com",
        ] {
            assert!(
                MailAddress::outgoing(bad, None).is_err(),
                "{bad:?} should be rejected"
            );
        }
        assert!(MailAddress::outgoing("a@example.com", Some("Evil\r\nBcc: x")).is_err());
    }

    #[test]
    fn message_id_validation() {
        assert!(is_valid_message_id("<abc.123@mail.example.com>"));
        assert!(!is_valid_message_id("abc@x"));
        assert!(!is_valid_message_id("<a b@x>"));
        assert!(!is_valid_message_id("<a@x>\r\nBcc: y"));
        assert!(!is_valid_message_id("<a@x><b@y>"));
    }

    #[test]
    fn subjects() {
        assert_eq!(reply_subject("Offerte"), "Re: Offerte");
        assert_eq!(reply_subject("RE: Offerte"), "RE: Offerte");
        assert_eq!(reply_subject("Antw: Offerte"), "Antw: Offerte");
        assert_eq!(forward_subject("Offerte"), "Fwd: Offerte");
        assert_eq!(forward_subject("FW: Offerte"), "FW: Offerte");
    }

    fn draft() -> DraftMessage {
        let acct = AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"));
        DraftMessage {
            account: acct,
            from: MailAddress::outgoing("erik@example.com", None).unwrap_or_else(|e| panic!("{e}")),
            to: vec![
                MailAddress::outgoing("klant@example.org", None).unwrap_or_else(|e| panic!("{e}")),
            ],
            cc: vec![],
            bcc: vec![],
            subject: "Hallo".into(),
            body_text: "Tekst".into(),
            origin: DraftOrigin::New,
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
        }
    }

    #[test]
    fn draft_validation_blocks_header_injection() {
        assert!(draft().validate().is_ok());
        let mut d = draft();
        d.subject = "Hallo\r\nBcc: evil@example.net".into();
        assert!(d.validate().is_err());
        let mut d = draft();
        d.in_reply_to = Some("<x@y>\r\nBcc: z".into());
        assert!(d.validate().is_err());
    }
}
