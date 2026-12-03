use super::*;
use jiff::SignedDuration;
use mailpilot_core::approval::ActionPayload;
use mailpilot_core::ids::MessageKey;
use mailpilot_core::model::{DraftOrigin, MailAddress};
use mailpilot_core::policy::SecurityMode;

fn acct(s: &str) -> AccountId {
    AccountId::new(s).unwrap_or_else(|e| panic!("{e}"))
}

fn t(secs: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + secs).unwrap_or_else(|e| panic!("{e}"))
}

fn ok<T>(r: Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

fn draft(account: &str) -> DraftMessage {
    DraftMessage {
        account: acct(account),
        from: ok(MailAddress::outgoing("erik@example.com", Some("Erik"))),
        to: vec![ok(MailAddress::outgoing("klant@example.org", None))],
        cc: vec![],
        bcc: vec![],
        subject: "Offerte".into(),
        body_text: "Beste klant,\n\nHierbij de offerte.".into(),
        origin: DraftOrigin::New,
        in_reply_to: None,
        references: vec![],
        attachments: vec![],
    }
}

fn send_action(store: &mut Store) -> PendingAction {
    let a = ok(PendingAction::new(
        acct("prot"),
        ActionPayload::Send {
            draft: draft("prot"),
            draft_id: "d1".into(),
            attachment_sha256: vec![],
        },
        Interface::Mcp,
        None,
        t(0),
        SignedDuration::from_secs(3600),
    ));
    ok(store.insert_action(&a));
    a
}

fn file_store(dir: &tempfile::TempDir) -> Store {
    ok(Store::open(&dir.path().join("mailpilot.db")))
}

#[test]
fn migrations_apply_and_are_idempotent() {
    let dir = ok(tempfile::tempdir().map_err(|e| MailPilotError::internal(e.to_string())));
    let s = file_store(&dir);
    assert_eq!(ok(s.schema_version()), SCHEMA_VERSION);
    assert_eq!(ok(s.quick_check()), "ok");
    drop(s);
    let s = file_store(&dir);
    assert_eq!(ok(s.schema_version()), SCHEMA_VERSION);
}

#[test]
fn draft_crud_and_account_lock() {
    let mut s = ok(Store::open_in_memory());
    let d = ok(s.save_draft(None, &draft("prot"), t(0)));
    let mut changed = d.draft.clone();
    changed.subject = "Offerte v2".into();
    let d2 = ok(s.save_draft(Some(&d.id), &changed, t(10)));
    assert_eq!(d2.draft.subject, "Offerte v2");
    assert_eq!(d2.created_at, t(0));
    assert_eq!(d2.updated_at, t(10));

    // Moving a draft to another account is refused.
    let mut other = changed.clone();
    other.account = acct("gmail");
    assert!(s.save_draft(Some(&d.id), &other, t(20)).is_err());

    assert_eq!(ok(s.list_drafts(Some(&acct("prot")), 10)).len(), 1);
    assert_eq!(ok(s.list_drafts(Some(&acct("gmail")), 10)).len(), 0);
    assert!(ok(s.delete_draft(&d.id)));
    assert!(ok(s.get_draft(&d.id)).is_none());
}

#[test]
fn invalid_draft_is_not_stored() {
    let mut s = ok(Store::open_in_memory());
    let mut d = draft("prot");
    d.subject = "x\r\nBcc: evil@example.net".into();
    assert!(s.save_draft(None, &d, t(0)).is_err());
}

#[test]
fn full_approval_lifecycle() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    let loaded = ok(s.get_action(&a.id)).unwrap_or_else(|| panic!("missing"));
    assert_eq!(loaded.status, ActionStatus::AwaitingApproval);

    // Cannot execute before approval.
    assert!(s.begin_execution(&a.id, t(1)).is_err());

    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(2),
        SignedDuration::from_secs(300),
    ));
    let exec = ok(s.begin_execution(&a.id, t(3)));
    assert_eq!(exec.status, ActionStatus::Executing);
    ok(s.finish_execution(&a.id, ActionStatus::Succeeded, Some("250 OK"), None, t(4)));
    let done = ok(s.get_action(&a.id)).unwrap_or_else(|| panic!("missing"));
    assert_eq!(done.status, ActionStatus::Succeeded);
}

