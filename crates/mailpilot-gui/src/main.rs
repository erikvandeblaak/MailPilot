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
mod links;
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
    let mut context = tauri::generate_context!();
    let (identifier, single_instance) = instance_identity(
        &context.config().identifier,
        trust.trusted,
        selftest || selftest_ui,
        &paths,
        std::process::id(),
    );
    context.config_mut().identifier = identifier;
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
    let mut builder = tauri::Builder::default();
    // Not on macOS: the plugin listens there on a fixed name in the shared /tmp, so another
    // user of the same Mac could keep the app from starting. macOS itself already brings the
    // running app forward when it is opened again (GUI_DESIGN § 5.6).
    if single_instance && !cfg!(target_os = "macos") {
        // Registered first, as the plugin requires. A second trusted launch only brings this
        // window forward; its arguments and working directory are ignored.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            bring_to_front(app);
        }));
    }
    let result = builder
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
            account_target: std::sync::Mutex::new(None),
            open_links: std::sync::Mutex::new(None),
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
                links::open_link,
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
                accounts::account_window_mode,
                accounts::account_update,
                accounts::account_remove,
                commands::approval_probe,
                commands::close_self,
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
        .run(context);

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("MailPilot Desktop kon niet starten: {e}");
            ExitCode::from(1)
        }
    }
}

/// The application identity of this launch, and whether it takes part in "one app at a time"
/// (GUI_DESIGN § 5.6).
///
/// Only a trusted, normal launch takes part, under the shared identity: a limited window
/// (started from an AI agent) must never be what the user gets when they open MailPilot from
/// the Start menu. Every other launch (limited, self-test, or Linux without a usable session
/// bus) gets an identity of its own process, so nothing can merge it with the real app: not the
/// plugin, and not GTK, which treats applications with the same id as one (security review
/// 2026-11-30, finding 7). An isolated profile (`MAILPILOT_HOME`) gets an identity derived from
/// its data directory, so a test launch never brings the real app forward or is taken over by it.
fn instance_identity(
    base: &str,
    trusted: bool,
    selftest: bool,
    paths: &mailpilot_app::paths::Paths,
    pid: u32,
) -> (String, bool) {
    if !trusted || selftest || !session_bus_usable() {
        return (format!("{base}.run{pid}"), false);
    }
    if !paths.isolated {
        return (base.to_owned(), true);
    }
    // The same directory written differently (case, relative) is the same profile. Not
    // `canonicalize`: its result depends on whether the directory exists yet (`\\?\` on
    // Windows), which differs between the first launch and the next.
    let dir = std::path::absolute(&paths.data_dir).unwrap_or_else(|_| paths.data_dir.clone());
    let text = dir.to_string_lossy();
    #[cfg(windows)]
    let text = text.to_lowercase();
    (
        format!("{base}.profile{:016x}", stable_hash(text.as_bytes())),
        true,
    )
}

/// Linux: the plugin talks over the D-Bus session bus and panics on a malformed
/// `DBUS_SESSION_BUS_ADDRESS`; without a usable address the app simply runs on its own.
#[cfg(target_os = "linux")]
fn session_bus_usable() -> bool {
    zbus::Address::session().is_ok()
}

#[cfg(not(target_os = "linux"))]
fn session_bus_usable() -> bool {
    true
}

/// FNV-1a: stable across runs and builds (unlike `DefaultHasher`), only used to name the
/// single-instance identity of an isolated profile.
fn stable_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A second launch from the Start menu: show the open main window (or, if that is gone,
/// any open MailPilot window) instead of starting another copy.
fn bring_to_front(app: &AppHandle) {
    use tauri::Manager;
    let window = app
        .get_webview_window(MAIN_WINDOW)
        .or_else(|| app.webview_windows().into_values().next());
    if let Some(w) = window {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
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

#[cfg(test)]
mod tests {
    use super::*;
    use mailpilot_app::paths::Paths;
    use std::path::Path;

    const BASE: &str = "nl.vandeblaak.mailpilot";

    fn real_profile() -> Paths {
        let mut p = Paths::under(Path::new("profile"));
        p.isolated = false;
        p
    }

    fn id(trusted: bool, selftest: bool, p: &Paths) -> (String, bool) {
        instance_identity(BASE, trusted, selftest, p, 4242)
    }

    #[test]
    fn only_a_trusted_normal_launch_takes_part() {
        let p = real_profile();
        assert_eq!(id(true, false, &p), (BASE.to_owned(), true));
        // A limited launch (from an agent) gets an identity of its own process: neither the
        // plugin nor GTK can merge it with the real app.
        assert_eq!(id(false, false, &p), (format!("{BASE}.run4242"), false));
        // Self-tests always run on their own.
        assert_eq!(id(true, true, &p), (format!("{BASE}.run4242"), false));
    }

    #[test]
    fn an_isolated_profile_never_shares_the_real_identity() {
        let a = Paths::under(Path::new("scratch-a"));
        let b = Paths::under(Path::new("scratch-b"));
        let (id_a, takes_part) = id(true, false, &a);
        let (id_b, _) = id(true, false, &b);
        assert!(takes_part);
        assert!(
            id_a.starts_with("nl.vandeblaak.mailpilot.profile"),
            "{id_a}"
        );
        assert_ne!(id_a, BASE);
        assert_ne!(id_a, id_b);
        // Stable: the same profile gets the same identity on every launch.
        assert_eq!(id(true, false, &a).0, id_a);
    }

    #[test]
    fn the_same_profile_written_differently_has_one_identity() {
        let rel = Paths::under(Path::new("scratch-same"));
        let abs_home = std::path::absolute("scratch-same").unwrap_or_else(|e| panic!("{e}"));
        let abs = Paths::under(&abs_home);
        assert_eq!(id(true, false, &rel).0, id(true, false, &abs).0);
        // Whether the directory exists yet (first launch vs. the next) makes no difference.
        let dir = std::env::temp_dir().join(format!("mp-si-{}", std::process::id()));
        let p = Paths::under(&dir);
        let before = id(true, false, &p).0;
        std::fs::create_dir_all(&p.data_dir).unwrap_or_else(|e| panic!("{e}"));
        let after = id(true, false, &p).0;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(before, after);
        #[cfg(windows)]
        {
            let upper = Paths::under(Path::new(&abs_home.to_string_lossy().to_uppercase()));
            assert_eq!(id(true, false, &upper).0, id(true, false, &abs).0);
        }
    }

    #[test]
    fn identities_are_valid_application_and_bus_names() {
        // GTK application ids and D-Bus names: elements of letters and digits (not starting
        // with a digit), separated by dots.
        let iso = Paths::under(Path::new("x"));
        for (name, _) in [
            id(true, false, &real_profile()),
            id(false, false, &iso),
            id(true, false, &iso),
        ] {
            for el in name.split('.') {
                assert!(!el.is_empty(), "{name}");
                assert!(el.chars().all(|c| c.is_ascii_alphanumeric()), "{name}");
                assert!(!el.starts_with(|c: char| c.is_ascii_digit()), "{name}");
            }
        }
    }
}
