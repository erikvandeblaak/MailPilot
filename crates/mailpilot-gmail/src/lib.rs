//! Gmail provider for MailPilot: OAuth (loopback + PKCE) and the Gmail REST API.

pub mod api;
pub mod oauth;
pub mod provider;

pub use api::{GmailApi, RefreshTokenSource};
pub use oauth::{Access, OAuthClient};
pub use provider::GmailProvider;
