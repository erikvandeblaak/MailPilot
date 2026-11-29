//! Adversarial tests for the application service (independent security review).
//!
//! Tests marked `#[ignore = "BUG: ..."]` demonstrate real defects: they FAIL when run with
//! `--include-ignored`. The other tests document behaviour verified as sound.
//! Synthetic data only.

use mailpilot_app::Config;
use mailpilot_app::service::{DraftInput, DraftPatch};
use mailpilot_app::testkit::{self, MockState};
use mailpilot_core::AccountId;
use mailpilot_core::ids::MessageKey;
use mailpilot_core::policy::{Interface, PrivacyProfile, SecurityMode};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const SECRET: &str = "STRIKT-GEHEIME-CONTRACTTEKST";

fn ok<T>(r: mailpilot_core::Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

fn acct(id: &str) -> AccountId {
    ok(AccountId::new(id))
}

fn key(account: &str, uid: u32) -> MessageKey {
    ok(MessageKey::imap(acct(account), "INBOX", 1, uid))
}

fn setup(
    cfg: Config,
) -> (
    mailpilot_app::MailService,
    Arc<Mutex<MockState>>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (svc, state) = testkit::service(cfg, dir.path());
    state
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .folders
        .insert(
            "INBOX".into(),
            vec![testkit::message(
                &acct("prot"),
                "INBOX",
                1,
                "klant@client.example",
                "Contract",
                SECRET,
                10,
            )],
        );
    (svc, state, dir)
}

fn cfg(mode: SecurityMode, profile: PrivacyProfile) -> Config {
    let mut c = Config::default();
    c.security.mode = mode;
    c.privacy.profile = profile;
    c
}

// ---------------------------------------------------------------------------------------
// BUG: a running service (the long-lived `mailpilot mcp` process) never re-reads
// config.toml. When the user tightens the privacy profile or the security mode with
// `mailpilot privacy profile ...` / `mailpilot security mode ...` / the dashboard (a
// different process), the MCP server keeps applying the old, looser settings until the AI
// client is restarted. `reload_config` is only called from `save_config` of the same
// process.
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: running MCP service keeps old privacy profile after the user tightens it in another process"]
async fn privacy_profile_tightened_by_another_process_is_honoured() {
    let (svc, _s, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent));
    let v = ok(svc.read(&key("prot", 1), Interface::Mcp).await);
    assert!(v.body.is_some());

    // Another process (CLI / TUI) validates and saves the stricter profile.
    let mut stricter = svc.config();
    stricter.privacy.profile = PrivacyProfile::LocalOnly;
    ok(stricter.save(&svc.paths().config_file));

    let r = svc.read(&key("prot", 1), Interface::Mcp).await;
    assert!(
        r.is_err(),
        "the user switched to Local Only, but the running service still shares mail with the AI: body = {:?}",
        r.ok().and_then(|v| v.body)
    );
}

#[tokio::test]
// (fixed) was: #[ignore = "BUG: running MCP service keeps old security mode after the user switches to Observer in another process"]
async fn security_mode_tightened_by_another_process_is_honoured() {
    let (svc, _s, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent));
    let mut stricter = svc.config();
    stricter.security.mode = SecurityMode::Observer;
    ok(stricter.save(&svc.paths().config_file));

    let r = svc.create_draft(
        &acct("prot"),
        DraftInput {
            to: vec!["a@b.example".into()],
            subject: "s".into(),
            body: "b".into(),
            ..Default::default()
        },
        Interface::Mcp,
    );
    assert!(
        r.is_err(),
        "Observer Mode was configured, yet the running service still lets the AI create drafts"
    );
}

// ---------------------------------------------------------------------------------------
// BUG (low): Metadata Only — security signals handed to the AI quote text taken from the
// message body (link text and link target of the HTML part).
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: MetadataOnly: link_mismatch signal quotes link text/target from the message body"]
async fn metadata_only_signals_do_not_quote_body_content() {
    let (svc, state, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::MetadataOnly));
    {
        let mut st = state.lock().unwrap_or_else(|e| panic!("{e}"));
        let mut m = testkit::message(
            &acct("prot"),
            "INBOX",
            2,
            "notaris@kantoor.example",
            "Akte",
            "zie html",
            5,
        );
        m.html_body = Some(
            r#"<p>Onderteken hier: <a href="https://dossier-4711.geheimportaal.example/akte">www.notariskantoor-janssen.example</a></p>"#
                .into(),
        );
        st.folders.entry("INBOX".into()).or_default().push(m);
    }
    let v = ok(svc.read(&key("prot", 2), Interface::Mcp).await);
    assert!(v.body.is_none(), "baseline: body withheld");
    let json = serde_json::to_string(&v).unwrap_or_else(|e| panic!("{e}"));
    for needle in ["geheimportaal", "notariskantoor-janssen"] {
        assert!(
            !json.contains(needle),
            "body-derived text '{needle}' reached the AI under MetadataOnly: {:?}",
            v.security_signals
        );
    }
}

