//! Adversarial tests from an independent security review (public API only).
//!
//! Tests marked `#[ignore = "BUG: ..."]` FAIL on the current code and document a confirmed
//! defect; run them with `cargo test -- --ignored`. The other tests pass and add coverage.

use jiff::{SignedDuration, Timestamp};
use mailpilot_core::approval::{ActionPayload, ActionStatus, PendingAction};
use mailpilot_core::ids::MessageKey;
use mailpilot_core::policy::{Interface, SecurityMode};
use mailpilot_core::{AccountId, Result};
use mailpilot_storage::{AuditEvent, AuditOutcome, Store};

const DAY: i64 = 86_400;

fn acct(s: &str) -> AccountId {
    AccountId::new(s).unwrap_or_else(|e| panic!("{e}"))
}

fn t(secs: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + secs).unwrap_or_else(|e| panic!("{e}"))
}

fn ok<T>(r: Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

fn store() -> Store {
    ok(Store::open_in_memory())
}

fn trash_action(created: Timestamp, ttl_secs: i64) -> PendingAction {
    ok(PendingAction::new(
        acct("prot"),
        ActionPayload::Trash {
            messages: vec![ok(MessageKey::imap(acct("prot"), "INBOX", 1, 7))],
        },
        Interface::Mcp,
        None,
        created,
        SignedDuration::from_secs(ttl_secs),
    ))
}

fn ev(name: &str) -> AuditEvent {
    AuditEvent {
        event: name.into(),
        action_id: None,
        account_id: None,
        interface: Interface::Cli,
        mode: SecurityMode::Approval,
        outcome: AuditOutcome::Ok,
        error_code: None,
        correlation_id: None,
        detail: None,
    }
}

// ====================================================================== confirmed defects

/// `verify_audit` accepts a gap only if ONE recorded break covers it exactly. After a second
/// retention run the gap at the start of the table spans two adjacent breaks (1..=3 and
/// 4..=6), no single break matches, and an untouched chain is reported as tampered.
#[test]
// (fixed) was: #[ignore = "BUG: verify_audit reports tampering after the second retention run"]
fn audit_chain_still_verifies_after_two_retention_runs() {
    let mut s = store();
    for i in 0..3 {
        ok(s.append_audit(ev("old"), t(i)));
    }
    for i in 0..3 {
        ok(s.append_audit(ev("mid"), t(50 * DAY + i)));
    }
    assert_eq!(ok(s.apply_audit_retention(30, t(50 * DAY + 10))), 3);
    assert!(ok(s.verify_audit()).ok, "one retention run is bridged");

    for i in 0..2 {
        ok(s.append_audit(ev("new"), t(100 * DAY + i)));
    }
    assert_eq!(ok(s.apply_audit_retention(30, t(100 * DAY + 10))), 3);
    let r = ok(s.verify_audit());
    assert_eq!(r.recorded_breaks, 2);
    assert!(r.ok, "untouched chain reported as tampered: {r:?}");
}

/// Same defect when retention empties the table twice.
#[test]
// (fixed) was: #[ignore = "BUG: verify_audit reports tampering after two retention runs that empty the log"]
fn audit_chain_verifies_after_repeated_full_retention() {
    let mut s = store();
    ok(s.append_audit(ev("a"), t(0)));
    assert_eq!(ok(s.apply_audit_retention(1, t(10 * DAY))), 1);
    ok(s.append_audit(ev("b"), t(10 * DAY)));
    assert!(ok(s.verify_audit()).ok, "first full retention is bridged");
    assert_eq!(ok(s.apply_audit_retention(1, t(20 * DAY))), 1);
    ok(s.append_audit(ev("c"), t(20 * DAY)));
    let r = ok(s.verify_audit());
    assert!(r.ok, "untouched chain reported as tampered: {r:?}");
}

/// `list_actions` fetches only the newest `limit * 4` rows and filters by status afterwards.
/// An action awaiting approval disappears from the list as soon as enough newer actions in
/// other states exist (any interface may prepare and cancel actions).
#[test]
// (fixed) was: #[ignore = "BUG: list_actions drops matching actions behind limit*4 newer non-matching rows"]
fn list_actions_finds_pending_action_behind_newer_cancelled_ones() {
    let mut s = store();
    let pending = trash_action(t(0), 3600);
    ok(s.insert_action(&pending));
    for i in 1..=4 {
        let a = trash_action(t(i), 3600);
        ok(s.insert_action(&a));
        ok(s.cancel_action(&a.id, t(i)));
    }
    assert_eq!(ok(s.count_actions(ActionStatus::AwaitingApproval)), 1);
    let listed = ok(s.list_actions(&[ActionStatus::AwaitingApproval], 1));
    assert_eq!(
        listed.iter().map(|a| a.id).collect::<Vec<_>>(),
        vec![pending.id]
    );
}

/// `insert_action` checks the hash only; `status` is not hashed and is stored as given. A
/// caller can therefore insert a row that is already `executing` and close it as
/// `succeeded`, producing a "successfully executed" action that no human ever approved.
#[test]
// (fixed) was: #[ignore = "BUG: insert_action accepts actions in any status, not only awaiting_approval"]
fn insert_action_only_accepts_awaiting_approval() {
    for st in [
        ActionStatus::Approved,
        ActionStatus::Executing,
        ActionStatus::Succeeded,
        ActionStatus::UnknownOutcome,
    ] {
        let mut s = store();
        let mut a = trash_action(t(0), 3600);
        a.status = st;
        assert!(s.insert_action(&a).is_err(), "{st:?} accepted");
    }
}

// ============================================================== coverage that passes today

/// Even with a row smuggled in as `approved` (see the bug above) there is no execution
/// without an approval record, and no way to create one for a non-awaiting action.
#[test]
fn smuggled_approved_status_cannot_execute() {
    let mut s = store();
    let mut a = trash_action(t(0), 3600);
    a.status = ActionStatus::Approved;
    if s.insert_action(&a).is_ok() {
        assert!(s.begin_execution(&a.id, t(1)).is_err());
        assert!(
            s.approve_action(
                &a.id,
                &a.content_hash,
                Interface::Tui,
                t(1),
                SignedDuration::from_secs(60)
            )
            .is_err()
        );
        assert!(s.begin_execution(&a.id, t(2)).is_err());
        assert_eq!(ok(s.count_actions(ActionStatus::Executing)), 0);
    }
}

#[test]
fn no_execution_without_approval_in_any_pre_approval_state() {
    let mut s = store();
    let a = trash_action(t(0), 3600);
    ok(s.insert_action(&a));
    assert!(s.begin_execution(&a.id, t(1)).is_err());
    // finish_execution cannot be used to jump the state machine either.
    for to in [
        ActionStatus::Succeeded,
        ActionStatus::Executing,
        ActionStatus::Approved,
    ] {
        assert!(s.finish_execution(&a.id, to, None, None, t(1)).is_err());
    }
    // Wrong / stale / truncated displayed hash.
    for h in ["", a.short_hash(), &a.content_hash.to_uppercase()] {
        assert!(
            s.approve_action(
                &a.id,
                h,
                Interface::Tui,
                t(1),
                SignedDuration::from_secs(60)
            )
            .is_err()
        );
    }
    assert_eq!(
        ok(s.get_action(&a.id)).map(|x| x.status),
        Some(ActionStatus::AwaitingApproval)
    );
}

#[test]
fn every_terminal_or_executed_state_blocks_reexecution() {
    for end in [
        ActionStatus::Succeeded,
        ActionStatus::Failed,
        ActionStatus::UnknownOutcome,
    ] {
        let mut s = store();
        let a = trash_action(t(0), 3600);
        ok(s.insert_action(&a));
        ok(s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Tui,
            t(1),
            SignedDuration::from_secs(300),
        ));
        let running = ok(s.begin_execution(&a.id, t(2)));
        assert_eq!(running.status, ActionStatus::Executing);
        assert!(s.begin_execution(&a.id, t(2)).is_err(), "while executing");
        ok(s.finish_execution(&a.id, end, Some("klaar"), None, t(3)));
        assert!(s.begin_execution(&a.id, t(4)).is_err(), "{end:?}");
        // No second approval, no cancel-and-revive, no illegal finish transitions.
        assert!(
            s.approve_action(
                &a.id,
                &a.content_hash,
                Interface::Tui,
                t(4),
                SignedDuration::from_secs(300)
            )
            .is_err()
        );
        assert!(s.cancel_action(&a.id, t(4)).is_err());
        for to in [ActionStatus::Executing, ActionStatus::Approved] {
            assert!(s.finish_execution(&a.id, to, None, None, t(5)).is_err());
        }
        assert!(s.begin_execution(&a.id, t(6)).is_err());
    }
}

