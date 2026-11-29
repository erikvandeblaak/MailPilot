//! Phase 2b (GUI_DESIGN § 5.7): approving in the app, in a separate `approval` window.
//!
//! - The session (action, the hash that was shown, the code, attempts) lives here in Rust,
//!   never in the page. `approve` takes only the typed code; the hash comes from the session.
//! - Only the `approval` window may call these commands (capability) and Rust checks the
//!   calling window's label and page again.
//! - Only a clean start (`Interface::Gui`) may approve; the window never opens by itself.
//! - Approving and executing go through `MailService::approve_and_execute`: the same hash
//!   binding, single use, expiry and compare-and-swap as the dashboard (ADR 0004).

use crate::commands::{AppState, provenance};
use mailpilot_app::service::ExecutionReport;
use mailpilot_app::views::ActionView;
use mailpilot_core::approval::{ActionStatus, code_matches, confirmation_code};
use mailpilot_core::policy::Interface;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use uuid::Uuid;

/// Wrong codes allowed per session; then the session ends and a new code is needed.
pub const MAX_ATTEMPTS: u8 = 3;
/// Minimum time between showing and approving (guards against a double click).
pub const MIN_DELAY: Duration = Duration::from_secs(1);
/// The page of the approval window.
pub const APPROVAL_PAGE: &str = "approval.html";
/// Wrong codes (across all sessions) within [`FAILURE_WINDOW`] that lock approving in the app.
pub const MAX_FAILURES: usize = 5;
pub const FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);
/// First lock; every further lock doubles it (capped at a day).
pub const FIRST_LOCK: Duration = Duration::from_secs(5 * 60);

/// Process-wide limit on wrong codes (security review phase 2b, finding 2): a new session
/// gives a new code and 3 fresh attempts, so without this an automated caller could keep
/// trying. After [`MAX_FAILURES`] wrong codes in [`FAILURE_WINDOW`], approving in the app is
/// locked for [`FIRST_LOCK`], doubling each time. The terminal dashboard stays available.
#[derive(Debug, Default)]
pub struct Lockout {
    failures: Vec<Instant>,
    locked_until: Option<Instant>,
    locks: u32,
}

