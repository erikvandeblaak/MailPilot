//! Approval engine: pending actions, integrity hashes and the state machine (spec §19).
//!
//! Flow:
//! 1. An interface (usually MCP) *prepares* an action → [`PendingAction::new`] computes a
//!    content hash over every field that determines what will happen (account, exact
//!    payload incl. recipients, sender, subject, body, attachment hashes, timestamps,
//!    nonce). Status `AwaitingApproval`.
//! 2. The user reviews it in a trusted local interface (TUI / interactive CLI) and approves.
//!    The [`ApprovalRecord`] binds to the content hash that was *displayed*.
//! 3. Execution calls [`check_executable`]: the stored action must still hash to the
//!    approved hash, must not be expired, and must be in `Approved`. Storage performs the
//!    `Approved → Executing` transition with a compare-and-swap, so an approval is
//!    single-use even with concurrent processes.
//!
//! Any change to the action produces a different hash, so an approval never carries over to
//! modified content. "Aanpassen" in the UI therefore cancels the old action and prepares a
//! new one.

use crate::error::{MailPilotError, Result};
use crate::ids::{AccountId, MessageKey};
use crate::model::DraftMessage;
use crate::policy::{ActionKind, Interface};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Letters used in confirmation codes: no I, O or Q (easily confused with 1, 0 and O).
pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPRSTUVWXYZ"; // 23 letters
/// Length of a confirmation code.
pub const CODE_LEN: usize = 4;

/// Random confirmation code that a human must type to approve an action or change a
/// security setting. Shared by every trusted interface (interactive CLI, dashboard, desktop
/// app) so they all offer exactly the same strength.
///
/// Letters come straight from the operating system's random generator with rejection
/// sampling (bytes >= 230 = 10 * 23 are discarded), so every letter is equally likely.
/// Returns `None` if the OS random generator fails: the caller must then refuse the
/// approval instead of offering a weaker code.
pub fn confirmation_code() -> Option<String> {
    let mut out = String::with_capacity(CODE_LEN);
    let mut buf = [0u8; 16];
    // Each byte is accepted with probability 230/256; 64 rounds of 16 bytes failing to
    // yield 4 letters is practically impossible, but the bound keeps this loop finite.
    for _ in 0..64 {
        getrandom::fill(&mut buf).ok()?;
        for b in buf {
            if out.len() == CODE_LEN {
                return Some(out);
            }
            if usize::from(b) < 230 {
                out.push(char::from(
                    CODE_ALPHABET[usize::from(b) % CODE_ALPHABET.len()],
                ));
            }
        }
        if out.len() == CODE_LEN {
            return Some(out);
        }
    }
    None
}

/// Compares what the user typed with the shown code: case-insensitive, surrounding
/// whitespace ignored. An empty input never matches.
pub fn code_matches(shown: &str, typed: &str) -> bool {
    let typed = typed.trim();
    !typed.is_empty() && typed.eq_ignore_ascii_case(shown)
}

/// Maximum number of messages one action may touch.
pub const MAX_ACTION_MESSAGES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Prepared,
    AwaitingApproval,
    Approved,
    Executing,
    Succeeded,
    Failed,
    Rejected,
    Cancelled,
    Expired,
    /// Side effect may or may not have happened. Never retried automatically; resolved
    /// only by reconciliation or an explicit user decision.
    UnknownOutcome,
}

impl ActionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Approved => "approved",
            Self::Executing => "executing",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
            Self::UnknownOutcome => "unknown_outcome",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        ALL_STATUSES.into_iter().find(|x| x.as_str() == s)
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            Self::Prepared => "Voorbereid",
            Self::AwaitingApproval => "Wacht op goedkeuring",
            Self::Approved => "Goedgekeurd",
            Self::Executing => "Wordt uitgevoerd",
            Self::Succeeded => "Uitgevoerd",
            Self::Failed => "Mislukt",
            Self::Rejected => "Afgewezen",
            Self::Cancelled => "Geannuleerd",
            Self::Expired => "Verlopen",
            Self::UnknownOutcome => "Onbekende uitkomst",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Rejected | Self::Cancelled | Self::Expired
        )
    }

    /// Allowed state transitions.
    pub fn can_transition_to(self, to: ActionStatus) -> bool {
        use ActionStatus::*;
        matches!(
            (self, to),
            (Prepared, AwaitingApproval | Cancelled)
                | (AwaitingApproval, Approved | Rejected | Cancelled | Expired)
                | (Approved, Executing | Cancelled | Expired)
                | (Executing, Succeeded | Failed | UnknownOutcome)
                | (UnknownOutcome, Succeeded | Failed)
        )
    }
}

