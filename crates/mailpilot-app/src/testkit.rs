//! In-memory mail provider and sender for tests (feature `testkit`). Contains only
//! synthetic data.

use crate::config::{AccountConfig, Config, FolderOverrides, ServerConfig, TlsMode};
use crate::credentials::SessionStore;
use crate::factory::ProviderFactory;
use crate::paths::Paths;
use crate::service::MailService;
use jiff::Timestamp;
use mailpilot_core::ids::{MessageKey, ProviderKind, ProviderMessageId, ThreadKey};
use mailpilot_core::model::{
    DraftMessage, FolderRole, FolderSelector, MailAddress, MailFolder, MailMessage, MailThread,
    MessageQuery, MessageSummary, Page, ProviderCapabilities,
};
use mailpilot_core::provider::{ChangeResult, MailProvider, MailSender, SendOutcome};
use mailpilot_core::{AccountId, MailPilotError, Result};
use mailpilot_storage::Store;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct MockState {
    /// folder -> messages
    pub folders: BTreeMap<String, Vec<MailMessage>>,
    pub sent: Vec<(String, Vec<String>, Vec<u8>)>,
    pub sent_copies: Vec<Vec<u8>>,
    pub calls: Vec<String>,
    pub next_send: Option<SendOutcome>,
}

pub struct MockProvider {
    pub account: AccountId,
    pub state: Arc<Mutex<MockState>>,
}

fn lock(s: &Arc<Mutex<MockState>>) -> Result<std::sync::MutexGuard<'_, MockState>> {
    s.lock()
        .map_err(|_| MailPilotError::internal("mock poisoned"))
}

impl MockProvider {
    fn folder_name(&self, sel: Option<&FolderSelector>) -> String {
        match sel {
            None | Some(FolderSelector::Role(FolderRole::Inbox)) => "INBOX".into(),
            Some(FolderSelector::Role(FolderRole::Sent)) => "Sent".into(),
            Some(FolderSelector::Role(FolderRole::Trash)) => "Trash".into(),
            Some(FolderSelector::Role(FolderRole::Archive)) => "Archive".into(),
            Some(FolderSelector::Role(r)) => format!("{r:?}"),
            Some(FolderSelector::Id(i)) => i.clone(),
        }
    }

    fn mv(&self, keys: &[MessageKey], to: &str) -> Result<ChangeResult> {
        let mut st = lock(&self.state)?;
        st.calls.push(format!("move {} -> {to}", keys.len()));
        let mut res = ChangeResult {
            succeeded: vec![],
            failed: vec![],
        };
        for k in keys {
            k.ensure_account(&self.account, ProviderKind::ImapSmtp)?;
            let ProviderMessageId::Imap { folder, .. } = &k.id else {
                continue;
            };
            let pos = st
                .folders
                .get(folder)
                .and_then(|v| v.iter().position(|m| &m.summary.key == k));
            match pos {
                Some(i) => {
                    let m = st.folders.get_mut(folder).map(|v| v.remove(i));
                    if let Some(m) = m {
                        st.folders.entry(to.to_owned()).or_default().push(m);
                    }
                    res.succeeded.push(k.clone());
                }
                None => res.failed.push((k.clone(), "niet gevonden".into())),
            }
        }
        Ok(res)
    }
}

