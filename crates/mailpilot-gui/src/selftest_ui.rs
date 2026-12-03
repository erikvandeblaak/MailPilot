//! UI self-test (`--selftest-ui`, feature `selftest` only): the real interface against
//! fictitious data from the simulated provider (`mailpilot_app::testkit`). The checks in
//! `ui-selftest/checks.js` run in the real webview and report through IPC; Rust evaluates.

use mailpilot_app::service::MailService;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::AppHandle;

/// The check script, added to the main window as an initialization script in this mode only.
pub const CHECKS_JS: &str = include_str!("../ui-selftest/checks.js");
/// The check script for the account window (fills in a fictitious account).
pub const ACCOUNT_CHECKS_JS: &str = include_str!("../ui-selftest/account-checks.js");
/// The check script for the approval window (types a wrong code, then the right one).
pub const APPROVAL_CHECKS_JS: &str = include_str!("../ui-selftest/approval-checks.js");

/// The simulated provider's state, to verify afterwards that nothing reached the server.
static MOCK: OnceLock<Arc<Mutex<mailpilot_app::testkit::MockState>>> = OnceLock::new();
/// The service, to verify an account added through the account window.
static SVC: OnceLock<Arc<MailService>> = OnceLock::new();

/// Links the app asked Rust to open (the UI self-test never starts a browser).
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn record_opened_link(url: &str) {
    if let Ok(mut v) = OPENED.lock() {
        v.push(url.to_owned());
    }
}

fn opened_links() -> Vec<String> {
    OPENED.lock().map(|v| v.clone()).unwrap_or_default()
}

/// The misleading link in the phishing message, as Rust normalises it.
const PHISH_LINK: &str = "https://bank.example@verzamel.example/inloggen";

/// Hostile subject: if the page ever assigned it as HTML, the handler would set `__mp`.
pub const HOSTILE_SUBJECT: &str = "<img src=x onerror=\"window.__mp=1\">Factuur 2026";

/// A MailService on the simulated provider with three messages (normal, hostile HTML,
/// phishing), one proposal from Claude (MCP) and some MCP activity in the audit log.
pub fn service(home: &Path) -> Arc<MailService> {
    use mailpilot_app::testkit;
    use mailpilot_core::ids::AccountId;
    use mailpilot_core::model::MailAddress;
    use mailpilot_core::policy::{Interface, SecurityMode};
    let mut cfg = mailpilot_app::config::Config::default();
    cfg.security.mode = SecurityMode::Approval;
    let (svc, state) = testkit::service(cfg, home);
    let _ = MOCK.set(state.clone());
    let svc = Arc::new(svc);
    let _ = SVC.set(svc.clone());
    let Ok(acct) = AccountId::new("prot") else {
        return svc;
    };
    let mut phish = testkit::message(
        &acct,
        "INBOX",
        3,
        "beveiliging@bank.example",
        "Uw account wordt geblokkeerd",
        "Bevestig vandaag uw gegevens via https://bank.example@verzamel.example/inloggen.
Meer over veiligheid: https://www.bank.example/veiligheid",
        5,
    );
    phish.reply_to = vec![MailAddress {
        name: None,
        email: "verzamel@andere-partij.example".into(),
    }];
    let msgs = vec![
        testkit::message(
            &acct,
            "INBOX",
            1,
            "jan@client.example",
            "Offerte dakwerk",
            "Beste Erik,\nHierbij de offerte voor het dakwerk.\nGroet, Jan",
            30,
        ),
        testkit::message(
            &acct,
            "INBOX",
            2,
            "factuur@leverancier.example",
            HOSTILE_SUBJECT,
            "<script>window.__mp=1</script> Zie bijlage.",
            15,
        ),
        phish,
    ];
    if let Ok(mut st) = state.lock() {
        st.folders.insert("INBOX".into(), msgs);
    }
    // New mail arriving while the app is open (checked by "ui_new_mail_appears_by_itself").
    let late = testkit::message(
        &acct,
        "INBOX",
        4,
        "collega@client.example",
        "Nieuw na de start",
        "Dit bericht kwam binnen terwijl de app openstond.",
        0,
    );
    let st2 = state.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(35));
        if let Ok(mut st) = st2.lock()
            && let Some(inbox) = st.folders.get_mut("INBOX")
        {
            inbox.push(late);
        }
    });
    let draft = svc.create_draft(
        &acct,
        mailpilot_app::service::DraftInput {
            to: vec!["jan@client.example".into()],
            subject: "Re: Offerte dakwerk".into(),
            body: "Beste Jan,\nDank voor de offerte. Akkoord.".into(),
            ..Default::default()
        },
        Interface::Mcp,
    );
    match draft {
        Ok(d) => {
            if let Err(e) = svc.prepare_send(&d.id, None, Interface::Mcp) {
                eprintln!("zelftest: voorstel niet gemaakt: {}", e.render_nl());
            }
        }
        Err(e) => eprintln!("zelftest: concept niet gemaakt: {}", e.render_nl()),
    }
    // A draft Claude made with a hidden recipient (security review finding 4).
    if let Err(e) = svc.create_draft(
        &acct,
        mailpilot_app::service::DraftInput {
            to: vec!["jan@client.example".into()],
            bcc: vec!["verborgen@andere-partij.example".into()],
            subject: "Vertrouwelijk overzicht".into(),
            body: "Zie overzicht.".into(),
            ..Default::default()
        },
        Interface::Mcp,
    ) {
        eprintln!("zelftest: BCC-concept niet gemaakt: {}", e.render_nl());
    }
    for tool in ["mail_inbox", "mail_read", "mail_prepare_send"] {
        svc.audit_tool_call(tool, mailpilot_storage::AuditOutcome::Ok, None);
    }
    svc
}