impl Lockout {
    /// Remaining lock time, if locked.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.locked_until
            .and_then(|t| t.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    /// Records a wrong code; returns the new lock duration when this failure triggers a lock.
    pub fn record_failure(&mut self, now: Instant) -> Option<Duration> {
        self.failures
            .retain(|t| now.saturating_duration_since(*t) < FAILURE_WINDOW);
        self.failures.push(now);
        if self.failures.len() < MAX_FAILURES {
            return None;
        }
        self.failures.clear();
        let factor = 2u32.saturating_pow(self.locks.min(8));
        let lock = (FIRST_LOCK * factor).min(Duration::from_secs(24 * 3600));
        self.locks = self.locks.saturating_add(1);
        self.locked_until = Some(now + lock);
        Some(lock)
    }
}

fn minutes(d: Duration) -> u64 {
    d.as_secs().div_ceil(60).max(1)
}

pub struct ApprovalSession {
    pub action_id: Uuid,
    /// The content hash of the action as it was shown.
    pub content_hash: String,
    pub code: String,
    pub issued_at: Instant,
    pub attempts: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CodeCheck {
    TooSoon,
    Wrong { attempt: u8 },
    Exhausted,
    Ok,
}

/// Pure check of a typed code against the session (testable).
pub fn check_code(s: &mut ApprovalSession, typed: &str, now: Instant) -> CodeCheck {
    if now.saturating_duration_since(s.issued_at) < MIN_DELAY {
        return CodeCheck::TooSoon;
    }
    if code_matches(&s.code, typed) {
        return CodeCheck::Ok;
    }
    s.attempts = s.attempts.saturating_add(1);
    if s.attempts >= MAX_ATTEMPTS {
        CodeCheck::Exhausted
    } else {
        CodeCheck::Wrong {
            attempt: s.attempts,
        }
    }
}

fn nl(e: mailpilot_core::MailPilotError) -> String {
    e.render_nl()
}

/// The calling window must be the approval window showing the approval page.
fn check_window(window: &WebviewWindow) -> Result<(), String> {
    let ok = window.label() == crate::APPROVAL_WINDOW
        && window.url().is_ok_and(|u| {
            crate::nav::is_app_page(&u) && u.path().trim_start_matches('/') == APPROVAL_PAGE
        });
    if ok {
        Ok(())
    } else {
        Err("Geweigerd: goedkeuren kan alleen in het goedkeuringsvenster.".into())
    }
}

/// The service for approving: only a clean start (`Interface::Gui`).
fn svc_for_approval(
    state: &AppState,
) -> Result<&std::sync::Arc<mailpilot_app::service::MailService>, String> {
    // The trust decision is repeated at every approval step: the approval window gets its own
    // webview, created later than the main window, so a WebView2 policy or variable set after
    // a clean start must still be caught (security review phase 2b, finding 3).
    if state.iface != Interface::Gui
        || !state.iface.may_approve()
        || !state.trust.trusted
        || !crate::trust::Trust::evaluate().trusted
    {
        return Err(
            "Goedkeuren is niet beschikbaar in beperkte modus. Gebruik het dashboard \
                    in een eigen terminal: mailpilot approvals review."
                .into(),
        );
    }
    let lock = state
        .lockout
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remaining(Instant::now());
    if let Some(d) = lock {
        return Err(format!(
            "Goedkeuren in de app is tijdelijk geblokkeerd na te veel onjuiste codes. Probeer \
             het over {} minuten opnieuw, of gebruik het dashboard: mailpilot approvals review.",
            minutes(d)
        ));
    }
    state.svc()
}

/// A wrong code: count it process-wide and write it to the audit log.
fn wrong_code(state: &AppState, svc: &mailpilot_app::service::MailService) -> Option<Duration> {
    svc.audit_event(
        "approval.code_failed",
        None,
        Interface::Gui,
        Some("onjuiste bevestigingscode in de app".into()),
    );
    let lock = state
        .lockout
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .record_failure(Instant::now());
    if let Some(d) = lock {
        svc.audit_event(
            "approval.locked",
            None,
            Interface::Gui,
            Some(format!(
                "goedkeuren in de app {} minuten geblokkeerd",
                minutes(d)
            )),
        );
    }
    lock
}

fn parse_id(s: &str) -> Result<Uuid, String> {
    Uuid::parse_str(s.trim()).map_err(|_| "Ongeldig voorstel.".to_owned())
}

/// Main window: open (or reopen) the approval window for one proposal. Only after a click by
/// the user; the window never opens by itself.
///
/// `async` on purpose: a synchronous command runs on the main thread, and creating a window
/// there deadlocks on Windows (found in the phase-2b self-test).
#[tauri::command]
pub async fn review_proposal(
    app: AppHandle,
    state: State<'_, AppState>,
    action_id: String,
) -> Result<(), String> {
    let svc = svc_for_approval(&state)?;
    let id = parse_id(&action_id)?;
    let a = svc.action(&id).map_err(nl)?;
    if a.status != ActionStatus::AwaitingApproval {
        return Err("Dit voorstel wacht niet (meer) op goedkeuring.".into());
    }
    if svc.action_view_for(&a, state.iface).is_none() {
        return Err("Voorstel niet gevonden.".into());
    }
    *state
        .approval_target
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(id);
    *state.approval.lock().unwrap_or_else(|p| p.into_inner()) = None;
    // A fresh window per proposal: the page asks for its session when it loads.
    if let Some(w) = app.get_webview_window(crate::APPROVAL_WINDOW) {
        let _ = w.destroy();
    }
    let init = crate::approval_init_script(&state);
    let w = crate::open_window(
        &app,
        crate::APPROVAL_WINDOW,
        APPROVAL_PAGE,
        "MailPilot – goedkeuren",
        &state.webview_dir,
        init,
        true,
    )
    .map_err(|e| format!("Het goedkeuringsvenster kon niet openen: {e}"))?;
    let _ = w.set_size(tauri::LogicalSize::new(780.0, 760.0));
    // When the window goes away, so does its session (unless an approved action is running).
    let handle = app.clone();
    w.on_window_event(move |e| {
        if matches!(e, tauri::WindowEvent::Destroyed) {
            let st = handle.state::<AppState>();
            if !st
                .approval_executing
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                *st.approval.lock().unwrap_or_else(|p| p.into_inner()) = None;
            }
        }
    });
    let _ = w.set_focus();
    Ok(())
}

#[derive(Serialize)]
pub struct ApprovalView {
    #[serde(flatten)]
    pub view: ActionView,
    /// `you`, `claude` or `agent` (from the database).
    pub by: &'static str,
    /// The code the user must type. Only ever sent to the approval window, as this reply.
    pub code: String,
    pub attempts_left: u8,
}

/// Approval window: start a session for the selected proposal and return what to show.
#[tauri::command]
pub fn approval_open(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<ApprovalView, String> {
    check_window(&window)?;
    let svc = svc_for_approval(&state)?;
    let id = state
        .approval_target
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .ok_or_else(|| "Geen voorstel gekozen.".to_owned())?;
    let a = svc.action(&id).map_err(nl)?;
    if a.status != ActionStatus::AwaitingApproval {
        return Err("Dit voorstel wacht niet (meer) op goedkeuring.".into());
    }
    let view = svc
        .action_view_for(&a, state.iface)
        .ok_or_else(|| "Voorstel niet gevonden.".to_owned())?;
    let code = confirmation_code().ok_or_else(|| {
        "Geen veilige willekeurige code beschikbaar; goedkeuren is nu niet mogelijk.".to_owned()
    })?;
    *state.approval.lock().unwrap_or_else(|p| p.into_inner()) = Some(ApprovalSession {
        action_id: id,
        content_hash: a.content_hash.clone(),
        code: code.clone(),
        issued_at: Instant::now(),
        attempts: 0,
    });
    Ok(ApprovalView {
        view,
        by: provenance(a.requested_by),
        code,
        attempts_left: MAX_ATTEMPTS,
    })
}

#[derive(Serialize)]
pub struct ApprovalStatus {
    /// False when the proposal was cancelled, expired, executed or changed elsewhere.
    pub valid: bool,
    pub status_label: String,
}

/// Approval window: is the proposal on screen still the one waiting for approval?
#[tauri::command]
pub fn approval_status(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<ApprovalStatus, String> {
    check_window(&window)?;
    // While an approved action runs, the window must not say it is invalid (security review
    // phase 2b, finding 1): the session is already gone by then.
    if state
        .approval_executing
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Ok(ApprovalStatus {
            valid: true,
            status_label: "Wordt uitgevoerd".into(),
        });
    }
    let svc = svc_for_approval(&state)?;
    let (id, hash) = {
        let g = state.approval.lock().unwrap_or_else(|p| p.into_inner());
        match g.as_ref() {
            Some(s) => (s.action_id, s.content_hash.clone()),
            None => {
                return Ok(ApprovalStatus {
                    valid: false,
                    status_label: "Geen open goedkeuring".into(),
                });
            }
        }
    };
    let a = svc.action(&id).map_err(nl)?;
    Ok(ApprovalStatus {
        valid: a.status == ActionStatus::AwaitingApproval && a.content_hash == hash,
        status_label: a.status.label_nl().to_owned(),
    })
}

/// Approval window: approve with the typed code, then execute.
#[tauri::command]
pub async fn approve(
    window: WebviewWindow,
    state: State<'_, AppState>,
    code: String,
) -> Result<ExecutionReport, String> {
    check_window(&window)?;
    let svc = svc_for_approval(&state)?.clone();
    let (id, hash) = {
        let mut g = state.approval.lock().unwrap_or_else(|p| p.into_inner());
        let s = g
            .as_mut()
            .ok_or_else(|| "Geen open goedkeuring. Open het voorstel opnieuw.".to_owned())?;
        let outcome = check_code(s, &code, Instant::now());
        #[cfg(feature = "selftest")]
        crate::selftest::record_report(window.label(), "approve-check", &format!("{outcome:?}"));
        let locked = if matches!(outcome, CodeCheck::Wrong { .. } | CodeCheck::Exhausted) {
            wrong_code(&state, &svc)
        } else {
            None
        };
        if let Some(d) = locked {
            *g = None;
            return Err(format!(
                "Te veel onjuiste codes: goedkeuren in de app is {} minuten geblokkeerd. Er is \
                 niets verzonden.",
                minutes(d)
            ));
        }
        match outcome {
            CodeCheck::TooSoon => {
                return Err("Lees het voorstel eerst; probeer het zo opnieuw.".into());
            }
            CodeCheck::Wrong { attempt } => {
                return Err(format!(
                    "Onjuiste code (poging {attempt} van {MAX_ATTEMPTS}). Er is niets verzonden."
                ));
            }
            CodeCheck::Exhausted => {
                *g = None;
                return Err(format!(
                    "{MAX_ATTEMPTS} keer een onjuiste code: deze goedkeuring is gesloten. Open \
                     het voorstel opnieuw voor een nieuwe code. Er is niets verzonden."
                ));
            }
            CodeCheck::Ok => {
                // Single use: the session ends here, whatever happens next.
                let ids = (s.action_id, s.content_hash.clone());
                *g = None;
                ids
            }
        }
    };
    state
        .approval_executing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let report = svc
        .approve_and_execute(&id, &hash, Interface::Gui)
        .await
        .map_err(nl);
    state
        .approval_executing
        .store(false, std::sync::atomic::Ordering::SeqCst);
    #[cfg(feature = "selftest")]
    crate::selftest::record_report(
        window.label(),
        "approve-result",
        &match &report {
            Ok(r) => format!("ok {}", r.status),
            Err(e) => format!("err {e}"),
        },
    );
    report
}

/// Approval window: reject the proposal (it will not be executed).
#[tauri::command]
pub fn reject(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    check_window(&window)?;
    let svc = svc_for_approval(&state)?;
    let id = {
        let mut g = state.approval.lock().unwrap_or_else(|p| p.into_inner());
        let id = g
            .as_ref()
            .map(|s| s.action_id)
            .ok_or_else(|| "Geen open goedkeuring.".to_owned())?;
        *g = None;
        id
    };
    svc.reject(&id, state.iface).map_err(nl)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(code: &str, age: Duration) -> ApprovalSession {
        ApprovalSession {
            action_id: Uuid::nil(),
            content_hash: "h".into(),
            code: code.into(),
            issued_at: Instant::now() - age,
            attempts: 0,
        }
    }

    #[test]
    fn approving_right_away_is_refused() {
        let mut s = session("KTMR", Duration::from_millis(100));
        assert_eq!(
            check_code(&mut s, "KTMR", Instant::now()),
            CodeCheck::TooSoon
        );
        assert_eq!(s.attempts, 0, "too soon does not count as an attempt");
    }

    #[test]
    fn the_right_code_is_accepted_case_insensitively() {
        let mut s = session("KTMR", Duration::from_secs(2));
        assert_eq!(check_code(&mut s, " ktmr ", Instant::now()), CodeCheck::Ok);
    }

    #[test]
    fn repeated_wrong_codes_lock_approving_and_the_lock_doubles() {
        let mut l = Lockout::default();
        let t0 = Instant::now();
        for i in 0..(MAX_FAILURES - 1) {
            assert_eq!(l.record_failure(t0 + Duration::from_secs(i as u64)), None);
        }
        assert_eq!(
            l.record_failure(t0 + Duration::from_secs(10)),
            Some(FIRST_LOCK)
        );
        assert!(l.remaining(t0 + Duration::from_secs(11)).is_some());
        assert!(
            l.remaining(t0 + FIRST_LOCK + Duration::from_secs(11))
                .is_none()
        );
        let t1 = t0 + FIRST_LOCK + Duration::from_secs(20);
        for i in 0..(MAX_FAILURES - 1) {
            assert_eq!(l.record_failure(t1 + Duration::from_secs(i as u64)), None);
        }
        assert_eq!(
            l.record_failure(t1 + Duration::from_secs(10)),
            Some(FIRST_LOCK * 2)
        );
    }

    #[test]
    fn old_failures_expire() {
        let mut l = Lockout::default();
        let t0 = Instant::now();
        for i in 0..(MAX_FAILURES - 1) {
            l.record_failure(t0 + Duration::from_secs(i as u64));
        }
        // The next failure comes after the window: no lock.
        assert_eq!(
            l.record_failure(t0 + FAILURE_WINDOW + Duration::from_secs(60)),
            None
        );
    }

    #[test]
    fn three_wrong_codes_end_the_session() {
        let mut s = session("KTMR", Duration::from_secs(2));
        let now = Instant::now();
        assert_eq!(
            check_code(&mut s, "AAAA", now),
            CodeCheck::Wrong { attempt: 1 }
        );
        assert_eq!(check_code(&mut s, "", now), CodeCheck::Wrong { attempt: 2 });
        assert_eq!(check_code(&mut s, "KTM", now), CodeCheck::Exhausted);
    }
}
