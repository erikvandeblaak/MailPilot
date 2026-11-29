//! "Claude-activiteit" (GUI_DESIGN § 6.1): what the AI assistant did, in plain Dutch, built
//! from the audit log. Only events made through MCP are shown. Details come from the audit
//! log, which stores no message bodies; the page shows everything with `textContent`.

use mailpilot_core::policy::Interface;
use mailpilot_storage::AuditEntry;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActivityItem {
    pub id: i64,
    /// RFC 3339 UTC.
    pub at: String,
    pub text: String,
    pub account: Option<String>,
    /// `ok`, `denied`, `failed`, `pending`, `unknown`.
    pub outcome: String,
    /// Set when the item is a proposal that may be waiting for approval.
    pub action_id: Option<String>,
}

/// Dutch phrase for an MCP tool (the tool name is stored, never its arguments).
pub fn tool_phrase(tool: &str) -> String {
    let p = match tool {
        "mail_inbox" => "bekeek de inbox",
        "mail_unread" => "bekeek de ongelezen berichten",
        "mail_search" => "zocht in uw e-mail",
        "mail_read" => "las een bericht",
        "mail_thread" => "las een conversatie",
        "mail_sent" => "bekeek verzonden berichten",
        "mail_attachments" => "bekeek bijlagen (alleen namen)",
        "mail_list_folders" => "bekeek de mappen",
        "mail_accounts" | "mail_account_status" => "bekeek de accounts",
        "mail_capabilities" => "vroeg de mogelijkheden op",
        "mail_security_status" => "vroeg de beveiligingsmodus op",
        "mail_privacy_status" => "vroeg het privacyprofiel op",
        "mail_briefing_data" => "maakte een overzicht van de inbox",
        "mail_statistics" => "bekeek statistieken",
        "mail_followups" => "zocht berichten om op te volgen",
        "mail_unanswered" => "zocht onbeantwoorde berichten",
        "mail_cleanup_candidates" => "zocht berichten om op te ruimen",
        "mail_style_samples" => "bekeek voorbeelden van uw schrijfstijl",
        "mail_drafts" => "bekeek concepten",
        "mail_draft" => "maakte een concept",
        "mail_update_draft" => "wijzigde een concept",
        "mail_reply" => "schreef een conceptantwoord",
        "mail_forward" => "maakte een concept om door te sturen",
        "mail_pending_actions" => "bekeek de wachtrij",
        "mail_action_status" => "vroeg de status van een voorstel op",
        "mail_cancel_action" => "trok een voorstel in",
        "mail_audit" => "bekeek het auditlog",
        "mail_prepare_send" => "stelde voor een e-mail te verzenden",
        "mail_prepare_archive" => "stelde voor berichten te archiveren",
        "mail_prepare_trash" => "stelde voor berichten naar de prullenbak te verplaatsen",
        "mail_prepare_restore" => "stelde voor berichten terug te zetten",
        "mail_prepare_move" => "stelde voor berichten te verplaatsen",
        "mail_prepare_label" => "stelde voor labels te wijzigen",
        "mail_prepare_mark_read" => "stelde voor berichten als gelezen te markeren",
        "mail_prepare_mark_unread" => "stelde voor berichten als ongelezen te markeren",
        _ => "gebruikte een MailPilot-functie",
    };
    format!("Claude {p}")
}