#[async_trait::async_trait]
impl MailProvider for MockProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            server_search: true,
            provider_drafts: true,
            move_native: true,
            send: true,
            ..Default::default()
        }
    }
    async fn check(&self) -> Result<()> {
        Ok(())
    }
    async fn list_folders(&self) -> Result<Vec<MailFolder>> {
        let st = lock(&self.state)?;
        Ok(st
            .folders
            .keys()
            .map(|f| MailFolder {
                account: self.account.clone(),
                id: f.clone(),
                name: f.clone(),
                role: FolderRole::Other,
                total: None,
                unread: None,
            })
            .collect())
    }
    async fn list_messages(&self, q: &MessageQuery) -> Result<Page<MessageSummary>> {
        let folder = self.folder_name(q.folder.as_ref());
        let st = lock(&self.state)?;
        let mut items: Vec<MessageSummary> = st
            .folders
            .get(&folder)
            .map(|v| v.iter().map(|m| m.summary.clone()).collect())
            .unwrap_or_default();
        if q.unread_only {
            items.retain(|m| m.unread);
        }
        if let Some(t) = &q.text {
            let t = t.to_lowercase();
            items.retain(|m| m.subject.to_lowercase().contains(&t));
        }
        items.sort_by_key(|m| std::cmp::Reverse(m.date));
        items.truncate(q.clamped_limit() as usize);
        Ok(Page {
            total_estimate: Some(items.len() as u64),
            items,
            next_cursor: None,
        })
    }
    async fn get_message(&self, key: &MessageKey) -> Result<MailMessage> {
        key.ensure_account(&self.account, ProviderKind::ImapSmtp)?;
        let st = lock(&self.state)?;
        st.folders
            .values()
            .flatten()
            .find(|m| &m.summary.key == key)
            .cloned()
            .ok_or_else(|| MailPilotError::not_found("Bericht niet gevonden."))
    }
    async fn get_thread(&self, _key: &ThreadKey) -> Result<MailThread> {
        Err(MailPilotError::not_supported("mock"))
    }
    async fn save_draft(&self, _d: &DraftMessage, r: Option<&str>) -> Result<String> {
        let mut st = lock(&self.state)?;
        st.calls.push(match r {
            Some(old) => format!("save_draft replace={old}"),
            None => "save_draft".into(),
        });
        let n = st.calls.len();
        Ok(format!("<draft-{n}@mock>"))
    }
    async fn archive(&self, m: &[MessageKey]) -> Result<ChangeResult> {
        self.mv(m, "Archive")
    }
    async fn trash(&self, m: &[MessageKey]) -> Result<ChangeResult> {
        self.mv(m, "Trash")
    }
    async fn restore(&self, m: &[MessageKey]) -> Result<ChangeResult> {
        self.mv(m, "INBOX")
    }
    async fn move_to(&self, m: &[MessageKey], f: &str) -> Result<ChangeResult> {
        self.mv(m, f)
    }
    async fn set_read(&self, m: &[MessageKey], read: bool) -> Result<ChangeResult> {
        let mut st = lock(&self.state)?;
        st.calls.push(format!("set_read {read} {}", m.len()));
        for msg in st.folders.values_mut().flatten() {
            if m.contains(&msg.summary.key) {
                msg.summary.unread = !read;
            }
        }
        Ok(ChangeResult {
            succeeded: m.to_vec(),
            failed: vec![],
        })
    }
    async fn set_labels(
        &self,
        _m: &[MessageKey],
        _a: &[String],
        _r: &[String],
    ) -> Result<ChangeResult> {
        Err(MailPilotError::not_supported("Labels niet ondersteund."))
    }
    async fn store_sent_copy(&self, raw: &[u8]) -> Result<()> {
        lock(&self.state)?.sent_copies.push(raw.to_vec());
        Ok(())
    }
    async fn sent_contains(&self, mid: &str) -> Result<Option<bool>> {
        let st = lock(&self.state)?;
        Ok(Some(
            st.sent_copies
                .iter()
                .any(|c| String::from_utf8_lossy(c).contains(mid)),
        ))
    }
}

pub struct MockSender {
    pub state: Arc<Mutex<MockState>>,
}

#[async_trait::async_trait]
impl MailSender for MockSender {
    async fn send_raw(&self, from: &str, rcpts: &[String], raw: &[u8]) -> SendOutcome {
        let Ok(mut st) = self.state.lock() else {
            return SendOutcome::Rejected {
                reason: "mock".into(),
            };
        };
        let out = st
            .next_send
            .take()
            .unwrap_or(SendOutcome::Accepted { provider_id: None });
        if matches!(
            out,
            SendOutcome::Accepted { .. } | SendOutcome::Unknown { .. }
        ) {
            st.sent
                .push((from.to_owned(), rcpts.to_vec(), raw.to_vec()));
        }
        out
    }
}

