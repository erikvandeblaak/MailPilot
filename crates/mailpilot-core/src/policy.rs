//! Security modes, privacy profiles and the central policy decision.
//!
//! The policy is evaluated in the application service layer for **every** request,
//! regardless of whether it comes from the CLI, the TUI or the MCP server. AI clients can
//! never change the mode: there is no MCP tool for it, and the setting lives in the user's
//! configuration file, which only the trusted local interface writes.

use serde::{Deserialize, Serialize};

/// Security mode (spec §18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SecurityMode {
    /// Read, search, summarise. No changes at all.
    Observer,
    /// Default. Observer + local drafts (and provider drafts if allowed by config).
    #[default]
    Draft,
    /// Draft + mailbox changes and sending, each after explicit user approval.
    Approval,
    /// Approval + narrowly scoped pre-approved rules for low-risk actions.
    Automation,
}

impl SecurityMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "observer" => Some(Self::Observer),
            "draft" => Some(Self::Draft),
            "approval" => Some(Self::Approval),
            "automation" => Some(Self::Automation),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observer => "observer",
            Self::Draft => "draft",
            Self::Approval => "approval",
            Self::Automation => "automation",
        }
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            Self::Observer => "OBSERVER MODE",
            Self::Draft => "DRAFT MODE",
            Self::Approval => "APPROVAL MODE",
            Self::Automation => "AUTOMATION MODE",
        }
    }

    pub fn description_nl(self) -> &'static str {
        match self {
            Self::Observer => "Alleen lezen, zoeken en analyseren. Geen wijzigingen.",
            Self::Draft => {
                "Lezen en concepten voorbereiden. Geen verzending of mailboxwijzigingen."
            }
            Self::Approval => "Verzenden en mailboxwijzigingen na uw expliciete goedkeuring.",
            Self::Automation => {
                "Als Approval. Vooraf goedgekeurde automatiseringsregels zijn gepland; tot die tijd vraagt elke actie uw goedkeuring. Nooit automatisch verzenden of definitief verwijderen."
            }
        }
    }
}

/// What AI clients may see (spec §22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyProfile {
    /// Date, subject, sender, read state only.
    MetadataOnly,
    /// Message bodies only for explicitly requested messages (bounded).
    #[default]
    SelectedContent,
    /// Full conversation context on request.
    ExtendedContext,
    /// No mail content for external AI clients at all.
    LocalOnly,
}

impl PrivacyProfile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "metadata_only" => Some(Self::MetadataOnly),
            "selected_content" => Some(Self::SelectedContent),
            "extended_context" => Some(Self::ExtendedContext),
            "local_only" => Some(Self::LocalOnly),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MetadataOnly => "metadata_only",
            Self::SelectedContent => "selected_content",
            Self::ExtendedContext => "extended_context",
            Self::LocalOnly => "local_only",
        }
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            Self::MetadataOnly => "Alleen metadata",
            Self::SelectedContent => "Geselecteerde inhoud",
            Self::ExtendedContext => "Uitgebreide context",
            Self::LocalOnly => "Alleen lokaal",
        }
    }

    /// May an AI client see metadata (sender, subject, date)?
    pub fn ai_metadata(self) -> bool {
        !matches!(self, Self::LocalOnly)
    }

    /// May an AI client read the body of one explicitly requested message?
    pub fn ai_body(self) -> bool {
        matches!(self, Self::SelectedContent | Self::ExtendedContext)
    }

    /// May an AI client read bodies of a whole conversation / multiple messages at once?
    pub fn ai_thread_bodies(self) -> bool {
        matches!(self, Self::ExtendedContext)
    }

    /// Maximum characters of body text per message handed to an AI client.
    pub fn ai_body_limit(self) -> usize {
        match self {
            Self::ExtendedContext => 20_000,
            Self::SelectedContent => 8_000,
            _ => 0,
        }
    }
}

/// Every action with an external side effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Send,
    SaveProviderDraft,
    Archive,
    Trash,
    Restore,
    Move,
    MarkRead,
    MarkUnread,
    Label,
}

