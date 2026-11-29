//! MailPilot Desktop (GUI_DESIGN.md, ADR 0008). Phase 0: window with all protections, the
//! `mailview` scheme and a self-test that measures them on the real webview.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod commands_list;
mod mailview;
mod nav;
#[cfg(feature = "selftest")]
mod selftest;
mod trust;

use std::path::PathBuf;
use std::process::ExitCode;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

pub const MAIN_WINDOW: &str = "main";
pub const APPROVAL_WINDOW: &str = "approval";

fn main() -> ExitCode {
    // Decided before any webview exists; never changed afterwards (GUI_DESIGN § 5.2).
    let trust = trust::Trust::evaluate();

    let selftest = std::env::args().any(|a| a == "--selftest");
    #[cfg(not(feature = "selftest"))]
    if selftest {
        eprintln!("--selftest is niet beschikbaar in deze build.");
        return ExitCode::from(2);
    }

    let data_dir = match mailpilot_app::paths::Paths::resolve() {
        Ok(p) => p.data_dir,
        Err(e) => {
            eprintln!("{}", e.render_nl());
            return ExitCode::from(1);
        }
    };
    let webview_dir = data_dir.join("webview");

    #[cfg(feature = "selftest")]
    if selftest {
        selftest::prepare(&trust, &webview_dir);
    }

    let result = tauri::Builder::default()
        .manage(commands::AppState { trust })
        .register_uri_scheme_protocol("mailview", |_ctx, request| mailview::handle(&request))
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::approval_probe,
            commands::selftest_report
        ])
        .setup(move |app| {
            let page = if selftest {
                "selftest.html"
            } else {
                "index.html"
            };
            open_window(app.handle(), MAIN_WINDOW, page, "MailPilot", &webview_dir)?;
            #[cfg(feature = "selftest")]
            if selftest {
                open_window(
                    app.handle(),
                    APPROVAL_WINDOW,
                    "selftest-approval.html",
                    "MailPilot – zelftest goedkeuren",
                    &webview_dir,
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
fn open_window(
    app: &AppHandle,
    label: &str,
    page: &str,
    title: &str,
    webview_dir: &std::path::Path,
) -> tauri::Result<()> {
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
        .on_download(|_webview, _event| false);
    builder.build()?;
    Ok(())
}
