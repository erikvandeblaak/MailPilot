//! MailPilot application layer.
//!
//! The CLI, TUI and MCP server all go through [`service::MailService`]. It applies the
//! security policy, privacy profile, account isolation and audit logging centrally, so no
//! interface can bypass them.

pub mod analysis;
pub mod config;
pub mod credentials;
pub mod environment;
pub mod factory;
pub mod paths;
pub mod service;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod views;

pub use config::Config;
pub use paths::Paths;
pub use service::{MailService, folder_display};