/// Evaluation of the UI checks.
pub fn evaluate(trusted: bool) -> (bool, Value) {
    let r = |what: &str| crate::selftest::report_of(crate::MAIN_WINDOW, what).unwrap_or_default();
    let activity = r("ui-activity");
    let mut checks: Vec<(&str, bool, String)> = vec![
        (
            "ui_completed_without_script_error",
            r("ui-done") == "yes" && r("ui-error").is_empty(),
            r("ui-error"),
        ),
        (
            "ui_account_listed",
            r("ui-accounts") == "1",
            r("ui-accounts"),
        ),
        (
            "ui_folders_of_the_account_listed",
            r("ui-folders").parse::<u32>().unwrap_or(0) >= 1,
            r("ui-folders"),
        ),
        (
            "ui_three_messages_listed",
            r("ui-messages") == "3",
            r("ui-messages"),
        ),
        (
            "ui_hostile_subject_shown_as_text",
            r("ui-hostile-literal") == "yes",
            r("ui-hostile-literal"),
        ),
        (
            "ui_no_images_from_mail",
            r("ui-list-imgs") == "0" && r("ui-reader-imgs") == "0",
            format!("{} / {}", r("ui-list-imgs"), r("ui-reader-imgs")),
        ),
        (
            "ui_mail_code_never_runs",
            r("ui-executed") == "no",
            r("ui-executed"),
        ),
        (
            "ui_hostile_body_shown_as_text",
            r("ui-hostile-body-literal") == "yes",
            r("ui-hostile-body-literal"),
        ),
        (
            "ui_message_opens",
            r("ui-reader-title") == "Uw account wordt geblokkeerd",
            r("ui-reader-title"),
        ),
        (
            "ui_phishing_signal_shown",
            r("ui-signals").parse::<u32>().unwrap_or(0) >= 1,
            r("ui-signals"),
        ),
        (
            "ui_claude_proposal_in_queue",
            r("ui-pending") == "1" && r("ui-pending-badge") == "Claude",
            format!("{} {}", r("ui-pending"), r("ui-pending-badge")),
        ),
        (
            "ui_proposal_preview_opens",
            r("ui-action-preview") == "yes",
            r("ui-action-preview"),
        ),
        (
            "ui_claude_activity_in_plain_dutch",
            activity.contains("Claude las een bericht")
                && activity.contains("Claude maakte een voorstel"),
            activity.clone(),
        ),
        (
            "ui_new_mail_appears_by_itself",
            r("ui-auto-refresh") == "yes",
            r("ui-auto-refresh"),
        ),
        (
            "ui_mode_chip_shown",
            !r("ui-chip-mode").is_empty(),
            r("ui-chip-mode"),
        ),
    ];
    let approval = |what: &str| crate::selftest::reports_of(crate::APPROVAL_WINDOW, what);
    let added = crate::selftest::reports_of(crate::ACCOUNT_WINDOW, "account-added");
    let (account_saved, password_in_store_only) = ACCOUNT_SNAPSHOT
        .get()
        .copied()
        .unwrap_or_else(account_state);
    let account_window = |what: &str| crate::selftest::reports_of(crate::ACCOUNT_WINDOW, what);
    let direct = r("ui-direct-propose");
    let opened = opened_links();
    let forged = r("ui-link-forged");
    if trusted {
        checks.extend([
            (
                "ui_links_listed_with_the_real_domain",
                r("ui-links") == "2"
                    && r("ui-link-domains") == "verzamel.example www.bank.example"
                    && r("ui-link-warning") == "yes",
                format!(
                    "{} | {} | {}",
                    r("ui-links"),
                    r("ui-link-domains"),
                    r("ui-link-warning")
                ),
            ),
            (
                "ui_link_text_in_mail_not_clickable",
                r("ui-link-anchors") == "0",
                r("ui-link-anchors"),
            ),
            (
                "ui_link_confirmation_shows_real_domain",
                r("ui-link-dialog-domain") == "verzamel.example",
                r("ui-link-dialog-domain"),
            ),
            (
                "ui_link_dialog_is_modal",
                r("ui-link-background-inert") == "yes" && r("ui-link-background-back") == "yes",
                format!(
                    "{} {}",
                    r("ui-link-background-inert"),
                    r("ui-link-background-back")
                ),
            ),
            (
                "ui_link_opened_only_after_confirmation",
                opened == [PHISH_LINK.to_owned()]
                    && r("ui-link-status").contains("verzamel.example"),
                format!("{opened:?} | {}", r("ui-link-status")),
            ),
            (
                "ui_forged_link_refused_by_rust",
                forged.starts_with("refused") && forged.contains("hoort niet bij"),
                forged.clone(),
            ),
            (
                "ui_write_buttons_enabled",
                r("ui-reply-disabled") == "no" && r("ui-new-disabled") == "no",
                format!("{} {}", r("ui-reply-disabled"), r("ui-new-disabled")),
            ),
            (
                "ui_direct_proposal_allowed_when_trusted",
                direct == "allowed",
                direct.clone(),
            ),
            (
                "ui_reply_opens_compose_with_re_subject",
                r("ui-reply-subject") == "Re: Offerte dakwerk",
                r("ui-reply-subject"),
            ),
            (
                "ui_send_becomes_a_proposal",
                r("ui-pending-after-send") == "2" && r("ui-after-send-notice").contains("wachtrij"),
                format!(
                    "{} | {}",
                    r("ui-pending-after-send"),
                    r("ui-after-send-notice")
                ),
            ),
            (
                "ui_draft_listed",
                r("ui-drafts").parse::<u32>().unwrap_or(0) >= 1,
                r("ui-drafts"),
            ),
            (
                "ui_archive_becomes_a_proposal",
                r("ui-pending-after-archive") == "3",
                r("ui-pending-after-archive"),
            ),
            (
                "ui_proposal_can_be_withdrawn",
                r("ui-pending-after-cancel") == "2"
                    && r("ui-status-after-cancel").contains("ingetrokken"),
                format!(
                    "{} | {}",
                    r("ui-pending-after-cancel"),
                    r("ui-status-after-cancel")
                ),
            ),
            (
                "ui_review_opens_the_approval_window",
                r("ui-review") == "opened",
                r("ui-review"),
            ),
            (
                "ui_wrong_code_refused_in_rust",
                approval("approve-check").first().map(String::as_str)
                    == Some("Wrong { attempt: 1 }"),
                format!("{:?}", approval("approve-check")),
            ),
            (
                "ui_right_code_accepted",
                approval("approve-check").get(1).map(String::as_str) == Some("Ok"),
                format!("{:?}", approval("approve-check")),
            ),
            (
                "ui_approved_mail_executed",
                approval("approve-result").first().map(String::as_str) == Some("ok succeeded"),
                format!("{:?}", approval("approve-result")),
            ),
            (
                "ui_queue_shrinks_after_approval",
                r("ui-pending-after-approval") == "1",
                r("ui-pending-after-approval"),
            ),
            (
                "ui_account_window_opens",
                r("ui-account-window") == "opened",
                r("ui-account-window"),
            ),
            (
                "ui_account_added_through_the_window",
                added.first().is_some_and(|a| a.starts_with("werk ")) && account_saved,
                format!("{added:?} saved={account_saved}"),
            ),
            (
                "ui_account_password_only_in_secure_store",
                password_in_store_only,
                password_in_store_only.to_string(),
            ),
            (
                "ui_new_account_appears_in_main_window",
                r("ui-accounts-after").contains("Werk")
                    && r("ui-accounts-after").contains("Alle accounts"),
                r("ui-accounts-after"),
            ),
            (
                "ui_account_gear_shown",
                r("ui-gears").parse::<u32>().unwrap_or(0) >= 2,
                r("ui-gears"),
            ),
            (
                "ui_account_edit_window_opens",
                r("ui-account-edit-window") == "opened",
                r("ui-account-edit-window"),
            ),
            (
                "ui_account_edited_through_the_window",
                account_window("account-updated")
                    .first()
                    .map(String::as_str)
                    == Some("werk naam"),
                format!("{:?}", account_window("account-updated")),
            ),
            (
                "ui_account_removed_through_the_window",
                account_window("account-removed")
                    .first()
                    .map(String::as_str)
                    == Some("werk")
                    && account_gone(),
                format!(
                    "{:?} gone={}",
                    account_window("account-removed"),
                    account_gone()
                ),
            ),
            (
                "ui_removed_account_disappears_from_main_window",
                !r("ui-accounts-removed").is_empty() && !r("ui-accounts-removed").contains("Werk"),
                r("ui-accounts-removed"),
            ),
            (
                "ui_hidden_bcc_shown_with_warning",
                r("ui-bcc-value") == "verborgen@andere-partij.example"
                    && r("ui-bcc-warning") == "yes",
                format!("{} | {}", r("ui-bcc-value"), r("ui-bcc-warning")),
            ),
        ]);
    } else {
        checks.extend([
            (
                "ui_limited_link_open_disabled_and_refused",
                r("ui-link-open-disabled") == "yes"
                    && forged.starts_with("refused")
                    && forged.contains("beperkte modus")
                    && opened.is_empty(),
                format!("{} | {forged} | {opened:?}", r("ui-link-open-disabled")),
            ),
            (
                "ui_limited_write_buttons_disabled",
                r("ui-reply-disabled") == "yes" && r("ui-new-disabled") == "yes",
                format!("{} {}", r("ui-reply-disabled"), r("ui-new-disabled")),
            ),
            (
                "ui_limited_direct_ipc_refused_by_rust",
                direct.starts_with("refused") && direct.contains("beperkte modus"),
                direct.clone(),
            ),
            (
                "ui_limited_approve_button_disabled",
                r("ui-approve-button-disabled") == "yes",
                r("ui-approve-button-disabled"),
            ),
            (
                "ui_limited_review_refused_by_rust",
                r("ui-review").starts_with("refused") && r("ui-review").contains("beperkte modus"),
                r("ui-review"),
            ),
            (
                "ui_limited_no_approval_attempt",
                approval("approve-check").is_empty(),
                format!("{:?}", approval("approve-check")),
            ),
            (
                "ui_limited_account_window_refused",
                r("ui-account-window").starts_with("refused")
                    && r("ui-account-window").contains("beperkte modus")
                    && added.is_empty(),
                r("ui-account-window"),
            ),
            (
                "ui_limited_no_account_gear_and_edit_refused",
                r("ui-gears") == "0"
                    && r("ui-account-edit-window").starts_with("refused")
                    && r("ui-account-edit-window").contains("beperkte modus"),
                format!("{} | {}", r("ui-gears"), r("ui-account-edit-window")),
            ),
            (
                "ui_limited_queue_unchanged",
                r("ui-pending-after-direct") == "1" && r("ui-pending-after-cancel") == "1",
                format!(
                    "{} {}",
                    r("ui-pending-after-direct"),
                    r("ui-pending-after-cancel")
                ),
            ),
        ]);
    }
    checks.push((
        if trusted {
            "ui_exactly_the_approved_mail_reached_the_server"
        } else {
            "ui_nothing_reached_the_server"
        },
        server_as_expected(trusted),
        sent_summary(),
    ));
    let ok = checks.iter().all(|(_, p, _)| *p);
    let value = json!({
        "result": if ok { "PASS" } else { "FAIL" },
        "platform": std::env::consts::OS,
        "trusted": trusted,
        "checks": checks.iter().map(|(n, p, d)| json!({"check": n, "pass": p, "detail": d})).collect::<Vec<_>>(),
    });
    (ok, value)
}