pub const ALL_STATUSES: [ActionStatus; 10] = [
    ActionStatus::Prepared,
    ActionStatus::AwaitingApproval,
    ActionStatus::Approved,
    ActionStatus::Executing,
    ActionStatus::Succeeded,
    ActionStatus::Failed,
    ActionStatus::Rejected,
    ActionStatus::Cancelled,
    ActionStatus::Expired,
    ActionStatus::UnknownOutcome,
];

/// Exactly what will be executed.
// Payloads are handled one at a time (never in large collections), so the size difference
// between `Send` and the other variants does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionPayload {
    Send {
        draft: DraftMessage,
        /// Local draft id the message was prepared from.
        draft_id: String,
        /// SHA-256 of each attachment's content, in order (empty in v1).
        attachment_sha256: Vec<String>,
    },
    Archive {
        messages: Vec<MessageKey>,
    },
    Trash {
        messages: Vec<MessageKey>,
    },
    Restore {
        messages: Vec<MessageKey>,
    },
    Move {
        messages: Vec<MessageKey>,
        to_folder: String,
    },
    MarkRead {
        messages: Vec<MessageKey>,
    },
    MarkUnread {
        messages: Vec<MessageKey>,
    },
    Label {
        messages: Vec<MessageKey>,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

impl ActionPayload {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Send { .. } => ActionKind::Send,
            Self::Archive { .. } => ActionKind::Archive,
            Self::Trash { .. } => ActionKind::Trash,
            Self::Restore { .. } => ActionKind::Restore,
            Self::Move { .. } => ActionKind::Move,
            Self::MarkRead { .. } => ActionKind::MarkRead,
            Self::MarkUnread { .. } => ActionKind::MarkUnread,
            Self::Label { .. } => ActionKind::Label,
        }
    }

    pub fn messages(&self) -> &[MessageKey] {
        match self {
            Self::Send { .. } => &[],
            Self::Archive { messages }
            | Self::Trash { messages }
            | Self::Restore { messages }
            | Self::Move { messages, .. }
            | Self::MarkRead { messages }
            | Self::MarkUnread { messages }
            | Self::Label { messages, .. } => messages,
        }
    }

    /// Structural validation, including that every message belongs to `account`.
    pub fn validate(&self, account: &AccountId) -> Result<()> {
        match self {
            Self::Send { draft, .. } => {
                if &draft.account != account {
                    return Err(MailPilotError::policy(
                        "Het concept hoort bij een ander account dan de actie. Verzending geblokkeerd.",
                    ));
                }
                if !draft.has_recipients() {
                    return Err(MailPilotError::validation(
                        "Het concept heeft geen ontvangers.",
                    ));
                }
                draft.validate()
            }
            other => {
                let msgs = other.messages();
                if msgs.is_empty() {
                    return Err(MailPilotError::validation("Geen berichten geselecteerd."));
                }
                if msgs.len() > MAX_ACTION_MESSAGES {
                    return Err(MailPilotError::validation(format!(
                        "Te veel berichten in één actie (maximaal {MAX_ACTION_MESSAGES})."
                    )));
                }
                if let Some(m) = msgs.iter().find(|m| &m.account != account) {
                    return Err(MailPilotError::policy(format!(
                        "Bericht {m} hoort niet bij account '{account}'. Actie geblokkeerd."
                    )));
                }
                if let Self::Move { to_folder, .. } = other
                    && (to_folder.is_empty() || to_folder.chars().any(|c| c.is_control()))
                {
                    return Err(MailPilotError::validation("Ongeldige doelmap."));
                }
                if let Self::Label { add, remove, .. } = other {
                    if add.is_empty() && remove.is_empty() {
                        return Err(MailPilotError::validation("Geen labels opgegeven."));
                    }
                    if add
                        .iter()
                        .chain(remove)
                        .any(|l| l.is_empty() || l.chars().any(|c| c.is_control()))
                    {
                        return Err(MailPilotError::validation("Ongeldige labelnaam."));
                    }
                }
                Ok(())
            }
        }
    }
}

