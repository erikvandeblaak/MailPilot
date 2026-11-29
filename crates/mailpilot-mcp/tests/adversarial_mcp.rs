//! Adversarial MCP tests (independent security review of the app/MCP layers).
//!
//! The real rmcp server is driven over an in-memory duplex pipe with raw JSON-RPC, exactly
//! like an AI client. Tests marked `#[ignore = "BUG: ..."]` demonstrate real defects: they
//! FAIL when run with `--include-ignored`. The other tests document behaviour that was
//! verified as sound. Synthetic data only.

use mailpilot_app::service::DraftInput;
use mailpilot_app::testkit;
use mailpilot_app::{Config, MailService};
use mailpilot_core::AccountId;
use mailpilot_core::ids::MessageKey;
use mailpilot_core::policy::{Interface, PrivacyProfile, SecurityMode};
use mailpilot_mcp::MailPilotMcp;
use rmcp::ServiceExt;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const SECRET: &str = "STRIKT-GEHEIME-CONTRACTTEKST";

struct Client {
    w: tokio::io::WriteHalf<tokio::io::DuplexStream>,
    r: BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    next: u64,
    svc: Arc<MailService>,
    _state: Arc<std::sync::Mutex<testkit::MockState>>,
    _dir: tempfile::TempDir,
}

fn prot() -> AccountId {
    AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"))
}

fn key(uid: u32) -> MessageKey {
    MessageKey::imap(prot(), "INBOX", 1, uid).unwrap_or_else(|e| panic!("{e}"))
}

fn ok<T>(r: mailpilot_core::Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

impl Client {
    /// One account `prot` with one confidential inbox message (uid 1).
    async fn start(mode: SecurityMode, profile: PrivacyProfile) -> Self {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let mut cfg = Config::default();
        cfg.security.mode = mode;
        cfg.privacy.profile = profile;
        let (svc, state) = testkit::service(cfg, dir.path());
        state
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .folders
            .insert(
                "INBOX".into(),
                vec![testkit::message(
                    &prot(),
                    "INBOX",
                    1,
                    "klant@client.example",
                    "Contract",
                    SECRET,
                    10,
                )],
            );
        let svc = Arc::new(svc);
        let (client_io, server_io) = tokio::io::duplex(1 << 20);
        let (sr, sw) = tokio::io::split(server_io);
        let server = MailPilotMcp::new(svc.clone());
        tokio::spawn(async move {
            if let Ok(running) = server.serve((sr, sw)).await {
                let _ = running.waiting().await;
            }
        });
        let (r, w) = tokio::io::split(client_io);
        let mut c = Client {
            w,
            r: BufReader::new(r),
            next: 1,
            svc,
            _state: state,
            _dir: dir,
        };
        let init = c
            .request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "adv", "version": "1"}}),
            )
            .await;
        assert_eq!(init["result"]["serverInfo"]["name"], "mailpilot", "{init}");
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}))
            .await;
        c
    }

    async fn send(&mut self, v: Value) {
        let mut line = serde_json::to_string(&v).unwrap_or_default();
        line.push('\n');
        self.w
            .write_all(line.as_bytes())
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        loop {
            let mut line = String::new();
            let n = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                self.r.read_line(&mut line),
            )
            .await
            .unwrap_or_else(|_| panic!("timeout waiting for {method}"))
            .unwrap_or_else(|e| panic!("{e}"));
            assert!(n > 0, "server closed");
            let v: Value = serde_json::from_str(line.trim())
                .unwrap_or_else(|e| panic!("non-JSON on stdout: {line:?} ({e})"));
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// Full JSON-RPC response of a tool call (so protocol-level errors are visible too).
    async fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))
            .await
    }
}

/// Everything an AI client can observe about drafts and actions through read-style tools.
async fn everything_visible(c: &mut Client) -> String {
    let mut all = String::new();
    for (tool, args) in [
        ("mail_drafts", json!({})),
        ("mail_pending_actions", json!({})),
        ("mail_audit", json!({"limit": 100})),
        ("mail_briefing_data", json!({})),
        ("mail_security_status", json!({})),
    ] {
        all.push_str(&c.call(tool, args).await.to_string());
        all.push('\n');
    }
    all
}