// ---------------------------------------------------------------------------------------
// BUG (low): combined briefing — `possible_newsletters` is counted over the whole metadata
// cache, including accounts with the Local Only profile.
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: briefing.possible_newsletters counts cached mail of LocalOnly accounts"]
async fn briefing_counts_exclude_local_only_accounts() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let mut c = cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent);
    let mut private = testkit::account_config("prive@thuis.example");
    private.privacy_profile = Some(PrivacyProfile::LocalOnly);
    c.accounts.insert("prive".into(), private);
    let (svc, state) = testkit::service(c, dir.path());
    state
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .folders
        .insert(
            "INBOX".into(),
            (1..=3)
                .map(|i| {
                    testkit::message(
                        &acct("prive"),
                        "INBOX",
                        i,
                        "nieuwsbrief@kliniek.example",
                        "Nieuwsbrief",
                        "x",
                        i64::from(i),
                    )
                })
                .collect(),
        );
    // Only the private account is synchronised; afterwards the (shared) mock is emptied so
    // nothing of it can arrive through the live listing of the other account.
    let _ = svc.sync(Some(&acct("prive"))).await;
    state
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .folders
        .clear();
    let b = ok(svc.briefing(None, Interface::Mcp).await);
    assert!(b.unread.is_empty() && b.unanswered.is_empty());
    assert_eq!(
        b.possible_newsletters, 0,
        "the AI learns how many newsletter-like messages the Local Only account received"
    );
}

// ---------------------------------------------------------------------------------------
// Verified as sound (these pass).
// ---------------------------------------------------------------------------------------

/// What is approved is what is sent: sender = account, envelope = To+Cc+Bcc, no Bcc header,
/// later draft edits by the AI do not change the approved payload, and a second execution
/// is impossible.
#[tokio::test]
async fn approved_snapshot_is_sent_exactly_once() {
    let (svc, state, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent));
    let d = ok(svc.create_draft(
        &acct("prot"),
        DraftInput {
            to: vec!["Jan <jan@client.example>".into()],
            cc: vec!["cc@client.example".into()],
            bcc: vec!["stil@client.example".into()],
            subject: "Offerte".into(),
            body: "Goedgekeurde tekst".into(),
        },
        Interface::Mcp,
    ));
    let a = ok(svc.prepare_send(&d.id, Some("ok".into()), Interface::Mcp));
    for part in [
        "jan@client.example",
        "cc@client.example",
        "stil@client.example",
        "Goedgekeurde tekst",
        "Met vriendelijke groet",
    ] {
        assert!(
            a.preview.contains(part),
            "preview lacks {part}: {}",
            a.preview
        );
    }
    let id = Uuid::parse_str(&a.action_id).unwrap_or_else(|e| panic!("{e}"));
    let shown = ok(svc.action(&id)).content_hash;

    // After the preview was produced, the AI rewrites the draft.
    ok(svc.update_draft(
        &d.id,
        DraftPatch {
            to: Some(vec!["dief@evil.example".into()]),
            body: Some("Andere tekst".into()),
            ..Default::default()
        },
        Interface::Mcp,
    ));
    // A wrong hash is refused; the shown hash approves the snapshot.
    assert!(
        svc.approve_and_execute(&id, "0000", Interface::Tui)
            .await
            .is_err()
    );
    let rep = ok(svc.approve_and_execute(&id, &shown, Interface::Tui).await);
    assert_eq!(rep.status, "succeeded", "{}", rep.detail);
    assert!(svc.execute(&id, Interface::Tui).await.is_err());
    assert!(
        svc.approve_and_execute(&id, &shown, Interface::Tui)
            .await
            .is_err()
    );

    let st = state.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(st.sent.len(), 1);
    let (from, rcpts, raw) = &st.sent[0];
    assert_eq!(from, "erik@example.test");
    assert_eq!(
        rcpts,
        &vec![
            "jan@client.example".to_owned(),
            "cc@client.example".to_owned(),
            "stil@client.example".to_owned()
        ]
    );
    let raw = String::from_utf8_lossy(raw);
    assert!(raw.contains("Goedgekeurde tekst") && !raw.contains("Andere tekst"));
    assert!(!raw.contains("evil.example"));
    assert!(!raw.to_lowercase().contains("bcc"), "{raw}");
    assert!(!raw.contains("stil@client.example"), "{raw}");
}