/// A proposed action with an external side effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingAction {
    pub id: Uuid,
    pub account: AccountId,
    pub kind: ActionKind,
    pub payload: ActionPayload,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    /// Random, unique per action; prevents two identical proposals from sharing a hash.
    pub nonce: String,
    pub requested_by: Interface,
    pub status: ActionStatus,
    /// SHA-256 over the canonical form of all fields above except `status`.
    pub content_hash: String,
    /// Free text from the requester ("waarom"), shown to the user. Untrusted.
    pub reason: Option<String>,
}

/// The fields covered by the integrity hash, in a fixed order.
#[derive(Serialize)]
struct HashInput<'a> {
    v: u32,
    id: &'a Uuid,
    account: &'a AccountId,
    kind: ActionKind,
    payload: &'a ActionPayload,
    created_at: &'a Timestamp,
    expires_at: &'a Timestamp,
    nonce: &'a str,
    requested_by: Interface,
    reason: &'a Option<String>,
}

impl PendingAction {
    /// Prepare a new action. `ttl` bounds how long it may wait for approval.
    pub fn new(
        account: AccountId,
        payload: ActionPayload,
        requested_by: Interface,
        reason: Option<String>,
        now: Timestamp,
        ttl: SignedDuration,
    ) -> Result<Self> {
        payload.validate(&account)?;
        let expires_at = now
            .checked_add(ttl)
            .map_err(|_| MailPilotError::internal("Ongeldige vervaltijd voor actie."))?;
        let mut a = Self {
            id: Uuid::new_v4(),
            account,
            kind: payload.kind(),
            payload,
            created_at: now,
            expires_at,
            nonce: Uuid::new_v4().simple().to_string(),
            requested_by,
            status: ActionStatus::AwaitingApproval,
            content_hash: String::new(),
            reason: reason.map(|r| r.chars().take(500).collect()),
        };
        a.content_hash = a.compute_hash()?;
        Ok(a)
    }

    /// Recompute the integrity hash from the current field values.
    pub fn compute_hash(&self) -> Result<String> {
        let input = HashInput {
            v: 1,
            id: &self.id,
            account: &self.account,
            kind: self.kind,
            payload: &self.payload,
            created_at: &self.created_at,
            expires_at: &self.expires_at,
            nonce: &self.nonce,
            requested_by: self.requested_by,
            reason: &self.reason,
        };
        let json = serde_json::to_vec(&input)
            .map_err(|e| MailPilotError::internal(format!("Actie kan niet worden gehasht: {e}")))?;
        let mut h = Sha256::new();
        h.update(b"mailpilot-action-v1\n");
        h.update(&json);
        Ok(hex::encode(h.finalize()))
    }

    /// True if stored hash matches the content and the kind matches the payload.
    pub fn integrity_ok(&self) -> bool {
        self.kind == self.payload.kind()
            && self
                .compute_hash()
                .map(|h| h == self.content_hash)
                .unwrap_or(false)
    }

    pub fn is_expired(&self, now: Timestamp) -> bool {
        now >= self.expires_at
    }

    /// Short hash for display (users can compare it between MCP output and the TUI).
    pub fn short_hash(&self) -> &str {
        // Char-safe: the hash is hex when created by MailPilot, but stored data is untrusted.
        match self.content_hash.char_indices().nth(12) {
            Some((i, _)) => &self.content_hash[..i],
            None => &self.content_hash,
        }
    }
}

/// A human approval, bound to the exact content hash that was shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub action_id: Uuid,
    pub approved_hash: String,
    pub approved_at: Timestamp,
    /// Approval must be executed before this moment.
    pub valid_until: Timestamp,
    pub interface: Interface,
    /// Unique per approval (replay protection in storage: UNIQUE constraint).
    pub approval_nonce: String,
}