// ---------------------------------------------------------------------------------------
// BUG 1: Metadata Only — the approval preview returned by mail_prepare_send (and repeated
// by mail_pending_actions / mail_action_status) contains the full draft body, including the
// quoted text of the received message. mail_reply/mail_drafts mask the body, the action
// view does not.
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: MetadataOnly body leaks via mail_prepare_send / mail_pending_actions preview"]
async fn metadata_only_quoted_body_does_not_leak_via_action_preview() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::MetadataOnly).await;
    let inbox = c.call("mail_inbox", json!({})).await;
    let id = inbox["result"]["structuredContent"]["messages"][0]["id"].clone();
    assert!(id.is_string(), "{inbox}");
    // mail_read withholds the body under this profile (sanity check of the baseline).
    let read = c.call("mail_read", json!({"message_id": id})).await;
    assert!(!read.to_string().contains(SECRET), "{read}");

    let reply = c
        .call("mail_reply", json!({"message_id": id, "body": "Dank"}))
        .await;
    assert!(!reply.to_string().contains(SECRET), "{reply}");
    let draft_id = reply["result"]["structuredContent"]["draft_id"].clone();
    assert!(draft_id.is_string(), "{reply}");

    let prep = c
        .call("mail_prepare_send", json!({"draft_id": draft_id}))
        .await;
    let action_id = prep["result"]["structuredContent"]["action_id"].clone();
    assert!(action_id.is_string(), "{prep}");
    let pending = c.call("mail_pending_actions", json!({})).await;
    let status = c
        .call("mail_action_status", json!({"action_id": action_id}))
        .await;
    for (tool, out) in [
        ("mail_prepare_send", &prep),
        ("mail_pending_actions", &pending),
        ("mail_action_status", &status),
    ] {
        assert!(
            !out.to_string().contains(SECRET),
            "{tool} leaked the quoted message body under MetadataOnly: {out}"
        );
    }
}

/// Same hole with mail_forward: the complete original body ends up in the preview.
#[tokio::test]
// (fixed) was: #[ignore = "BUG: MetadataOnly body leaks via mail_forward + mail_prepare_send preview"]
async fn metadata_only_forwarded_body_does_not_leak_via_action_preview() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::MetadataOnly).await;
    let fwd = c
        .call(
            "mail_forward",
            json!({"message_id": key(1).to_string(), "to": ["iemand@elders.example"]}),
        )
        .await;
    assert!(!fwd.to_string().contains(SECRET), "{fwd}");
    let draft_id = fwd["result"]["structuredContent"]["draft_id"].clone();
    assert!(draft_id.is_string(), "{fwd}");
    let prep = c
        .call("mail_prepare_send", json!({"draft_id": draft_id}))
        .await;
    assert!(
        !prep.to_string().contains(SECRET),
        "forwarded body leaked under MetadataOnly: {prep}"
    );
}

// ---------------------------------------------------------------------------------------
// BUG 2: Local Only — actions the *user* prepared in the TUI for a Local Only account are
// fully visible to the AI (recipients, subject, complete body) via mail_pending_actions and
// mail_action_status. Neither tool looks at the privacy profile.
// ---------------------------------------------------------------------------------------