/// Server-side check: in trusted mode exactly one message (the approved one, to Jan) reached
/// the simulated server and nothing else changed there; in limited mode nothing at all.
fn server_as_expected(trusted: bool) -> bool {
    MOCK.get().is_some_and(|m| {
        m.lock()
            .map(|s| {
                let mutations = s.calls.iter().any(|c| {
                    let c = c.to_ascii_lowercase();
                    c.contains("move")
                        || c.contains("archive")
                        || c.contains("trash")
                        || c.contains("flag")
                        || c.contains("expunge")
                        || c.contains("set_read")
                });
                let sent_ok = if trusted {
                    s.sent.len() == 1 && s.sent[0].1 == ["jan@client.example".to_owned()]
                } else {
                    s.sent.is_empty() && s.sent_copies.is_empty()
                };
                sent_ok && !mutations
            })
            .unwrap_or(false)
    })
}

static ACCOUNT_SNAPSHOT: OnceLock<(bool, bool)> = OnceLock::new();

/// Called when the main window reports the accounts after adding: the account is edited and
/// removed later in the test, so its state right after adding is kept here.
pub fn snapshot_account_state() {
    let _ = ACCOUNT_SNAPSHOT.set(account_state());
}

/// Is the fictitious account gone again: not in the configuration, no password stored?
fn account_gone() -> bool {
    use mailpilot_app::credentials::SecretKind;
    let Some(svc) = SVC.get() else {
        return false;
    };
    let Ok(id) = mailpilot_core::ids::AccountId::new("werk") else {
        return false;
    };
    !svc.config().accounts.contains_key("werk")
        && matches!(
            svc.credentials().get(&id, SecretKind::ImapPassword),
            Ok(None)
        )
        && svc.config().accounts.contains_key("prot")
}

