//! Error type with user-facing Dutch messages.
//!
//! Every error has a [`ErrorKind`] (stable machine code for JSON/MCP output and exit codes),
//! a Dutch message, and optional hints ("Wat kunt u doen?"). Messages never contain secrets:
//! constructors take already-safe text, and provider crates map their errors to these kinds
//! without forwarding raw server responses that might echo credentials.

use std::fmt;

pub type Result<T, E = MailPilotError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    Authentication,
    Authorization,
    Network,
    Configuration,
    Tls,
    Provider,
    Database,
    Validation,
    PolicyViolation,
    /// The outcome of an external side effect is unknown (e.g. SMTP connection dropped after
    /// DATA). Never retried automatically.
    UncertainOutcome,
    NotFound,
    NotSupported,
    CredentialStore,
    Internal,
}

impl ErrorKind {
    /// Stable code for JSON output and MCP error responses.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Authentication => "authentication_failed",
            ErrorKind::Authorization => "not_authorized",
            ErrorKind::Network => "network_error",
            ErrorKind::Configuration => "configuration_error",
            ErrorKind::Tls => "tls_error",
            ErrorKind::Provider => "provider_error",
            ErrorKind::Database => "database_error",
            ErrorKind::Validation => "invalid_input",
            ErrorKind::PolicyViolation => "policy_violation",
            ErrorKind::UncertainOutcome => "uncertain_outcome",
            ErrorKind::NotFound => "not_found",
            ErrorKind::NotSupported => "not_supported",
            ErrorKind::CredentialStore => "credential_store_error",
            ErrorKind::Internal => "internal_error",
        }
    }

    /// Process exit code for the CLI (0 = success, 1 = generic failure).
    pub fn exit_code(self) -> i32 {
        match self {
            ErrorKind::Validation => 2,
            ErrorKind::Configuration => 3,
            ErrorKind::Authentication | ErrorKind::Authorization | ErrorKind::CredentialStore => 4,
            ErrorKind::Network | ErrorKind::Tls => 5,
            ErrorKind::PolicyViolation => 6,
            ErrorKind::UncertainOutcome => 7,
            ErrorKind::NotFound => 8,
            ErrorKind::NotSupported => 9,
            ErrorKind::Provider | ErrorKind::Database | ErrorKind::Internal => 1,
        }
    }

    /// Dutch label for the category.
    pub fn label_nl(self) -> &'static str {
        match self {
            ErrorKind::Authentication => "Authenticatiefout",
            ErrorKind::Authorization => "Autorisatiefout",
            ErrorKind::Network => "Netwerkfout",
            ErrorKind::Configuration => "Configuratiefout",
            ErrorKind::Tls => "TLS-fout",
            ErrorKind::Provider => "Providerfout",
            ErrorKind::Database => "Databasefout",
            ErrorKind::Validation => "Ongeldige invoer",
            ErrorKind::PolicyViolation => "Geblokkeerd door beveiligingsbeleid",
            ErrorKind::UncertainOutcome => "Onzeker resultaat",
            ErrorKind::NotFound => "Niet gevonden",
            ErrorKind::NotSupported => "Niet ondersteund",
            ErrorKind::CredentialStore => "Fout in de beveiligde opslag",
            ErrorKind::Internal => "Interne fout",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailPilotError {
    pub kind: ErrorKind,
    /// Dutch, user-facing, free of secrets.
    pub message: String,
    /// Optional probable cause ("Mogelijke oorzaak").
    pub cause: Option<String>,
    /// Optional suggestions ("Wat kunt u doen?").
    pub hints: Vec<String>,
}

impl MailPilotError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            cause: None,
            hints: Vec::new(),
        }
    }

    pub fn with_cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hints.push(hint.into());
        self
    }

    pub fn validation(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, m)
    }
    pub fn config(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Configuration, m)
    }
    pub fn policy(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::PolicyViolation, m)
    }
    pub fn database(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Database, m)
    }
    pub fn not_found(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, m)
    }
    pub fn not_supported(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotSupported, m)
    }
    pub fn internal(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, m)
    }
    pub fn network(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, m)
    }
    pub fn provider(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Provider, m)
    }
    pub fn auth(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Authentication, m)
    }
    pub fn credential_store(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::CredentialStore, m)
    }

    /// Multi-line Dutch rendering for the terminal.
    pub fn render_nl(&self) -> String {
        let mut out = self.message.clone();
        if let Some(c) = &self.cause {
            out.push_str("\n\nMogelijke oorzaak:\n");
            out.push_str(c);
        }
        if !self.hints.is_empty() {
            out.push_str("\n\nWat kunt u doen?");
            for h in &self.hints {
                out.push_str("\n- ");
                out.push_str(h);
            }
        }
        out
    }
}

impl fmt::Display for MailPilotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.label_nl(), self.message)
    }
}

impl std::error::Error for MailPilotError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_contains_cause_and_hints() {
        let e = MailPilotError::network("Kan geen verbinding maken met Protagonist.")
            .with_cause("De IMAP-server reageert niet binnen de ingestelde tijd.")
            .with_hint("Controleer uw internetverbinding.")
            .with_hint("Voer mailpilot doctor uit.");
        let r = e.render_nl();
        assert!(r.starts_with("Kan geen verbinding maken met Protagonist."));
        assert!(r.contains("Mogelijke oorzaak:\nDe IMAP-server"));
        assert!(r.contains("Wat kunt u doen?\n- Controleer"));
        assert_eq!(e.kind.code(), "network_error");
    }

    #[test]
    fn exit_codes_are_distinct_for_important_kinds() {
        assert_ne!(
            ErrorKind::PolicyViolation.exit_code(),
            ErrorKind::UncertainOutcome.exit_code()
        );
        assert_ne!(ErrorKind::PolicyViolation.exit_code(), 0);
    }
}
