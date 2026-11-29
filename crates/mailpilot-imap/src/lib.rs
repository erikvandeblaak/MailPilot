//! IMAP (async-imap over tokio-rustls) and SMTP (lettre) provider for MailPilot.

pub mod imap;
pub mod mime;
pub mod smtp;
pub mod tls;
pub mod utf7;

pub use imap::{FolderHints, ImapProvider, ImapSettings, SecretSource, Security};
pub use smtp::{SmtpSender, SmtpSettings};
