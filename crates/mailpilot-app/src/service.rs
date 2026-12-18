//! The application service: one entry point for CLI, TUI and MCP.
//!
//! Every operation states which [`Interface`] requests it. Policy, privacy, account
//! isolation and audit logging are applied here, so they cannot be bypassed by choosing a
//! different interface. Approvals are only accepted from trusted local interfaces; the
//! service itself does not verify that a human is present — the CLI/TUI layer additionally
//! requires an interactive terminal.

use crate::config::{AccountConfig, Config};
use crate::credentials::CredentialStore;
use crate::factory::ProviderFactory;
use crate::paths::Paths;
use crate::views::{self, ActionView, ContentPolicy, MessageView, SummaryView};
use jiff::{SignedDuration, Timestamp};
use mailpilot_core::approval::{ActionPayload, ActionStatus, PendingAction};
use mailpilot_core::ids::{AccountId, MessageKey, ProviderKind, ProviderMessageId, ThreadKey};
use mailpilot_core::model::{
    DraftMessage, DraftOrigin, FolderRole, FolderSelector, MailAddress, MailFolder, MailMessage,
    MessageQuery, MessageSummary, forward_subject, reply_subject,
};
use mailpilot_core::policy::{self, ActionKind, Decision, Interface, PrivacyProfile, SecurityMode};
use mailpilot_core::provider::{MailProvider, MailSender, SendOutcome};
use mailpilot_core::{ErrorKind, MailPilotError, Result};
use mailpilot_storage::{AuditEvent, AuditOutcome, LocalDraft, Store};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use uuid::Uuid;

/// Input for a new draft (strings as typed by a user or an AI client).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftInput {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
}

/// Partial update of a draft. `None` = unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftPatch {
    pub to: Option<Vec<String>>,
    pub cc: Option<Vec<String>>,
    pub bcc: Option<Vec<String>>,
    pub subject: Option<String>,
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ExecutionReport {
    pub action_id: String,
    pub status: &'static str,
    pub status_label: &'static str,
    pub detail: String,
}

/// A new IMAP/SMTP account as entered by a human (no password; see
/// [`MailService::add_imap_account`]). Empty `smtp_host` = the IMAP server; empty `username` =
/// the e-mail address; empty `display_name` = the account id.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct NewImapAccount {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub sender_name: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_security: crate::config::TlsMode,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: crate::config::TlsMode,
    pub username: String,
    pub signature: String,
}

/// Longest accepted password for a new account.
pub const MAX_PASSWORD_CHARS: usize = 1024;

/// Result of [`MailService::save_provider_draft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderDraftSaved {
    /// Id of the new copy at the provider (IMAP: Message-ID, Gmail: draft id).
    pub provider_id: String,
    /// An earlier push of this draft left a copy at the provider; it was not removed.
    pub earlier_copy_left: bool,
}

impl NewImapAccount {
    /// Length limits and no control characters (the signature may contain line breaks).
    pub fn check_limits(&self) -> Result<()> {
        let short = [
            &self.id,
            &self.email,
            &self.display_name,
            &self.sender_name,
            &self.imap_host,
            &self.smtp_host,
            &self.username,
        ];
        if short.iter().any(|f| f.chars().count() > 512) || self.signature.chars().count() > 4000 {
            return Err(MailPilotError::validation("Een veld is te lang."));
        }
        if short.iter().any(|f| f.chars().any(char::is_control))
            || self
                .signature
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
        {
            return Err(MailPilotError::validation(
                "Een veld bevat ongeldige (onzichtbare) tekens.",
            ));
        }
        Ok(())
    }
}

/// One server of an account, as shown in the edit form (no secrets).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ServerDetails {
    pub host: String,
    pub port: u16,
    pub security: crate::config::TlsMode,
    pub username: String,
    /// A pinned CA file is kept as is; the app only shows that one is set.
    pub pinned_ca: bool,
}

/// An account's settings for the edit form of a trusted interface. Never contains a
/// password; `has_password` only says whether one is stored.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AccountDetails {
    pub id: String,
    pub provider: ProviderKind,
    pub email: String,
    pub display_name: String,
    pub sender_name: String,
    pub signature: String,
    pub enabled: bool,
    pub imap: Option<ServerDetails>,
    pub smtp: Option<ServerDetails>,
    pub has_password: bool,
    /// A separate SMTP password is stored (changing the IMAP password then leaves it alone).
    pub has_smtp_password: bool,
}

/// What [`MailService::update_account`] changed (Dutch field names, never values).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct AccountUpdate {
    pub changed: Vec<&'static str>,
    pub password_changed: bool,
    /// The message cache was emptied because the mailbox (address or IMAP server) changed.
    pub cache_reset: bool,
    /// Saved, but something afterwards did not work (Dutch, for the user).
    pub warnings: Vec<String>,
}

/// Result of [`MailService::remove_account`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct AccountRemoved {
    /// Gmail only: whether access at Google was revoked (`None` = nothing to revoke).
    pub google_revoked: Option<bool>,
    /// The account is gone from the configuration, but a clean-up step failed (Dutch, for the
    /// user). Removing it again is not possible, so this is reported instead of an error.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InboxResult {
    pub messages: Vec<SummaryView>,
    /// Accounts that could not be read, with a Dutch reason.
    pub errors: Vec<(String, String)>,
    pub next_cursors: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SyncReport {
    pub account: String,
    pub inbox: usize,
    pub sent: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FollowUp {
    pub id: String,
    pub subject: String,
    pub to: Vec<String>,
    pub sent_at: Option<String>,
    pub days_waiting: Option<i64>,
    pub note: &'static str,
}

/// Parse "Naam <adres>" or "adres". Leading/trailing whitespace is trimmed here (user
/// input), the address itself is validated exactly.
pub fn parse_recipient(s: &str) -> Result<MailAddress> {
    let s = s.trim();
    if let Some((name, rest)) = s.rsplit_once('<')
        && let Some(addr) = rest.strip_suffix('>')
    {
        let name = name.trim().trim_matches('"').trim();
        return MailAddress::outgoing(addr.trim(), (!name.is_empty()).then_some(name));
    }
    MailAddress::outgoing(s, None)
}

fn parse_list(v: &[String]) -> Result<Vec<MailAddress>> {
    let mut out: Vec<MailAddress> = Vec::new();
    for s in v {
        for part in s.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
            let a = parse_recipient(part)?;
            if !out.iter().any(|x| x.email.eq_ignore_ascii_case(&a.email)) {
                out.push(a);
            }
        }
    }
    Ok(out)
}

/// Decoded folder name for display (IMAP modified UTF-7).
pub fn folder_display(raw: &str) -> String {
    mailpilot_imap::utf7::decode(raw)
}

pub struct MailService {
    paths: Paths,
    config: RwLock<Config>,
    /// (modified time, length) of config.toml when it was last loaded.
    config_stamp: Mutex<Option<(std::time::SystemTime, u64)>>,
    /// Set when the configuration changed; provider connections are rebuilt.
    providers_stale: std::sync::atomic::AtomicBool,
    store: Mutex<Store>,
    credentials: Arc<dyn CredentialStore>,
    factory: Arc<dyn ProviderFactory>,
    providers: tokio::sync::Mutex<HashMap<AccountId, Arc<dyn MailProvider>>>,
    /// Serialises account additions and removals in this process.
    account_lock: tokio::sync::Mutex<()>,
}

impl MailService {
    /// Open with explicit parts (tests use in-memory stores and mock factories).
    pub fn new(
        paths: Paths,
        config: Config,
        store: Store,
        credentials: Arc<dyn CredentialStore>,
        factory: Arc<dyn ProviderFactory>,
    ) -> Self {
        let s = Self {
            paths,
            config: RwLock::new(config),
            config_stamp: Mutex::new(None),
            providers_stale: std::sync::atomic::AtomicBool::new(false),
            store: Mutex::new(store),
            credentials,
            factory,
            providers: tokio::sync::Mutex::new(HashMap::new()),
            account_lock: tokio::sync::Mutex::new(()),
        };
        s.maintenance();
        s
    }

    /// Open the real environment: config file, database, OS keyring.
    pub fn open(paths: Paths) -> Result<Self> {
        paths.ensure()?;
        let config = Config::load(&paths.config_file)?;
        let store = Store::open(&paths.db_file)?;
        crate::paths::restrict_file(&paths.db_file);
        let credentials: Arc<dyn CredentialStore> =
            Arc::new(crate::credentials::KeyringStore::new(
                paths.isolated.then_some(paths.data_dir.as_path()),
            ));
        let factory = Arc::new(crate::factory::RealFactory {
            credentials: credentials.clone(),
        });
        let s = Self::new(paths, config, store, credentials, factory);
        s.remember_config_stamp();
        Ok(s)
    }

    fn file_stamp(&self) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(&self.paths.config_file).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    fn remember_config_stamp(&self) {
        let st = self.file_stamp();
        if let Ok(mut g) = self.config_stamp.lock() {
            *g = st;
        }
    }