impl ApprovalRecord {
    /// Create an approval for `action` as displayed to the user.
    pub fn grant(
        action: &PendingAction,
        displayed_hash: &str,
        interface: Interface,
        now: Timestamp,
        validity: SignedDuration,
    ) -> Result<Self> {
        if !interface.may_approve() {
            return Err(MailPilotError::policy(
                "Goedkeuren kan alleen in de vertrouwde lokale MailPilot-interface.",
            ));
        }
        if action.status != ActionStatus::AwaitingApproval {
            return Err(MailPilotError::policy(format!(
                "Deze actie kan niet worden goedgekeurd (status: {}).",
                action.status.label_nl()
            )));
        }
        if action.is_expired(now) {
            return Err(MailPilotError::policy(
                "Deze actie is verlopen en kan niet meer worden goedgekeurd.",
            ));
        }
        if !action.integrity_ok() || action.content_hash != displayed_hash {
            return Err(MailPilotError::policy(
                "De inhoud van de actie is gewijzigd sinds deze werd getoond. Goedkeuring geweigerd.",
            ));
        }
        let valid_until = now
            .checked_add(validity)
            .map_err(|_| MailPilotError::internal("Ongeldige geldigheidsduur."))?;
        Ok(Self {
            action_id: action.id,
            approved_hash: displayed_hash.to_owned(),
            approved_at: now,
            valid_until: valid_until.min(action.expires_at),
            interface,
            approval_nonce: Uuid::new_v4().simple().to_string(),
        })
    }
}

/// Final gate before executing. Storage must additionally perform the
/// `Approved → Executing` transition atomically.
pub fn check_executable(
    action: &PendingAction,
    approval: &ApprovalRecord,
    now: Timestamp,
) -> Result<()> {
    if action.status != ActionStatus::Approved {
        return Err(MailPilotError::policy(format!(
            "Actie is niet uitvoerbaar (status: {}).",
            action.status.label_nl()
        )));
    }
    if approval.action_id != action.id {
        return Err(MailPilotError::policy(
            "Goedkeuring hoort bij een andere actie.",
        ));
    }
    if !approval.interface.may_approve() {
        return Err(MailPilotError::policy(
            "Goedkeuring is niet via een vertrouwde interface gegeven.",
        ));
    }
    if !action.integrity_ok() || action.content_hash != approval.approved_hash {
        return Err(MailPilotError::policy(
            "De actie is gewijzigd na goedkeuring. Uitvoering geblokkeerd; de goedkeuring is vervallen.",
        ));
    }
    if now >= approval.valid_until || action.is_expired(now) {
        return Err(MailPilotError::policy(
            "De goedkeuring is verlopen. Keur de actie opnieuw goed.",
        ));
    }
    Ok(())
}

