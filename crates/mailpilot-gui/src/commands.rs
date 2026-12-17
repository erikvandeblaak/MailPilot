//! IPC commands. Every command is listed in `commands_list.rs`, registered in `main.rs` and
//! granted per window in `capabilities/*.json`; a test checks that the three lists agree.
//!
//! Each command is a thin layer over `MailService` with the interface decided at startup
//! (`Interface::Gui` or `Interface::GuiUntrusted`, GUI_DESIGN § 5.2); policy, privacy and
//! audit stay in `MailService`. Errors are Dutch strings, never panics.

use crate::activity::{self, ActivityItem};
use crate::trust::Trust;
use mailpilot_app::service::{InboxResult, MailService, SyncReport};
use mailpilot_app::views::{ActionView, MessageView};
use mailpilot_core::ids::{AccountId, MessageKey};
use mailpilot_core::model::{
    AccountInfo, FolderRole, FolderSelector, MAX_PAGE, MailFolder, MessageQuery,
};
use mailpilot_core::policy::Interface;
use serde::Serialize;
use std::sync::Arc;
use tauri::{State, WebviewWindow};

pub struct AppState {
    pub trust: Trust,
    /// `Gui` when trusted, otherwise `GuiUntrusted`. Never taken from the page.
    pub iface: Interface,
    pub svc: Option<Arc<MailService>>,
    /// Dutch reason when MailPilot could not be opened (e.g. invalid configuration).
    pub open_error: Option<String>,
    /// When a terminal was last opened (at most one per two seconds).
    pub last_terminal: std::sync::Mutex<Option<std::time::Instant>>,
    /// The proposal chosen for the approval window (phase 2b).
    pub approval_target: std::sync::Mutex<Option<uuid::Uuid>>,
    /// The open approval session: code, shown hash and attempts live only here.
    pub approval: std::sync::Mutex<Option<crate::approve::ApprovalSession>>,
    /// True while an approved action is being executed (the window must not claim otherwise).
    pub approval_executing: std::sync::atomic::AtomicBool,
    /// Process-wide limit on wrong codes across sessions.
    pub lockout: std::sync::Mutex<crate::approve::Lockout>,
    /// Webview data directory (each window gets its own sub-directory).
    pub webview_dir: std::path::PathBuf,
    /// The account added in the account window (the only one it may test or undo).
    pub account_added: std::sync::Mutex<Option<mailpilot_core::ids::AccountId>>,
    /// The account the account window was opened to edit (`None` = adding). Set only by the
    /// main window; the account window can never choose another account.
    pub account_target: std::sync::Mutex<Option<mailpilot_core::ids::AccountId>>,
    /// The links of the message that is open in the main window (`links.rs`).
    pub open_links: crate::links::OpenLinks,
    /// UI self-test mode (feature `selftest` only).
    #[cfg_attr(not(feature = "selftest"), allow(dead_code))]
    pub selftest_ui: bool,
}

/// Who made a proposal, for the label in the app. Only a human at a trusted interface counts
/// as "you"; MCP is Claude; everything else (scripts and agent shells through the
/// non-interactive CLI, automation, an app started from an agent) is "agent".
pub fn provenance(i: Interface) -> &'static str {
    match i {
        Interface::Tui | Interface::CliInteractive | Interface::Gui => "you",
        Interface::Mcp => "claude",
        Interface::Cli | Interface::Automation | Interface::GuiUntrusted => "agent",
    }
}

/// Longest text accepted for a folder id, cursor or search text from the page.
const MAX_SHORT: usize = 512;

pub(crate) fn short(s: Option<String>, what: &str) -> Result<Option<String>, String> {
    match s {
        Some(v) if v.chars().count() > MAX_SHORT => Err(format!("{what} is te lang.")),
        other => Ok(other),
    }
}

impl AppState {
    /// The service, for actions that change something (drafts, proposals, cancelling).
    /// Refused in limited mode: an app started from an AI agent only reads
    /// (GUI_DESIGN § 5.2; security review phase 2a, findings 1 and 8).
    pub(crate) fn svc_for_changes(&self) -> Result<&Arc<MailService>, String> {
        if self.iface != Interface::Gui {
            return Err(format!(
                "Niet beschikbaar in beperkte modus: deze app is gestart vanuit een AI-agent \
                 of een omgeving waarin het venster van buitenaf bestuurbaar is. Start MailPilot \
                 via {}.",
                crate::trust::START_MENU
            ));
        }
        self.svc()
    }

    pub(crate) fn svc(&self) -> Result<&Arc<MailService>, String> {
        self.svc.as_ref().ok_or_else(|| {
            self.open_error
                .clone()
                .unwrap_or_else(|| "MailPilot is niet geopend.".into())
        })
    }
}

pub(crate) fn nl(e: mailpilot_core::MailPilotError) -> String {
    e.render_nl()
}

fn account_id(s: &str) -> Result<AccountId, String> {
    AccountId::new(s.trim()).map_err(nl)
}

