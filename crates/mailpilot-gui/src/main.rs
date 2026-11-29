//! MailPilot Desktop (GUI_DESIGN.md, ADR 0008). Phase 1: read-only app (accounts, folders,
//! messages as plain text, the approval queue and Claude's activity), writing and proposing,
//! approving in a separate approval window and adding accounts in a separate account window,
//! on top of the phase-0 protections (GUI_DESIGN.md).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod activity;
mod approve;
mod commands;
mod commands_list;
mod drafts;
mod live;
mod mailview;
mod nav;
#[cfg(feature = "selftest")]
mod selftest;
#[cfg(feature = "selftest")]
mod selftest_ui;
mod terminal;
mod trust;

use std::path::PathBuf;
use std::process::ExitCode;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

pub const MAIN_WINDOW: &str = "main";
pub const APPROVAL_WINDOW: &str = "approval";
pub const ACCOUNT_WINDOW: &str = "account";

fn main() -> ExitCode {
    // Decided before any webview exists; never changed afterwards (GUI_DESIGN § 5.2).
    let trust = trust::Trust::evaluate();
    #[cfg(feature = "selftest")]
    let trusted_at_start = trust.trusted;

    let selftest = std::env::args().any(|a| a == "--selftest");
    let selftest_ui = std::env::args().any(|a| a == "--selftest-ui");
    #[cfg(not(feature = "selftest"))]
    if selftest || selftest_ui {
        eprintln!("--selftest is niet beschikbaar in deze build.");
        return ExitCode::from(2);
    }

    let paths = match mailpilot_app::paths::Paths::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e.render_nl());
            return ExitCode::from(1);
        }
    };
    let webview_dir = paths.data_dir.join("webview");
    let iface = if trust.trusted {
        mailpilot_core::policy::Interface::Gui
    } else {
        mailpilot_core::policy::Interface::GuiUntrusted
    };
    // A configuration error must not prevent the window from explaining it.
    let (svc, open_error) = if selftest {
        (None, Some("Zelftest: MailPilot niet geopend.".to_owned()))
    } else if selftest_ui {
        #[cfg(feature = "selftest")]
        {
            (Some(selftest_ui::service(&paths.data_dir)), None)
        }
        #[cfg(not(feature = "selftest"))]
        {
            (None, None)
        }
    } else {
        match mailpilot_app::service::MailService::open(paths) {
            Ok(s) => (Some(std::sync::Arc::new(s)), None),
            Err(e) => (None, Some(e.render_nl())),
        }
    };

    #[cfg(feature = "selftest")]
    if selftest {
        selftest::prepare(&trust, &webview_dir);
    }

    // Live updates follow the files of the service that is actually open (the same as
    // `paths` in normal use; the simulated service in the UI self-test).
    let watched = svc
        .as_ref()
        .map(|s| (s.paths().db_file.clone(), s.paths().config_file.clone()));
    let result = tauri::Builder::default()
        .manage(commands::AppState {
            trust,
            iface,
            svc,
            open_error,
            last_terminal: std::sync::Mutex::new(None),
            approval_target: std::sync::Mutex::new(None),
            approval: std::sync::Mutex::new(None),
            approval_executing: std::sync::atomic::AtomicBool::new(false),
            lockout: std::sync::Mutex::new(approve::Lockout::default()),
            account_added: std::sync::Mutex::new(None),
            webview_dir: webview_dir.clone(),
            selftest_ui,
        })
        .register_uri_scheme_protocol("mailview", |_ctx, request| mailview::handle(&request))
        .invoke_handler({
            type Handler = dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync;
            let handler: Box<Handler> = Box::new(tauri::generate_handler![
                commands::app_status,
                commands::accounts,
                commands::folders,
                commands::list_messages,
                commands::read_message,
                commands::pending,
                commands::claude_activity,
                commands::sync,
                commands::open_in_terminal,
                drafts::drafts,
                drafts::draft_save,
                drafts::draft_reply,
                drafts::draft_forward,
                drafts::draft_delete,
                drafts::propose_send,
                drafts::propose_mailbox,
                drafts::cancel_action,
                approve::review_proposal,
                approve::approval_open,
                approve::approval_status,
                approve::approve,
                approve::reject,
                accounts::open_account_window,
                accounts::account_add,
                accounts::account_test,
                accounts::account_undo,
                commands::approval_probe,
                commands::selftest_report
            ]);
            // Every IPC call must come from the app's own page, never from a `mailview`
            // document (e-mail content) or anything else (security review phase 2a, finding 9).
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
                let from_app = invoke
                    .message
                    .webview_ref()
                    .url()
                    .is_ok_and(|u| nav::is_app_page(&u));
                if !from_app {
                    invoke
                        .resolver
                        .reject("Geweigerd: dit verzoek komt niet van de MailPilot-app.");
                    return true;
                }
                handler(invoke)
            }
        })
        .setup(move |app| {
            let page = if selftest {
                "selftest.html"
            } else {
                "index.html"
            };
            #[cfg(feature = "selftest")]
            let init = selftest_ui.then_some(selftest_ui::CHECKS_JS);
            #[cfg(not(feature = "selftest"))]
            let init: Option<&str> = None;
            open_window(
                app.handle(),
                MAIN_WINDOW,
                page,
                "MailPilot",
                &webview_dir,
                init,
                false,
            )?;
            if let Some((db, config)) = watched.clone() {
                live::watch(app.handle().clone(), db, config);
            }
            #[cfg(feature = "selftest")]
            if selftest_ui {
                selftest_ui::finish_later(
                    app.handle().clone(),
                    webview_dir.clone(),
                    trusted_at_start,
                );
            }
            #[cfg(feature = "selftest")]
            if selftest {
                open_window(
                    app.handle(),
                    APPROVAL_WINDOW,
                    "selftest-approval.html",
                    "MailPilot – zelftest goedkeuren",
                    &webview_dir,
                    None,
                    false,
                )?;
                selftest::finish_later(app.handle().clone(), webview_dir.clone());
            }
            Ok(())
        })
        .run(tauri::generate_context!());

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("MailPilot Desktop kon niet starten: {e}");
            ExitCode::from(1)
        }
    }
}

