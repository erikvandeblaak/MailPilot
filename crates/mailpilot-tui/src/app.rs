//! Dashboard state, key handling and background jobs.
//!
//! Network work runs on the tokio runtime and reports back over a channel, so the UI stays
//! responsive. Every external side effect goes through the approval flow: shortcuts such as
//! `A` (archive) or `D` (trash) only *prepare* an action, which the user then confirms in
//! the approval screen by typing a confirmation code.

use crate::editor::TextField;
use mailpilot_app::MailService;
use mailpilot_app::analysis::{SecurityStatus, Statistics};
use mailpilot_app::service::{
    DraftInput, DraftPatch, ExecutionReport, FollowUp, InboxResult, SyncReport,
};
use mailpilot_app::views::{ActionView, MessageView, SummaryView};
use mailpilot_core::approval::{ActionStatus, PendingAction};
use mailpilot_core::model::{AccountInfo, MessageQuery};
use mailpilot_core::policy::{ActionKind, Interface, PrivacyProfile, SecurityMode};
use mailpilot_core::{AccountId, MailPilotError, MessageKey, Result};
use mailpilot_storage::LocalDraft;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Inbox,
    Detail,
    Drafts,
    Approvals,
    Followups,
    Statistics,
    Security,
    Settings,
}

pub const NAV: [(Screen, &str); 8] = [
    (Screen::Dashboard, "Dashboard"),
    (Screen::Inbox, "Inbox"),
    (Screen::Drafts, "Concepten"),
    (Screen::Approvals, "Goedkeuringen"),
    (Screen::Followups, "Opvolging"),
    (Screen::Statistics, "Statistieken"),
    (Screen::Security, "Security"),
    (Screen::Settings, "Instellingen"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Ok,
    Warn,
    Error,
}

pub struct Compose {
    pub draft_id: Option<String>,
    pub account: AccountId,
    pub field: usize,
    pub to: TextField,
    pub cc: TextField,
    pub subject: TextField,
    pub body: TextField,
}

pub enum Modal {
    Help,
    Search(TextField),
    Palette {
        input: TextField,
        sel: usize,
    },
    Confirm {
        action_id: uuid::Uuid,
        hash: String,
        code: String,
        input: TextField,
    },
    ModeChange {
        mode: SecurityMode,
        code: String,
        input: TextField,
    },
    PrivacyChange {
        profile: PrivacyProfile,
        code: String,
        input: TextField,
    },
    Compose(Box<Compose>),
    Forward {
        key: MessageKey,
        to: TextField,
    },
    Message {
        title: String,
        body: String,
    },
}

pub enum Job {
    Inbox(Result<InboxResult>),
    Detail(Result<MessageView>),
    Synced(Vec<SyncReport>),
    Analysis {
        followups: Vec<FollowUp>,
        unanswered: Vec<SummaryView>,
        stats: Option<Statistics>,
        security: Option<SecurityStatus>,
    },
    DraftCreated(Result<LocalDraft>),
    Prepared(Result<ActionView>),
    Executed(Result<ExecutionReport>),
    Config(Result<String>),
}

pub struct App {
    pub svc: Arc<MailService>,
    rt: tokio::runtime::Handle,
    tx: Sender<Job>,
    rx: Receiver<Job>,
    pub theme: crate::theme::Theme,
    /// A human at an interactive terminal outside an AI agent (approvals allowed).
    pub trusted: bool,
    pub screen: Screen,
    pub back: Screen,
    pub sidebar_focus: bool,
    pub nav_sel: usize,
    pub accounts: Vec<AccountInfo>,
    pub account_status: Vec<(String, Option<bool>)>,
    pub account_filter: Option<AccountId>,
    pub inbox: Vec<SummaryView>,
    pub inbox_errors: Vec<(String, String)>,
    pub inbox_sel: usize,
    pub search: Option<String>,
    pub detail: Option<MessageView>,
    pub detail_scroll: u16,
    pub drafts: Vec<LocalDraft>,
    pub drafts_sel: usize,
    pub actions: Vec<PendingAction>,
    pub actions_sel: usize,
    pub action_scroll: u16,
    pub followups: Vec<FollowUp>,
    pub unanswered: Vec<SummaryView>,
    pub stats: Option<Statistics>,
    pub security: Option<SecurityStatus>,
    pub status: Option<(String, Level, Instant)>,
    pub busy: usize,
    pub modal: Option<Modal>,
    pub quit: bool,
    pub last_sync: Option<String>,
}

impl App {
    /// Interface for every service call: `Tui` only for a trusted dashboard. Otherwise `Cli`,
    /// so the privacy profile applies and the service refuses approvals and setting changes
    /// itself, not only this UI.
    pub fn iface(&self) -> Interface {
        if self.trusted {
            Interface::Tui
        } else {
            Interface::Cli
        }
    }

    pub fn new(svc: Arc<MailService>, rt: tokio::runtime::Handle, trusted: bool) -> Self {
        let (tx, rx) = channel();
        let ascii = svc.config().application.ascii;
        let mut a = Self {
            svc,
            rt,
            tx,
            rx,
            theme: crate::theme::Theme::new(ascii),
            trusted,
            screen: Screen::Dashboard,
            back: Screen::Dashboard,
            sidebar_focus: false,
            nav_sel: 0,
            accounts: vec![],
            account_status: vec![],
            account_filter: None,
            inbox: vec![],
            inbox_errors: vec![],
            inbox_sel: 0,
            search: None,
            detail: None,
            detail_scroll: 0,
            drafts: vec![],
            drafts_sel: 0,
            actions: vec![],
            actions_sel: 0,
            action_scroll: 0,
            followups: vec![],
            unanswered: vec![],
            stats: None,
            security: None,
            status: None,
            busy: 0,
            modal: None,
            quit: false,
            last_sync: None,
        };
        a.reload_local();
        a
    }

    /// New confirmation code from the shared generator in `mailpilot-core`. If the OS random
    /// generator fails, the user is told and no confirmation dialog is opened.
    fn new_code(&mut self) -> Option<String> {
        let code = mailpilot_core::approval::confirmation_code();
        if code.is_none() {
            self.notify(
                "Geen veilige willekeurige code beschikbaar; goedkeuren is nu niet mogelijk.",
                Level::Error,
            );
        }
        code
    }

    pub fn notify(&mut self, msg: impl Into<String>, level: Level) {
        self.status = Some((msg.into(), level, Instant::now()));
    }

    fn err(&mut self, e: &MailPilotError) {
        self.notify(e.render_nl().replace('\n', " "), Level::Error);
    }

    fn spawn<F>(&mut self, fut: F)
    where
        F: std::future::Future<Output = Job> + Send + 'static,
    {
        self.busy += 1;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(fut.await);
        });
    }

    /// Fast local data (database only).
    pub fn reload_local(&mut self) {
        let iface = self.iface();
        let svc = self.svc.clone();
        self.accounts = svc
            .accounts()
            .into_iter()
            .filter(|a| svc.visible_to(&a.id, iface))
            .collect();
        if self.account_status.len() != self.accounts.len() {
            self.account_status = self
                .accounts
                .iter()
                .map(|a| (a.id.to_string(), None))
                .collect();
        }
        self.drafts = self
            .svc
            .drafts_for(None, 200, self.iface())
            .unwrap_or_default();
        self.drafts_sel = self.drafts_sel.min(self.drafts.len().saturating_sub(1));
        self.actions = self.svc.pending_for(200, self.iface()).unwrap_or_default();
        self.actions_sel = self.actions_sel.min(self.actions.len().saturating_sub(1));
        self.last_sync = self
            .accounts
            .iter()
            .filter_map(|a| self.svc.last_sync(&a.id))
            .max();
        let svc = self.svc.clone();
        let filter = self.account_filter.clone();
        let iface = self.iface();
        self.spawn(async move {
            Job::Analysis {
                followups: svc
                    .followups_for(filter.as_ref(), 100, iface)
                    .unwrap_or_default(),
                unanswered: svc
                    .unanswered_for(filter.as_ref(), 7, 50, iface)
                    .unwrap_or_default(),
                stats: svc.statistics_for(filter.as_ref(), 14, iface).ok(),
                security: svc.security_status().ok(),
            }
        });
    }

    pub fn load_inbox(&mut self) {
        let svc = self.svc.clone();
        let filter = self.account_filter.clone();
        let q = MessageQuery {
            text: self.search.clone(),
            limit: 100,
            ..Default::default()
        };
        let iface = self.iface();
        self.spawn(async move { Job::Inbox(svc.list(filter.as_ref(), &q, iface).await) });
    }

    pub fn sync(&mut self) {
        self.notify("Synchroniseren…", Level::Info);
        let svc = self.svc.clone();
        let iface = self.iface();
        self.spawn(async move { Job::Synced(svc.sync_for(None, iface).await.unwrap_or_default()) });
    }

    pub fn start(&mut self) {
        self.load_inbox();
        if self.last_sync.is_none() && !self.accounts.is_empty() {
            self.sync();
        }
    }

    /// Apply finished background jobs.
    pub fn poll_jobs(&mut self) {
        while let Ok(job) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            match job {
                Job::Inbox(Ok(r)) => {
                    let ok_accounts: Vec<String> = self
                        .accounts
                        .iter()
                        .map(|a| a.id.to_string())
                        .filter(|a| !r.errors.iter().any(|(e, _)| e == a))
                        .collect();
                    for (id, st) in self.account_status.iter_mut() {
                        *st = Some(ok_accounts.contains(id));
                    }
                    self.inbox = r.messages;
                    self.inbox_errors = r.errors;
                    self.inbox_sel = self.inbox_sel.min(self.inbox.len().saturating_sub(1));
                    if let Some((a, e)) = self.inbox_errors.first().cloned() {
                        self.notify(
                            format!("{a}: {}", e.lines().next().unwrap_or("")),
                            Level::Warn,
                        );
                    }
                }
                Job::Inbox(Err(e)) => self.err(&e),
                Job::Detail(Ok(v)) => {
                    self.detail = Some(v);
                    self.detail_scroll = 0;
                }
                Job::Detail(Err(e)) => self.err(&e),
                Job::Synced(r) => {
                    let errs: Vec<_> = r
                        .iter()
                        .filter_map(|x| {
                            x.error.as_ref().map(|e| {
                                format!("{}: {}", x.account, e.lines().next().unwrap_or(""))
                            })
                        })
                        .collect();
                    if errs.is_empty() {
                        let n: usize = r.iter().map(|x| x.inbox + x.sent).sum();
                        self.notify(
                            format!("Gesynchroniseerd: {n} berichtgegevens bijgewerkt."),
                            Level::Ok,
                        );
                    } else {
                        self.notify(errs.join(" | "), Level::Warn);
                    }
                    self.reload_local();
                    self.load_inbox();
                }
                Job::Analysis {
                    followups,
                    unanswered,
                    stats,
                    security,
                } => {
                    self.followups = followups;
                    self.unanswered = unanswered;
                    self.stats = stats;
                    self.security = security;
                }
                Job::DraftCreated(Ok(d)) => {
                    self.reload_local();
                    self.open_compose(Some(d));
                }
                Job::DraftCreated(Err(e)) => self.err(&e),
                Job::Prepared(Ok(v)) => {
                    self.reload_local();
                    self.screen = Screen::Approvals;
                    if let Some(i) = self
                        .actions
                        .iter()
                        .position(|a| a.id.to_string() == v.action_id)
                    {
                        self.actions_sel = i;
                    }
                    self.notify(
                        "Actie voorbereid. Controleer de details en druk op G om goed te keuren.",
                        Level::Info,
                    );
                }
                Job::Prepared(Err(e)) => self.err(&e),
                Job::Executed(Ok(r)) => {
                    let level = if r.status == "succeeded" {
                        Level::Ok
                    } else {
                        Level::Warn
                    };
                    self.notify(
                        format!(
                            "{}: {}",
                            r.status_label,
                            r.detail.lines().next().unwrap_or("")
                        ),
                        level,
                    );
                    self.modal = Some(Modal::Message {
                        title: r.status_label.to_owned(),
                        body: r.detail,
                    });
                    self.reload_local();
                    self.load_inbox();
                }
                Job::Executed(Err(e)) => {
                    self.err(&e);
                    self.reload_local();
                }
                Job::Config(Ok(m)) => {
                    self.notify(m, Level::Ok);
                    self.reload_local();
                }
                Job::Config(Err(e)) => self.err(&e),
            }
        }
    }

    fn selected_message(&self) -> Option<MessageKey> {
        match self.screen {
            Screen::Detail => self
                .detail
                .as_ref()
                .and_then(|d| MessageKey::parse(&d.summary.id).ok()),
            Screen::Inbox | Screen::Dashboard => self
                .inbox
                .get(self.inbox_sel)
                .and_then(|m| MessageKey::parse(&m.id).ok()),
            _ => None,
        }
    }

    fn open_detail(&mut self, key: MessageKey) {
        self.back = self.screen;
        self.screen = Screen::Detail;
        self.detail = None;
        let svc = self.svc.clone();
        let iface = self.iface();
        self.spawn(async move { Job::Detail(svc.read(&key, iface).await) });
    }

    fn open_compose(&mut self, d: Option<LocalDraft>) {
        if !self.allow_write("Schrijven") {
            return;
        }
        let account = d
            .as_ref()
            .map(|d| d.draft.account.clone())
            .or_else(|| self.account_filter.clone())
            .or_else(|| self.accounts.first().map(|a| a.id.clone()));
        let Some(account) = account else {
            self.notify(
                "Voeg eerst een account toe ('mailpilot accounts add').",
                Level::Warn,
            );
            return;
        };
        let join = |v: &[mailpilot_core::model::MailAddress]| {
            v.iter()
                .map(|a| a.email.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let c = Compose {
            draft_id: d.as_ref().map(|d| d.id.clone()),
            account,
            field: if d.is_some() { 3 } else { 0 },
            to: TextField::new(
                &d.as_ref().map(|d| join(&d.draft.to)).unwrap_or_default(),
                false,
            ),
            cc: TextField::new(
                &d.as_ref().map(|d| join(&d.draft.cc)).unwrap_or_default(),
                false,
            ),
            subject: TextField::new(
                &d.as_ref()
                    .map(|d| d.draft.subject.clone())
                    .unwrap_or_default(),
                false,
            ),
            body: TextField::new(
                &d.as_ref()
                    .map(|d| d.draft.body_text.clone())
                    .unwrap_or_default(),
                true,
            ),
        };
        self.modal = Some(Modal::Compose(Box::new(c)));
    }

    fn save_compose(&mut self, c: &Compose) -> Result<LocalDraft> {
        self.check_trusted("Een concept opslaan")?;
        let split = |t: &TextField| {
            t.text()
                .split([',', ';'])
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        match &c.draft_id {
            Some(id) => self.svc.update_draft(
                id,
                DraftPatch {
                    to: Some(split(&c.to)),
                    cc: Some(split(&c.cc)),
                    bcc: None,
                    subject: Some(c.subject.text()),
                    body: Some(c.body.text()),
                },
                self.iface(),
            ),
            None => self.svc.create_draft(
                &c.account,
                DraftInput {
                    to: split(&c.to),
                    cc: split(&c.cc),
                    bcc: vec![],
                    subject: c.subject.text(),
                    body: c.body.text(),
                },
                self.iface(),
            ),
        }
    }

    fn prepare(&mut self, kind: ActionKind) {
        if !self.allow_write("Een actie voorstellen") {
            return;
        }
        let Some(key) = self.selected_message() else {
            self.notify("Selecteer eerst een bericht.", Level::Warn);
            return;
        };
        let r =
            self.svc
                .prepare_mailbox(kind, vec![key], None, (vec![], vec![]), None, self.iface());
        self.tx.send(Job::Prepared(r)).ok();
        self.busy += 1;
    }

    pub fn go(&mut self, s: Screen) {
        self.screen = s;
        self.sidebar_focus = false;
        if let Some(i) = NAV.iter().position(|(n, _)| *n == s) {
            self.nav_sel = i;
        }
        if matches!(
            s,
            Screen::Approvals
                | Screen::Drafts
                | Screen::Security
                | Screen::Followups
                | Screen::Statistics
        ) {
            self.reload_local();
        }
    }

    fn list_move(sel: &mut usize, len: usize, delta: isize) {
        if len == 0 {
            *sel = 0;
            return;
        }
        let n = (*sel as isize + delta).clamp(0, len as isize - 1);
        *sel = n as usize;
    }

    pub fn palette_items() -> Vec<(&'static str, &'static str)> {
        vec![
            ("dashboard", "Ga naar dashboard"),
            ("inbox", "Ga naar inbox"),
            ("concepten", "Ga naar concepten"),
            ("goedkeuringen", "Ga naar goedkeuringen"),
            ("opvolging", "Ga naar opvolging"),
            ("statistieken", "Ga naar statistieken"),
            ("security", "Ga naar Security Center"),
            ("instellingen", "Ga naar instellingen"),
            ("sync", "Synchroniseren"),
            ("nieuw", "Nieuw concept"),
            ("zoeken", "Zoeken in inbox"),
            ("account", "Volgend accountfilter"),
            ("help", "Sneltoetsen"),
            ("afsluiten", "MailPilot afsluiten"),
        ]
    }

    fn run_palette(&mut self, cmd: &str) {
        match cmd {
            "dashboard" => self.go(Screen::Dashboard),
            "inbox" => self.go(Screen::Inbox),
            "concepten" => self.go(Screen::Drafts),
            "goedkeuringen" => self.go(Screen::Approvals),
            "opvolging" => self.go(Screen::Followups),
            "statistieken" => self.go(Screen::Statistics),
            "security" => self.go(Screen::Security),
            "instellingen" => self.go(Screen::Settings),
            "sync" => self.sync(),
            "nieuw" => self.open_compose(None),
            "zoeken" => {
                self.modal = Some(Modal::Search(TextField::new(
                    self.search.as_deref().unwrap_or(""),
                    false,
                )))
            }
            "account" => self.cycle_account(),
            "help" => self.modal = Some(Modal::Help),
            "afsluiten" => self.quit = true,
            _ => {}
        }
    }

    fn cycle_account(&mut self) {
        let ids: Vec<AccountId> = self.accounts.iter().map(|a| a.id.clone()).collect();
        self.account_filter = match &self.account_filter {
            None => ids.first().cloned(),
            Some(cur) => ids
                .iter()
                .position(|i| i == cur)
                .and_then(|p| ids.get(p + 1).cloned()),
        };
        self.notify(
            match &self.account_filter {
                Some(a) => format!("Filter: alleen account {a}"),
                None => "Filter: alle accounts".into(),
            },
            Level::Info,
        );
        self.load_inbox();
        self.reload_local();
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char('c')
            && k.modifiers.contains(KeyModifiers::CONTROL)
            && self.modal.is_none()
        {
            self.quit = true;
            return;
        }
        if let Some(m) = self.modal.take() {
            self.on_modal_key(m, k);
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => self.quit = true,
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char(':') => {
                self.modal = Some(Modal::Palette {
                    input: TextField::new("", false),
                    sel: 0,
                })
            }
            KeyCode::Char('p') if ctrl => {
                self.modal = Some(Modal::Palette {
                    input: TextField::new("", false),
                    sel: 0,
                })
            }
            KeyCode::Char('/') => {
                if self.screen != Screen::Inbox {
                    self.go(Screen::Inbox);
                }
                self.modal = Some(Modal::Search(TextField::new(
                    self.search.as_deref().unwrap_or(""),
                    false,
                )));
            }
            KeyCode::Char('s') | KeyCode::Char('S') => self.sync(),
            KeyCode::Char('n') | KeyCode::Char('N') => self.open_compose(None),
            KeyCode::Char('f') if ctrl => self.cycle_account(),
            KeyCode::Tab => self.sidebar_focus = !self.sidebar_focus,
            KeyCode::BackTab => self.sidebar_focus = !self.sidebar_focus,
            KeyCode::Char(c @ '1'..='8') => {
                let i = (c as u8 - b'1') as usize;
                self.go(NAV[i].0);
            }
            KeyCode::Esc => {
                if self.screen == Screen::Detail {
                    self.screen = self.back;
                } else if self.search.take().is_some() {
                    self.load_inbox();
                } else {
                    self.go(Screen::Dashboard);
                }
            }
            _ if self.sidebar_focus => self.on_sidebar_key(k),
            _ => self.on_screen_key(k),
        }
    }

    fn on_sidebar_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Up => Self::list_move(&mut self.nav_sel, NAV.len(), -1),
            KeyCode::Down => Self::list_move(&mut self.nav_sel, NAV.len(), 1),
            KeyCode::Home => self.nav_sel = 0,
            KeyCode::End => self.nav_sel = NAV.len() - 1,
            KeyCode::Enter | KeyCode::Right => {
                let s = NAV[self.nav_sel].0;
                self.go(s);
            }
            _ => {}
        }
    }

    fn on_screen_key(&mut self, k: KeyEvent) {
        let page = 10isize;
        match self.screen {
            Screen::Inbox | Screen::Dashboard => match k.code {
                KeyCode::Up => Self::list_move(&mut self.inbox_sel, self.inbox.len(), -1),
                KeyCode::Down => Self::list_move(&mut self.inbox_sel, self.inbox.len(), 1),
                KeyCode::PageUp => Self::list_move(&mut self.inbox_sel, self.inbox.len(), -page),
                KeyCode::PageDown => Self::list_move(&mut self.inbox_sel, self.inbox.len(), page),
                KeyCode::Home => self.inbox_sel = 0,
                KeyCode::End => self.inbox_sel = self.inbox.len().saturating_sub(1),
                KeyCode::Enter => {
                    if let Some(k) = self.selected_message() {
                        self.open_detail(k);
                    }
                }
                _ => self.on_message_action(k),
            },
            Screen::Detail => match k.code {
                KeyCode::Up => self.detail_scroll = self.detail_scroll.saturating_sub(1),
                KeyCode::Down => self.detail_scroll = self.detail_scroll.saturating_add(1),
                KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(15),
                KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(15),
                KeyCode::Home => self.detail_scroll = 0,
                _ => self.on_message_action(k),
            },
            Screen::Drafts => match k.code {
                KeyCode::Up => Self::list_move(&mut self.drafts_sel, self.drafts.len(), -1),
                KeyCode::Down => Self::list_move(&mut self.drafts_sel, self.drafts.len(), 1),
                KeyCode::Enter | KeyCode::Char('e') | KeyCode::Char('E') => {
                    let d = self.drafts.get(self.drafts_sel).cloned();
                    if d.is_some() {
                        self.open_compose(d);
                    }
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    if !self.allow_write("Verzenden voorstellen") {
                        return;
                    }
                    if let Some(d) = self.drafts.get(self.drafts_sel) {
                        let r = self.svc.prepare_send(&d.id, None, self.iface());
                        self.tx.send(Job::Prepared(r)).ok();
                        self.busy += 1;
                    }
                }
                KeyCode::Delete => {
                    if !self.allow_write("Een concept verwijderen") {
                        return;
                    }
                    if let Some(d) = self.drafts.get(self.drafts_sel).cloned() {
                        match self.svc.delete_draft(&d.id, self.iface()) {
                            Ok(()) => self.notify("Lokaal concept verwijderd.", Level::Ok),
                            Err(e) => self.err(&e),
                        }
                        self.reload_local();
                    }
                }
                _ => {}
            },
            Screen::Approvals => match k.code {
                KeyCode::Up => {
                    Self::list_move(&mut self.actions_sel, self.actions.len(), -1);
                    self.action_scroll = 0;
                }
                KeyCode::Down => {
                    Self::list_move(&mut self.actions_sel, self.actions.len(), 1);
                    self.action_scroll = 0;
                }
                KeyCode::PageUp => self.action_scroll = self.action_scroll.saturating_sub(10),
                KeyCode::PageDown => self.action_scroll = self.action_scroll.saturating_add(10),
                KeyCode::Char('g') | KeyCode::Char('G') | KeyCode::Enter => self.begin_approve(),
                KeyCode::Char('w') | KeyCode::Char('W') => {
                    if let Some(a) = self.actions.get(self.actions_sel).cloned() {
                        match self
                            .check_trusted("Afwijzen")
                            .and_then(|_| self.svc.reject(&a.id, self.iface()))
                        {
                            Ok(()) => self.notify("Actie afgewezen.", Level::Ok),
                            Err(e) => self.err(&e),
                        }
                        self.reload_local();
                    }
                }
                KeyCode::Char('x') | KeyCode::Char('X') => {
                    if let Some(a) = self.actions.get(self.actions_sel).cloned() {
                        match self.svc.cancel(&a.id, self.iface()) {
                            Ok(()) => self.notify("Actie geannuleerd.", Level::Ok),
                            Err(e) => self.err(&e),
                        }
                        self.reload_local();
                    }
                }
                _ => {}
            },
            Screen::Security => match k.code {
                KeyCode::Char('m') | KeyCode::Char('M') => {
                    if self.check_trusted("De modus wijzigen").is_ok() {
                        let next = match self.svc.security_mode() {
                            SecurityMode::Observer => SecurityMode::Draft,
                            SecurityMode::Draft => SecurityMode::Approval,
                            SecurityMode::Approval => SecurityMode::Automation,
                            SecurityMode::Automation => SecurityMode::Observer,
                        };
                        if let Some(code) = self.new_code() {
                            self.modal = Some(Modal::ModeChange {
                                mode: next,
                                code,
                                input: TextField::new("", false),
                            });
                        }
                    } else {
                        self.notify(
                            "Wijzigen van de modus kan hier niet (geen vertrouwde terminal).",
                            Level::Warn,
                        );
                    }
                }
                KeyCode::Char('p') | KeyCode::Char('P') => {
                    if self.check_trusted("Het privacyprofiel wijzigen").is_ok() {
                        let next = match self.svc.config().privacy.profile {
                            PrivacyProfile::MetadataOnly => PrivacyProfile::SelectedContent,
                            PrivacyProfile::SelectedContent => PrivacyProfile::ExtendedContext,
                            PrivacyProfile::ExtendedContext => PrivacyProfile::LocalOnly,
                            PrivacyProfile::LocalOnly => PrivacyProfile::MetadataOnly,
                        };
                        if let Some(code) = self.new_code() {
                            self.modal = Some(Modal::PrivacyChange {
                                profile: next,
                                code,
                                input: TextField::new("", false),
                            });
                        }
                    } else {
                        self.notify(
                            "Wijzigen van het privacyprofiel kan hier niet (geen vertrouwde terminal).",
                            Level::Warn,
                        );
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn on_message_action(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Char('r') | KeyCode::Char('R') => {
                if !self.allow_write("Beantwoorden") {
                    return;
                }
                if let Some(key) = self.selected_message() {
                    let svc = self.svc.clone();
                    let all = k.code == KeyCode::Char('R');
                    let iface = self.iface();
                    self.spawn(
                        async move { Job::DraftCreated(svc.reply(&key, "", all, iface).await) },
                    );
                }
            }
            KeyCode::Char('f') | KeyCode::Char('F') => {
                if !self.allow_write("Doorsturen") {
                    return;
                }
                if let Some(key) = self.selected_message() {
                    self.modal = Some(Modal::Forward {
                        key,
                        to: TextField::new("", false),
                    });
                }
            }
            KeyCode::Char('a') | KeyCode::Char('A') => self.prepare(ActionKind::Archive),
            KeyCode::Char('d') | KeyCode::Char('D') => self.prepare(ActionKind::Trash),
            KeyCode::Char('l') | KeyCode::Char('L') => self.prepare(ActionKind::MarkRead),
            KeyCode::Char('u') | KeyCode::Char('U') => self.prepare(ActionKind::MarkUnread),
            _ => {}
        }
    }

    /// Untrusted dashboards are read-only (like `GuiUntrusted`): no writing, proposing or
    /// approving. Returns false and shows why when the action is not allowed.
    fn allow_write(&mut self, what: &str) -> bool {
        match self.check_trusted(what) {
            Ok(()) => true,
            Err(e) => {
                self.err(&e);
                false
            }
        }
    }

    fn check_trusted(&self, what: &str) -> Result<()> {
        if self.trusted {
            Ok(())
        } else {
            Err(MailPilotError::policy(format!(
                "{what} is hier niet toegestaan: het dashboard draait niet in een vertrouwde interactieve terminal (of binnen een AI-agent)."
            )))
        }
    }

    fn begin_approve(&mut self) {
        let Some(a) = self.actions.get(self.actions_sel).cloned() else {
            return;
        };
        if let Err(e) = self.check_trusted("Goedkeuren") {
            self.err(&e);
            return;
        }
        if a.status != ActionStatus::AwaitingApproval {
            self.notify(
                format!(
                    "Deze actie kan niet worden goedgekeurd (status: {}).",
                    a.status.label_nl()
                ),
                Level::Warn,
            );
            return;
        }
        // Re-read: the version on screen is the version that will be approved.
        match self.svc.action(&a.id) {
            Ok(fresh) if fresh.content_hash == a.content_hash => {
                if let Some(code) = self.new_code() {
                    self.modal = Some(Modal::Confirm {
                        action_id: a.id,
                        hash: a.content_hash,
                        code,
                        input: TextField::new("", false),
                    });
                }
            }
            Ok(_) => {
                self.notify(
                    "De actie is gewijzigd sinds deze werd getoond; de lijst is vernieuwd.",
                    Level::Warn,
                );
                self.reload_local();
            }
            Err(e) => self.err(&e),
        }
    }

    fn text_key(f: &mut TextField, k: &KeyEvent) {
        match k.code {
            KeyCode::Char(c) => f.insert(c),
            KeyCode::Backspace => f.backspace(),
            KeyCode::Delete => f.delete(),
            KeyCode::Left => f.left(),
            KeyCode::Right => f.right(),
            KeyCode::Up => f.up(),
            KeyCode::Down => f.down(),
            KeyCode::Home => f.home(),
            KeyCode::End => f.end(),
            KeyCode::Enter => f.newline(),
            _ => {}
        }
    }

    fn on_modal_key(&mut self, m: Modal, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match m {
            Modal::Help | Modal::Message { .. } => {
                if !matches!(
                    k.code,
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Char('?')
                ) {
                    self.modal = Some(m);
                }
            }
            Modal::Search(mut f) => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let t = f.text().trim().to_owned();
                    self.search = (!t.is_empty()).then_some(t);
                    self.inbox_sel = 0;
                    self.load_inbox();
                }
                _ => {
                    Self::text_key(&mut f, &k);
                    self.modal = Some(Modal::Search(f));
                }
            },
            Modal::Palette { mut input, mut sel } => {
                let items: Vec<_> = Self::palette_items()
                    .into_iter()
                    .filter(|(c, d)| {
                        let q = input.text().to_lowercase();
                        c.contains(&q) || d.to_lowercase().contains(&q)
                    })
                    .collect();
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        if let Some((c, _)) = items.get(sel) {
                            self.run_palette(c);
                        }
                    }
                    KeyCode::Up => {
                        sel = sel.saturating_sub(1);
                        self.modal = Some(Modal::Palette { input, sel });
                    }
                    KeyCode::Down => {
                        sel = (sel + 1).min(items.len().saturating_sub(1));
                        self.modal = Some(Modal::Palette { input, sel });
                    }
                    _ => {
                        Self::text_key(&mut input, &k);
                        self.modal = Some(Modal::Palette { input, sel: 0 });
                    }
                }
            }
            Modal::Confirm {
                action_id,
                hash,
                code,
                mut input,
            } => match k.code {
                KeyCode::Esc => self.notify("Niet goedgekeurd.", Level::Info),
                KeyCode::Enter => {
                    if input.text().trim().to_uppercase() == code {
                        let svc = self.svc.clone();
                        self.notify("Goedgekeurd; wordt uitgevoerd…", Level::Info);
                        let iface = self.iface();
                        self.spawn(async move {
                            Job::Executed(svc.approve_and_execute(&action_id, &hash, iface).await)
                        });
                    } else {
                        self.notify("Code onjuist; niet goedgekeurd.", Level::Warn);
                    }
                }
                _ => {
                    Self::text_key(&mut input, &k);
                    self.modal = Some(Modal::Confirm {
                        action_id,
                        hash,
                        code,
                        input,
                    });
                }
            },
            Modal::ModeChange {
                mode,
                code,
                mut input,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    if input.text().trim().to_uppercase() == code {
                        let mut cfg = self.svc.config();
                        cfg.security.mode = mode;
                        let svc = self.svc.clone();
                        let iface = self.iface();
                        self.spawn(async move {
                            Job::Config(
                                svc.save_config(cfg, iface)
                                    .await
                                    .map(|_| format!("Beveiligingsmodus: {}", mode.label_nl())),
                            )
                        });
                    } else {
                        self.notify("Code onjuist; niets gewijzigd.", Level::Warn);
                    }
                }
                KeyCode::Char('m') | KeyCode::Char('M') if input.text().is_empty() => {
                    let next = match mode {
                        SecurityMode::Observer => SecurityMode::Draft,
                        SecurityMode::Draft => SecurityMode::Approval,
                        SecurityMode::Approval => SecurityMode::Automation,
                        SecurityMode::Automation => SecurityMode::Observer,
                    };
                    self.modal = Some(Modal::ModeChange {
                        mode: next,
                        code,
                        input,
                    });
                }
                _ => {
                    Self::text_key(&mut input, &k);
                    self.modal = Some(Modal::ModeChange { mode, code, input });
                }
            },
            Modal::PrivacyChange {
                profile,
                code,
                mut input,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    if input.text().trim().to_uppercase() == code {
                        let mut cfg = self.svc.config();
                        cfg.privacy.profile = profile;
                        let svc = self.svc.clone();
                        let iface = self.iface();
                        self.spawn(async move {
                            Job::Config(
                                svc.save_config(cfg, iface)
                                    .await
                                    .map(|_| format!("Privacyprofiel: {}", profile.label_nl())),
                            )
                        });
                    } else {
                        self.notify("Code onjuist; niets gewijzigd.", Level::Warn);
                    }
                }
                _ => {
                    Self::text_key(&mut input, &k);
                    self.modal = Some(Modal::PrivacyChange {
                        profile,
                        code,
                        input,
                    });
                }
            },
            Modal::Forward { key, mut to } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let rcpt: Vec<String> = to
                        .text()
                        .split([',', ';'])
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let svc = self.svc.clone();
                    let iface = self.iface();
                    self.spawn(async move {
                        Job::DraftCreated(svc.forward(&key, &rcpt, "", iface).await)
                    });
                }
                _ => {
                    Self::text_key(&mut to, &k);
                    self.modal = Some(Modal::Forward { key, to });
                }
            },
            Modal::Compose(mut c) => {
                match k.code {
                    KeyCode::Esc => {
                        self.notify("Bewerken gesloten zonder opslaan.", Level::Info);
                        return;
                    }
                    KeyCode::Char('s') if ctrl => match self.save_compose(&c) {
                        Ok(d) => {
                            self.notify("Concept lokaal opgeslagen. Niets verzonden.", Level::Ok);
                            c.draft_id = Some(d.id);
                            self.reload_local();
                        }
                        Err(e) => self.err(&e),
                    },
                    KeyCode::Char('v') if ctrl => match self.save_compose(&c) {
                        Ok(d) => {
                            let r = self.svc.prepare_send(&d.id, None, self.iface());
                            self.tx.send(Job::Prepared(r)).ok();
                            self.busy += 1;
                            return;
                        }
                        Err(e) => self.err(&e),
                    },
                    KeyCode::Tab => c.field = (c.field + 1) % 4,
                    KeyCode::BackTab => c.field = (c.field + 3) % 4,
                    _ => {
                        let f = match c.field {
                            0 => &mut c.to,
                            1 => &mut c.cc,
                            2 => &mut c.subject,
                            _ => &mut c.body,
                        };
                        Self::text_key(f, &k);
                    }
                }
                self.modal = Some(Modal::Compose(c));
            }
        }
    }
}