#[derive(Serialize)]
pub struct AppStatus {
    pub version: &'static str,
    pub trusted: bool,
    pub reason: Option<String>,
    pub open_error: Option<String>,
    pub security_mode: Option<&'static str>,
    pub privacy_profile: Option<&'static str>,
    pub accounts: usize,
}

/// Version, trust state, mode and privacy profile, for display only: every decision lives
/// in Rust.
#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppStatus {
    let svc = state.svc.as_ref();
    AppStatus {
        version: env!("CARGO_PKG_VERSION"),
        trusted: state.trust.trusted,
        reason: state.trust.reason.clone(),
        open_error: state.open_error.clone(),
        security_mode: svc.map(|s| s.security_mode().label_nl()),
        privacy_profile: svc.map(|s| s.config().privacy.profile.label_nl()),
        accounts: svc
            .map(|s| visible_accounts(s, state.iface).len())
            .unwrap_or(0),
    }
}

fn visible_accounts(svc: &MailService, iface: Interface) -> Vec<AccountInfo> {
    svc.accounts()
        .into_iter()
        .filter(|a| a.enabled && svc.visible_to(&a.id, iface))
        .collect()
}

/// An account as the main window lists it.
#[derive(Serialize)]
pub struct AccountItem {
    #[serde(flatten)]
    pub info: AccountInfo,
    /// Changes whenever the account's mailbox (address, IMAP server, port, security or
    /// username) changes, so the window knows its folders and messages are stale. Only a
    /// number: no server name or username reaches the page this way.
    pub mailbox_rev: String,
}

fn mailbox_rev(svc: &MailService, id: &AccountId) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Ok(a) = svc.config().account(id) {
        a.email.to_ascii_lowercase().hash(&mut h);
        if let Some(i) = &a.imap {
            (i.host.to_ascii_lowercase(), i.port, &i.username).hash(&mut h);
            format!("{:?}", i.security).hash(&mut h);
        }
    }
    format!("{:016x}", h.finish())
}

/// Accounts this interface may see (Local Only accounts are hidden in limited mode).
#[tauri::command]
pub fn accounts(state: State<'_, AppState>) -> Result<Vec<AccountItem>, String> {
    let svc = state.svc()?;
    Ok(visible_accounts(svc, state.iface)
        .into_iter()
        .map(|info| AccountItem {
            mailbox_rev: mailbox_rev(svc, &info.id),
            info,
        })
        .collect())
}

#[tauri::command]
pub async fn folders(
    state: State<'_, AppState>,
    account: String,
) -> Result<Vec<MailFolder>, String> {
    let id = account_id(&account)?;
    state.svc()?.folders(&id, state.iface).await.map_err(nl)
}

/// Messages of one account (or all) in one folder (or the inbox), optionally searched.
#[tauri::command]
pub async fn list_messages(
    state: State<'_, AppState>,
    account: Option<String>,
    folder: Option<String>,
    text: Option<String>,
    unread_only: Option<bool>,
    cursor: Option<String>,
) -> Result<InboxResult, String> {
    let id = account.as_deref().map(account_id).transpose()?;
    let folder = short(folder, "De map")?;
    let cursor = short(cursor, "De positie")?;
    let text = short(text, "De zoektekst")?
        .map(|t| t.trim().chars().take(200).collect::<String>())
        .filter(|t| !t.is_empty());
    let q = MessageQuery {
        folder: Some(match folder.filter(|f| !f.trim().is_empty()) {
            Some(f) => FolderSelector::Id(f),
            None => FolderSelector::Role(FolderRole::Inbox),
        }),
        unread_only: unread_only.unwrap_or(false),
        text,
        limit: 50.min(MAX_PAGE),
        cursor: cursor.filter(|c| !c.is_empty()),
        ..Default::default()
    };
    state
        .svc()?
        .list(id.as_ref(), &q, state.iface)
        .await
        .map_err(nl)
}

/// One message as plain text with security signals (never HTML; GUI_DESIGN § 5.3).
#[tauri::command]
pub async fn read_message(state: State<'_, AppState>, id: String) -> Result<ReadResult, String> {
    let key = MessageKey::parse(id.trim()).map_err(nl)?;
    let view = state.svc()?.read(&key, state.iface).await.map_err(nl)?;
    // Links only from text this interface may see; withheld text has none.
    let links = view
        .body
        .as_deref()
        .map(|b| {
            if view.body_truncated {
                crate::links::extract(crate::links::without_cut_tail(b))
            } else {
                crate::links::extract(b)
            }
        })
        .unwrap_or_default();
    crate::links::remember(&state, &id, &links);
    Ok(ReadResult { view, links })
}

/// An opened message with the links Rust found in its text (GUI_DESIGN § 4, D4).
#[derive(Serialize)]
pub struct ReadResult {
    #[serde(flatten)]
    pub view: MessageView,
    pub links: Vec<crate::links::Link>,
}

