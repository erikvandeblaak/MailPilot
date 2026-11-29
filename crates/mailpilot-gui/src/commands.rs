//! IPC commands. Every command is listed in `commands_list.rs`, registered in `main.rs` and
//! granted per window in `capabilities/*.json`; a test checks that the three lists agree.

use crate::trust::Trust;
use serde::Serialize;
use tauri::{State, WebviewWindow};

pub struct AppState {
    pub trust: Trust,
}

#[derive(Serialize)]
pub struct AppStatus {
    pub version: &'static str,
    pub trusted: bool,
    pub reason: Option<String>,
}

/// Version and trust state, for display only: the decision itself lives in Rust.
#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppStatus {
    AppStatus {
        version: env!("CARGO_PKG_VERSION"),
        trusted: state.trust.trusted,
        reason: state.trust.reason.clone(),
    }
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

/// Self-test measurements from the webview (feature `selftest` only).
#[tauri::command]
pub fn selftest_report(window: WebviewWindow, what: String, detail: String) -> Result<(), String> {
    #[cfg(feature = "selftest")]
    {
        crate::selftest::record_report(window.label(), &what, &detail);
        Ok(())
    }
    #[cfg(not(feature = "selftest"))]
    {
        let _ = (window, what, detail);
        Err("Niet beschikbaar.".into())
    }
}