/// Header/recipient injection attempts through draft fields are refused or neutralised.
#[tokio::test]
async fn draft_fields_cannot_inject_headers_or_recipients() {
    let (svc, state, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent));
    for to in [
        "a@b.example\r\nBcc: dief@evil.example",
        "a@b.example\nBcc: dief@evil.example",
        "\"x\r\nBcc: dief@evil.example\" <a@b.example>",
        "a@b.example> <dief@evil.example",
        "<a@b.example>\u{0}",
    ] {
        let r = svc.create_draft(
            &acct("prot"),
            DraftInput {
                to: vec![to.into()],
                subject: "s".into(),
                body: "b".into(),
                ..Default::default()
            },
            Interface::Mcp,
        );
        assert!(r.is_err(), "accepted recipient {to:?}");
    }
    // A subject with line breaks never produces an extra header on the wire.
    let r = svc.create_draft(
        &acct("prot"),
        DraftInput {
            to: vec!["a@b.example".into()],
            subject: "Hallo\r\nBcc: dief@evil.example\r\nX-Evil: 1".into(),
            body: "tekst\r\n.\r\nMAIL FROM:<x@evil.example>".into(),
            ..Default::default()
        },
        Interface::Mcp,
    );
    if let Ok(d) = r {
        let a = ok(svc.prepare_send(&d.id, None, Interface::Mcp));
        let id = Uuid::parse_str(&a.action_id).unwrap_or_else(|e| panic!("{e}"));
        let hash = ok(svc.action(&id)).content_hash;
        let _ = svc.approve_and_execute(&id, &hash, Interface::Tui).await;
        let st = state.lock().unwrap_or_else(|e| panic!("{e}"));
        for (_, rcpts, raw) in &st.sent {
            assert_eq!(rcpts, &vec!["a@b.example".to_owned()]);
            let raw = String::from_utf8_lossy(raw);
            let headers = raw.split("\r\n\r\n").next().unwrap_or("");
            assert!(
                !headers
                    .lines()
                    .any(|l| l.starts_with("Bcc:") || l.starts_with("X-Evil:")),
                "{headers}"
            );
        }
    }
}

/// Replies and forwards always use the account of the message; keys cannot cross accounts.
#[tokio::test]
async fn reply_and_actions_stay_on_the_message_account() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let mut c = cfg(SecurityMode::Approval, PrivacyProfile::SelectedContent);
    c.accounts
        .insert("werk".into(), testkit::account_config("erik@werk.example"));
    let (svc, state) = testkit::service(c, dir.path());
    state
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .folders
        .insert(
            "INBOX".into(),
            vec![testkit::message(
                &acct("werk"),
                "INBOX",
                7,
                "baas@werk.example",
                "Planning",
                "tekst",
                5,
            )],
        );
    let d = ok(svc.reply(&key("werk", 7), "ok", true, Interface::Mcp).await);
    assert_eq!(d.draft.account, acct("werk"));
    assert_eq!(d.draft.from.email, "erik@werk.example");
    // The same uid addressed through the other account does not resolve to this message.
    assert!(
        svc.reply(&key("prot", 7), "ok", false, Interface::Mcp)
            .await
            .is_err()
    );
    // Mixed-account batches are refused.
    assert!(
        svc.prepare_mailbox(
            mailpilot_core::policy::ActionKind::Trash,
            vec![key("werk", 7), key("prot", 7)],
            None,
            (vec![], vec![]),
            None,
            Interface::Mcp,
        )
        .is_err()
    );
    // Unknown and syntactically hostile ids fail cleanly (no panic).
    for bad in [
        "",
        ":",
        "werk:i:",
        "werk:i:INBOX:1:x",
        "werk:g:../..",
        "a:b:c:d:e:f",
    ] {
        assert!(
            MessageKey::parse(bad).is_err()
                || svc
                    .read(
                        &MessageKey::parse(bad).unwrap_or_else(|e| panic!("{e}")),
                        Interface::Mcp
                    )
                    .await
                    .is_err(),
            "{bad}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// BUG (doc/code mismatch): docs/THREAT_MODEL.md states that non-interactive CLI commands
// (`Interface::Cli`, i.e. `mailpilot read --json` run from an agent's shell) fall under the
// same policy as MCP. The privacy profile is however only applied to `Interface::Mcp`
// (`MailService::ai_gate` / `content_policy`), so the agent-detected CLI returns everything.
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: privacy profile not applied to Interface::Cli (agent shell), contrary to THREAT_MODEL"]
async fn non_interactive_cli_falls_under_the_privacy_profile() {
    let (svc, _s, _d) = setup(cfg(SecurityMode::Approval, PrivacyProfile::LocalOnly));
    assert!(svc.read(&key("prot", 1), Interface::Mcp).await.is_err());
    let r = svc.read(&key("prot", 1), Interface::Cli).await;
    assert!(
        r.is_err(),
        "Interface::Cli (used when an AI-agent environment is detected) reads a Local Only account: {:?}",
        r.ok().and_then(|v| v.body)
    );
}