#[derive(Serialize)]
pub struct PendingItem {
    #[serde(flatten)]
    pub view: ActionView,
    /// Provenance from the database, never from the page: `claude` (MCP) or `you`.
    pub by: &'static str,
}

/// Proposals waiting for a decision, with provenance (GUI_DESIGN § 5.7).
#[tauri::command]
pub fn pending(state: State<'_, AppState>) -> Result<Vec<PendingItem>, String> {
    let svc = state.svc()?;
    Ok(svc
        .pending(100)
        .map_err(nl)?
        .iter()
        .filter_map(|a| {
            svc.action_view_for(a, state.iface).map(|view| PendingItem {
                view,
                by: provenance(a.requested_by),
            })
        })
        .collect())
}

/// What Claude did, newest first.
#[tauri::command]
pub fn claude_activity(state: State<'_, AppState>) -> Result<Vec<ActivityItem>, String> {
    let entries = state.svc()?.audit_for(300, state.iface).map_err(nl)?;
    let mut items = activity::from_audit(&entries);
    items.truncate(100);
    Ok(items)
}

/// Fetch new mail from the server(s).
#[tauri::command]
pub async fn sync(
    state: State<'_, AppState>,
    account: Option<String>,
) -> Result<Vec<SyncReport>, String> {
    let id = account.as_deref().map(account_id).transpose()?;
    state
        .svc()?
        .sync_for(id.as_ref(), state.iface)
        .await
        .map_err(nl)
}

/// Opens a new terminal window with `mailpilot approvals review`, where the human approves
/// with the code (until approving in the app arrives in phase 2b). Takes no text from the
/// page; refused in limited mode, where the terminal would refuse anyway.
#[tauri::command]
pub fn open_in_terminal(state: State<'_, AppState>) -> Result<(), String> {
    if !state.trust.trusted {
        return Err(
            "Niet beschikbaar in beperkte modus. Open zelf een terminal en voer \
             'mailpilot approvals review' uit."
                .into(),
        );
    }
    {
        let mut last = state
            .last_terminal
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
            return Err("De terminal wordt al geopend.".into());
        }
        *last = Some(std::time::Instant::now());
    }
    crate::terminal::open_approvals().map_err(|e| {
        format!(
            "Kon geen terminal openen ({e}). Open zelf een terminal en voer \
             'mailpilot approvals review' uit."
        )
    })
}

/// Phase-0 stand-in for `approve`: proves that only the `approval` window can reach an
/// approval command (capability) and that Rust checks the calling window again. Approves
/// nothing.
#[tauri::command]
pub fn approval_probe(window: WebviewWindow) -> Result<&'static str, String> {
    let label = window.label().to_owned();
    #[cfg(feature = "selftest")]
    crate::selftest::record_probe(&label);
    if label != crate::APPROVAL_WINDOW {
        return Err("Geweigerd: dit venster mag niet goedkeuren.".into());
    }
    Ok("ok")
}

/// Account or approval window: close the calling window (only that one: the window is the
/// caller, never a parameter). WebView2 ignores `window.close()` for windows that a script
/// did not open, so the page's "Sluiten" needs this.
#[tauri::command]
pub fn close_self(window: WebviewWindow) -> Result<(), String> {
    let label = window.label();
    if label != crate::ACCOUNT_WINDOW && label != crate::APPROVAL_WINDOW {
        return Err("Dit venster kan zichzelf niet sluiten.".into());
    }
    window
        .close()
        .map_err(|e| format!("Het venster kon niet sluiten: {e}"))
}

/// Self-test measurements from the webview (feature `selftest` only).
#[tauri::command]
pub fn selftest_report(window: WebviewWindow, what: String, detail: String) -> Result<(), String> {
    #[cfg(feature = "selftest")]
    {
        crate::selftest::record_report(window.label(), &what, &detail);
        if what == "ui-accounts-after" {
            // The account is removed again later in the test: remember its state now.
            crate::selftest_ui::snapshot_account_state();
        }
        Ok(())
    }
    #[cfg(not(feature = "selftest"))]
    {
        let _ = (window, what, detail);
        Err("Niet beschikbaar.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_humans_at_trusted_interfaces_count_as_you() {
        let all = [
            Interface::Mcp,
            Interface::Cli,
            Interface::CliInteractive,
            Interface::Tui,
            Interface::Automation,
            Interface::Gui,
            Interface::GuiUntrusted,
        ];
        for i in all {
            let p = provenance(i);
            assert_eq!(p == "you", i.trusted_view(), "{i:?} -> {p}");
        }
        assert_eq!(provenance(Interface::Mcp), "claude");
        // Security review finding 3: an agent shell uses the non-interactive CLI.
        assert_eq!(provenance(Interface::Cli), "agent");
    }

    #[test]
    fn long_page_input_is_refused() {
        assert!(short(Some("x".repeat(MAX_SHORT + 1)), "De map").is_err());
        assert!(short(Some("INBOX".into()), "De map").is_ok());
        assert!(short(None, "De map").is_ok());
    }
}
