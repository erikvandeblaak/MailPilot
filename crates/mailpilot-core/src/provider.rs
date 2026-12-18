//! Provider port (hexagonal architecture): what the application needs from a mail backend.
//!
//! Implementations live in provider crates (IMAP/SMTP, Gmail). They know nothing about the
//! UI or the policy; the application services call them only after the policy and approval
//! checks. Sending is deliberately *not* part of this trait: it lives on [`MailSender`] and
//! is only reachable through the approval executor.

use crate::error::Result;
use crate::ids::{MessageKey, ThreadKey};
use crate::model::{
    DraftMessage, MailFolder, MailMessage, MailThread, MessageQuery, MessageSummary, Page,
    ProviderCapabilities,
};

/// Result of a mailbox change, per message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeResult {
    pub succeeded: Vec<MessageKey>,
    pub failed: Vec<(MessageKey, String)>,
}

#[async_trait::async_trait]
pub trait MailProvider: Send + Sync {
    fn capabilities(&self) -> ProviderCapabilities;

    /// Cheap connectivity/authentication check (no side effects).
    async fn check(&self) -> Result<()>;

    async fn list_folders(&self) -> Result<Vec<MailFolder>>;

    async fn list_messages(&self, query: &MessageQuery) -> Result<Page<MessageSummary>>;

    async fn get_message(&self, key: &MessageKey) -> Result<MailMessage>;

    async fn get_thread(&self, key: &ThreadKey) -> Result<MailThread>;

    /// Store a new copy of a draft at the provider (an external change; policy-gated by the
    /// caller). Never replaces or removes an earlier copy: that copy may have been edited in
    /// another mail client, and removing a draft is permanent at some providers (Gmail).
    async fn save_draft(&self, draft: &DraftMessage) -> Result<String>;

    async fn archive(&self, messages: &[MessageKey]) -> Result<ChangeResult>;

    /// Move to the trash folder. Must never permanently delete or expunge other messages.
    async fn trash(&self, messages: &[MessageKey]) -> Result<ChangeResult>;

    async fn restore(&self, messages: &[MessageKey]) -> Result<ChangeResult>;

    async fn move_to(&self, messages: &[MessageKey], folder: &str) -> Result<ChangeResult>;

    async fn set_read(&self, messages: &[MessageKey], read: bool) -> Result<ChangeResult>;

    async fn set_labels(
        &self,
        messages: &[MessageKey],
        add: &[String],
        remove: &[String],
    ) -> Result<ChangeResult>;

    /// Store a copy of a message that was just sent via SMTP in the Sent folder.
    /// Providers that do this server-side (Gmail) keep the default no-op.
    async fn store_sent_copy(&self, _rfc5322: &[u8]) -> Result<()> {
        Ok(())
    }

    /// Is a message with this RFC 5322 Message-ID present in the Sent folder?
    /// Used to reconcile sends with an unknown outcome. `None` = cannot determine.
    async fn sent_contains(&self, _message_id: &str) -> Result<Option<bool>> {
        Ok(None)
    }
}

/// Outcome of a send attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// Accepted by the server; provider message id / Message-ID if known.
    Accepted { provider_id: Option<String> },
    /// Rejected before acceptance (safe: nothing was sent).
    Rejected { reason: String },
    /// Connection lost or timeout after the message may have been transmitted.
    Unknown { reason: String },
}

#[async_trait::async_trait]
pub trait MailSender: Send + Sync {
    /// Send exactly this RFC 5322 message. Implementations must not retry on their own
    /// once the message data may have been transmitted.
    async fn send_raw(
        &self,
        envelope_from: &str,
        recipients: &[String],
        rfc5322: &[u8],
    ) -> SendOutcome;
}