/// Every window is created here, in Rust, with the same protections (GUI_DESIGN § 5.4):
/// navigation lock, no new windows, no downloads, incognito, own data directory.
pub(crate) fn open_window(
    app: &AppHandle,
    label: &str,
    page: &str,
    title: &str,
    webview_dir: &std::path::Path,
    init_script: Option<&str>,
    content_protected: bool,
) -> tauri::Result<tauri::WebviewWindow> {
    let label_owned = label.to_owned();
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(PathBuf::from(page)))
        .title(title)
        .inner_size(1200.0, 800.0)
        .min_inner_size(720.0, 480.0)
        .incognito(true)
        // One sub-directory per window: WebKitGTK shares a web context per data directory,
        // and each window must get its own protocol handlers.
        .data_directory(webview_dir.join(label))
        .on_navigation(move |url| {
            let ok = nav::allowed(url);
            #[cfg(feature = "selftest")]
            selftest::record_navigation(&label_owned, url.as_str(), ok);
            let _ = &label_owned;
            ok
        })
        .on_new_window(|_url, _features| {
            #[cfg(feature = "selftest")]
            selftest::record_new_window(_url.as_str());
            NewWindowResponse::Deny
        })
        .on_download(|_webview, _event| false)
        // Set before the window is shown (screenshot protection; effective on Windows).
        .content_protected(content_protected);
    // Only the UI self-test passes a script (feature `selftest`); release builds never do.
    let builder = match init_script {
        Some(js) => builder.initialization_script(js),
        None => builder,
    };
    builder.build()
}

/// The self-test script for the account window (UI self-test only).
pub(crate) fn account_init_script(state: &commands::AppState) -> Option<&'static str> {
    #[cfg(feature = "selftest")]
    if state.selftest_ui {
        return Some(selftest_ui::ACCOUNT_CHECKS_JS);
    }
    let _ = state;
    None
}

/// The self-test script for the approval window (UI self-test only).
pub(crate) fn approval_init_script(state: &commands::AppState) -> Option<&'static str> {
    #[cfg(feature = "selftest")]
    if state.selftest_ui {
        return Some(selftest_ui::APPROVAL_CHECKS_JS);
    }
    let _ = state;
    None
}