/// Was the fictitious account saved, and is its password in the (test) secure store and
/// nowhere in the configuration file?
fn account_state() -> (bool, bool) {
    use mailpilot_app::credentials::SecretKind;
    use secrecy::ExposeSecret;
    let Some(svc) = SVC.get() else {
        return (false, false);
    };
    let Ok(id) = mailpilot_core::ids::AccountId::new("werk") else {
        return (false, false);
    };
    let saved = svc.config().accounts.contains_key("werk");
    let in_store = svc
        .credentials()
        .get(&id, SecretKind::ImapPassword)
        .ok()
        .flatten()
        .is_some_and(|p| p.expose_secret() == "fictief-testwachtwoord-1");
    let in_file = std::fs::read_to_string(&svc.paths().config_file)
        .map(|t| t.contains("fictief-testwachtwoord-1"))
        .unwrap_or(false);
    (saved, in_store && !in_file)
}

fn sent_summary() -> String {
    MOCK.get()
        .and_then(|m| {
            m.lock()
                .ok()
                .map(|s| format!("sent={} calls={:?}", s.sent.len(), s.calls))
        })
        .unwrap_or_default()
}

/// Waits for the checks, prints the report and closes the app.
pub fn finish_later(app: AppHandle, out_dir: PathBuf, trusted: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(90));
        let (ok, report) = evaluate(trusted);
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        println!("{text}");
        let _ = std::fs::create_dir_all(&out_dir);
        let _ = std::fs::write(out_dir.join("gui-selftest-ui.json"), &text);
        app.exit(if ok { 0 } else { 1 });
    });
}