/// Turns audit entries (newest first) into activity items: everything not done by a human at
/// a trusted interface. MCP is named "Claude"; scripts and agent shells (non-interactive CLI),
/// automation and an app started from an agent are "Een script of AI-agent" (security review
/// phase 2a, finding 3). `mcp.list` and `mcp.read` are covered by the tool-call entry of the
/// same request and are skipped.
pub fn from_audit(entries: &[AuditEntry]) -> Vec<ActivityItem> {
    entries
        .iter()
        .filter(|e| !e.event.interface.trusted_view())
        .filter_map(|e| {
            let ev = &e.event;
            let who = if ev.interface == Interface::Mcp {
                "Claude"
            } else {
                "Een script of AI-agent"
            };
            let text = match ev.event.as_str() {
                "mcp.tool_call" => {
                    let tool = ev.detail.as_deref().unwrap_or_default();
                    let mut t = tool_phrase(tool);
                    match ev.outcome.as_str() {
                        "denied" => t.push_str(" (geweigerd)"),
                        "failed" => t.push_str(" (mislukt)"),
                        _ => {}
                    }
                    t
                }
                "action.prepared" => {
                    format!("{who} maakte een voorstel dat op uw goedkeuring wacht")
                }
                "action.cancelled" => format!("{who} trok een voorstel in"),
                "draft.created" | "draft.reply" | "draft.forward" | "draft.updated" => {
                    format!("{who} schreef of wijzigde een concept")
                }
                "policy.denied" => {
                    format!("Het beleid weigerde een verzoek van {}", who.to_lowercase())
                }
                "privacy.denied" => format!(
                    "Het privacyprofiel hield gegevens achter voor {}",
                    who.to_lowercase()
                ),
                _ => return None,
            };
            Some(ActivityItem {
                id: e.id,
                at: e.ts_utc.clone(),
                text: mailpilot_core::sanitize::visible_line(&text),
                account: ev
                    .account_id
                    .as_deref()
                    .map(mailpilot_core::sanitize::visible_line),
                outcome: ev.outcome.as_str().to_owned(),
                action_id: (ev.event == "action.prepared")
                    .then(|| ev.action_id.clone())
                    .flatten(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailpilot_core::policy::SecurityMode;
    use mailpilot_storage::{AuditEvent, AuditOutcome};

    fn entry(id: i64, event: &str, iface: Interface, detail: Option<&str>) -> AuditEntry {
        AuditEntry {
            id,
            ts_utc: "2026-11-29T10:45:00Z".into(),
            event: AuditEvent {
                event: event.into(),
                action_id: Some("a1".into()),
                account_id: Some("protagonist".into()),
                interface: iface,
                mode: SecurityMode::Draft,
                outcome: AuditOutcome::Ok,
                error_code: None,
                correlation_id: None,
                detail: detail.map(str::to_owned),
            },
            hash: String::new(),
        }
    }

    #[test]
    fn every_mcp_tool_has_its_own_phrase() {
        // The 36 tools of mailpilot-mcp; a new tool without a phrase falls back to the
        // generic text, which this test catches.
        let tools = [
            "mail_account_status",
            "mail_accounts",
            "mail_action_status",
            "mail_attachments",
            "mail_audit",
            "mail_briefing_data",
            "mail_cancel_action",
            "mail_capabilities",
            "mail_cleanup_candidates",
            "mail_draft",
            "mail_drafts",
            "mail_followups",
            "mail_forward",
            "mail_inbox",
            "mail_list_folders",
            "mail_pending_actions",
            "mail_prepare_archive",
            "mail_prepare_label",
            "mail_prepare_mark_read",
            "mail_prepare_mark_unread",
            "mail_prepare_move",
            "mail_prepare_restore",
            "mail_prepare_send",
            "mail_prepare_trash",
            "mail_privacy_status",
            "mail_read",
            "mail_reply",
            "mail_search",
            "mail_security_status",
            "mail_sent",
            "mail_statistics",
            "mail_style_samples",
            "mail_thread",
            "mail_unanswered",
            "mail_unread",
            "mail_update_draft",
        ];
        assert_eq!(tools.len(), 36);
        for t in tools {
            assert_ne!(tool_phrase(t), tool_phrase("unknown_tool"), "{t}");
        }
    }

    #[test]
    fn human_actions_are_not_shown() {
        let items = from_audit(&[
            entry(3, "mcp.tool_call", Interface::Mcp, Some("mail_read")),
            entry(2, "action.prepared", Interface::Tui, None),
            entry(4, "action.prepared", Interface::Gui, None),
            entry(1, "mcp.read", Interface::Mcp, Some("bericht gelezen")),
        ]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Claude las een bericht");
    }

    #[test]
    fn agent_shells_and_scripts_are_shown_and_named_as_such() {
        for i in [
            Interface::Cli,
            Interface::Automation,
            Interface::GuiUntrusted,
        ] {
            let items = from_audit(&[entry(9, "action.prepared", i, None)]);
            assert_eq!(
                items[0].text,
                "Een script of AI-agent maakte een voorstel dat op uw goedkeuring wacht",
                "{i:?}"
            );
        }
    }

    #[test]
    fn proposals_carry_their_action_id() {
        let items = from_audit(&[entry(5, "action.prepared", Interface::Mcp, None)]);
        assert_eq!(items[0].action_id.as_deref(), Some("a1"));
    }

    #[test]
    fn hostile_detail_never_becomes_text() {
        // The tool name is mapped, never echoed: an unknown name gives the generic text.
        let items = from_audit(&[entry(
            7,
            "mcp.tool_call",
            Interface::Mcp,
            Some("<img src=x onerror=alert(1)>\u{202e}"),
        )]);
        assert_eq!(items[0].text, "Claude gebruikte een MailPilot-functie");
    }
}
