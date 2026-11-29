//! Adding an account in the app, in a separate `account` window (like approving):
//! - only a clean start (`Interface::Gui`), re-checked at every step;
//! - only the `account` window may call these commands (capability) and Rust checks the
//!   calling window's label and page again, so the main window never sees the password;
//! - the password is deserialised straight into a `SecretString` (a wrongly typed value is
//!   never echoed in an error), stored in the OS keyring by `MailService::add_imap_account`,
//!   and the command returns at once: the connection test is a separate step without the
//!   password, so the secret lives in this process for milliseconds, not minutes;
//! - after a failed test the window can undo the account it just added (`account_undo`) and
//!   try again, so a typo never leaves a broken account behind.

use crate::commands::AppState;
use mailpilot_app::config::TlsMode;
use mailpilot_app::service::NewImapAccount;
use mailpilot_core::ids::AccountId;
use mailpilot_core::policy::Interface;
use secrecy::SecretString;
use serde::{Deserialize, Deserializer, Serialize};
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
    *state
        .account_added
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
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

/// Deserialises the password straight into a `SecretString`. Anything that is not a string
/// gets a fixed error, so no value is ever echoed back.
fn secret<'de, D: Deserializer<'de>>(d: D) -> Result<SecretString, D::Error> {
    struct V;
    impl serde::de::Visitor<'_> for V {
        type Value = SecretString;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("een wachtwoord")
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<SecretString, E> {
            Ok(SecretString::from(v.to_owned()))
        }
        fn visit_string<E: serde::de::Error>(self, v: String) -> Result<SecretString, E> {
            Ok(SecretString::from(v))
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<SecretString, E> {
            Err(E::custom("ongeldig wachtwoordveld"))
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<SecretString, E> {
            Err(E::custom("ongeldig wachtwoordveld"))
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<SecretString, E> {
            Err(E::custom("ongeldig wachtwoordveld"))
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<SecretString, E> {
            Err(E::custom("ongeldig wachtwoordveld"))
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<SecretString, E> {
            Err(E::custom("ongeldig wachtwoordveld"))
        }
    }
    // `deserialize_any`: with `deserialize_string`, serde_json reports a wrong type itself,
    // including the value, before this visitor runs (caught by the test below).
    d.deserialize_any(V)
}

/// What the account window sends.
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
    #[serde(deserialize_with = "secret")]
    pub password: SecretString,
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
}

/// Account window: store the account and its password, and return at once.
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
    let result = svc.add_imap_account(new, &password, Interface::Gui).await;
    drop(password);
    let account = result.map_err(|e| e.render_nl())?;
    *state
        .account_added
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(account.clone());
    #[cfg(feature = "selftest")]
    crate::selftest::record_report(window.label(), "account-added", &format!("{account} "));
    Ok(AccountAdded {
        id: account.to_string(),
    })
}

#[derive(Serialize)]
pub struct AccountTest {
    pub imap_ok: bool,
    pub imap_error: Option<String>,
    pub smtp_ok: bool,
    pub smtp_error: Option<String>,
}

/// The account this window just added (the only one it may test or undo).
fn just_added(state: &AppState) -> Result<AccountId, String> {
    state
        .account_added
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .ok_or_else(|| "Er is in dit venster nog geen account toegevoegd.".to_owned())
}

/// Account window: test IMAP and SMTP of the account just added (login only; nothing is
/// sent). Uses the stored password; none is passed here.
#[tauri::command]
pub async fn account_test(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<AccountTest, String> {
    check_window(&window)?;
    let svc = trusted_svc(&state)?.clone();
    let account = just_added(&state)?;
    let imap = svc.check_account(&account).await;
    let smtp = match svc.config().account(&account).cloned() {
        Ok(acc) => {
            let t = Duration::from_secs(u64::from(svc.config().sync.timeout_seconds));
            mailpilot_app::factory::smtp_check(&acc, &account, svc.credentials(), t).await
        }
        Err(e) => Err(e),
    };
    #[cfg(feature = "selftest")]
    crate::selftest::record_report(
        window.label(),
        "account-test",
        &format!("imap={}", imap.is_ok()),
    );
    Ok(AccountTest {
        imap_ok: imap.is_ok(),
        imap_error: imap.err().map(|e| e.render_nl()),
        smtp_ok: smtp.is_ok(),
        smtp_error: smtp.err().map(|e| e.render_nl()),
    })
}

/// Account window: undo the account it just added (after a failed test), so the user can
/// correct the details and try again. Never touches any other account.
#[tauri::command]
pub async fn account_undo(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    check_window(&window)?;
    let svc = trusted_svc(&state)?.clone();
    let account = just_added(&state)?;
    svc.remove_account(&account, Interface::Gui)
        .await
        .map_err(|e| e.render_nl())?;
    *state
        .account_added
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form_json(password: &str) -> String {
        format!(
            r#"{{"id":"werk","email":"a@b.example","display_name":"","sender_name":"",
            "imap_host":"h.example","imap_port":993,"imap_security":"tls","smtp_host":"",
            "smtp_port":587,"smtp_security":"starttls","username":"","signature":"",
            "password":{password}}}"#
        )
    }

    #[test]
    fn the_password_never_appears_in_debug_output() {
        let f: AccountForm = serde_json::from_str(&form_json("\"zeer-geheim-987\""))
            .unwrap_or_else(|e| panic!("{e}"));
        let shown = format!("{f:?}");
        assert!(!shown.contains("zeer-geheim-987"));
        assert!(shown.contains("<verborgen>"));
    }

    #[test]
    fn a_wrongly_typed_password_is_never_echoed() {
        for bad in ["987654321", "true", "98765.4321", "null"] {
            let err = match serde_json::from_str::<AccountForm>(&form_json(bad)) {
                Ok(_) => panic!("{bad} accepted"),
                Err(e) => e.to_string(),
            };
            assert!(!err.contains("987654321"), "{err}");
            assert!(!err.contains("98765"), "{err}");
            assert!(err.contains("ongeldig wachtwoordveld"), "{err}");
        }
    }
}