#[test]
fn approval_is_single_use() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    ok(s.begin_execution(&a.id, t(2)));
    assert!(
        s.begin_execution(&a.id, t(3)).is_err(),
        "second execution must be refused"
    );
    // Even after a failure, no re-execution.
    ok(s.finish_execution(
        &a.id,
        ActionStatus::Failed,
        Some("550"),
        Some("provider_error"),
        t(4),
    ));
    assert!(s.begin_execution(&a.id, t(5)).is_err());
}

#[test]
fn double_approval_refused() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Tui,
            t(2),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
}

#[test]
fn mcp_interface_cannot_approve_or_reject() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Mcp,
            t(1),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Cli,
            t(1),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
    assert!(s.reject_action(&a.id, Interface::Mcp, t(1)).is_err());
    assert_eq!(
        ok(s.get_action(&a.id)).map(|a| a.status),
        Some(ActionStatus::AwaitingApproval)
    );
}

#[test]
fn tampered_row_is_blocked() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    // Attacker with DB access changes the recipient in the JSON copy.
    let json: String = ok(s
        .conn()
        .query_row(
            "SELECT action_json FROM pending_actions WHERE id = ?1",
            [a.id.to_string()],
            |r| r.get(0),
        )
        .map_err(db_err));
    let evil = json.replace("klant@example.org", "attacker@evil.example");
    assert_ne!(json, evil);
    ok(s.conn()
        .execute(
            "UPDATE pending_actions SET action_json = ?2 WHERE id = ?1",
            params![a.id.to_string(), evil],
        )
        .map_err(db_err));
    // Approval of the originally displayed hash fails (integrity check)...
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Tui,
            t(1),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
}

#[test]
fn tamper_after_approval_blocks_execution() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));

    // Attacker rewrites the action *and* recomputes both hash columns consistently.
    let mut evil = a.clone();
    if let ActionPayload::Send { draft, .. } = &mut evil.payload {
        draft.to = vec![ok(MailAddress::outgoing("attacker@evil.example", None))];
    }
    evil.content_hash = ok(evil.compute_hash());
    let json =
        ok(serde_json::to_string(&evil).map_err(|e| MailPilotError::internal(e.to_string())));
    ok(s.conn()
        .execute(
            "UPDATE pending_actions SET action_json = ?2, content_hash = ?3 WHERE id = ?1",
            params![a.id.to_string(), json, evil.content_hash],
        )
        .map_err(db_err));
    let r = s.begin_execution(&a.id, t(2));
    assert!(r.is_err(), "approval is bound to the displayed hash");
}

#[test]
fn forged_approval_row_with_unknown_interface_is_refused() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.conn()
        .execute(
            "UPDATE pending_actions SET status = 'approved' WHERE id = ?1",
            [a.id.to_string()],
        )
        .map_err(db_err));
    ok(s.conn()
        .execute(
            "INSERT INTO approvals(action_id, approved_hash, approved_at, valid_until, interface, approval_nonce)
             VALUES (?1, ?2, 0, 9999999999999, 'mcp', 'n1')",
            params![a.id.to_string(), a.content_hash],
        )
        .map_err(db_err));
    assert!(s.begin_execution(&a.id, t(1)).is_err());
}

#[test]
fn expiry() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    let b = send_action(&mut s);
    ok(s.approve_action(
        &b.id,
        &b.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    let expired = ok(s.expire_due(t(3601)));
    assert_eq!(expired.len(), 2);
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Tui,
            t(3602),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );
    assert!(s.begin_execution(&b.id, t(3602)).is_err());
}

#[test]
fn approval_window_expires_before_execution() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    assert!(s.begin_execution(&a.id, t(302)).is_err());
}

#[test]
fn cancel_rules() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.cancel_action(&a.id, t(1)));
    assert!(
        s.approve_action(
            &a.id,
            &a.content_hash,
            Interface::Tui,
            t(2),
            SignedDuration::from_secs(300)
        )
        .is_err()
    );

    let b = send_action(&mut s);
    ok(s.approve_action(
        &b.id,
        &b.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    ok(s.begin_execution(&b.id, t(2)));
    assert!(
        s.cancel_action(&b.id, t(3)).is_err(),
        "executing actions cannot be cancelled"
    );
}

#[test]
fn unknown_outcome_is_never_reexecuted() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    ok(s.begin_execution(&a.id, t(2)));
    ok(s.finish_execution(
        &a.id,
        ActionStatus::UnknownOutcome,
        Some("verbinding verbroken na DATA"),
        Some("uncertain_outcome"),
        t(3),
    ));
    assert!(s.begin_execution(&a.id, t(4)).is_err());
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
    // Reconciliation may resolve it.
    ok(s.finish_execution(
        &a.id,
        ActionStatus::Succeeded,
        Some("gevonden in Verzonden"),
        None,
        t(5),
    ));
}