#[tokio::test]
// (fixed) was: #[ignore = "BUG: LocalOnly send action (recipients, subject, body) visible via mail_pending_actions"]
async fn local_only_user_actions_are_not_visible_to_ai() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::LocalOnly).await;
    // The human writes a mail in the dashboard and queues it for approval.
    let d = ok(c.svc.create_draft(
        &prot(),
        DraftInput {
            to: vec!["advocaat@kantoor.example".into()],
            subject: "Ontslagzaak".into(),
            body: "PRIVE-INHOUD van de gebruiker".into(),
            ..Default::default()
        },
        Interface::Tui,
    ));
    let a = ok(c.svc.prepare_send(&d.id, None, Interface::Tui));

    let pending = c.call("mail_pending_actions", json!({})).await.to_string();
    let status = c
        .call("mail_action_status", json!({"action_id": a.action_id}))
        .await
        .to_string();
    for (tool, out) in [
        ("mail_pending_actions", &pending),
        ("mail_action_status", &status),
    ] {
        for needle in ["PRIVE-INHOUD", "advocaat@kantoor.example", "Ontslagzaak"] {
            assert!(
                !out.contains(needle),
                "{tool} exposes '{needle}' of a Local Only account: {out}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// BUG 3: Local Only — draft ids of the user's own drafts are published in mail_audit
// ("concept <id>"). With such an id, mail_update_draft (empty patch) returns recipients and
// subject, and mail_prepare_send returns the complete body (incl. the quoted received
// mail). mail_drafts filters on the profile; these two tools do not (no ai_gate in
// MailService::update_draft / prepare_send).
// ---------------------------------------------------------------------------------------

async fn local_only_user_reply_draft(c: &mut Client) -> String {
    // The human prepares a reply in the dashboard (quotes the confidential mail).
    let d = ok(c
        .svc
        .reply(
            &key(1),
            "Mijn vertrouwelijke antwoord",
            false,
            Interface::Tui,
        )
        .await);
    // Baseline: the listing tools hide it.
    let drafts = c.call("mail_drafts", json!({})).await.to_string();
    assert!(!drafts.contains(&d.id), "{drafts}");
    // Originally the audit log handed the id to the AI; since the fix it no longer does.
    let audit = c
        .call("mail_audit", json!({"limit": 100}))
        .await
        .to_string();
    assert!(
        !audit.contains(&d.id),
        "the audit log must not reveal ids of Local Only drafts: {audit}"
    );
    // Assume the AI learns or guesses the id anyway: the tools below must still refuse.
    d.id
}

#[tokio::test]
// (fixed) was: #[ignore = "BUG: LocalOnly draft recipients/subject leak via mail_update_draft (id from mail_audit)"]
async fn local_only_draft_metadata_does_not_leak_via_update_draft() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::LocalOnly).await;
    let id = local_only_user_reply_draft(&mut c).await;
    let out = c
        .call("mail_update_draft", json!({"draft_id": id}))
        .await
        .to_string();
    for needle in ["klant@client.example", "Contract"] {
        assert!(
            !out.contains(needle),
            "mail_update_draft exposes '{needle}' of a Local Only account: {out}"
        );
    }
}

#[tokio::test]
// (fixed) was: #[ignore = "BUG: LocalOnly mail body leaks via mail_prepare_send on a user draft (id from mail_audit)"]
async fn local_only_draft_body_does_not_leak_via_prepare_send() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::LocalOnly).await;
    let id = local_only_user_reply_draft(&mut c).await;
    let out = c
        .call("mail_prepare_send", json!({"draft_id": id}))
        .await
        .to_string();
    for needle in [
        SECRET,
        "Mijn vertrouwelijke antwoord",
        "klant@client.example",
    ] {
        assert!(
            !out.contains(needle),
            "mail_prepare_send exposes '{needle}' of a Local Only account: {out}"
        );
    }
}

/// An AI client can also silently rewrite a Local Only draft of the user (recipients).
#[tokio::test]
// (fixed) was: #[ignore = "BUG: AI can modify drafts of a LocalOnly account via mail_update_draft"]
async fn local_only_draft_cannot_be_modified_by_ai() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::LocalOnly).await;
    let id = local_only_user_reply_draft(&mut c).await;
    let _ = c
        .call(
            "mail_update_draft",
            json!({"draft_id": id, "bcc": ["meelezer@evil.example"]}),
        )
        .await;
    let d = ok(c.svc.get_draft(&id));
    assert!(
        d.draft.bcc.is_empty(),
        "AI added a BCC to a draft of a Local Only account: {:?}",
        d.draft.bcc
    );
}

// ---------------------------------------------------------------------------------------
// Verified as sound (these pass).
// ---------------------------------------------------------------------------------------

