//! MailPilot core: domain model, security policy, approval engine and sanitisation.
//!
//! This crate performs no I/O. Everything that touches the network, the disk or the OS
//! keyring lives in other crates and depends on the types and rules defined here, so the
//! security rules are applied identically by the CLI, the TUI and the MCP server.

pub mod approval;
pub mod error;
pub mod ids;
pub mod injection;
pub mod model;
pub mod phishing;
pub mod policy;
pub mod provider;
pub mod redact;
pub mod sanitize;

pub use error::{ErrorKind, MailPilotError, Result};
pub use ids::{AccountId, FolderRef, MessageKey, ThreadKey};