impl ActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::SaveProviderDraft => "save_provider_draft",
            Self::Archive => "archive",
            Self::Trash => "trash",
            Self::Restore => "restore",
            Self::Move => "move",
            Self::MarkRead => "mark_read",
            Self::MarkUnread => "mark_unread",
            Self::Label => "label",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Send,
            Self::SaveProviderDraft,
            Self::Archive,
            Self::Trash,
            Self::Restore,
            Self::Move,
            Self::MarkRead,
            Self::MarkUnread,
            Self::Label,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            Self::Send => "E-mail verzenden",
            Self::SaveProviderDraft => "Concept opslaan bij provider",
            Self::Archive => "Archiveren",
            Self::Trash => "Naar prullenbak verplaatsen",
            Self::Restore => "Herstellen uit prullenbak",
            Self::Move => "Verplaatsen",
            Self::MarkRead => "Markeren als gelezen",
            Self::MarkUnread => "Markeren als ongelezen",
            Self::Label => "Labels wijzigen",
        }
    }

    /// Low-risk actions that an Automation rule may perform without per-action approval.
    /// Sending, trashing and restoring are never automatable.
    pub fn automatable(self) -> bool {
        matches!(
            self,
            Self::Archive | Self::MarkRead | Self::MarkUnread | Self::Label | Self::Move
        )
    }
}

/// Which interface requested something.
///
/// Two separate questions (GUI_DESIGN § 5.2):
/// - [`Interface::trusted_view`]: a human at a trusted local interface sees everything; the
///   privacy profile does not apply.
/// - [`Interface::may_approve`]: may grant approvals and execute them. `Tui`,
///   `CliInteractive` and the desktop app started in a clean environment (`Gui`, since phase
///   2b after an independent review; the app approves only in its separate approval window
///   with the confirmation code, GUI_DESIGN § 5.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interface {
    Mcp,
    Cli,
    CliInteractive,
    Tui,
    Automation,
    /// Desktop app started in a clean environment (decided once at startup, in Rust).
    Gui,
    /// Desktop app started from an AI agent or with webview control variables: limited.
    GuiUntrusted,
}

impl Interface {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Cli => "cli",
            Self::CliInteractive => "cli_interactive",
            Self::Tui => "tui",
            Self::Automation => "automation",
            Self::Gui => "gui",
            Self::GuiUntrusted => "gui_untrusted",
        }
    }

    /// May grant approvals and execute them.
    pub fn may_approve(self) -> bool {
        matches!(self, Self::Tui | Self::CliInteractive | Self::Gui)
    }

    /// Sees everything a human at a trusted local interface may see; the privacy profile
    /// does not apply. Every interface that may approve also has a trusted view.
    pub fn trusted_view(self) -> bool {
        self.may_approve() || matches!(self, Self::Gui)
    }
}

/// Outcome of a policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", content = "reason", rename_all = "snake_case")]
pub enum Decision {
    /// May run immediately (only for actions without external side effects or explicitly
    /// configured provider drafts).
    Allow,
    /// May be prepared as a PendingAction; executes only after a human approval.
    RequireApproval,
    /// Refused, with a Dutch explanation.
    Deny(String),
}

/// Policy settings from configuration (only the trusted local UI changes them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicySettings {
    pub mode: SecurityMode,
    /// Draft mode: may drafts be saved at the provider (an external change)?
    pub allow_provider_drafts: bool,
}

impl Default for PolicySettings {
    fn default() -> Self {
        Self {
            mode: SecurityMode::Draft,
            allow_provider_drafts: false,
        }
    }
}

/// The central policy decision for an action with an external side effect.
///
/// Note that there is no `Allow` for anything except provider drafts: even in Approval and
/// Automation mode, sending and destructive actions always go through a PendingAction.
/// Automation rules are matched separately and can only auto-approve
/// [`ActionKind::automatable`] actions.
pub fn evaluate(settings: &PolicySettings, action: ActionKind) -> Decision {
    use SecurityMode::*;
    match (settings.mode, action) {
        (Observer, _) => Decision::Deny(
            "MailPilot staat in Observer Mode: er worden geen wijzigingen voorbereid of uitgevoerd.".into(),
        ),
        (_, ActionKind::SaveProviderDraft) if settings.allow_provider_drafts => Decision::Allow,
        (_, ActionKind::SaveProviderDraft) => Decision::Deny(
            "Concepten worden alleen lokaal opgeslagen. Opslaan bij de provider staat uit in de instellingen (allow_provider_drafts).".into(),
        ),
        (Draft, a) => Decision::Deny(format!(
            "'{}' is niet toegestaan in Draft Mode. De gebruiker kan Approval Mode inschakelen in MailPilot zelf.",
            a.label_nl()
        )),
        (Approval | Automation, _) => Decision::RequireApproval,
    }
}

