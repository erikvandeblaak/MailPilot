//! `config.toml`: schema, loading, validation and atomic saving.
//!
//! Secrets are never stored here. Unknown keys are rejected (typos must not silently weaken
//! the configuration), and keys that look like secrets get a dedicated error message.

use mailpilot_core::ids::{AccountId, ProviderKind};
use mailpilot_core::model::{AccountInfo, MailAddress};
use mailpilot_core::policy::{PolicySettings, PrivacyProfile, SecurityMode};
use mailpilot_core::{MailPilotError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub application: ApplicationConfig,
    pub security: SecurityConfig,
    pub privacy: PrivacyConfig,
    pub sync: SyncConfig,
    pub logging: LoggingConfig,
    pub followups: FollowupConfig,
    pub accounts: BTreeMap<String, AccountConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ApplicationConfig {
    pub language: String,
    pub theme: String,
    /// Always false; present so users can see it. MailPilot has no telemetry.
    pub telemetry: bool,
    /// Name shown in the dashboard header.
    pub user_name: Option<String>,
    /// Plain ASCII borders/symbols for terminals without full Unicode.
    pub ascii: bool,
}

impl Default for ApplicationConfig {
    fn default() -> Self {
        Self {
            language: "nl-NL".into(),
            theme: "midnight".into(),
            telemetry: false,
            user_name: None,
            ascii: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SecurityConfig {
    pub mode: SecurityMode,
    /// How long a prepared action waits for approval.
    pub pending_action_ttl_seconds: u32,
    /// Window between approval and execution.
    pub approval_timeout_seconds: u32,
    /// Draft mode: may drafts be stored at the provider?
    pub allow_provider_drafts: bool,
    /// Must stay false. Permanent deletion is not implemented; the key exists to make
    /// that explicit and is rejected if set to true.
    pub allow_permanent_delete: bool,
    /// Audit retention in days (0 = keep forever).
    pub audit_retention_days: u32,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            mode: SecurityMode::Draft,
            pending_action_ttl_seconds: 3600,
            approval_timeout_seconds: 300,
            allow_provider_drafts: false,
            allow_permanent_delete: false,
            audit_retention_days: 365,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PrivacyConfig {
    pub profile: PrivacyProfile,
    /// Redact e-mail addresses, phone numbers and IBANs in content handed to AI clients.
    pub redact_personal_data: bool,
    /// Must stay false in v1 (bodies are not cached).
    pub store_message_bodies: bool,
    /// Always false: remote content is never loaded.
    pub load_remote_images: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            profile: PrivacyProfile::SelectedContent,
            redact_personal_data: false,
            store_message_bodies: false,
            load_remote_images: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SyncConfig {
    pub interval_seconds: u32,
    /// Reserved: requests are currently sequential per account (1 connection). Validated
    /// so a future version can honour it without breaking existing files.
    pub max_concurrent_requests: u32,
    /// Messages per folder fetched into the metadata cache on a sync.
    pub initial_messages: u32,
    pub timeout_seconds: u32,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            interval_seconds: 300,
            max_concurrent_requests: 4,
            initial_messages: 500,
            timeout_seconds: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LoggingConfig {
    /// Log level for the log file: error, warn, info or debug.
    pub level: String,
    /// Must stay true: secret redaction is not optional.
    pub redact_secrets: bool,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".into(),
            redact_secrets: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FollowupConfig {
    /// A sent message without an observed reply becomes a follow-up after this many days.
    pub after_days: u32,
    /// Ignore sent messages older than this.
    pub max_age_days: u32,
}

impl Default for FollowupConfig {
    fn default() -> Self {
        Self {
            after_days: 3,
            max_age_days: 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsMode {
    /// Implicit TLS (IMAP 993, SMTP 465).
    Tls,
    /// STARTTLS, required (never falls back to plaintext).
    Starttls,
}

impl TlsMode {
    pub fn label_nl(self) -> &'static str {
        match self {
            TlsMode::Tls => "SSL/TLS",
            TlsMode::Starttls => "STARTTLS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub security: TlsMode,
    pub username: String,
    /// Optional PEM file with the CA certificate(s) of a self-hosted server. When set, ONLY
    /// these CAs are trusted for this server (pinning). Verification and hostname checks
    /// remain enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FolderOverrides {
    pub drafts: Option<String>,
    pub sent: Option<String>,
    pub trash: Option<String>,
    pub archive: Option<String>,
    pub junk: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountConfig {
    pub provider: ProviderKind,
    pub display_name: String,
    pub email: String,
    #[serde(default)]
    pub sender_name: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub imap: Option<ServerConfig>,
    #[serde(default)]
    pub smtp: Option<ServerConfig>,
    #[serde(default)]
    pub folders: FolderOverrides,
    /// Per-account privacy override (stricter or looser than the global profile).
    #[serde(default)]
    pub privacy_profile: Option<PrivacyProfile>,
    /// Gmail: path to the downloaded OAuth client JSON (contains no user tokens).
    #[serde(default)]
    pub oauth_client_file: Option<String>,
    /// Gmail: the access level that was authorised (least privilege per mode).
    #[serde(default)]
    pub gmail_access: Option<mailpilot_gmail::Access>,
}

fn yes() -> bool {
    true
}

const SECRET_KEYS: &[&str] = &[
    "password",
    "passwd",
    "wachtwoord",
    "token",
    "refresh_token",
    "access_token",
    "secret",
    "client_secret",
    "app_password",
];

impl Config {
    /// Load from `path`; a missing file yields the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(MailPilotError::config(format!(
                    "Kan {} niet lezen: {e}",
                    path.display()
                )));
            }
        };
        Self::parse(&text).map_err(|e| {
            e.with_hint(format!("Controleer {}.", path.display()))
                .with_hint("Voer 'mailpilot config' uit om de huidige instellingen te zien.")
        })
    }

    pub fn parse(text: &str) -> Result<Self> {
        // Reject secrets before schema validation, with a clear message.
        if let Ok(value) = text.parse::<toml::Table>()
            && let Some(k) = find_secret_key(&value)
        {
            return Err(MailPilotError::config(format!(
                "Het configuratiebestand bevat de sleutel '{k}'. Wachtwoorden en tokens horen niet in config.toml."
            ))
            .with_hint("Verwijder deze regel. MailPilot bewaart wachtwoorden in de beveiligde opslag van het besturingssysteem.")
            .with_hint("Stel een wachtwoord in met 'mailpilot accounts password <account>'."));
        }
        let cfg: Config = toml::from_str(text).map_err(|e| {
            MailPilotError::config(format!(
                "Het configuratiebestand is ongeldig: {}",
                mailpilot_core::sanitize::for_terminal_line(&e.to_string(), 400)
            ))
        })?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        if !self.logging.redact_secrets {
            return Err(MailPilotError::config(
                "'redact_secrets' moet true zijn; MailPilot logt nooit ongeredigeerde gegevens.",
            ));
        }
        if !["error", "warn", "info", "debug"].contains(&self.logging.level.as_str()) {
            return Err(MailPilotError::config(
                "'[logging] level' moet error, warn, info of debug zijn.",
            ));
        }
        if self.application.telemetry {
            return Err(MailPilotError::config(
                "MailPilot heeft geen telemetrie; 'telemetry' moet false zijn.",
            ));
        }
        if self.security.allow_permanent_delete {
            return Err(MailPilotError::config(
                "Definitief verwijderen wordt niet ondersteund; 'allow_permanent_delete' moet false zijn.",
            ));
        }
        if self.privacy.load_remote_images || self.privacy.store_message_bodies {
            return Err(MailPilotError::config(
                "'load_remote_images' en 'store_message_bodies' worden in deze versie niet ondersteund en moeten false zijn.",
            ));
        }
        if !(60..=86_400).contains(&self.security.pending_action_ttl_seconds) {
            return Err(MailPilotError::config(
                "'pending_action_ttl_seconds' moet tussen 60 en 86400 liggen.",
            ));
        }
        if !(30..=3600).contains(&self.security.approval_timeout_seconds) {
            return Err(MailPilotError::config(
                "'approval_timeout_seconds' moet tussen 30 en 3600 liggen.",
            ));
        }
        if !(1..=16).contains(&self.sync.max_concurrent_requests) {
            return Err(MailPilotError::config(
                "'max_concurrent_requests' moet tussen 1 en 16 liggen.",
            ));
        }
        if !(5..=300).contains(&self.sync.timeout_seconds) {
            return Err(MailPilotError::config(
                "'timeout_seconds' moet tussen 5 en 300 liggen.",
            ));
        }
        let mut emails = std::collections::BTreeSet::new();
        for (id, a) in &self.accounts {
            let aid = AccountId::new(id)?;
            MailAddress::outgoing(&a.email, a.sender_name.as_deref())
                .map_err(|e| MailPilotError::config(format!("Account '{aid}': {}", e.message)))?;
            if !emails.insert(a.email.to_ascii_lowercase()) {
                return Err(MailPilotError::config(format!(
                    "Het e-mailadres {} is aan meer dan één account gekoppeld.",
                    a.email
                )));
            }
            match a.provider {
                ProviderKind::ImapSmtp => {
                    for (label, s) in [("imap", &a.imap), ("smtp", &a.smtp)] {
                        let s = s.as_ref().ok_or_else(|| {
                            MailPilotError::config(format!(
                                "Account '{aid}' mist de sectie [{label}]."
                            ))
                        })?;
                        validate_server(&aid, label, s)?;
                    }
                }
                ProviderKind::Gmail => {
                    if a.imap.is_some() || a.smtp.is_some() {
                        return Err(MailPilotError::config(format!(
                            "Account '{aid}' is een Gmail-account en gebruikt de Gmail API; [imap]/[smtp] zijn niet van toepassing."
                        )));
                    }
                    if a.oauth_client_file.is_none() || a.gmail_access.is_none() {
                        return Err(MailPilotError::config(format!(
                            "Gmail-account '{aid}' mist 'oauth_client_file' of 'gmail_access'."
                        ))
                        .with_hint("Voeg het account toe met 'mailpilot accounts add-gmail'."));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn policy(&self) -> PolicySettings {
        PolicySettings {
            mode: self.security.mode,
            allow_provider_drafts: self.security.allow_provider_drafts,
        }
    }

    /// Effective privacy profile for an account (account override wins).
    pub fn privacy_for(&self, account: &AccountId) -> PrivacyProfile {
        self.accounts
            .get(account.as_str())
            .and_then(|a| a.privacy_profile)
            .unwrap_or(self.privacy.profile)
    }

    pub fn account(&self, id: &AccountId) -> Result<&AccountConfig> {
        self.accounts.get(id.as_str()).ok_or_else(|| {
            MailPilotError::not_found(format!("Account '{id}' bestaat niet."))
                .with_hint("Bekijk de accounts met 'mailpilot accounts'.")
        })
    }

    pub fn account_infos(&self) -> Vec<AccountInfo> {
        self.accounts
            .iter()
            .filter_map(|(id, a)| {
                Some(AccountInfo {
                    id: AccountId::new(id).ok()?,
                    provider: a.provider,
                    display_name: a.display_name.clone(),
                    email: a.email.clone(),
                    sender_name: a.sender_name.clone(),
                    enabled: a.enabled,
                })
            })
            .collect()
    }

    pub fn to_toml(&self) -> Result<String> {
        let body = toml::to_string_pretty(self).map_err(|e| {
            MailPilotError::internal(format!("Configuratie kan niet worden opgeslagen: {e}"))
        })?;
        Ok(format!(
            "# MailPilot-configuratie. Bevat geen wachtwoorden of tokens; die staan in de beveiligde opslag van uw besturingssysteem.\n# Wijzig de beveiligingsmodus bij voorkeur via 'mailpilot security mode <modus>'.\n\n{body}"
        ))
    }

    /// Validate and write atomically (temp file + rename).
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let text = self.to_toml()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                MailPilotError::config(format!("Kan configuratiemap niet aanmaken: {e}"))
            })?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)
            .map_err(|e| MailPilotError::config(format!("Kan configuratie niet schrijven: {e}")))?;
        crate::paths::restrict_file(&tmp);
        std::fs::rename(&tmp, path)
            .map_err(|e| MailPilotError::config(format!("Kan configuratie niet vervangen: {e}")))?;
        Ok(())
    }
}

fn validate_server(aid: &AccountId, label: &str, s: &ServerConfig) -> Result<()> {
    let host_ok = !s.host.is_empty()
        && s.host.len() <= 253
        && s.host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !s.host.starts_with(['.', '-']);
    if !host_ok {
        return Err(MailPilotError::config(format!(
            "Account '{aid}': ongeldige {label}-host '{}'.",
            s.host
        )));
    }
    if s.port == 0 {
        return Err(MailPilotError::config(format!(
            "Account '{aid}': ongeldige {label}-poort."
        )));
    }
    if s.username.is_empty() || s.username.chars().any(|c| c.is_control()) {
        return Err(MailPilotError::config(format!(
            "Account '{aid}': ongeldige {label}-gebruikersnaam."
        )));
    }
    Ok(())
}

fn find_secret_key(t: &toml::Table) -> Option<String> {
    for (k, v) in t {
        if SECRET_KEYS.contains(&k.to_ascii_lowercase().as_str()) {
            return Some(k.clone());
        }
        if let toml::Value::Table(inner) = v
            && let Some(f) = find_secret_key(inner)
        {
            return Some(f);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
[application]
language = "nl-NL"
user_name = "Erik van de Blaak"

[security]
mode = "approval"

[accounts.protagonist]
provider = "imap_smtp"
display_name = "Protagonist"
email = "erik@example.nl"
sender_name = "Erik van de Blaak"

[accounts.protagonist.imap]
host = "mail.example.nl"
port = 993
security = "tls"
username = "erik@example.nl"

[accounts.protagonist.smtp]
host = "mail.example.nl"
port = 587
security = "starttls"
username = "erik@example.nl"
"#;

    fn ok<T>(r: Result<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
    }

    #[test]
    fn defaults_are_safe() {
        let c = Config::default();
        assert_eq!(c.security.mode, SecurityMode::Draft);
        assert_eq!(c.privacy.profile, PrivacyProfile::SelectedContent);
        assert!(!c.application.telemetry);
        assert!(!c.security.allow_permanent_delete);
        ok(c.validate());
    }

    #[test]
    fn parses_example_and_roundtrips() {
        let c = ok(Config::parse(EXAMPLE));
        assert_eq!(c.security.mode, SecurityMode::Approval);
        let a = &c.accounts["protagonist"];
        assert_eq!(a.imap.as_ref().map(|s| s.port), Some(993));
        let again = ok(Config::parse(&ok(c.to_toml())));
        assert_eq!(again, c);
    }

    #[test]
    fn rejects_secrets_anywhere() {
        let t = format!("{EXAMPLE}\npassword = \"x\"\n");
        let e = Config::parse(&t)
            .err()
            .unwrap_or_else(|| panic!("must fail"));
        assert!(e.message.contains("Wachtwoorden"));
        let t = EXAMPLE.replace("username = \"erik@example.nl\"\n\n[accounts.protagonist.smtp]", "username = \"erik@example.nl\"\nwachtwoord = \"geheim\"\n\n[accounts.protagonist.smtp]");
        assert!(Config::parse(&t).is_err());
    }

    #[test]
    fn rejects_unknown_keys_and_unsafe_flags() {
        assert!(Config::parse("[security]\nmdoe = \"automation\"\n").is_err());
        assert!(Config::parse("[security]\nallow_permanent_delete = true\n").is_err());
        assert!(Config::parse("[application]\ntelemetry = true\n").is_err());
        assert!(Config::parse("[privacy]\nload_remote_images = true\n").is_err());
        assert!(Config::parse("[security]\nmode = \"god\"\n").is_err());
    }

    #[test]
    fn rejects_bad_accounts() {
        assert!(
            Config::parse(&EXAMPLE.replace("[accounts.protagonist", "[accounts.Prot")).is_err()
        );
        assert!(
            Config::parse(
                &EXAMPLE.replace("host = \"mail.example.nl\"", "host = \"mail example\"")
            )
            .is_err()
        );
        assert!(Config::parse(&EXAMPLE.replace("[accounts.protagonist.smtp]\nhost = \"mail.example.nl\"\nport = 587\nsecurity = \"starttls\"\nusername = \"erik@example.nl\"\n", "")).is_err());
        assert!(
            Config::parse(&EXAMPLE.replace("security = \"starttls\"", "security = \"none\""))
                .is_err(),
            "plaintext is not an option"
        );
    }

    #[test]
    fn duplicate_email_rejected() {
        let mut c = ok(Config::parse(EXAMPLE));
        let a = c.accounts["protagonist"].clone();
        c.accounts.insert("second".into(), a);
        assert!(c.validate().is_err());
    }

    #[test]
    fn save_is_atomic_and_loadable() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let p = dir.path().join("config.toml");
        let c = ok(Config::parse(EXAMPLE));
        ok(c.save(&p));
        assert_eq!(ok(Config::load(&p)), c);
        assert!(!p.with_extension("toml.tmp").exists());
        assert_eq!(
            ok(Config::load(&dir.path().join("missing.toml"))),
            Config::default()
        );
    }

    #[test]
    fn privacy_override_per_account() {
        let t = EXAMPLE.replace(
            "sender_name = \"Erik van de Blaak\"",
            "sender_name = \"Erik van de Blaak\"\nprivacy_profile = \"local_only\"",
        );
        let c = ok(Config::parse(&t));
        let id = ok(AccountId::new("protagonist"));
        assert_eq!(c.privacy_for(&id), PrivacyProfile::LocalOnly);
    }
}