#[test]
fn concurrent_processes_execute_once() {
    let dir = ok(tempfile::tempdir().map_err(|e| MailPilotError::internal(e.to_string())));
    let path = dir.path().join("mailpilot.db");
    let mut s = ok(Store::open(&path));
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    drop(s);

    let id = a.id;
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut s = Store::open(&path).unwrap_or_else(|e| panic!("{e}"));
                s.begin_execution(&id, t(2)).is_ok()
            })
        })
        .collect();
    let wins = handles
        .into_iter()
        .map(|h| h.join().unwrap_or(false))
        .filter(|w| *w)
        .count();
    assert_eq!(wins, 1, "exactly one process may start execution");
}

#[test]
fn audit_chain_verifies_and_detects_tampering() {
    let mut s = ok(Store::open_in_memory());
    for i in 0..5 {
        ok(s.append_audit(
            AuditEvent {
                event: "action.prepared".into(),
                action_id: Some(format!("a{i}")),
                account_id: Some("prot".into()),
                interface: Interface::Mcp,
                mode: SecurityMode::Approval,
                outcome: AuditOutcome::Pending,
                error_code: None,
                correlation_id: None,
                detail: Some(format!("detail {i} password=geheim123")),
            },
            t(i),
        ));
    }
    let r = ok(s.verify_audit());
    assert!(r.ok);
    assert_eq!(r.entries, 5);

    let entries = ok(s.list_audit(10, None));
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].id, 5, "newest first");
    assert!(
        entries.iter().all(|e| !e
            .event
            .detail
            .as_deref()
            .unwrap_or("")
            .contains("geheim123")),
        "secrets redacted"
    );

    ok(s.conn()
        .execute(
            "UPDATE audit SET record_json = replace(record_json, 'a2', 'aX') WHERE id = 3",
            [],
        )
        .map_err(db_err));
    let r = ok(s.verify_audit());
    assert!(!r.ok);
    assert_eq!(r.first_bad_id, Some(3));
}

#[test]
fn audit_silent_deletion_detected_but_retention_bridged() {
    let mut s = ok(Store::open_in_memory());
    let ev = |n: &str| AuditEvent {
        event: n.into(),
        action_id: None,
        account_id: None,
        interface: Interface::Cli,
        mode: SecurityMode::Draft,
        outcome: AuditOutcome::Ok,
        error_code: None,
        correlation_id: None,
        detail: None,
    };
    for i in 0..4 {
        ok(s.append_audit(ev("e"), t(i)));
    }
    for i in 0..3 {
        ok(s.append_audit(ev("new"), t(100 * 86_400 + i)));
    }
    // Retention of everything older than 30 days, measured at day 100.
    let removed = ok(s.apply_audit_retention(30, t(100 * 86_400 + 10)));
    assert_eq!(removed, 4);
    let r = ok(s.verify_audit());
    assert!(r.ok, "{r:?}");
    assert_eq!(r.recorded_breaks, 1);

    // A silent deletion in the middle is detected.
    ok(s.append_audit(ev("x"), t(100 * 86_400 + 20)));
    ok(s.conn()
        .execute("DELETE FROM audit WHERE id = 6", [])
        .map_err(db_err));
    assert!(!ok(s.verify_audit()).ok);
}