pub struct MockFactory {
    pub state: Arc<Mutex<MockState>>,
}

impl ProviderFactory for MockFactory {
    fn provider(
        &self,
        id: &AccountId,
        _c: &AccountConfig,
        _t: Duration,
    ) -> Result<Arc<dyn MailProvider>> {
        Ok(Arc::new(MockProvider {
            account: id.clone(),
            state: self.state.clone(),
        }))
    }
    fn sender(
        &self,
        _id: &AccountId,
        _c: &AccountConfig,
        _t: Duration,
    ) -> Result<Arc<dyn MailSender>> {
        Ok(Arc::new(MockSender {
            state: self.state.clone(),
        }))
    }
}

pub fn account_config(email: &str) -> AccountConfig {
    let server = |port| ServerConfig {
        host: "mail.example.test".into(),
        port,
        security: TlsMode::Tls,
        username: email.into(),
        ca_file: None,
    };
    AccountConfig {
        provider: ProviderKind::ImapSmtp,
        display_name: "Test".into(),
        email: email.into(),
        sender_name: Some("Erik Test".into()),
        enabled: true,
        signature: Some("Met vriendelijke groet,\nErik".into()),
        imap: Some(server(993)),
        smtp: Some(server(465)),
        folders: FolderOverrides::default(),
        privacy_profile: None,
        oauth_client_file: None,
        gmail_access: None,
    }
}

/// Build a synthetic received message.
pub fn message(
    account: &AccountId,
    folder: &str,
    uid: u32,
    from: &str,
    subject: &str,
    body: &str,
    minutes_ago: i64,
) -> MailMessage {
    let key = MessageKey::imap(account.clone(), folder, 1, uid).unwrap_or_else(|e| panic!("{e}"));
    let date = Timestamp::now() - jiff::SignedDuration::from_mins(minutes_ago);
    MailMessage {
        summary: MessageSummary {
            key,
            thread: None,
            from: Some(MailAddress {
                name: Some("Afzender".into()),
                email: from.into(),
            }),
            to: vec![MailAddress {
                name: None,
                email: "erik@example.test".into(),
            }],
            subject: subject.into(),
            date: Some(date),
            unread: true,
            flagged: false,
            has_attachments: false,
            folder: Some(folder.into()),
            labels: vec![],
            snippet: Some(body.chars().take(100).collect()),
            message_id: Some(format!("<m{uid}@sender.example>")),
            in_reply_to: None,
            size: Some(body.len() as u64),
        },
        reply_to: vec![],
        cc: vec![],
        bcc: vec![],
        in_reply_to: None,
        references: vec![],
        text_body: Some(body.into()),
        html_body: None,
        attachments: vec![],
        security_headers: vec![],
    }
}

/// A service with one account `prot` (erik@example.test) on the mock provider.
pub fn service(mut cfg: Config, home: &std::path::Path) -> (MailService, Arc<Mutex<MockState>>) {
    cfg.accounts
        .insert("prot".into(), account_config("erik@example.test"));
    // Like the real service, the configuration lives on disk: code that re-reads
    // config.toml (e.g. adding an account) then sees the same accounts as the service.
    let paths = Paths::under(home);
    let _ = std::fs::create_dir_all(home);
    cfg.save(&paths.config_file)
        .unwrap_or_else(|e| panic!("testkit config: {e}"));
    let state = Arc::new(Mutex::new(MockState::default()));
    let svc = MailService::new(
        paths,
        cfg,
        Store::open_in_memory().unwrap_or_else(|e| panic!("{e}")),
        Arc::new(SessionStore::default()),
        Arc::new(MockFactory {
            state: state.clone(),
        }),
    );
    (svc, state)
}