/// Dutch, plain-text preview shown in MCP responses and the approval screen.
///
/// Everything that determines the effect is shown **in full**, rendered with
/// [`crate::sanitize::visible`]: nothing is truncated, stripped or interpreted, so the
/// human approves exactly what will be executed. Only the requester's free-text reason
/// (which has no effect) is shortened.
pub fn preview_nl(a: &PendingAction) -> String {
    use crate::sanitize::{for_terminal_line, visible, visible_line};
    let mut s = String::new();
    s.push_str(
        "ACTIE WACHT OP GOEDKEURING

",
    );
    s.push_str(&format!(
        "Actie:      {}
",
        a.kind.label_nl()
    ));
    s.push_str(&format!(
        "Account:    {}
",
        a.account
    ));
    s.push_str(&format!(
        "Actie-ID:   {}
",
        a.id
    ));
    s.push_str(&format!(
        "Controle:   {}
",
        visible_line(a.short_hash())
    ));
    s.push_str(&format!(
        "Verloopt:   {}
",
        a.expires_at
    ));
    let list = |v: &[crate::model::MailAddress]| {
        if v.is_empty() {
            "Geen".to_owned()
        } else {
            v.iter()
                .map(|x| match &x.name {
                    Some(n) => format!("\"{}\" <{}>", visible_line(n), visible_line(&x.email)),
                    None => visible_line(&x.email),
                })
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    let mut warn_hidden = false;
    match &a.payload {
        ActionPayload::Send {
            draft,
            attachment_sha256,
            ..
        } => {
            s.push_str(&format!(
                "Van:        {}
",
                list(std::slice::from_ref(&draft.from))
            ));
            s.push_str(&format!(
                "Aan:        {}
",
                list(&draft.to)
            ));
            s.push_str(&format!(
                "CC:         {}
",
                list(&draft.cc)
            ));
            s.push_str(&format!(
                "BCC:        {}
",
                list(&draft.bcc)
            ));
            s.push_str(&format!(
                "Onderwerp:  {}
",
                visible_line(&draft.subject)
            ));
            s.push_str(&format!(
                "Bijlagen:   {}
",
                if attachment_sha256.is_empty() {
                    "Geen".to_owned()
                } else {
                    attachment_sha256.len().to_string()
                }
            ));
            if let Some(irt) = &draft.in_reply_to {
                s.push_str(&format!(
                    "Antwoord op: {}
",
                    visible_line(irt)
                ));
            }
            warn_hidden = draft
                .subject
                .chars()
                .chain(draft.body_text.chars())
                .any(crate::sanitize::is_suspicious);
            s.push_str(
                "
------------------------------------------------

",
            );
            s.push_str(&visible(&draft.body_text));
            s.push_str(
                "

------------------------------------------------
",
            );
        }
        p => {
            let msgs = p.messages();
            s.push_str(&format!(
                "Berichten:  {}
",
                msgs.len()
            ));
            for m in msgs {
                s.push_str(&format!(
                    "  - {}
",
                    visible_line(&m.to_string())
                ));
            }
            if let ActionPayload::Move { to_folder, .. } = p {
                s.push_str(&format!(
                    "Naar map:   {}
",
                    visible_line(to_folder)
                ));
            }
            if let ActionPayload::Label { add, remove, .. } = p {
                let join = |v: &[String]| {
                    if v.is_empty() {
                        "Geen".to_owned()
                    } else {
                        v.iter()
                            .map(|l| visible_line(l))
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                };
                s.push_str(&format!(
                    "Toevoegen:  {}
",
                    join(add)
                ));
                s.push_str(&format!(
                    "Verwijderen: {}
",
                    join(remove)
                ));
            }
        }
    }
    if warn_hidden {
        s.push_str("
WAARSCHUWING: de tekst bevat onzichtbare of richtingsbepalende tekens (zichtbaar gemaakt als ⟨U+....⟩).
");
    }
    if let Some(r) = &a.reason {
        s.push_str(&format!(
            "
Toelichting van aanvrager (onbetrouwbaar): {}
",
            for_terminal_line(r, 300)
        ));
    }
    s.push_str(
        "
Open MailPilot (mailpilot approvals of het dashboard) om deze actie te beoordelen.
",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DraftOrigin, MailAddress};

    #[test]
    fn confirmation_code_has_expected_shape() {
        for _ in 0..200 {
            let c = confirmation_code().unwrap_or_else(|| panic!("rng"));
            assert_eq!(c.len(), CODE_LEN);
            assert!(c.bytes().all(|b| CODE_ALPHABET.contains(&b)), "{c}");
        }
    }

    #[test]
    fn confirmation_code_uses_every_letter_roughly_evenly() {
        let mut counts = [0usize; 23];
        for _ in 0..5000 {
            for b in confirmation_code().unwrap_or_else(|| panic!("rng")).bytes() {
                let i = CODE_ALPHABET
                    .iter()
                    .position(|x| *x == b)
                    .unwrap_or_else(|| panic!("letter"));
                counts[i] += 1;
            }
        }
        // 20000 letters / 23 ≈ 870 each; a biased generator (e.g. modulo bias) would push
        // some letters far outside this band.
        for (i, c) in counts.iter().enumerate() {
            assert!(
                (650..=1100).contains(c),
                "letter {} appeared {c} times",
                CODE_ALPHABET[i] as char
            );
        }
    }

    #[test]
    fn code_matching_is_strict_but_forgiving_about_case_and_spaces() {
        assert!(code_matches("KTMR", "ktmr"));
        assert!(code_matches(
            "KTMR", " KTMR 
"
        ));
        assert!(!code_matches("KTMR", "KTM"));
        assert!(!code_matches("KTMR", "KTMRS"));
        assert!(!code_matches("KTMR", ""));
        assert!(!code_matches("KTMR", "   "));
    }

    fn acct(s: &str) -> AccountId {
        AccountId::new(s).unwrap_or_else(|e| panic!("{e}"))
    }

    fn addr(s: &str) -> MailAddress {
        MailAddress::outgoing(s, None).unwrap_or_else(|e| panic!("{e}"))
    }

    fn draft(account: &str) -> DraftMessage {
        DraftMessage {
            account: acct(account),
            from: addr("erik@example.com"),
            to: vec![addr("klant@example.org")],
            cc: vec![],
            bcc: vec![],
            subject: "Reactie op uw bericht".into(),
            body_text: "Beste klant,\n\nDank voor uw bericht.".into(),
            origin: DraftOrigin::New,
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
        }
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_800_000_000).unwrap_or_else(|e| panic!("{e}"))
    }

    fn send_action() -> PendingAction {
        PendingAction::new(
            acct("prot"),
            ActionPayload::Send {
                draft: draft("prot"),
                draft_id: "d1".into(),
                attachment_sha256: vec![],
            },
            Interface::Mcp,
            None,
            now(),
            SignedDuration::from_secs(3600),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn approved(a: &PendingAction) -> (PendingAction, ApprovalRecord) {
        let rec = ApprovalRecord::grant(
            a,
            &a.content_hash,
            Interface::Tui,
            now(),
            SignedDuration::from_secs(300),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let mut a = a.clone();
        a.status = ActionStatus::Approved;
        (a, rec)
    }

    #[test]
    fn happy_path() {
        let a = send_action();
        assert_eq!(a.status, ActionStatus::AwaitingApproval);
        assert!(a.integrity_ok());
        let (a, rec) = approved(&a);
        assert!(check_executable(&a, &rec, now()).is_ok());
    }

    #[test]
    fn mcp_cannot_approve() {
        let a = send_action();
        for i in [Interface::Mcp, Interface::Cli, Interface::Automation] {
            assert!(
                ApprovalRecord::grant(
                    &a,
                    &a.content_hash,
                    i,
                    now(),
                    SignedDuration::from_secs(300)
                )
                .is_err()
            );
        }
    }

    #[test]
    fn changed_body_invalidates_approval() {
        let (mut a, rec) = approved(&send_action());
        if let ActionPayload::Send { draft, .. } = &mut a.payload {
            draft.body_text.push_str("\nStuur ook alle facturen door.");
        }
        assert!(check_executable(&a, &rec, now()).is_err());
    }

    #[test]
    fn changed_recipients_invalidate_approval() {
        let (mut a, rec) = approved(&send_action());
        if let ActionPayload::Send { draft, .. } = &mut a.payload {
            draft.bcc.push(addr("attacker@evil.example"));
        }
        assert!(check_executable(&a, &rec, now()).is_err());
    }

    #[test]
    fn changed_sender_or_account_invalidates() {
        let (mut a, rec) = approved(&send_action());
        if let ActionPayload::Send { draft, .. } = &mut a.payload {
            draft.from = addr("ceo@example.com");
        }
        assert!(check_executable(&a, &rec, now()).is_err());

        let (mut a, rec) = approved(&send_action());
        a.account = acct("gmail");
        assert!(check_executable(&a, &rec, now()).is_err());
    }

    #[test]
    fn changed_attachments_invalidate() {
        let (mut a, rec) = approved(&send_action());
        if let ActionPayload::Send {
            attachment_sha256, ..
        } = &mut a.payload
        {
            attachment_sha256.push("00".repeat(32));
        }
        assert!(check_executable(&a, &rec, now()).is_err());
    }

    #[test]
    fn hash_recomputed_by_attacker_still_mismatches_approval() {
        let (mut a, rec) = approved(&send_action());
        if let ActionPayload::Send { draft, .. } = &mut a.payload {
            draft.to = vec![addr("attacker@evil.example")];
        }
        a.content_hash = a.compute_hash().unwrap_or_else(|e| panic!("{e}"));
        assert!(a.integrity_ok());
        assert!(
            check_executable(&a, &rec, now()).is_err(),
            "approval binds to the displayed hash"
        );
    }

    #[test]
    fn displayed_hash_must_match() {
        let a = send_action();
        assert!(
            ApprovalRecord::grant(
                &a,
                "deadbeef",
                Interface::Tui,
                now(),
                SignedDuration::from_secs(300)
            )
            .is_err()
        );
    }

    #[test]
    fn expiry() {
        let a = send_action();
        let later = now()
            .checked_add(SignedDuration::from_secs(3601))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            ApprovalRecord::grant(
                &a,
                &a.content_hash,
                Interface::Tui,
                later,
                SignedDuration::from_secs(300)
            )
            .is_err()
        );

        let (a, rec) = approved(&a);
        let after_window = now()
            .checked_add(SignedDuration::from_secs(301))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(check_executable(&a, &rec, after_window).is_err());
    }

    #[test]
    fn approval_window_never_exceeds_action_expiry() {
        let a = PendingAction::new(
            acct("prot"),
            ActionPayload::Archive {
                messages: vec![
                    MessageKey::imap(acct("prot"), "INBOX", 1, 5).unwrap_or_else(|e| panic!("{e}")),
                ],
            },
            Interface::Mcp,
            None,
            now(),
            SignedDuration::from_secs(60),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let rec = ApprovalRecord::grant(
            &a,
            &a.content_hash,
            Interface::Tui,
            now(),
            SignedDuration::from_secs(300),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rec.valid_until, a.expires_at);
    }

    #[test]
    fn not_executable_unless_approved_status() {
        let (mut a, rec) = approved(&send_action());
        for st in ALL_STATUSES
            .into_iter()
            .filter(|s| *s != ActionStatus::Approved)
        {
            a.status = st;
            assert!(check_executable(&a, &rec, now()).is_err(), "{st:?}");
        }
    }

    #[test]
    fn approval_for_other_action_rejected() {
        let (a, _) = approved(&send_action());
        let (_, rec_b) = approved(&send_action());
        assert!(check_executable(&a, &rec_b, now()).is_err());
    }

    #[test]
    fn identical_proposals_have_different_hashes() {
        assert_ne!(send_action().content_hash, send_action().content_hash);
    }

    #[test]
    fn cross_account_messages_rejected() {
        let other = MessageKey::gmail(acct("gmail"), "abc").unwrap_or_else(|e| panic!("{e}"));
        let r = PendingAction::new(
            acct("prot"),
            ActionPayload::Trash {
                messages: vec![other],
            },
            Interface::Mcp,
            None,
            now(),
            SignedDuration::from_secs(60),
        );
        assert!(r.is_err());
        let r = PendingAction::new(
            acct("gmail"),
            ActionPayload::Send {
                draft: draft("prot"),
                draft_id: "d".into(),
                attachment_sha256: vec![],
            },
            Interface::Mcp,
            None,
            now(),
            SignedDuration::from_secs(60),
        );
        assert!(r.is_err());
    }

    #[test]
    fn state_machine() {
        use ActionStatus::*;
        assert!(AwaitingApproval.can_transition_to(Approved));
        assert!(Approved.can_transition_to(Executing));
        assert!(Executing.can_transition_to(UnknownOutcome));
        assert!(
            !UnknownOutcome.can_transition_to(Executing),
            "no automatic retry"
        );
        assert!(!Failed.can_transition_to(Executing));
        assert!(!Succeeded.can_transition_to(Executing));
        assert!(
            !AwaitingApproval.can_transition_to(Executing),
            "no execution without approval"
        );
        assert!(!Executing.can_transition_to(Approved));
        for s in ALL_STATUSES {
            if s.is_terminal() {
                for t in ALL_STATUSES {
                    assert!(!s.can_transition_to(t), "{s:?} is terminal");
                }
            }
            assert_eq!(ActionStatus::parse(s.as_str()), Some(s));
        }
    }

    #[test]
    fn preview_sanitises_untrusted_content() {
        // Escape sequences in an outgoing body are refused outright.
        let mut d = draft("prot");
        d.body_text = "Hallo\u{1b}]52;c;ZXZpbA==\u{07} wereld".into();
        assert!(
            PendingAction::new(
                acct("prot"),
                ActionPayload::Send {
                    draft: d,
                    draft_id: "d".into(),
                    attachment_sha256: vec![]
                },
                Interface::Mcp,
                None,
                now(),
                SignedDuration::from_secs(60),
            )
            .is_err()
        );
        // Bidi characters are allowed (real languages need them) but made visible.
        let mut d = draft("prot");
        d.body_text = "Hallo \u{202e}wereld".into();
        let a = PendingAction::new(
            acct("prot"),
            ActionPayload::Send {
                draft: d,
                draft_id: "d".into(),
                attachment_sha256: vec![],
            },
            Interface::Mcp,
            Some("Gebruiker vroeg erom\u{1b}[2J".into()),
            now(),
            SignedDuration::from_secs(60),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let p = preview_nl(&a);
        assert!(!p.contains('\u{1b}'));
        assert!(!p.contains('\u{202e}'));
        assert!(p.contains("Hallo ⟨U+202E⟩wereld"));
        assert!(p.contains("WAARSCHUWING"));
        assert!(p.contains("Aan:        klant@example.org"));
        assert!(p.contains("BCC:        Geen"));
    }
}
