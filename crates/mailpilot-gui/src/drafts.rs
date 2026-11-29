//! Phase 2a (GUI_DESIGN § 6.3, § 7): drafts and proposals. Everything here creates a local
//! draft or a *proposal* (`PendingAction`); nothing is sent or changed before a human
//! approves it with the code in the terminal. Policy (mode, privacy, account separation) is
//! enforced by `MailService`; this layer only parses and limits input.

use crate::commands::AppState;
use mailpilot_app::views::ActionView;
use mailpilot_core::ids::{AccountId, MessageKey};
use mailpilot_core::policy::ActionKind;
use serde::Serialize;
use tauri::State;

fn nl(e: mailpilot_core::MailPilotError) -> String {
    e.render_nl()
}

#[derive(Debug, Serialize)]
pub struct DraftView {
    pub id: String,
    pub account: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    /// RFC 3339 UTC.
    pub updated_at: String,
}

fn draft_view(d: &mailpilot_storage::LocalDraft) -> DraftView {
    let list = |v: &[mailpilot_core::model::MailAddress]| {
        v.iter().map(|a| a.email.clone()).collect::<Vec<_>>()
    };
    DraftView {
        id: d.id.clone(),
        account: d.draft.account.to_string(),
        to: list(&d.draft.to),
        cc: list(&d.draft.cc),
        subject: d.draft.subject.clone(),
        body: d.draft.body_text.clone(),
        updated_at: d.updated_at.to_string(),
    }
}

/// Recipients as typed: split on commas and semicolons, trimmed, empty parts dropped.
/// Validation happens in `MailService` (`parse_recipient`).
pub fn split_recipients(s: &str) -> Vec<String> {
    s.split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

const MAX_BODY: usize = 200_000;

pub fn check_lengths(subject: &str, body: &str) -> Result<(), String> {
    if subject.chars().count() > 998 {
        return Err("Het onderwerp is te lang.".into());
    }
    if body.len() > MAX_BODY {
        return Err("De tekst is te lang (meer dan 200 kB).".into());
    }
    Ok(())
}

/// Mailbox actions the app may propose (no moves to arbitrary folders and no labels yet).
pub fn mailbox_kind(s: &str) -> Result<ActionKind, String> {
    match s {
        "archive" => Ok(ActionKind::Archive),
        "trash" => Ok(ActionKind::Trash),
        "mark_read" => Ok(ActionKind::MarkRead),
        "mark_unread" => Ok(ActionKind::MarkUnread),
        _ => Err("Onbekende actie.".into()),
    }
}

#[tauri::command]
pub fn drafts(state: State<'_, AppState>) -> Result<Vec<DraftView>, String> {
    Ok(state
        .svc()?
        .drafts_for(None, 100, state.iface)
        .map_err(nl)?
        .iter()
        .map(draft_view)
        .collect())
}

/// Create (no `id`) or update a local draft. Recipients are comma-separated text.
#[tauri::command]
pub fn draft_save(
    state: State<'_, AppState>,
    id: Option<String>,
    account: String,
    to: String,
    cc: String,
    subject: String,
    body: String,
) -> Result<DraftView, String> {
    check_lengths(&subject, &body)?;
    let svc = state.svc()?;
    let d = match id.filter(|i| !i.trim().is_empty()) {
        Some(id) => svc.update_draft(
            id.trim(),
            mailpilot_app::service::DraftPatch {
                to: Some(split_recipients(&to)),
                cc: Some(split_recipients(&cc)),
                bcc: None,
                subject: Some(subject),
                body: Some(body),
            },
            state.iface,
        ),
        None => svc.create_draft(
            &AccountId::new(account.trim()).map_err(nl)?,
            mailpilot_app::service::DraftInput {
                to: split_recipients(&to),
                cc: split_recipients(&cc),
                bcc: vec![],
                subject,
                body,
            },
            state.iface,
        ),
    }
    .map_err(nl)?;
    Ok(draft_view(&d))
}

/// Draft reply to a message (signature included); the user edits it before proposing.
#[tauri::command]
pub async fn draft_reply(
    state: State<'_, AppState>,
    message_id: String,
    reply_all: bool,
) -> Result<DraftView, String> {
    let key = MessageKey::parse(message_id.trim()).map_err(nl)?;
    let d = state
        .svc()?
        .reply(&key, "", reply_all, state.iface)
        .await
        .map_err(nl)?;
    Ok(draft_view(&d))
}

/// Draft forward of a message; the user adds recipients before proposing.
#[tauri::command]
pub async fn draft_forward(
    state: State<'_, AppState>,
    message_id: String,
) -> Result<DraftView, String> {
    let key = MessageKey::parse(message_id.trim()).map_err(nl)?;
    let d = state
        .svc()?
        .forward(&key, &[], "", state.iface)
        .await
        .map_err(nl)?;
    Ok(draft_view(&d))
}

/// Deletes a *local* draft (never mail at the provider).
#[tauri::command]
pub fn draft_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let svc = state.svc()?;
    let d = svc.get_draft(id.trim()).map_err(nl)?;
    if !svc.visible_to(&d.draft.account, state.iface) {
        return Err("Concept niet gevonden.".into());
    }
    svc.delete_draft(id.trim(), state.iface).map_err(nl)
}

/// Proposal to send a draft. Waits for approval in the terminal.
#[tauri::command]
pub fn propose_send(state: State<'_, AppState>, draft_id: String) -> Result<ActionView, String> {
    state
        .svc()?
        .prepare_send(draft_id.trim(), None, state.iface)
        .map_err(nl)
}

/// Proposal for a mailbox action on one or more messages of one account.
#[tauri::command]
pub fn propose_mailbox(
    state: State<'_, AppState>,
    kind: String,
    message_ids: Vec<String>,
) -> Result<ActionView, String> {
    if message_ids.is_empty() || message_ids.len() > 500 {
        return Err("Kies tussen 1 en 500 berichten.".into());
    }
    let keys = message_ids
        .iter()
        .map(|i| MessageKey::parse(i.trim()).map_err(nl))
        .collect::<Result<Vec<_>, _>>()?;
    state
        .svc()?
        .prepare_mailbox(
            mailbox_kind(&kind)?,
            keys,
            None,
            (vec![], vec![]),
            None,
            state.iface,
        )
        .map_err(nl)
}

/// Withdraws a proposal (it will not be executed).
#[tauri::command]
pub fn cancel_action(state: State<'_, AppState>, action_id: String) -> Result<(), String> {
    let id =
        uuid::Uuid::parse_str(action_id.trim()).map_err(|_| "Ongeldig voorstel.".to_owned())?;
    state.svc()?.cancel(&id, state.iface).map_err(nl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipients_are_split_on_comma_and_semicolon() {
        assert_eq!(
            split_recipients(" a@x.example; b@y.example ,, c@z.example "),
            vec!["a@x.example", "b@y.example", "c@z.example"]
        );
        assert!(split_recipients("  ").is_empty());
    }

    #[test]
    fn only_known_mailbox_actions_are_accepted() {
        for k in ["archive", "trash", "mark_read", "mark_unread"] {
            assert!(mailbox_kind(k).is_ok(), "{k}");
        }
        for k in ["send", "delete", "move", "label", "restore", "", "ARCHIVE"] {
            assert!(mailbox_kind(k).is_err(), "{k}");
        }
    }

    #[test]
    fn overly_long_input_is_refused() {
        assert!(check_lengths(&"x".repeat(999), "").is_err());
        assert!(check_lengths("ok", &"x".repeat(MAX_BODY + 1)).is_err());
        assert!(check_lengths("ok", "tekst").is_ok());
    }
}
