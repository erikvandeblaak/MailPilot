//! Adding an account in the app, in a separate `account` window (like approving):
//! - only a clean start (`Interface::Gui`), re-checked at every step;
//! - only the `account` window may call `account_add` (capability) and Rust checks the
//!   calling window's label and page again, so the main window never sees the password;
//! - the password goes straight from that window into a `SecretString` and the OS keyring
//!   (`MailService::add_imap_account`); it is never returned, logged or written to disk.

use crate::commands::AppState;
use mailpilot_app::config::TlsMode;
use mailpilot_app::service::NewImapAccount;
use mailpilot_core::policy::Interface;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewWindow};

pub const ACCOUNT_PAGE: &str = "account.html";

fn trusted_svc(state: &AppState) -> Result<&Arc<mailpilot_app::service::MailService>, String> {
    if state.iface != Interface::Gui
        || !state.iface.may_approve()
        || !state.trust.trusted
        || !crate::trust::Trust::evaluate().trusted
    {
        return Err(
            "Een account toevoegen kan niet in beperkte modus. Gebruik een eigen \
                    terminal: mailpilot accounts add."
                .into(),
        );
    }
    state.svc()
}

fn check_window(window: &WebviewWindow) -> Result<(), String> {
    let ok = window.label() == crate::ACCOUNT_WINDOW
        && window.url().is_ok_and(|u| {
            crate::nav::is_app_page(&u) && u.path().trim_start_matches('/') == ACCOUNT_PAGE
        });
    if ok {
        Ok(())
    } else {
        Err("Geweigerd: een account toevoegen kan alleen in het accountvenster.".into())
    }
}

/// Main window: open the "Account toevoegen" window (async: creating a window from a
/// synchronous command deadlocks on Windows).
#[tauri::command]
pub async fn open_account_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    trusted_svc(&state)?;
    if let Some(w) = app.get_webview_window(crate::ACCOUNT_WINDOW) {
        let _ = w.set_focus();
        return Ok(());
    }
    let init = crate::account_init_script(&state);
    let w = crate::open_window(
        &app,
        crate::ACCOUNT_WINDOW,
        ACCOUNT_PAGE,
        "MailPilot – account toevoegen",
        &state.webview_dir,
        init,
        true,
    )
    .map_err(|e| format!("Het accountvenster kon niet openen: {e}"))?;
    let _ = w.set_size(tauri::LogicalSize::new(720.0, 820.0));
    let _ = w.set_focus();
    Ok(())
}

/// What the account window sends. `password` is moved into a `SecretString` at once.
#[derive(Deserialize)]
pub struct AccountForm {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub sender_name: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_security: TlsMode,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: TlsMode,
    pub username: String,
    pub signature: String,
    pub password: String,
}

impl std::fmt::Debug for AccountForm {
    // Never print the password, not even by accident in a debug message.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountForm")
            .field("id", &self.id)
            .field("email", &self.email)
            .field("password", &"<verborgen>")
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
pub struct AccountAdded {
    pub id: String,
    pub imap_ok: bool,
    pub imap_error: Option<String>,
    pub smtp_ok: bool,
    pub smtp_error: Option<String>,
}

const MAX_FIELD: usize = 512;

/// Account window: add the account, store the password, then test IMAP and SMTP (without
/// sending anything).
#[tauri::command]
pub async fn account_add(
    window: WebviewWindow,
    state: State<'_, AppState>,
    form: AccountForm,
) -> Result<AccountAdded, String> {
    check_window(&window)?;
    let svc = trusted_svc(&state)?.clone();
    let AccountForm {
        id,
        email,
        display_name,
        sender_name,
        imap_host,
        imap_port,
        imap_security,
        smtp_host,
        smtp_port,
        smtp_security,
        username,
        signature,
        password,
    } = form;
    let password = SecretString::from(password);
    if [
        &id,
        &email,
        &display_name,
        &sender_name,
        &imap_host,
        &smtp_host,
        &username,
    ]
    .iter()
    .any(|f| f.chars().count() > MAX_FIELD)
        || signature.chars().count() > 4000
    {
        return Err("Een veld is te lang.".into());
    }
    let new = NewImapAccount {
        id,
        email,
        display_name,
        sender_name,
        imap_host,
        imap_port,
        imap_security,
        smtp_host,
        smtp_port,
        smtp_security,
        username,
        signature,
    };
    let account = svc
        .add_imap_account(new, &password, Interface::Gui)
        .await
        .map_err(|e| e.render_nl())?;
    drop(password);
    let imap = svc.check_account(&account).await;
    let smtp = match svc.config().account(&account).cloned() {
        Ok(acc) => {
            let t = Duration::from_secs(u64::from(svc.config().sync.timeout_seconds));
            mailpilot_app::factory::smtp_check(&acc, &account, svc.credentials(), t).await
        }
        Err(e) => Err(e),
    };
    let result = AccountAdded {
        id: account.to_string(),
        imap_ok: imap.is_ok(),
        imap_error: imap.err().map(|e| e.render_nl()),
        smtp_ok: smtp.is_ok(),
        smtp_error: smtp.err().map(|e| e.render_nl()),
    };
    #[cfg(feature = "selftest")]
    crate::selftest::record_report(
        window.label(),
        "account-added",
        &format!("{} imap={}", result.id, result.imap_ok),
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_never_appears_in_debug_output() {
        let f = AccountForm {
            id: "werk".into(),
            email: "a@b.example".into(),
            display_name: String::new(),
            sender_name: String::new(),
            imap_host: "h.example".into(),
            imap_port: 993,
            imap_security: TlsMode::Tls,
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_security: TlsMode::Starttls,
            username: String::new(),
            signature: String::new(),
            password: "zeer-geheim-987".into(),
        };
        let shown = format!("{f:?}");
        assert!(!shown.contains("zeer-geheim-987"));
        assert!(shown.contains("<verborgen>"));
    }
}