    /// Pick up changes another MailPilot process (CLI/TUI) made to config.toml, so a
    /// long-running MCP server honours a stricter mode or privacy profile immediately.
    /// An invalid file is ignored (the previous, validated settings stay in force).
    fn refresh_config(&self) {
        let Some(now) = self.file_stamp() else { return };
        let Ok(mut stamp) = self.config_stamp.lock() else {
            return;
        };
        if stamp.as_ref() == Some(&now) {
            return;
        }
        match Config::load(&self.paths.config_file) {
            Ok(cfg) => {
                if let Ok(mut c) = self.config.write() {
                    *c = cfg;
                }
                *stamp = Some(now);
                self.providers_stale
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            Err(e) => tracing::warn!(
                "config.toml gewijzigd maar ongeldig; vorige instellingen blijven actief: {}",
                e.message
            ),
        }
    }

    /// Expire due actions, recover crashed executions, apply audit retention.
    fn maintenance(&self) {
        let now = Timestamp::now();
        let retention = self.config().security.audit_retention_days;
        if let Ok(mut st) = self.store.lock() {
            let _ = st.expire_due(now);
            let _ = st.recover_stale_executing(SignedDuration::from_mins(15), now);
            if retention > 0 {
                let _ = st.apply_audit_retention(retention, now);
            }
        }
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn credentials(&self) -> Arc<dyn CredentialStore> {
        self.credentials.clone()
    }

    pub fn config(&self) -> Config {
        self.refresh_config();
        match self.config.read() {
            Ok(c) => c.clone(),
            // Fail closed: if the lock is poisoned, behave as Observer + Local Only.
            Err(_) => {
                let mut c = Config::default();
                c.security.mode = SecurityMode::Observer;
                c.privacy.profile = PrivacyProfile::LocalOnly;
                c
            }
        }
    }

    /// Re-read config.toml (after the user changed it). Provider connections are reset.
    pub async fn reload_config(&self) -> Result<()> {
        let cfg = Config::load(&self.paths.config_file)?;
        if let Ok(mut c) = self.config.write() {
            *c = cfg;
        }
        self.remember_config_stamp();
        self.providers.lock().await.clear();
        Ok(())
    }

    /// Validate + save config (trusted local interfaces only) and apply it.
    pub async fn save_config(&self, cfg: Config, iface: Interface) -> Result<()> {
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Instellingen kunnen alleen in de lokale MailPilot-interface worden gewijzigd.",
            ));
        }
        let old_mode = self.config().security.mode;
        cfg.save(&self.paths.config_file)?;
        let new_mode = cfg.security.mode;
        self.reload_config().await?;
        self.audit(
            "config.saved",
            None,
            None,
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!(
                "modus {} → {}",
                old_mode.as_str(),
                new_mode.as_str()
            )),
        );
        Ok(())
    }

    fn with_store<T>(&self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let mut g = self
            .store
            .lock()
            .map_err(|_| MailPilotError::internal("Databaseslot is beschadigd."))?;
        f(&mut g)
    }

    #[allow(clippy::too_many_arguments)]
    fn audit(
        &self,
        event: &str,
        action_id: Option<&Uuid>,
        account: Option<&AccountId>,
        iface: Interface,
        outcome: AuditOutcome,
        error_code: Option<&str>,
        detail: Option<String>,
    ) {
        let mode = self.config().security.mode;
        let ev = AuditEvent {
            event: event.into(),
            action_id: action_id.map(|i| i.to_string()),
            account_id: account.map(|a| a.to_string()),
            interface: iface,
            mode,
            outcome,
            error_code: error_code.map(str::to_owned),
            correlation_id: None,
            detail,
        };
        if let Err(e) = self.with_store(|s| s.append_audit(ev, Timestamp::now())) {
            tracing::error!("auditlog kan niet worden geschreven: {}", e.message);
        }
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(u64::from(self.config().sync.timeout_seconds))
    }

    fn account(&self, id: &AccountId) -> Result<AccountConfig> {
        let cfg = self.config();
        let a = cfg.account(id)?.clone();
        if !a.enabled {
            return Err(MailPilotError::config(format!(
                "Account '{id}' is uitgeschakeld."
            )));
        }
        Ok(a)
    }

    pub fn account_ids(&self) -> Vec<AccountId> {
        self.config()
            .account_infos()
            .into_iter()
            .filter(|a| a.enabled)
            .map(|a| a.id)
            .collect()
    }

    pub fn accounts(&self) -> Vec<mailpilot_core::model::AccountInfo> {
        self.config().account_infos()
    }

    async fn provider(&self, id: &AccountId) -> Result<Arc<dyn MailProvider>> {
        let mut g = self.providers.lock().await;
        if self
            .providers_stale
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            g.clear();
        }
        if let Some(p) = g.get(id) {
            return Ok(p.clone());
        }
        let cfg = self.account(id)?;
        let p = self.factory.provider(id, &cfg, self.timeout())?;
        g.insert(id.clone(), p.clone());
        Ok(p)
    }

    fn sender(&self, id: &AccountId) -> Result<Arc<dyn MailSender>> {
        let cfg = self.account(id)?;
        self.factory.sender(id, &cfg, self.timeout())
    }

    fn privacy(&self, account: &AccountId) -> PrivacyProfile {
        self.config().privacy_for(account)
    }

    /// Refuse AI access entirely under the Local Only profile.
    fn ai_gate(&self, account: &AccountId, iface: Interface) -> Result<()> {
        if !iface.trusted_view() && !self.privacy(account).ai_metadata() {
            self.audit(
                "privacy.denied",
                None,
                Some(account),
                iface,
                AuditOutcome::Denied,
                Some("privacy_local_only"),
                None,
            );
            return Err(MailPilotError::policy(format!(
                "Account '{account}' staat op het privacyprofiel 'Alleen lokaal'. Er wordt geen e-mailinformatie met AI-clients gedeeld."
            ))
            .with_hint("De gebruiker kan dit wijzigen met 'mailpilot privacy'."));
        }
        Ok(())
    }

    /// May an AI client see anything (metadata) of this account?
    pub fn ai_metadata_allowed(&self, account: &AccountId) -> bool {
        self.privacy(account).ai_metadata()
    }

    /// May an AI client see message content of this account?
    pub fn ai_body_allowed(&self, account: &AccountId) -> bool {
        self.privacy(account).ai_body()
    }

    fn content_policy(&self, account: &AccountId, iface: Interface, multi: bool) -> ContentPolicy {
        // Only the trusted local interfaces see full content; MCP, non-interactive CLI
        // (scripts, agent shells) and automation fall under the privacy profile.
        if iface.trusted_view() {
            return ContentPolicy::local();
        }
        let p = self.privacy(account);
        let redact = self.config().privacy.redact_personal_data;
        if multi {
            ContentPolicy::ai_multi(p, redact)
        } else {
            ContentPolicy::ai_single(p, redact)
        }
    }

    fn own_domains(&self) -> Vec<String> {
        self.accounts()
            .into_iter()
            .filter_map(|a| {
                a.email
                    .rsplit_once('@')
                    .map(|(_, d)| d.to_ascii_lowercase())
            })
            .collect()
    }

    // ------------------------------------------------------------------ reading

    pub async fn folders(&self, account: &AccountId, iface: Interface) -> Result<Vec<MailFolder>> {
        self.ai_gate(account, iface)?;
        self.provider(account).await?.list_folders().await
    }

    /// List messages (one account or all). Results are cached as metadata.
    pub async fn list(
        &self,
        account: Option<&AccountId>,
        query: &MessageQuery,
        iface: Interface,
    ) -> Result<InboxResult> {
        let ids: Vec<AccountId> = match account {
            Some(a) => {
                self.account(a)?;
                vec![a.clone()]
            }
            None => self.account_ids(),
        };
        let mut out = InboxResult {
            messages: Vec::new(),
            errors: Vec::new(),
            next_cursors: Vec::new(),
        };
        let mut all: Vec<MessageSummary> = Vec::new();
        for id in ids {
            if let Err(e) = self.ai_gate(&id, iface) {
                if account.is_some() {
                    return Err(e);
                }
                continue; // silently skip Local Only accounts in combined views
            }
            let r = async { self.provider(&id).await?.list_messages(query).await }.await;
            match r {
                Ok(page) => {
                    let is_sent =
                        matches!(query.folder, Some(FolderSelector::Role(FolderRole::Sent)));
                    let _ = self
                        .with_store(|s| s.upsert_messages(&page.items, is_sent, Timestamp::now()));
                    if let Some(c) = page.next_cursor {
                        out.next_cursors.push((id.to_string(), c));
                    }
                    all.extend(page.items);
                }
                Err(e) => out.errors.push((id.to_string(), e.render_nl())),
            }
        }
        all.sort_by_key(|m| std::cmp::Reverse(m.date));
        all.truncate(query.clamped_limit() as usize);
        out.messages = all
            .iter()
            .map(|m| {
                let cp = self.content_policy(&m.key.account, iface, true);
                views::summary_view(m, cp.include_body, cp.redact_personal)
            })
            .collect();
        if iface == Interface::Mcp {
            self.audit(
                "mcp.list",
                None,
                account,
                iface,
                AuditOutcome::Ok,
                None,
                Some(format!("{} berichten", out.messages.len())),
            );
        }
        Ok(out)
    }

    /// Full message (internal, unfiltered). Never hand this to an AI client directly.
    pub async fn fetch(&self, key: &MessageKey) -> Result<MailMessage> {
        let cfg = self.account(&key.account)?;
        key.ensure_account(&key.account, cfg.provider)?;
        self.provider(&key.account).await?.get_message(key).await
    }

    /// Read one message as a view for `iface` (privacy filtered for AI clients).
    pub async fn read(&self, key: &MessageKey, iface: Interface) -> Result<MessageView> {
        self.ai_gate(&key.account, iface)?;
        let m = self.fetch(key).await?;
        let signals = mailpilot_core::phishing::analyse(&m, &self.own_domains());
        let cp = self.content_policy(&key.account, iface, false);
        if iface == Interface::Mcp {
            self.audit(
                "mcp.read",
                None,
                Some(&key.account),
                iface,
                AuditOutcome::Ok,
                None,
                Some(format!(
                    "bericht gelezen (inhoud gedeeld: {})",
                    if cp.include_body { "ja" } else { "nee" }
                )),
            );
        }
        Ok(views::message_view(&m, cp, signals))
    }

    /// Conversation: native for Gmail, reconstructed from the metadata cache for IMAP.
    pub async fn thread(&self, key: &ThreadKey, iface: Interface) -> Result<Vec<MessageView>> {
        self.ai_gate(&key.account, iface)?;
        let cfg = self.account(&key.account)?;
        if cfg.provider != key.kind {
            return Err(MailPilotError::policy(
                "Conversatie-id hoort niet bij dit account.",
            ));
        }
        let keys: Vec<MessageKey> = match key.kind {
            ProviderKind::Gmail => self
                .provider(&key.account)
                .await?
                .get_thread(key)
                .await?
                .messages
                .into_iter()
                .map(|m| m.key)
                .collect(),
            ProviderKind::ImapSmtp => self
                .with_store(|s| s.thread_message_keys(&key.to_string(), 50))?
                .iter()
                .filter_map(|k| MessageKey::parse(k).ok())
                .filter(|k| k.account == key.account)
                .collect(),
        };
        if keys.is_empty() {
            return Err(
                MailPilotError::not_found("Geen berichten van deze conversatie gevonden.")
                    .with_hint("Voer 'mailpilot sync' uit om de lokale gegevens bij te werken."),
            );
        }
        let cp = self.content_policy(&key.account, iface, true);
        let own = self.own_domains();
        let mut out = Vec::new();
        for k in keys.iter().take(50) {
            if let Ok(m) = self.fetch(k).await {
                let sig = mailpilot_core::phishing::analyse(&m, &own);
                out.push(views::message_view(&m, cp, sig));
            }
        }
        out.sort_by(|a, b| a.summary.date.cmp(&b.summary.date));
        Ok(out)
    }

    // ------------------------------------------------------------------ drafts

    fn require_local_drafts(&self, iface: Interface, account: &AccountId) -> Result<()> {
        if !policy::local_drafts_allowed(&self.config().policy()) {
            self.audit(
                "policy.denied",
                None,
                Some(account),
                iface,
                AuditOutcome::Denied,
                Some("observer_mode"),
                Some("concept".into()),
            );
            return Err(MailPilotError::policy(
                "MailPilot staat in Observer Mode: concepten maken is uitgeschakeld.",
            ));
        }
        Ok(())
    }

    /// The sender is always the account's own address (never chosen by the caller).
    /// The account signature, as it will appear in the draft body (and thus in the
    /// approval preview and the integrity hash).
    fn signature_block(&self, account: &AccountId) -> String {
        match self
            .config()
            .accounts
            .get(account.as_str())
            .and_then(|c| c.signature.clone())
        {
            Some(sig) if !sig.trim().is_empty() => {
                format!("\n\n-- \n{}", sig.replace("\r\n", "\n"))
            }
            _ => String::new(),
        }
    }

    fn sender_address(&self, account: &AccountId) -> Result<MailAddress> {
        let a = self.account(account)?;
        MailAddress::outgoing(&a.email, a.sender_name.as_deref())
    }

    pub fn create_draft(
        &self,
        account: &AccountId,
        input: DraftInput,
        iface: Interface,
    ) -> Result<LocalDraft> {
        self.ai_gate(account, iface)?;
        self.require_local_drafts(iface, account)?;
        let d = DraftMessage {
            account: account.clone(),
            from: self.sender_address(account)?,
            to: parse_list(&input.to)?,
            cc: parse_list(&input.cc)?,
            bcc: parse_list(&input.bcc)?,
            subject: input.subject.trim().to_owned(),
            body_text: format!("{}{}", input.body.trim_end(), self.signature_block(account)),
            origin: DraftOrigin::New,
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
        };
        let saved = self.with_store(|s| s.save_draft(None, &d, Timestamp::now()))?;
        self.audit(
            "draft.created",
            None,
            Some(account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {}", saved.id)),
        );
        Ok(saved)
    }

    fn quote(m: &MailMessage) -> String {
        let who = m
            .summary
            .from
            .as_ref()
            .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()))
            .unwrap_or_else(|| "onbekend".into());
        let when = m
            .summary
            .date
            .map(|d| d.strftime("%d-%m-%Y %H:%M UTC").to_string())
            .unwrap_or_default();
        let body = views::plain_body(m).unwrap_or_default();
        let body = mailpilot_core::sanitize::for_terminal(&body);
        let mut q = format!(
            "\n\nOp {when} schreef {}:\n",
            mailpilot_core::sanitize::for_terminal_line(&who, 100)
        );
        for line in body.lines().take(200) {
            q.push_str("> ");
            q.push_str(line);
            q.push('\n');
        }
        q
    }

    /// Prepare a reply as a local draft on the account that received the message.
    pub async fn reply(
        &self,
        key: &MessageKey,
        body: &str,
        reply_all: bool,
        iface: Interface,
    ) -> Result<LocalDraft> {
        self.ai_gate(&key.account, iface)?;
        self.require_local_drafts(iface, &key.account)?;
        let m = self.fetch(key).await?;
        let me = self.sender_address(&key.account)?;
        let own: Vec<String> = self
            .accounts()
            .into_iter()
            .map(|a| a.email.to_ascii_lowercase())
            .collect();
        let valid = |a: &MailAddress| MailAddress::outgoing(&a.email, a.name.as_deref()).ok();
        let primary: Vec<MailAddress> = if !m.reply_to.is_empty() {
            m.reply_to.clone()
        } else {
            m.summary.from.clone().into_iter().collect()
        };
        let mut to: Vec<MailAddress> = primary.iter().filter_map(valid).collect();
        let mut cc = Vec::new();
        if reply_all {
            for a in m.summary.to.iter().chain(&m.cc).filter_map(valid) {
                if !own.contains(&a.email.to_ascii_lowercase())
                    && !to
                        .iter()
                        .chain(&cc)
                        .any(|x: &MailAddress| x.email.eq_ignore_ascii_case(&a.email))
                {
                    cc.push(a);
                }
            }
        }
        to.retain(|a| !a.email.eq_ignore_ascii_case(&me.email) || primary.len() == 1);
        if to.is_empty() {
            return Err(MailPilotError::validation(
                "Het oorspronkelijke bericht heeft geen geldig afzenderadres om op te antwoorden.",
            ));
        }
        let mut references = m.references.clone();
        if let Some(mid) = &m.summary.message_id {
            references.push(mid.clone());
        }
        references.retain(|r| mailpilot_core::model::is_valid_message_id(r));
        references.dedup();
        if references.len() > 20 {
            references.drain(..references.len() - 20);
        }
        let d = DraftMessage {
            account: key.account.clone(),
            from: me,
            to,
            cc,
            bcc: vec![],
            subject: reply_subject(&mailpilot_core::sanitize::for_terminal_line(
                &m.summary.subject,
                900,
            )),
            body_text: format!(
                "{}{}{}",
                body.trim_end(),
                self.signature_block(&key.account),
                Self::quote(&m)
            ),
            origin: DraftOrigin::Reply {
                to: key.clone(),
                all: reply_all,
            },
            in_reply_to: m
                .summary
                .message_id
                .clone()
                .filter(|i| mailpilot_core::model::is_valid_message_id(i)),
            references,
            attachments: vec![],
        };
        let saved = self.with_store(|s| s.save_draft(None, &d, Timestamp::now()))?;
        self.audit(
            "draft.reply",
            None,
            Some(&key.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {}", saved.id)),
        );
        Ok(saved)
    }

    /// Prepare a forward as a local draft. Attachments are not forwarded in this version.
    pub async fn forward(
        &self,
        key: &MessageKey,
        to: &[String],
        body: &str,
        iface: Interface,
    ) -> Result<LocalDraft> {
        self.ai_gate(&key.account, iface)?;
        self.require_local_drafts(iface, &key.account)?;
        let m = self.fetch(key).await?;
        let from = m
            .summary
            .from
            .as_ref()
            .map(|a| a.email.clone())
            .unwrap_or_default();
        let orig =
            mailpilot_core::sanitize::for_terminal(&views::plain_body(&m).unwrap_or_default());
        let note = if m.attachments.iter().any(|a| !a.inline) {
            "\n[Bijlagen van het oorspronkelijke bericht zijn niet meegestuurd.]\n"
        } else {
            ""
        };
        let fwd = format!(
            "{}{}\n\n---------- Doorgestuurd bericht ----------\nVan: {}\nOnderwerp: {}\n{}\n{}",
            body.trim_end(),
            self.signature_block(&key.account),
            mailpilot_core::sanitize::for_terminal_line(&from, 254),
            mailpilot_core::sanitize::for_terminal_line(&m.summary.subject, 300),
            note,
            orig
        );
        let d = DraftMessage {
            account: key.account.clone(),
            from: self.sender_address(&key.account)?,
            to: parse_list(to)?,
            cc: vec![],
            bcc: vec![],
            subject: forward_subject(&mailpilot_core::sanitize::for_terminal_line(
                &m.summary.subject,
                900,
            )),
            body_text: fwd,
            origin: DraftOrigin::Forward { of: key.clone() },
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
        };
        let saved = self.with_store(|s| s.save_draft(None, &d, Timestamp::now()))?;
        self.audit(
            "draft.forward",
            None,
            Some(&key.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {}", saved.id)),
        );
        Ok(saved)
    }

    pub fn update_draft(
        &self,
        id: &str,
        patch: DraftPatch,
        iface: Interface,
    ) -> Result<LocalDraft> {
        let existing = self.get_draft(id)?;
        self.ai_gate(&existing.draft.account, iface)?;
        self.require_local_drafts(iface, &existing.draft.account)?;
        let mut d = existing.draft.clone();
        if let Some(v) = patch.to {
            d.to = parse_list(&v)?;
        }
        if let Some(v) = patch.cc {
            d.cc = parse_list(&v)?;
        }
        if let Some(v) = patch.bcc {
            d.bcc = parse_list(&v)?;
        }
        if let Some(v) = patch.subject {
            d.subject = v.trim().to_owned();
        }
        if let Some(v) = patch.body {
            d.body_text = v;
        }
        // The sender always follows the account configuration.
        d.from = self.sender_address(&d.account)?;
        let saved = self.with_store(|s| s.save_draft(Some(id), &d, Timestamp::now()))?;
        self.audit(
            "draft.updated",
            None,
            Some(&d.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {id}")),
        );
        Ok(saved)
    }

    pub fn get_draft(&self, id: &str) -> Result<LocalDraft> {
        self.with_store(|s| s.get_draft(id))?.ok_or_else(|| {
            MailPilotError::not_found(format!(
                "Concept '{}' bestaat niet.",
                mailpilot_core::sanitize::for_terminal_line(id, 60)
            ))
        })
    }

    pub fn drafts(&self, account: Option<&AccountId>, limit: u32) -> Result<Vec<LocalDraft>> {
        self.with_store(|s| s.list_drafts(account, limit))
    }

    /// Delete a local draft (no provider change).
    pub fn delete_draft(&self, id: &str, iface: Interface) -> Result<()> {
        let d = self.get_draft(id)?;
        self.ai_gate(&d.draft.account, iface)?;
        self.with_store(|s| s.delete_draft(id))?;
        self.audit(
            "draft.deleted",
            None,
            Some(&d.draft.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {id}")),
        );
        Ok(())
    }

    /// Store a new copy of a local draft at the provider (policy: `allow_provider_drafts`).
    /// An earlier copy stays at the provider: it may have been edited in another mail client,
    /// and MailPilot never removes it (see `MailProvider::save_draft`). Like reading, this
    /// respects the privacy profile: an untrusted interface cannot push a draft of a
    /// 'local only' account.
    pub async fn save_provider_draft(
        &self,
        id: &str,
        iface: Interface,
    ) -> Result<ProviderDraftSaved> {
        let d = self.get_draft(id)?;
        self.ai_gate(&d.draft.account, iface)?;
        match policy::evaluate(&self.config().policy(), ActionKind::SaveProviderDraft) {
            Decision::Allow => {}
            Decision::Deny(r) => {
                self.audit(
                    "policy.denied",
                    None,
                    Some(&d.draft.account),
                    iface,
                    AuditOutcome::Denied,
                    Some("provider_draft"),
                    None,
                );
                return Err(MailPilotError::policy(r));
            }
            Decision::RequireApproval => {
                return Err(MailPilotError::policy(
                    "Opslaan bij de provider vereist goedkeuring.",
                ));
            }
        }
        let p = self.provider(&d.draft.account).await?;
        let pid = p.save_draft(&d.draft).await?;
        self.with_store(|s| s.set_provider_draft_id(id, &pid))?;
        self.audit(
            "draft.provider_saved",
            None,
            Some(&d.draft.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(format!("concept {id}")),
        );
        Ok(ProviderDraftSaved {
            provider_id: pid,
            earlier_copy_left: d.provider_draft_id.is_some(),
        })
    }

    // ------------------------------------------------------------------ actions

    fn prepare(
        &self,
        account: &AccountId,
        payload: ActionPayload,
        reason: Option<String>,
        iface: Interface,
    ) -> Result<PendingAction> {
        let kind = payload.kind();
        let cfg = self.config();
        match policy::evaluate(&cfg.policy(), kind) {
            Decision::Deny(r) => {
                self.audit(
                    "policy.denied",
                    None,
                    Some(account),
                    iface,
                    AuditOutcome::Denied,
                    Some("policy_violation"),
                    Some(kind.as_str().into()),
                );
                return Err(MailPilotError::policy(r));
            }
            Decision::Allow | Decision::RequireApproval => {}
        }
        let ttl = SignedDuration::from_secs(i64::from(cfg.security.pending_action_ttl_seconds));
        let a = PendingAction::new(
            account.clone(),
            payload,
            iface,
            reason,
            Timestamp::now(),
            ttl,
        )?;
        self.with_store(|s| s.insert_action(&a))?;
        self.audit(
            "action.prepared",
            Some(&a.id),
            Some(account),
            iface,
            AuditOutcome::Pending,
            None,
            Some(kind.as_str().into()),
        );
        Ok(a)
    }

    /// Propose sending a local draft. Executes only after human approval.
    pub fn prepare_send(
        &self,
        draft_id: &str,
        reason: Option<String>,
        iface: Interface,
    ) -> Result<ActionView> {
        let d = self.get_draft(draft_id)?;
        self.ai_gate(&d.draft.account, iface)?;
        // One open send proposal per draft: approving two would send twice.
        let open = self.with_store(|st| {
            st.list_actions(
                &[ActionStatus::AwaitingApproval, ActionStatus::Approved],
                500,
            )
        })?;
        if open.iter().any(
            |a| matches!(&a.payload, ActionPayload::Send { draft_id, .. } if draft_id == &d.id),
        ) {
            return Err(MailPilotError::validation(
                "Voor dit concept wacht al een verzendvoorstel op goedkeuring. Annuleer dat eerst als u het wilt vervangen.",
            ));
        }
        let me = self.sender_address(&d.draft.account)?;
        if !d.draft.from.email.eq_ignore_ascii_case(&me.email) {
            return Err(MailPilotError::policy(
                "De afzender van het concept komt niet overeen met het account. Verzending geblokkeerd.",
            ));
        }
        if !d.draft.has_recipients() {
            return Err(MailPilotError::validation(
                "Het concept heeft nog geen ontvangers.",
            ));
        }
        if !d.draft.bcc.is_empty()
            && self.account(&d.draft.account)?.provider == ProviderKind::Gmail
        {
            // The Gmail API derives recipients from the headers; MailPilot never writes a Bcc
            // header, so BCC recipients would silently not receive the message.
            return Err(MailPilotError::not_supported(
                "BCC wordt bij Gmail-accounts in deze versie niet ondersteund. Verwijder de BCC-ontvangers of zet ze in CC.",
            ));
        }
        let a = self.prepare(
            &d.draft.account,
            ActionPayload::Send {
                draft: d.draft.clone(),
                draft_id: d.id.clone(),
                attachment_sha256: vec![],
            },
            reason,
            iface,
        )?;
        self.action_view_for(&a, iface).ok_or_else(|| {
            MailPilotError::policy("Dit account is niet zichtbaar voor deze interface.")
        })
    }

    /// Propose a mailbox change. All messages must belong to one account.
    pub fn prepare_mailbox(
        &self,
        kind: ActionKind,
        messages: Vec<MessageKey>,
        folder: Option<String>,
        labels: (Vec<String>, Vec<String>),
        reason: Option<String>,
        iface: Interface,
    ) -> Result<ActionView> {
        let account = messages
            .first()
            .map(|m| m.account.clone())
            .ok_or_else(|| MailPilotError::validation("Geen berichten opgegeven."))?;
        if messages.iter().any(|m| m.account != account) {
            return Err(MailPilotError::validation(
                "Eén actie mag alleen berichten van één account bevatten.",
            ));
        }
        self.ai_gate(&account, iface)?;
        let cfg = self.account(&account)?;
        for m in &messages {
            m.ensure_account(&account, cfg.provider)?;
        }
        if kind == ActionKind::Label && cfg.provider == ProviderKind::ImapSmtp {
            return Err(MailPilotError::not_supported(
                "Labels worden bij IMAP-accounts niet ondersteund; gebruik verplaatsen naar een map.",
            ));
        }
        let payload = match kind {
            ActionKind::Archive => ActionPayload::Archive { messages },
            ActionKind::Trash => ActionPayload::Trash { messages },
            ActionKind::Restore => ActionPayload::Restore { messages },
            ActionKind::MarkRead => ActionPayload::MarkRead { messages },
            ActionKind::MarkUnread => ActionPayload::MarkUnread { messages },
            ActionKind::Move => ActionPayload::Move {
                messages,
                to_folder: folder
                    .ok_or_else(|| MailPilotError::validation("Geen doelmap opgegeven."))?,
            },
            ActionKind::Label => ActionPayload::Label {
                messages,
                add: labels.0,
                remove: labels.1,
            },
            ActionKind::Send | ActionKind::SaveProviderDraft => {
                return Err(MailPilotError::validation(
                    "Gebruik prepare_send voor verzending.",
                ));
            }
        };
        let a = self.prepare(&account, payload, reason, iface)?;
        self.action_view_for(&a, iface).ok_or_else(|| {
            MailPilotError::policy("Dit account is niet zichtbaar voor deze interface.")
        })
    }

    /// Is this account visible to `iface` at all?
    pub fn visible_to(&self, account: &AccountId, iface: Interface) -> bool {
        iface.trusted_view() || self.ai_metadata_allowed(account)
    }

    /// Drafts as `iface` may see them: hidden accounts removed; bodies masked when the
    /// privacy profile does not allow content (drafts may quote received mail).
    pub fn drafts_for(
        &self,
        account: Option<&AccountId>,
        limit: u32,
        iface: Interface,
    ) -> Result<Vec<LocalDraft>> {
        Ok(self
            .drafts(account, limit)?
            .into_iter()
            .filter(|d| self.visible_to(&d.draft.account, iface))
            .map(|mut d| {
                if !iface.trusted_view() && !self.ai_body_allowed(&d.draft.account) {
                    d.draft.body_text = "(Niet gedeeld: het privacyprofiel staat het delen van berichtinhoud niet toe.)".into();
                }
                d
            })
            .collect())
    }

    pub fn followups_for(
        &self,
        account: Option<&AccountId>,
        limit: u32,
        iface: Interface,
    ) -> Result<Vec<FollowUp>> {
        Ok(self
            .followups(account, limit)?
            .into_iter()
            .filter(|f| self.key_visible(&f.id, iface))
            .collect())
    }

    pub fn unanswered_for(
        &self,
        account: Option<&AccountId>,
        days: u32,
        limit: u32,
        iface: Interface,
    ) -> Result<Vec<SummaryView>> {
        Ok(self
            .unanswered(account, days, limit)?
            .into_iter()
            .filter(|m| self.key_visible(&m.id, iface))
            .collect())
    }

    /// Audit entries; entries of hidden accounts are removed for untrusted interfaces.
    pub fn audit_for(
        &self,
        limit: u32,
        iface: Interface,
    ) -> Result<Vec<mailpilot_storage::AuditEntry>> {
        let entries = self.store_read(|s| s.list_audit(limit, None))?;
        Ok(entries
            .into_iter()
            .filter(|e| {
                iface.trusted_view()
                    || e.event.account_id.as_deref().is_none_or(|a| {
                        AccountId::new(a)
                            .map(|a| self.ai_metadata_allowed(&a))
                            .unwrap_or(false)
                    })
            })
            .collect())
    }

    /// Pending actions as views for `iface` (hidden accounts removed, bodies masked).
    pub fn pending_views(&self, limit: u32, iface: Interface) -> Result<Vec<ActionView>> {
        Ok(self
            .pending(limit)?
            .iter()
            .filter_map(|a| self.action_view_for(a, iface))
            .collect())
    }

    fn key_visible(&self, message_key: &str, iface: Interface) -> bool {
        iface.trusted_view()
            || message_key
                .split(':')
                .next()
                .and_then(|a| AccountId::new(a).ok())
                .is_some_and(|a| self.ai_metadata_allowed(&a))
    }

    /// The view of an action for `iface`, or `None` if the account is hidden from it.
    pub fn action_view_for(&self, a: &PendingAction, iface: Interface) -> Option<ActionView> {
        if iface.trusted_view() {
            return Some(views::action_view(a));
        }
        if !self.ai_metadata_allowed(&a.account) {
            return None;
        }
        Some(if self.ai_body_allowed(&a.account) {
            views::action_view(a)
        } else {
            views::action_view_without_body(a)
        })
    }

    /// Pending actions as `iface` may see them: hidden accounts removed and send bodies masked
    /// for untrusted interfaces (same rules as [`Self::action_view_for`]).
    pub fn pending_for(&self, limit: u32, iface: Interface) -> Result<Vec<PendingAction>> {
        let all = self.pending(limit)?;
        if iface.trusted_view() {
            return Ok(all);
        }
        Ok(all
            .into_iter()
            .filter(|a| self.ai_metadata_allowed(&a.account))
            .map(|a| {
                if self.ai_body_allowed(&a.account) {
                    a
                } else {
                    views::action_without_body(&a)
                }
            })
            .collect())
    }

    pub fn pending(&self, limit: u32) -> Result<Vec<PendingAction>> {
        let _ = self.with_store(|s| s.expire_due(Timestamp::now()));
        self.with_store(|s| {
            s.list_actions(
                &[
                    ActionStatus::AwaitingApproval,
                    ActionStatus::Approved,
                    ActionStatus::UnknownOutcome,
                ],
                limit,
            )
        })
    }

    pub fn actions(&self, statuses: &[ActionStatus], limit: u32) -> Result<Vec<PendingAction>> {
        self.with_store(|s| s.list_actions(statuses, limit))
    }

    pub fn action(&self, id: &Uuid) -> Result<PendingAction> {
        let _ = self.with_store(|s| s.expire_due(Timestamp::now()));
        self.with_store(|s| s.get_action(id))?
            .ok_or_else(|| MailPilotError::not_found("Actie niet gevonden."))
    }

    pub fn action_result(&self, id: &Uuid) -> Result<(Option<String>, Option<String>)> {
        Ok(self
            .with_store(|s| s.action_result(id))?
            .unwrap_or((None, None)))
    }

    /// Cancel (any interface may cancel: it only makes things safer).
    pub fn cancel(&self, id: &Uuid, iface: Interface) -> Result<()> {
        let a = self.action(id)?;
        if !iface.trusted_view() && !self.ai_metadata_allowed(&a.account) {
            return Err(MailPilotError::not_found("Actie niet gevonden."));
        }
        self.with_store(|s| s.cancel_action(id, Timestamp::now()))?;
        self.audit(
            "action.cancelled",
            Some(id),
            Some(&a.account),
            iface,
            AuditOutcome::Ok,
            None,
            None,
        );
        Ok(())
    }

    /// Reject (trusted interfaces only).
    pub fn reject(&self, id: &Uuid, iface: Interface) -> Result<()> {
        let a = self.action(id)?;
        self.with_store(|s| s.reject_action(id, iface, Timestamp::now()))?;
        self.audit(
            "action.rejected",
            Some(id),
            Some(&a.account),
            iface,
            AuditOutcome::Ok,
            None,
            None,
        );
        Ok(())
    }

    /// Approve the action exactly as displayed (`displayed_hash`) and execute it.
    pub async fn approve_and_execute(
        &self,
        id: &Uuid,
        displayed_hash: &str,
        iface: Interface,
    ) -> Result<ExecutionReport> {
        if !iface.may_approve() {
            self.audit(
                "approval.denied",
                Some(id),
                None,
                iface,
                AuditOutcome::Denied,
                Some("untrusted_interface"),
                None,
            );
            return Err(MailPilotError::policy(
                "Goedkeuren kan alleen in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        let validity =
            SignedDuration::from_secs(i64::from(self.config().security.approval_timeout_seconds));
        let a = self.action(id)?;
        // The mode may have changed since the action was prepared.
        if let Decision::Deny(r) = policy::evaluate(&self.config().policy(), a.kind) {
            return Err(MailPilotError::policy(format!(
                "{r} Goedkeuren is daarom niet mogelijk."
            )));
        }
        match self
            .with_store(|s| s.approve_action(id, displayed_hash, iface, Timestamp::now(), validity))
        {
            Ok(_) => self.audit(
                "action.approved",
                Some(id),
                Some(&a.account),
                iface,
                AuditOutcome::Ok,
                None,
                None,
            ),
            Err(e) => {
                self.audit(
                    "action.approve_failed",
                    Some(id),
                    Some(&a.account),
                    iface,
                    AuditOutcome::Denied,
                    Some(e.kind.code()),
                    Some(e.message.clone()),
                );
                return Err(e);
            }
        }
        self.execute(id, iface).await
    }

    /// Execute an approved action (trusted interfaces only).
    pub async fn execute(&self, id: &Uuid, iface: Interface) -> Result<ExecutionReport> {
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Uitvoeren kan alleen vanuit de vertrouwde lokale interface.",
            ));
        }
        let pre = self.action(id)?;
        // Re-check policy against the *current* configuration.
        if let Decision::Deny(r) = policy::evaluate(&self.config().policy(), pre.kind) {
            let _ = self.with_store(|s| s.cancel_action(id, Timestamp::now()));
            self.audit(
                "action.blocked",
                Some(id),
                Some(&pre.account),
                iface,
                AuditOutcome::Denied,
                Some("policy_violation"),
                Some(r.clone()),
            );
            return Err(MailPilotError::policy(format!(
                "{r} De goedgekeurde actie is geannuleerd."
            )));
        }
        let a = self.with_store(|s| s.begin_execution(id, Timestamp::now()))?;
        self.audit(
            "action.executing",
            Some(id),
            Some(&a.account),
            iface,
            AuditOutcome::Pending,
            None,
            None,
        );
        let (status, detail, code) = self.run(&a).await;
        let _ = self.with_store(|s| {
            s.finish_execution(id, status, Some(&detail), code.as_deref(), Timestamp::now())
        });
        let outcome = match status {
            ActionStatus::Succeeded => AuditOutcome::Ok,
            ActionStatus::UnknownOutcome => AuditOutcome::Unknown,
            _ => AuditOutcome::Failed,
        };
        self.audit(
            "action.executed",
            Some(id),
            Some(&a.account),
            iface,
            outcome,
            code.as_deref(),
            Some(detail.clone()),
        );
        Ok(ExecutionReport {
            action_id: id.to_string(),
            status: status.as_str(),
            status_label: status.label_nl(),
            detail,
        })
    }

    fn message_id_for(a: &PendingAction, from: &MailAddress) -> String {
        format!("<{}.mailpilot@{}>", a.id.simple(), from.domain())
    }

    /// Perform the side effect. Uses only the approved payload (never re-reads the draft).
    async fn run(&self, a: &PendingAction) -> (ActionStatus, String, Option<String>) {
        let fail = |e: MailPilotError| {
            let st = if e.kind == ErrorKind::Network {
                ActionStatus::UnknownOutcome
            } else {
                ActionStatus::Failed
            };
            (st, e.render_nl(), Some(e.kind.code().to_owned()))
        };
        match &a.payload {
            ActionPayload::Send {
                draft, draft_id, ..
            } => {
                // The sender must (still) match the account.
                match self.sender_address(&a.account) {
                    Ok(me) if me.email.eq_ignore_ascii_case(&draft.from.email) => {}
                    Ok(_) => {
                        return (
                            ActionStatus::Failed,
                            "Afzender komt niet meer overeen met het account.".into(),
                            Some("policy_violation".into()),
                        );
                    }
                    Err(e) => {
                        return (
                            ActionStatus::Failed,
                            e.render_nl(),
                            Some(e.kind.code().into()),
                        );
                    }
                }
                // The signature is part of the draft body (added when the draft was created),
                // so exactly the approved text is sent; nothing is appended here.
                let mid = Self::message_id_for(a, &draft.from);
                let out =
                    match mailpilot_imap::mime::build_outgoing(draft, &mid, None, Timestamp::now())
                    {
                        Ok(o) => o,
                        Err(e) => {
                            return (
                                ActionStatus::Failed,
                                e.render_nl(),
                                Some(e.kind.code().into()),
                            );
                        }
                    };
                let sender = match self.sender(&a.account) {
                    Ok(s) => s,
                    Err(e) => {
                        return (
                            ActionStatus::Failed,
                            e.render_nl(),
                            Some(e.kind.code().into()),
                        );
                    }
                };
                match sender
                    .send_raw(&out.envelope_from, &out.recipients, &out.rfc5322)
                    .await
                {
                    SendOutcome::Accepted { .. } => {
                        let mut detail = format!("Verzonden. Message-ID: {mid}");
                        if let Ok(p) = self.provider(&a.account).await
                            && let Err(e) = p.store_sent_copy(&out.rfc5322).await
                        {
                            detail.push_str(&format!(
                                "\nLet op: kopie in 'Verzonden' opslaan mislukt: {}",
                                e.message
                            ));
                        }
                        let _ = self.with_store(|s| s.delete_draft(draft_id));
                        (ActionStatus::Succeeded, detail, None)
                    }
                    SendOutcome::Rejected { reason } => (
                        ActionStatus::Failed,
                        format!("Niet verzonden. {reason}"),
                        Some("provider_error".into()),
                    ),
                    SendOutcome::Unknown { reason } => (
                        ActionStatus::UnknownOutcome,
                        format!(
                            "Uitkomst onbekend: {reason}\nMessage-ID: {mid}\nMailPilot verzendt niet automatisch opnieuw. Controleer bij de ontvanger of in uw webmail of het bericht is aangekomen."
                        ),
                        Some("uncertain_outcome".into()),
                    ),
                }
            }
            p => {
                let provider = match self.provider(&a.account).await {
                    Ok(p) => p,
                    Err(e) => return fail(e),
                };
                let msgs = p.messages();
                let r = match p {
                    ActionPayload::Archive { .. } => provider.archive(msgs).await,
                    ActionPayload::Trash { .. } => provider.trash(msgs).await,
                    ActionPayload::Restore { .. } => provider.restore(msgs).await,
                    ActionPayload::Move { to_folder, .. } => {
                        provider.move_to(msgs, to_folder).await
                    }
                    ActionPayload::MarkRead { .. } => provider.set_read(msgs, true).await,
                    ActionPayload::MarkUnread { .. } => provider.set_read(msgs, false).await,
                    ActionPayload::Label { add, remove, .. } => {
                        provider.set_labels(msgs, add, remove).await
                    }
                    ActionPayload::Send { .. } => Err(MailPilotError::internal(
                        "Verzending hoort niet in dit pad.",
                    )),
                };
                match r {
                    Ok(cr) if cr.failed.is_empty() => (
                        ActionStatus::Succeeded,
                        format!("{} bericht(en) verwerkt.", cr.succeeded.len()),
                        None,
                    ),
                    Ok(cr) => {
                        let first = cr
                            .failed
                            .first()
                            .map(|(_, e)| e.clone())
                            .unwrap_or_default();
                        (
                            ActionStatus::Failed,
                            format!(
                                "{} gelukt, {} mislukt. Eerste fout: {first}",
                                cr.succeeded.len(),
                                cr.failed.len()
                            ),
                            Some("partial_failure".into()),
                        )
                    }
                    Err(e) => fail(e),
                }
            }
        }
    }

    /// Try to determine the outcome of an `UnknownOutcome` send by searching the Sent
    /// folder. Returns `Some(true)` if found (then marked Succeeded).
    pub async fn reconcile(&self, id: &Uuid, iface: Interface) -> Result<Option<bool>> {
        let a = self.action(id)?;
        if a.status != ActionStatus::UnknownOutcome {
            return Err(MailPilotError::validation(
                "Alleen acties met een onbekende uitkomst kunnen worden gecontroleerd.",
            ));
        }
        let ActionPayload::Send { draft, .. } = &a.payload else {
            return Ok(None);
        };
        let mid = Self::message_id_for(&a, &draft.from);
        let found = self.provider(&a.account).await?.sent_contains(&mid).await?;
        if found == Some(true) {
            self.with_store(|s| {
                s.finish_execution(
                    id,
                    ActionStatus::Succeeded,
                    Some("Gevonden in Verzonden (reconciliatie)."),
                    None,
                    Timestamp::now(),
                )
            })?;
            self.audit(
                "action.reconciled",
                Some(id),
                Some(&a.account),
                iface,
                AuditOutcome::Ok,
                None,
                None,
            );
        }
        Ok(found)
    }

    /// The user decides the outcome of an `UnknownOutcome` action (trusted only).
    pub fn resolve_unknown(&self, id: &Uuid, delivered: bool, iface: Interface) -> Result<()> {
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Alleen de gebruiker kan dit vastleggen, in de lokale interface.",
            ));
        }
        let a = self.action(id)?;
        let (st, txt) = if delivered {
            (
                ActionStatus::Succeeded,
                "Door gebruiker gemarkeerd als verzonden.",
            )
        } else {
            (
                ActionStatus::Failed,
                "Door gebruiker gemarkeerd als niet verzonden.",
            )
        };
        self.with_store(|s| s.finish_execution(id, st, Some(txt), None, Timestamp::now()))?;
        self.audit(
            "action.resolved",
            Some(id),
            Some(&a.account),
            iface,
            AuditOutcome::Ok,
            None,
            Some(txt.into()),
        );
        Ok(())
    }

    // ------------------------------------------------------------------ sync & analysis

    /// Refresh the metadata cache (newest messages of Inbox and Sent).
    /// [`MailService::sync`] for an interface: accounts the interface may not see (privacy
    /// profile `local_only` for non-trusted interfaces) are skipped silently in a combined
    /// sync and refused when named explicitly, so not even their id or counts are revealed.
    pub async fn sync_for(
        &self,
        account: Option<&AccountId>,
        iface: Interface,
    ) -> Result<Vec<SyncReport>> {
        if let Some(a) = account {
            self.ai_gate(a, iface)?;
            return Ok(self.sync(Some(a)).await);
        }
        let mut out = Vec::new();
        for id in self.account_ids() {
            if self.ai_gate(&id, iface).is_ok() {
                out.extend(self.sync(Some(&id)).await);
            }
        }
        Ok(out)
    }

    pub async fn sync(&self, account: Option<&AccountId>) -> Vec<SyncReport> {
        let ids = match account {
            Some(a) => vec![a.clone()],
            None => self.account_ids(),
        };
        let n = self.config().sync.initial_messages.clamp(1, 5000);
        let mut out = Vec::new();
        for id in ids {
            let mut rep = SyncReport {
                account: id.to_string(),
                inbox: 0,
                sent: 0,
                error: None,
            };
            for (role, is_sent) in [(FolderRole::Inbox, false), (FolderRole::Sent, true)] {
                let mut cursor = None;
                let mut fetched = 0usize;
                loop {
                    let q = MessageQuery {
                        folder: Some(FolderSelector::Role(role)),
                        limit: 200,
                        cursor: cursor.clone(),
                        ..Default::default()
                    };
                    let r = async { self.provider(&id).await?.list_messages(&q).await }.await;
                    match r {
                        Ok(page) => {
                            fetched += page.items.len();
                            let _ = self.with_store(|s| {
                                s.upsert_messages(&page.items, is_sent, Timestamp::now())
                            });
                            cursor = page.next_cursor;
                            if cursor.is_none() || fetched >= n as usize {
                                break;
                            }
                        }
                        Err(e) => {
                            if !(role == FolderRole::Sent && e.kind == ErrorKind::NotFound) {
                                rep.error = Some(e.render_nl());
                            }
                            break;
                        }
                    }
                }
                if is_sent {
                    rep.sent = fetched
                } else {
                    rep.inbox = fetched
                }
            }
            let _ = self.with_store(|s| {
                s.set_sync_cursor(
                    &id,
                    "last_sync",
                    &Timestamp::now().to_string(),
                    Timestamp::now(),
                )
            });
            out.push(rep);
        }
        out
    }

    pub fn last_sync(&self, account: &AccountId) -> Option<String> {
        self.with_store(|s| s.sync_cursor(account, "last_sync"))
            .ok()
            .flatten()
    }

    /// Sent messages without an observed reply (from the metadata cache).
    pub fn followups(&self, account: Option<&AccountId>, limit: u32) -> Result<Vec<FollowUp>> {
        let cfg = self.config();
        let now = Timestamp::now();
        let rows = self.with_store(|s| {
            s.sent_without_reply(
                account,
                SignedDuration::from_hours(24 * i64::from(cfg.followups.after_days)),
                SignedDuration::from_hours(24 * i64::from(cfg.followups.max_age_days)),
                now,
                limit,
            )
        })?;
        Ok(rows
            .into_iter()
            .map(|r| FollowUp {
                id: r.message_key,
                subject: mailpilot_core::sanitize::for_terminal_line(&r.subject, 300),
                to: serde_json::from_str::<Vec<String>>(&r.to_json).unwrap_or_default(),
                sent_at: r.date_ms.and_then(|d| Timestamp::from_millisecond(d).ok()).map(|t| t.to_string()),
                days_waiting: r.date_ms.map(|d| (now.as_millisecond() - d) / 86_400_000),
                note: "Geen antwoord waargenomen in MailPilot. Dit bewijst niet dat er niet via een ander kanaal is gereageerd.",
            })
            .collect())
    }

    /// Received messages without an observed reply from the user.
    pub fn unanswered(
        &self,
        account: Option<&AccountId>,
        days: u32,
        limit: u32,
    ) -> Result<Vec<SummaryView>> {
        let rows = self.with_store(|s| {
            s.received_without_reply(
                account,
                SignedDuration::from_hours(24 * i64::from(days)),
                Timestamp::now(),
                limit,
            )
        })?;
        Ok(rows
            .iter()
            .filter(|r| {
                let own = self.own_domains();
                !r.from_email
                    .as_ref()
                    .is_some_and(|f| own.iter().any(|d| f.ends_with(&format!("@{d}"))))
            })
            .map(|r| SummaryView {
                id: r.message_key.clone(),
                account: r.account_id.clone(),
                thread_id: None,
                folder: None,
                from: r.from_email.clone().map(|e| views::AddressView {
                    name: r
                        .from_name
                        .as_deref()
                        .map(|n| mailpilot_core::sanitize::for_terminal_line(n, 120)),
                    email: mailpilot_core::sanitize::for_terminal_line(&e, 254),
                }),
                to: vec![],
                subject: mailpilot_core::sanitize::for_terminal_line(&r.subject, 300),
                date: r
                    .date_ms
                    .and_then(|d| Timestamp::from_millisecond(d).ok())
                    .map(|t| t.to_string()),
                unread: r.unread,
                flagged: false,
                has_attachments: false,
                snippet: None,
            })
            .collect())
    }

    pub fn store_read<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let g = self
            .store
            .lock()
            .map_err(|_| MailPilotError::internal("Databaseslot is beschadigd."))?;
        f(&g)
    }

    pub fn security_mode(&self) -> SecurityMode {
        self.config().security.mode
    }

    /// Audit an MCP tool call (name only; arguments are not stored).
    pub fn audit_tool_call(&self, tool: &str, outcome: AuditOutcome, error_code: Option<&str>) {
        self.audit(
            "mcp.tool_call",
            None,
            None,
            Interface::Mcp,
            outcome,
            error_code,
            Some(tool.to_owned()),
        );
    }

    /// Capabilities of an account's provider (complete after a successful connection).
    pub async fn capabilities(
        &self,
        id: &AccountId,
    ) -> Result<mailpilot_core::model::ProviderCapabilities> {
        Ok(self.provider(id).await?.capabilities())
    }

    /// Add an IMAP/SMTP account and store its password in the OS keyring. Only a human at a
    /// trusted interface (`may_approve`: dashboard, interactive CLI, desktop app started
    /// cleanly) may do this. The password is never written to the configuration, the audit
    /// log or any output.
    ///
    /// Concurrency and failure (security review of "account toevoegen in de app"): one lock for
    /// all account changes in this process; the configuration is re-read from disk right
    /// before saving, so a setting changed meanwhile in a terminal is kept; a stored password
    /// is removed again when saving fails, and a failed removal is reported, not hidden.
    pub async fn add_imap_account(
        &self,
        a: NewImapAccount,
        password: &secrecy::SecretString,
        iface: Interface,
    ) -> Result<AccountId> {
        use crate::config::{FolderOverrides, ServerConfig};
        use crate::credentials::{SecretKind, StoreStatus};
        use secrecy::ExposeSecret;
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Een account toevoegen kan alleen in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        a.check_limits()?;
        let pw_len = password.expose_secret().chars().count();
        if pw_len == 0 {
            return Err(MailPilotError::validation("Vul het wachtwoord in."));
        }
        if pw_len > MAX_PASSWORD_CHARS {
            return Err(MailPilotError::validation("Het wachtwoord is te lang."));
        }
        let _guard = self.account_lock.lock().await;
        let id = AccountId::new(a.id.trim())?;
        // Refuse rather than overwrite a configuration file that cannot be read.
        let on_disk = Config::load(&self.paths.config_file)?;
        if on_disk.accounts.contains_key(id.as_str())
            || self.config().accounts.contains_key(id.as_str())
        {
            return Err(MailPilotError::validation(format!(
                "Account '{id}' bestaat al."
            )));
        }
        let email = a.email.trim().to_owned();
        mailpilot_core::model::MailAddress::outgoing(&email, None)?;
        let imap_host = a.imap_host.trim().to_lowercase();
        if imap_host.is_empty() {
            return Err(MailPilotError::validation("Een IMAP-server is verplicht."));
        }
        let smtp_host = match a.smtp_host.trim() {
            "" => imap_host.clone(),
            h => h.to_lowercase(),
        };
        let username = match a.username.trim() {
            "" => email.clone(),
            u => u.to_owned(),
        };
        let display = match a.display_name.trim() {
            "" => id.to_string(),
            d => d.to_owned(),
        };
        let acc = AccountConfig {
            provider: ProviderKind::ImapSmtp,
            display_name: display,
            email: email.clone(),
            sender_name: Some(a.sender_name.trim().to_owned()).filter(|s| !s.is_empty()),
            enabled: true,
            signature: Some(a.signature.trim_end().to_owned()).filter(|s| !s.trim().is_empty()),
            imap: Some(ServerConfig {
                host: imap_host,
                port: a.imap_port,
                security: a.imap_security,
                username: username.clone(),
                ca_file: None,
            }),
            smtp: Some(ServerConfig {
                host: smtp_host,
                port: a.smtp_port,
                security: a.smtp_security,
                username,
                ca_file: None,
            }),
            folders: FolderOverrides::default(),
            privacy_profile: None,
            oauth_client_file: None,
            gmail_access: None,
        };
        // Validate against what is on disk now.
        let mut probe = on_disk.clone();
        probe.accounts.insert(id.to_string(), acc.clone());
        probe.validate()?;
        if let StoreStatus::Unavailable { reason } = self.credentials.status() {
            return Err(MailPilotError::credential_store(format!(
                "De beveiligde opslag is niet beschikbaar: {reason}"
            ))
            .with_hint("MailPilot slaat wachtwoorden nooit onversleuteld op."));
        }
        // Clear secrets a previous account with this id may have left (an old SMTP password
        // would otherwise take precedence), then store the new one, off the async runtime.
        let creds = self.credentials.clone();
        let cid = id.clone();
        let secret = password.clone();
        tokio::task::spawn_blocking(move || {
            for k in [SecretKind::SmtpPassword, SecretKind::GmailRefreshToken] {
                let _ = creds.delete(&cid, k);
            }
            creds.set(&cid, SecretKind::ImapPassword, &secret)
        })
        .await
        .map_err(|e| {
            MailPilotError::internal(format!("Opslaan van het wachtwoord mislukte: {e}"))
        })??;
        self.audit_event(
            "credential.set",
            Some(&id),
            iface,
            Some(SecretKind::ImapPassword.label_nl().into()),
        );
        // Re-read the configuration just before saving: keep changes made meanwhile.
        let saved = match Config::load(&self.paths.config_file) {
            Ok(mut fresh) if !fresh.accounts.contains_key(id.as_str()) => {
                fresh.accounts.insert(id.to_string(), acc);
                match fresh.validate() {
                    Ok(()) => self.save_config(fresh, iface).await,
                    Err(e) => Err(e),
                }
            }
            Ok(_) => Err(MailPilotError::validation(format!(
                "Account '{id}' bestaat al."
            ))),
            Err(e) => Err(e),
        };
        if let Err(e) = saved {
            let creds = self.credentials.clone();
            let cid = id.clone();
            let removed =
                tokio::task::spawn_blocking(move || creds.delete(&cid, SecretKind::ImapPassword))
                    .await
                    .map_err(|e| MailPilotError::internal(e.to_string()))
                    .and_then(|r| r);
            self.audit(
                "credential.rollback",
                None,
                Some(&id),
                iface,
                if removed.is_ok() {
                    AuditOutcome::Ok
                } else {
                    AuditOutcome::Failed
                },
                None,
                None,
            );
            return Err(match removed {
                Ok(()) => e,
                Err(_) => e.with_hint(
                    "Het al opgeslagen wachtwoord kon niet worden verwijderd; verwijder het zo nodig \
                     in Windows Referentiebeheer of de sleutelbos (macOS: Sleutelhangertoegang).",
                ),
            });
        }
        self.audit_event("account.added", Some(&id), iface, None);
        Ok(id)
    }

    /// An account's settings for the edit form. Only a human at a trusted interface may see
    /// them (they include server names and usernames, never a password).
    pub fn account_details(&self, id: &AccountId, iface: Interface) -> Result<AccountDetails> {
        use crate::credentials::SecretKind;
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Accountinstellingen zijn alleen zichtbaar in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        let cfg = self.config();
        let a = cfg.account(id)?;
        let server = |s: &crate::config::ServerConfig| ServerDetails {
            host: s.host.clone(),
            port: s.port,
            security: s.security,
            username: s.username.clone(),
            pinned_ca: s.ca_file.is_some(),
        };
        let stored = |k| matches!(self.credentials.get(id, k), Ok(Some(_)));
        Ok(AccountDetails {
            id: id.to_string(),
            provider: a.provider,
            email: a.email.clone(),
            display_name: a.display_name.clone(),
            sender_name: a.sender_name.clone().unwrap_or_default(),
            signature: a.signature.clone().unwrap_or_default(),
            enabled: a.enabled,
            imap: a.imap.as_ref().map(server),
            smtp: a.smtp.as_ref().map(server),
            has_password: match a.provider {
                ProviderKind::Gmail => stored(SecretKind::GmailRefreshToken),
                ProviderKind::ImapSmtp => stored(SecretKind::ImapPassword),
            },
            has_smtp_password: stored(SecretKind::SmtpPassword),
        })
    }

    /// Change an existing account (human at a trusted interface only). The account id never
    /// changes (`a.id` must match). Empty fields follow the same defaults as adding: empty SMTP
    /// server = IMAP server, empty username = e-mail address, empty display name = id.
    /// For Gmail only the display name, sender name and signature can change (the address is
    /// bound to the Google authorisation). A pinned CA file, folder names and the per-account
    /// privacy profile are kept. `password` (`None` = keep) replaces the IMAP password; when
    /// saving the configuration fails, the previous password is put back.
    ///
    /// When the mailbox changes (address, IMAP server, port, security or username), the message
    /// cache is emptied, so nothing of the old mailbox is shown as if it were in the new one.
    /// Open send proposals keep their old sender and are refused at execution
    /// ("Afzender komt niet meer overeen met het account").
    pub async fn update_account(
        &self,
        id: &AccountId,
        a: NewImapAccount,
        password: Option<&secrecy::SecretString>,
        iface: Interface,
    ) -> Result<AccountUpdate> {
        use crate::config::ServerConfig;
        use crate::credentials::{SecretKind, StoreStatus};
        use secrecy::ExposeSecret;
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Een account wijzigen kan alleen in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        a.check_limits()?;
        if a.id.trim() != id.as_str() {
            return Err(MailPilotError::validation(
                "De account-id kan niet worden gewijzigd.",
            ));
        }
        let password = password.filter(|p| !p.expose_secret().is_empty());
        if let Some(p) = password
            && p.expose_secret().chars().count() > MAX_PASSWORD_CHARS
        {
            return Err(MailPilotError::validation("Het wachtwoord is te lang."));
        }
        let _guard = self.account_lock.lock().await;
        // Work on what is on disk now; refuse rather than overwrite an unreadable file.
        let on_disk = Config::load(&self.paths.config_file)?;
        let Some(old) = on_disk.accounts.get(id.as_str()).cloned() else {
            return Err(MailPilotError::not_found(format!(
                "Account '{id}' bestaat niet."
            )));
        };
        let mut acc = old.clone();
        acc.display_name = match a.display_name.trim() {
            "" => id.to_string(),
            d => d.to_owned(),
        };
        acc.sender_name = Some(a.sender_name.trim().to_owned()).filter(|s| !s.is_empty());
        acc.signature = Some(a.signature.trim_end().to_owned()).filter(|s| !s.trim().is_empty());
        let email = a.email.trim().to_owned();
        match old.provider {
            ProviderKind::Gmail => {
                if !email.eq_ignore_ascii_case(&old.email) {
                    return Err(MailPilotError::validation(
                        "Het adres van een Gmail-account kan niet worden gewijzigd; verwijder het \
                         account en voeg het opnieuw toe.",
                    ));
                }
                if password.is_some() {
                    return Err(MailPilotError::validation(
                        "Een Gmail-account heeft geen wachtwoord in MailPilot.",
                    ));
                }
            }
            ProviderKind::ImapSmtp => {
                mailpilot_core::model::MailAddress::outgoing(&email, None)?;
                let imap_host = a.imap_host.trim().to_lowercase();
                if imap_host.is_empty() {
                    return Err(MailPilotError::validation("Een IMAP-server is verplicht."));
                }
                let smtp_host = match a.smtp_host.trim() {
                    "" => imap_host.clone(),
                    h => h.to_lowercase(),
                };
                let username = match a.username.trim() {
                    "" => email.clone(),
                    u => u.to_owned(),
                };
                // A separate SMTP username (only possible in config.toml; the form shows one
                // username) is kept as it is.
                let smtp_username = match (&old.imap, &old.smtp) {
                    (Some(i), Some(s)) if s.username != i.username => s.username.clone(),
                    _ => username.clone(),
                };
                // A pinned CA belongs to one server: keep it only while the host stays.
                let ca = |s: &Option<ServerConfig>, host: &str| {
                    s.as_ref()
                        .filter(|s| s.host.eq_ignore_ascii_case(host))
                        .and_then(|s| s.ca_file.clone())
                };
                acc.email = email;
                acc.imap = Some(ServerConfig {
                    ca_file: ca(&old.imap, &imap_host),
                    host: imap_host,
                    port: a.imap_port,
                    security: a.imap_security,
                    username: username.clone(),
                });
                acc.smtp = Some(ServerConfig {
                    ca_file: ca(&old.smtp, &smtp_host),
                    host: smtp_host,
                    port: a.smtp_port,
                    security: a.smtp_security,
                    username: smtp_username,
                });
            }
        }
        let mut changed = Vec::new();
        let server_changed = |o: &Option<ServerConfig>, n: &Option<ServerConfig>| {
            let key = |s: &Option<ServerConfig>| {
                s.as_ref().map(|s| {
                    (
                        s.host.to_ascii_lowercase(),
                        s.port,
                        s.security,
                        s.username.clone(),
                    )
                })
            };
            key(o) != key(n)
        };
        if acc.display_name != old.display_name {
            changed.push("weergavenaam");
        }
        if acc.sender_name != old.sender_name {
            changed.push("naam");
        }
        if acc.signature != old.signature {
            changed.push("handtekening");
        }
        if acc.email != old.email {
            changed.push("e-mailadres");
        }
        let imap_changed = server_changed(&old.imap, &acc.imap);
        if imap_changed {
            changed.push("IMAP-server");
        }
        if server_changed(&old.smtp, &acc.smtp) {
            changed.push("SMTP-server");
        }
        let mailbox_changed = imap_changed || !acc.email.eq_ignore_ascii_case(&old.email);
        if changed.is_empty() && password.is_none() {
            return Ok(AccountUpdate::default());
        }
        let mut probe = on_disk;
        probe.accounts.insert(id.to_string(), acc.clone());
        probe.validate()?;
        // The password first (the old one is kept to put back), then the configuration.
        let previous = if let Some(new_pw) = password {
            if let StoreStatus::Unavailable { reason } = self.credentials.status() {
                return Err(MailPilotError::credential_store(format!(
                    "De beveiligde opslag is niet beschikbaar: {reason}"
                ))
                .with_hint("MailPilot slaat wachtwoorden nooit onversleuteld op."));
            }
            let creds = self.credentials.clone();
            let cid = id.clone();
            let secret = new_pw.clone();
            let old_pw = tokio::task::spawn_blocking(move || {
                let old = creds.get(&cid, SecretKind::ImapPassword)?;
                creds.set(&cid, SecretKind::ImapPassword, &secret)?;
                Ok::<_, MailPilotError>(old)
            })
            .await
            .map_err(|e| {
                MailPilotError::internal(format!("Opslaan van het wachtwoord mislukte: {e}"))
            })??;
            self.audit_event(
                "credential.set",
                Some(id),
                iface,
                Some(SecretKind::ImapPassword.label_nl().into()),
            );
            Some(old_pw)
        } else {
            None
        };
        if !changed.is_empty() {
            // Re-read just before saving (the keyring call above may have waited for an unlock
            // prompt): a setting changed meanwhile in a terminal is kept, and an account changed
            // meanwhile is not overwritten with what this form was based on.
            let saved = match Config::load(&self.paths.config_file) {
                Ok(mut fresh) if fresh.accounts.get(id.as_str()) == Some(&old) => {
                    fresh.accounts.insert(id.to_string(), acc);
                    match fresh.validate() {
                        Ok(()) => self.save_config(fresh, iface).await,
                        Err(e) => Err(e),
                    }
                }
                Ok(_) => Err(MailPilotError::validation(format!(
                    "Account '{id}' is intussen elders gewijzigd of verwijderd. Open het opnieuw \
                     en probeer het nog eens."
                ))),
                Err(e) => Err(e),
            };
            if let Err(e) = saved {
                if let Some(old_pw) = previous {
                    let creds = self.credentials.clone();
                    let cid = id.clone();
                    let restored = tokio::task::spawn_blocking(move || match old_pw {
                        Some(p) => creds.set(&cid, SecretKind::ImapPassword, &p),
                        None => creds.delete(&cid, SecretKind::ImapPassword),
                    })
                    .await
                    .map_err(|e| MailPilotError::internal(e.to_string()))
                    .and_then(|r| r);
                    self.audit(
                        "credential.rollback",
                        None,
                        Some(id),
                        iface,
                        if restored.is_ok() {
                            AuditOutcome::Ok
                        } else {
                            AuditOutcome::Failed
                        },
                        None,
                        None,
                    );
                    if restored.is_err() {
                        return Err(e.with_hint(
                            "Het nieuwe wachtwoord is al opgeslagen en het oude kon niet worden \
                             teruggezet; stel het zo nodig opnieuw in.",
                        ));
                    }
                }
                return Err(e);
            }
        }
        // The connection with the old settings or password must not be reused.
        self.providers.lock().await.clear();
        self.audit_event(
            "account.updated",
            Some(id),
            iface,
            Some({
                let mut d = changed.join(", ");
                if password.is_some() {
                    if !d.is_empty() {
                        d.push_str(", ");
                    }
                    d.push_str("wachtwoord");
                }
                d
            }),
        );
        let mut warnings = Vec::new();
        let mut cache_reset = false;
        if mailbox_changed {
            match self.with_store(|s| s.reset_message_cache(id)) {
                Ok(()) => cache_reset = true,
                Err(e) => {
                    tracing::error!("cache legen mislukt: {}", e.message);
                    warnings.push(
                        "De lokale kopie van het oude postvak kon niet worden geleegd; \
                         MailPilot controleert bij het ophalen of mappen bij de server horen."
                            .to_owned(),
                    );
                }
            }
        }
        Ok(AccountUpdate {
            changed,
            password_changed: password.is_some(),
            cache_reset,
            warnings,
        })
    }

    /// Remove an account from MailPilot (configuration, local data, stored secrets). The mail
    /// at the provider is not touched. Only for a human at a trusted interface. For Gmail the
    /// access at Google is revoked as well (best effort; the result says whether it worked).
    pub async fn remove_account(&self, id: &AccountId, iface: Interface) -> Result<AccountRemoved> {
        use crate::credentials::SecretKind;
        if !iface.may_approve() {
            return Err(MailPilotError::policy(
                "Een account verwijderen kan alleen in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        let _guard = self.account_lock.lock().await;
        // Read the Gmail token first: the keyring may wait for an unlock prompt, and the
        // configuration must be read right before it is saved (changes made meanwhile stay).
        let refresh = crate::credentials::get_blocking(
            self.credentials.clone(),
            id.clone(),
            SecretKind::GmailRefreshToken,
        )
        .await
        .ok()
        .flatten();
        let mut cfg = Config::load(&self.paths.config_file)?;
        if cfg.accounts.remove(id.as_str()).is_none() {
            return Err(MailPilotError::not_found(format!(
                "Account '{id}' bestaat niet."
            )));
        }
        self.save_config(cfg, iface).await?;
        // From here on the account is gone: every further step is best effort and reported.
        let mut removed = AccountRemoved::default();
        self.providers.lock().await.remove(id);
        if let Err(e) = self.forget_account(id, iface) {
            tracing::error!("lokale gegevens wissen mislukt: {}", e.message);
            self.audit(
                "account.removed",
                None,
                Some(id),
                iface,
                AuditOutcome::Failed,
                Some(e.kind.code()),
                None,
            );
            removed.warnings.push(
                "De lokale kopie, concepten en voorstellen van dit account konden niet worden \
                 gewist; ze worden niet meer getoond of uitgevoerd zolang het account ontbreekt."
                    .to_owned(),
            );
        }
        if let Some(rt) = refresh {
            let revoked = match mailpilot_gmail::api::http_client(Duration::from_secs(15)) {
                Ok(http) => mailpilot_gmail::oauth::revoke(&http, &rt).await.is_ok(),
                Err(_) => false,
            };
            removed.google_revoked = Some(revoked);
        }
        let creds = self.credentials.clone();
        let cid = id.clone();
        let failed = tokio::task::spawn_blocking(move || {
            [
                SecretKind::ImapPassword,
                SecretKind::SmtpPassword,
                SecretKind::GmailRefreshToken,
            ]
            .into_iter()
            .filter(|k| creds.delete(&cid, *k).is_err())
            .count()
        })
        .await
        .unwrap_or(1);
        if failed > 0 {
            removed.warnings.push(
                "Niet alle opgeslagen wachtwoorden konden worden verwijderd. Verwijder ze zo nodig \
                 in Windows Referentiebeheer of de sleutelbos (macOS: Sleutelhangertoegang; naam \
                 begint met MailPilot)."
                    .to_owned(),
            );
        }
        Ok(removed)
    }

    /// Check connectivity of one account (no side effects).
    pub async fn check_account(&self, id: &AccountId) -> Result<()> {
        self.provider(id).await?.check().await
    }

    /// Drop cached data of a removed account.
    pub fn forget_account(&self, id: &AccountId, iface: Interface) -> Result<()> {
        self.with_store(|s| s.forget_account(id))?;
        self.audit(
            "account.removed",
            None,
            Some(id),
            iface,
            AuditOutcome::Ok,
            None,
            None,
        );
        Ok(())
    }

    pub fn audit_event(
        &self,
        event: &str,
        account: Option<&AccountId>,
        iface: Interface,
        detail: Option<String>,
    ) {
        self.audit(event, None, account, iface, AuditOutcome::Ok, None, detail);
    }

    /// Message key's IMAP folder, if any (for display).
    pub fn key_folder(k: &MessageKey) -> Option<String> {
        match &k.id {
            ProviderMessageId::Imap { folder, .. } => Some(folder_display(folder)),
            _ => None,
        }
    }
}