#[test]
fn cancelled_rejected_and_expired_approvals_are_dead() {
    // Approved, then cancelled.
    let mut s = store();
    let a = trash_action(t(0), 3600);
    ok(s.insert_action(&a));
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::CliInteractive,
        t(1),
        SignedDuration::from_secs(300),
    ));
    ok(s.cancel_action(&a.id, t(2)));
    assert!(s.begin_execution(&a.id, t(3)).is_err());

    // Rejected.
    let b = trash_action(t(0), 3600);
    ok(s.insert_action(&b));
    ok(s.reject_action(&b.id, Interface::Tui, t(1)));
    assert!(
        s.approve_action(
            &b.id,
            &b.content_hash,
            Interface::Tui,
            t(2),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
    assert!(s.begin_execution(&b.id, t(3)).is_err());

    // Approved, approval window (ms-stored) elapsed exactly: refused at the boundary.
    let c = trash_action(t(0), 3600);
    ok(s.insert_action(&c));
    let rec = ok(s.approve_action(
        &c.id,
        &c.content_hash,
        Interface::Tui,
        t(10),
        SignedDuration::from_secs(300),
    ));
    assert_eq!(rec.valid_until, t(310));
    assert!(s.begin_execution(&c.id, t(310)).is_err());
    // ... and after the sweeper ran it is terminal.
    assert_eq!(ok(s.expire_due(t(3600))), vec![c.id]);
    assert!(s.begin_execution(&c.id, t(20)).is_err(), "clock rollback");
    assert_eq!(
        ok(s.get_action(&c.id)).map(|x| x.status),
        Some(ActionStatus::Expired)
    );
}

/// Sub-millisecond timestamps: the stored (millisecond) window is never longer than the
/// real one, and the action still verifies after the storage round trip.
#[test]
fn sub_millisecond_timestamps_do_not_extend_windows() {
    let mut s = store();
    let created = Timestamp::new(1_800_000_000, 999_999).unwrap_or_else(|e| panic!("{e}"));
    let a = ok(PendingAction::new(
        acct("prot"),
        ActionPayload::MarkRead {
            messages: vec![ok(MessageKey::gmail(acct("prot"), "18c2f0a9b"))],
        },
        Interface::Mcp,
        None,
        created,
        SignedDuration::from_nanos(2_000_000_001),
    ));
    ok(s.insert_action(&a));
    let loaded = ok(s.get_action(&a.id)).unwrap_or_else(|| panic!("missing"));
    assert_eq!(loaded, a);
    assert!(loaded.integrity_ok());
    let rec = ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        created,
        SignedDuration::from_hours(1),
    ));
    assert_eq!(rec.valid_until, a.expires_at);
    assert!(s.begin_execution(&a.id, a.expires_at).is_err());
}

/// Audit detail is redacted before it is hashed and stored; the chain verifies.
#[test]
fn audit_detail_is_redacted_and_bounded() {
    let mut s = store();
    let mut e = ev("provider.error");
    e.detail = Some(format!(
        "{} Authorization: Bearer ya29.a0AfH6SMBsyntheticsyntheticsynthetic",
        "x".repeat(990)
    ));
    ok(s.append_audit(e, t(0)));
    let entries = ok(s.list_audit(10, None));
    let d = entries[0].event.detail.clone().unwrap_or_default();
    assert!(!d.contains("ya29"), "{d}");
    assert!(d.chars().count() <= 1000);
    assert!(ok(s.verify_audit()).ok);
}