#[test]
fn metadata_cache_and_followups() {
    let mut s = ok(Store::open_in_memory());
    let prot = acct("prot");
    let key = |uid| ok(MessageKey::imap(prot.clone(), "Sent", 1, uid));
    let summary = |k: MessageKey, mid: &str, date: Timestamp| MessageSummary {
        key: k,
        thread: None,
        from: Some(ok(MailAddress::outgoing("erik@example.com", None))),
        to: vec![ok(MailAddress::outgoing("klant@example.org", None))],
        subject: "Offerte".into(),
        date: Some(date),
        unread: false,
        flagged: false,
        has_attachments: false,
        folder: Some("Sent".into()),
        labels: vec![],
        snippet: None,
        message_id: Some(mid.into()),
        in_reply_to: None,
        size: None,
    };
    let now = t(30 * 86_400);
    ok(s.upsert_messages(
        &[
            summary(key(1), "<a@example.com>", t(0)),
            summary(key(2), "<b@example.com>", t(86_400)),
        ],
        true,
        now,
    ));
    // A reply to <b@...> arrives.
    let reply_key = ok(MessageKey::imap(prot.clone(), "INBOX", 1, 7));
    let mut reply = summary(reply_key.clone(), "<c@example.org>", t(2 * 86_400));
    reply.folder = Some("INBOX".into());
    reply.in_reply_to = Some("<b@example.com>".into());
    ok(s.upsert_messages(&[reply], false, now));

    let open = ok(s.sent_without_reply(
        Some(&prot),
        SignedDuration::from_hours(72),
        SignedDuration::from_hours(24 * 60),
        now,
        50,
    ));
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].message_key, key(1).to_string());

    let counts = ok(s.message_counts());
    assert_eq!(counts, vec![("prot".to_owned(), 1, 0)]);
    assert!(!ok(s.daily_counts(None, 60, now)).is_empty());
}

#[test]
fn reset_message_cache_keeps_drafts_and_actions() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.save_draft(None, &draft("prot"), t(0)));
    ok(s.set_sync_cursor(&acct("prot"), "INBOX", "c1", t(0)));
    ok(s.set_sync_cursor(&acct("ander"), "INBOX", "c2", t(0)));
    ok(s.reset_message_cache(&acct("prot")));
    assert_eq!(ok(s.sync_cursor(&acct("prot"), "INBOX")), None);
    assert_eq!(
        ok(s.sync_cursor(&acct("ander"), "INBOX")).as_deref(),
        Some("c2"),
        "other accounts untouched"
    );
    assert_eq!(
        ok(s.get_action(&a.id)).map(|a| a.status),
        Some(ActionStatus::AwaitingApproval)
    );
    assert_eq!(ok(s.list_drafts(None, 10)).len(), 1);
}

#[test]
fn forget_account_cancels_pending() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.save_draft(None, &draft("prot"), t(0)));
    ok(s.forget_account(&acct("prot")));
    assert_eq!(
        ok(s.get_action(&a.id)).map(|a| a.status),
        Some(ActionStatus::Cancelled)
    );
    assert!(ok(s.list_drafts(None, 10)).is_empty());
}

#[test]
fn stale_executing_becomes_unknown_outcome() {
    let mut s = ok(Store::open_in_memory());
    let a = send_action(&mut s);
    ok(s.approve_action(
        &a.id,
        &a.content_hash,
        Interface::Tui,
        t(1),
        SignedDuration::from_secs(300),
    ));
    ok(s.begin_execution(&a.id, t(2)));
    assert!(ok(s.recover_stale_executing(SignedDuration::from_secs(600), t(100))).is_empty());
    let r = ok(s.recover_stale_executing(SignedDuration::from_secs(600), t(700)));
    assert_eq!(r, vec![a.id]);
    assert_eq!(
        ok(s.get_action(&a.id)).map(|a| a.status),
        Some(ActionStatus::UnknownOutcome)
    );
    assert!(s.begin_execution(&a.id, t(701)).is_err());
}

#[test]
fn retention_never_deletes_newer_entries_after_clock_jump() {
    let mut s = ok(Store::open_in_memory());
    let ev = || AuditEvent {
        event: "e".into(),
        action_id: None,
        account_id: None,
        interface: Interface::Cli,
        mode: SecurityMode::Draft,
        outcome: AuditOutcome::Ok,
        error_code: None,
        correlation_id: None,
        detail: None,
    };
    ok(s.append_audit(ev(), t(0)));
    ok(s.append_audit(ev(), t(100 * 86_400)));
    // Clock went backwards for the third entry.
    ok(s.append_audit(ev(), t(1)));
    assert_eq!(ok(s.apply_audit_retention(30, t(100 * 86_400))), 1);
    assert_eq!(ok(s.list_audit(10, None)).len(), 2);
    assert!(ok(s.verify_audit()).ok);
}

#[test]
fn sync_cursor_roundtrip() {
    let s = ok(Store::open_in_memory());
    let g = acct("gmail");
    assert_eq!(ok(s.sync_cursor(&g, "history")), None);
    ok(s.set_sync_cursor(&g, "history", "12345", t(0)));
    ok(s.set_sync_cursor(&g, "history", "12399", t(1)));
    assert_eq!(ok(s.sync_cursor(&g, "history")).as_deref(), Some("12399"));
}