/// Is creating/editing a *local* draft allowed? (No external side effect.)
pub fn local_drafts_allowed(settings: &PolicySettings) -> bool {
    !matches!(settings.mode, SecurityMode::Observer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ActionKind; 9] = [
        ActionKind::Send,
        ActionKind::SaveProviderDraft,
        ActionKind::Archive,
        ActionKind::Trash,
        ActionKind::Restore,
        ActionKind::Move,
        ActionKind::MarkRead,
        ActionKind::MarkUnread,
        ActionKind::Label,
    ];

    fn s(mode: SecurityMode, pd: bool) -> PolicySettings {
        PolicySettings {
            mode,
            allow_provider_drafts: pd,
        }
    }

    /// Invariant: no mode ever allows sending or a mailbox change without approval.
    #[test]
    fn nothing_but_provider_drafts_is_ever_allowed_directly() {
        for mode in [
            SecurityMode::Observer,
            SecurityMode::Draft,
            SecurityMode::Approval,
            SecurityMode::Automation,
        ] {
            for pd in [false, true] {
                for a in ALL {
                    let d = evaluate(&s(mode, pd), a);
                    if a != ActionKind::SaveProviderDraft {
                        assert_ne!(d, Decision::Allow, "{mode:?} {a:?} must never be Allow");
                    }
                }
            }
        }
    }

    #[test]
    fn observer_denies_everything() {
        for a in ALL {
            assert!(matches!(
                evaluate(&s(SecurityMode::Observer, true), a),
                Decision::Deny(_)
            ));
        }
        assert!(!local_drafts_allowed(&s(SecurityMode::Observer, false)));
    }

    #[test]
    fn draft_mode() {
        assert!(matches!(
            evaluate(&s(SecurityMode::Draft, false), ActionKind::Send),
            Decision::Deny(_)
        ));
        assert!(matches!(
            evaluate(&s(SecurityMode::Draft, false), ActionKind::Trash),
            Decision::Deny(_)
        ));
        assert!(matches!(
            evaluate(
                &s(SecurityMode::Draft, false),
                ActionKind::SaveProviderDraft
            ),
            Decision::Deny(_)
        ));
        assert_eq!(
            evaluate(&s(SecurityMode::Draft, true), ActionKind::SaveProviderDraft),
            Decision::Allow
        );
        assert!(local_drafts_allowed(&s(SecurityMode::Draft, false)));
    }

    #[test]
    fn approval_mode_requires_approval() {
        for a in ALL
            .into_iter()
            .filter(|a| *a != ActionKind::SaveProviderDraft)
        {
            assert_eq!(
                evaluate(&s(SecurityMode::Approval, false), a),
                Decision::RequireApproval
            );
        }
    }

    #[test]
    fn send_trash_restore_never_automatable() {
        assert!(!ActionKind::Send.automatable());
        assert!(!ActionKind::Trash.automatable());
        assert!(!ActionKind::Restore.automatable());
    }

    #[test]
    fn only_local_interfaces_approve() {
        assert!(!Interface::Mcp.may_approve());
        assert!(!Interface::Cli.may_approve());
        assert!(!Interface::Automation.may_approve());
        assert!(Interface::Tui.may_approve());
        // The desktop app approves only when started in a clean environment (GUI_DESIGN § 5.2).
        assert!(Interface::Gui.may_approve());
        assert!(!Interface::GuiUntrusted.may_approve());
    }

    #[test]
    fn trusted_view_is_human_interfaces_only() {
        for i in [Interface::Tui, Interface::CliInteractive, Interface::Gui] {
            assert!(i.trusted_view(), "{i:?}");
        }
        for i in [
            Interface::Mcp,
            Interface::Cli,
            Interface::Automation,
            Interface::GuiUntrusted,
        ] {
            assert!(!i.trusted_view(), "{i:?}");
        }
        // Approving implies seeing everything.
        for i in [
            Interface::Mcp,
            Interface::Cli,
            Interface::CliInteractive,
            Interface::Tui,
            Interface::Automation,
            Interface::Gui,
            Interface::GuiUntrusted,
        ] {
            assert!(!i.may_approve() || i.trusted_view(), "{i:?}");
        }
    }

    #[test]
    fn privacy_profiles() {
        assert!(!PrivacyProfile::LocalOnly.ai_metadata());
        assert!(!PrivacyProfile::MetadataOnly.ai_body());
        assert!(PrivacyProfile::SelectedContent.ai_body());
        assert!(!PrivacyProfile::SelectedContent.ai_thread_bodies());
        assert!(PrivacyProfile::ExtendedContext.ai_thread_bodies());
    }

    #[test]
    fn parse_roundtrip() {
        for a in ALL {
            assert_eq!(ActionKind::parse(a.as_str()), Some(a));
        }
        assert_eq!(SecurityMode::parse("Draft"), Some(SecurityMode::Draft));
        assert_eq!(
            PrivacyProfile::parse("local_only"),
            Some(PrivacyProfile::LocalOnly)
        );
    }
}