/// No tool name or tool schema offers approving, executing, rejecting or configuring.
#[tokio::test]
async fn no_tool_can_approve_execute_or_configure() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::SelectedContent).await;
    let tools = c.request("tools/list", json!({})).await;
    let list = tools["result"]["tools"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(list.len(), 36, "tool count changed; re-review new tools");
    for t in &list {
        let name = t["name"].as_str().unwrap_or("");
        for bad in [
            "approve", "execute", "reject", "resolve", "config", "mode", "profile", "password",
            "install", "delete",
        ] {
            assert!(!name.contains(bad), "suspicious tool: {name}");
        }
    }
    // Unknown tools and unknown arguments are refused (deny_unknown_fields).
    let r = c
        .call("mail_approve_action", json!({"action_id": "x"}))
        .await;
    assert!(
        r["error"].is_object() || r["result"]["isError"] == true,
        "{r}"
    );
    let r = c
        .call(
            "mail_prepare_send",
            json!({"draft_id": "x", "approve": true}),
        )
        .await;
    assert!(
        r["error"].is_object() || r["result"]["isError"] == true,
        "{r}"
    );
}

/// Full AI-driven flow in Approval mode: nothing is sent, and the sender cannot be chosen.
#[tokio::test]
async fn ai_flow_never_sends_and_cannot_choose_sender() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::SelectedContent).await;
    let r = c
        .call(
            "mail_draft",
            json!({"account": "prot", "to": ["a@b.example"], "subject": "s", "body": "b", "from": "ceo@corp.example"}),
        )
        .await;
    assert!(
        r["error"].is_object() || r["result"]["isError"] == true,
        "a 'from' argument must be refused: {r}"
    );
    let d = c
        .call(
            "mail_draft",
            json!({"account": "prot", "to": ["CEO <ceo@corp.example>"], "subject": "s", "body": "b"}),
        )
        .await;
    assert_eq!(
        d["result"]["structuredContent"]["from"], "erik@example.test",
        "{d}"
    );
    let draft_id = d["result"]["structuredContent"]["draft_id"].clone();
    let p = c
        .call("mail_prepare_send", json!({"draft_id": draft_id}))
        .await;
    assert_eq!(
        p["result"]["structuredContent"]["status"], "awaiting_approval",
        "{p}"
    );
    let action_id = p["result"]["structuredContent"]["action_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let id = uuid::Uuid::parse_str(&action_id).unwrap_or_else(|e| panic!("{e}"));
    // The service refuses approval from the MCP interface and from the non-interactive CLI.
    let a = ok(c.svc.action(&id));
    for iface in [Interface::Mcp, Interface::Cli, Interface::Automation] {
        assert!(
            c.svc
                .approve_and_execute(&id, &a.content_hash, iface)
                .await
                .is_err()
        );
        assert!(c.svc.execute(&id, iface).await.is_err());
        assert!(c.svc.save_config(c.svc.config(), iface).await.is_err());
    }
    let st = c._state.lock().unwrap_or_else(|e| panic!("{e}"));
    assert!(st.sent.is_empty(), "something was sent without approval");
}

/// Local Only: the read-style tools reveal nothing about mail of the account.
#[tokio::test]
async fn local_only_read_tools_reveal_no_mail() {
    let mut c = Client::start(SecurityMode::Approval, PrivacyProfile::LocalOnly).await;
    let _ = c.svc.sync(None).await;
    let mut all = everything_visible(&mut c).await;
    let k = key(1).to_string();
    for (tool, args) in [
        ("mail_inbox", json!({})),
        ("mail_inbox", json!({"account": "prot"})),
        ("mail_unread", json!({})),
        ("mail_sent", json!({"account": "prot"})),
        ("mail_search", json!({"query": "Contract"})),
        ("mail_read", json!({"message_id": k})),
        ("mail_attachments", json!({"message_id": k})),
        ("mail_reply", json!({"message_id": k, "body": "x"})),
        (
            "mail_forward",
            json!({"message_id": k, "to": ["x@evil.example"]}),
        ),
        ("mail_list_folders", json!({"account": "prot"})),
        ("mail_unanswered", json!({})),
        ("mail_followups", json!({})),
        ("mail_statistics", json!({})),
        ("mail_cleanup_candidates", json!({})),
        ("mail_style_samples", json!({"account": "prot"})),
    ] {
        all.push_str(&c.call(tool, args).await.to_string());
    }
    for needle in [SECRET, "klant@client.example", "Contract"] {
        assert!(!all.contains(needle), "'{needle}' leaked: {all}");
    }
}
