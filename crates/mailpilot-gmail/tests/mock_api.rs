//! Gmail provider against a local mock of the Gmail REST API and the token endpoint.
//! Verifies request shapes, token refresh, retry policy (never for send), MIME handling and
//! scope restrictions. Synthetic data only; no network access.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mailpilot_core::ids::{AccountId, MessageKey};
use mailpilot_core::model::{
    DraftMessage, DraftOrigin, FolderRole, FolderSelector, MailAddress, MessageQuery,
};
use mailpilot_core::provider::{MailProvider, MailSender, SendOutcome};
use mailpilot_core::{ErrorKind, Result};
use mailpilot_gmail::{Access, GmailApi, GmailProvider, OAuthClient, RefreshTokenSource};
use secrecy::SecretString;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[derive(Default)]
struct Mock {
    /// (method, path_and_query, body)
    requests: Vec<(String, String, String)>,
    /// Scripted status codes for specific paths (consumed in order).
    script: Vec<(String, VecDeque<u16>)>,
    token_calls: usize,
}

const RAW: &str = "From: Jan <jan@client.example>\r\nTo: erik@example.test\r\nSubject: =?UTF-8?Q?Vraag_over_h=C3=A9sting?=\r\nMessage-ID: <g1@client.example>\r\nDate: Mon, 23 Nov 2026 09:42:00 +0100\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nKunt u de hosting verlengen?\r\n";

fn meta(id: &str, unread: bool) -> Value {
    let mut labels = vec!["INBOX"];
    if unread {
        labels.push("UNREAD");
    }
    json!({
        "id": id, "threadId": "t1", "labelIds": labels, "snippet": "Kunt u de hosting verlengen?",
        "sizeEstimate": 321, "internalDate": "1795423320000",
        "payload": {"mimeType": "text/plain", "headers": [
            {"name": "From", "value": "Jan <jan@client.example>"},
            {"name": "To", "value": "erik@example.test"},
            {"name": "Subject", "value": "=?UTF-8?Q?Vraag_over_h=C3=A9sting?="},
            {"name": "Message-ID", "value": "<g1@client.example>"},
            {"name": "Date", "value": "Mon, 23 Nov 2026 09:42:00 +0100"}
        ]}
    })
}

fn route(m: &mut Mock, method: &str, path: &str) -> (u16, Value) {
    let p = path.split('?').next().unwrap_or("");
    if let Some((_, codes)) = m.script.iter_mut().find(|(sp, c)| sp == p && !c.is_empty())
        && let Some(code) = codes.pop_front()
    {
        return (
            code,
            json!({"error": {"code": code, "message": "scripted", "errors": [{"reason": "backendError"}]}}),
        );
    }
    match (method, p) {
        ("POST", "/token") => {
            m.token_calls += 1;
            (
                200,
                json!({"access_token": format!("ya29.fictief-{}", m.token_calls), "expires_in": 3600, "token_type": "Bearer"}),
            )
        }
        ("GET", "/me/profile") => (
            200,
            json!({"emailAddress": "erik@example.test", "historyId": "1"}),
        ),
        ("GET", "/me/labels") => (
            200,
            json!({"labels": [
                {"id": "INBOX", "name": "INBOX", "type": "system", "messagesTotal": 2, "messagesUnread": 1},
                {"id": "SENT", "name": "SENT", "type": "system"},
                {"id": "TRASH", "name": "TRASH", "type": "system"},
                {"id": "Label_7", "name": "Facturen", "type": "user"}
            ]}),
        ),
        ("GET", "/me/messages") => {
            if path.contains("rfc822msgid") {
                (200, json!({"messages": [{"id": "s1", "threadId": "t9"}]}))
            } else {
                (
                    200,
                    json!({"messages": [{"id": "a1", "threadId": "t1"}, {"id": "a2", "threadId": "t1"}], "nextPageToken": "NEXT", "resultSizeEstimate": 2}),
                )
            }
        }
        ("GET", p) if p.starts_with("/me/messages/") => {
            let id = p.trim_start_matches("/me/messages/");
            if path.contains("format=raw") {
                (200, json!({"id": id, "raw": URL_SAFE_NO_PAD.encode(RAW)}))
            } else {
                (200, meta(id, id == "a2"))
            }
        }
        ("POST", p)
            if p.ends_with("/modify") || p.ends_with("/trash") || p.ends_with("/untrash") =>
        {
            (200, json!({"id": "x"}))
        }
        ("POST", "/me/messages/send") => (200, json!({"id": "sent-1", "threadId": "t1"})),
        ("POST", "/me/drafts") => (200, json!({"id": "draft-1"})),
        ("GET", p) if p.starts_with("/me/threads/") => (
            200,
            json!({"id": "t1", "messages": [meta("a1", false), meta("a2", true)]}),
        ),
        _ => (404, json!({"error": {"code": 404, "message": "not found"}})),
    }
}

async fn serve(state: Arc<Mutex<Mock>>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("{e}"))
        .port();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                return;
            };
            let st = state.clone();
            tokio::spawn(async move {
                let (r, mut w) = sock.into_split();
                let mut r = BufReader::new(r);
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_owned();
                    let path = parts.next().unwrap_or("").to_owned();
                    let mut len = 0usize;
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).await.unwrap_or(0) == 0 {
                            return;
                        }
                        if h == "\r\n" {
                            break;
                        }
                        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                            len = v.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = vec![0u8; len];
                    if r.read_exact(&mut body).await.is_err() {
                        return;
                    }
                    let (code, v) = {
                        let mut m = st.lock().unwrap_or_else(|e| panic!("{e}"));
                        m.requests.push((
                            method.clone(),
                            path.clone(),
                            String::from_utf8_lossy(&body).into_owned(),
                        ));
                        route(&mut m, &method, &path)
                    };
                    let text = v.to_string();
                    let resp = format!(
                        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}",
                        text.len()
                    );
                    if w.write_all(resp.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

struct Rt;
#[async_trait::async_trait]
impl RefreshTokenSource for Rt {
    async fn refresh_token(&self) -> Result<SecretString> {
        Ok(SecretString::from("1//fictief-refresh".to_owned()))
    }
}

async fn setup(access: Access) -> (GmailProvider, Arc<Mutex<Mock>>) {
    let state = Arc::new(Mutex::new(Mock::default()));
    let port = serve(state.clone()).await;
    let http = mailpilot_gmail::api::http_client(std::time::Duration::from_secs(10))
        .unwrap_or_else(|e| panic!("{e}"));
    let client = OAuthClient {
        client_id: "1-x.apps.googleusercontent.com".into(),
        client_secret: Some("GOCSPX-fictief".into()),
    };
    let api = GmailApi::with_endpoints(
        http,
        client,
        Arc::new(Rt),
        format!("http://127.0.0.1:{port}/me"),
        format!("http://127.0.0.1:{port}/token"),
    );
    (
        GmailProvider::new(
            AccountId::new("gmail").unwrap_or_else(|e| panic!("{e}")),
            api,
            access,
        ),
        state,
    )
}

fn ok<T>(r: Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

fn key(id: &str) -> MessageKey {
    ok(MessageKey::gmail(
        AccountId::new("gmail").unwrap_or_else(|e| panic!("{e}")),
        id,
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn list_read_and_thread() {
    let (p, st) = setup(Access::Modify).await;
    ok(p.check().await);
    let page = ok(p
        .list_messages(&MessageQuery {
            unread_only: true,
            text: Some("hosting".into()),
            limit: 10,
            ..Default::default()
        })
        .await);
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_cursor.as_deref(), Some("NEXT"));
    assert_eq!(page.items[0].subject, "Vraag over hésting");
    assert!(page.items[1].unread && !page.items[0].unread);
    assert!(page.items[0].thread.is_some());
    let m = ok(p.get_message(&page.items[0].key).await);
    assert!(
        m.text_body
            .as_deref()
            .unwrap_or("")
            .contains("hosting verlengen")
    );
    let t = ok(p
        .get_thread(
            page.items[0]
                .thread
                .as_ref()
                .unwrap_or_else(|| panic!("thread")),
        )
        .await);
    assert_eq!(t.messages.len(), 2);
    let reqs = st.lock().map(|m| m.requests.clone()).unwrap_or_default();
    let list = reqs
        .iter()
        .find(|(m, p, _)| m == "GET" && p.starts_with("/me/messages?"))
        .map(|r| r.1.clone())
        .unwrap_or_default();
    assert!(
        list.contains("labelIds=INBOX") && list.contains("is%3Aunread"),
        "{list}"
    );
    assert_eq!(
        st.lock().map(|m| m.token_calls).unwrap_or(0),
        1,
        "access token is cached"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn mailbox_changes_use_labels_and_trash() {
    let (p, st) = setup(Access::Modify).await;
    ok(p.archive(&[key("a1")]).await);
    ok(p.trash(&[key("a2")]).await);
    ok(p.restore(&[key("a2")]).await);
    ok(p.set_read(&[key("a1")], true).await);
    ok(p.set_labels(&[key("a1")], &["Facturen".into()], &[]).await);
    assert!(
        p.set_labels(&[key("a1")], &["Bestaat-niet".into()], &[])
            .await
            .is_err()
    );
    assert!(
        p.set_labels(&[key("a1")], &["TRASH".into()], &[])
            .await
            .is_err(),
        "no trash via labels"
    );
    let reqs = st.lock().map(|m| m.requests.clone()).unwrap_or_default();
    let posts: Vec<_> = reqs
        .iter()
        .filter(|(m, _, _)| m == "POST" && !_is_token(&reqs, m))
        .map(|(_, p, b)| (p.clone(), b.clone()))
        .collect();
    assert!(posts.iter().any(|(p, b)| p.ends_with("/a1/modify") && b.contains("\"removeLabelIds\":[\"INBOX\"]")));
    assert!(posts.iter().any(|(p, _)| p.ends_with("/a2/trash")));
    assert!(
        posts
            .iter()
            .any(|(p, b)| p.ends_with("/a1/modify") && b.contains("Label_7"))
    );
    assert!(
        !reqs
            .iter()
            .any(|(m, p, _)| m == "DELETE" || p.contains("batchDelete")),
        "never permanent deletion"
    );
    // Cross-account key refused before any request.
    let foreign = ok(MessageKey::gmail(
        AccountId::new("other").unwrap_or_else(|e| panic!("{e}")),
        "zz",
    ));
    assert!(p.trash(&[foreign]).await.is_err());
}

fn _is_token(_r: &[(String, String, String)], _m: &str) -> bool {
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn send_is_never_retried_and_5xx_is_unknown() {
    let (p, st) = setup(Access::Modify).await;
    st.lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .script
        .push(("/me/messages/send".into(), VecDeque::from([500])));
    let out = p
        .send_raw(
            "erik@example.test",
            &["jan@client.example".into()],
            b"Subject: x\r\n\r\nhoi\r\n",
        )
        .await;
    let dbg = st
        .lock()
        .map(|m| {
            m.requests
                .iter()
                .map(|r| format!("{} {}", r.0, r.1))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert!(
        matches!(out, SendOutcome::Unknown { .. }),
        "{out:?} requests={dbg:?}"
    );
    let sends = st
        .lock()
        .map(|m| {
            m.requests
                .iter()
                .filter(|(_, p, _)| p == "/me/messages/send")
                .count()
        })
        .unwrap_or(0);
    assert_eq!(sends, 1, "exactly one send attempt");

    // 4xx = rejected (not sent).
    st.lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .script
        .push(("/me/messages/send".into(), VecDeque::from([400])));
    let out = p
        .send_raw(
            "erik@example.test",
            &["jan@client.example".into()],
            b"Subject: x\r\n\r\nhoi\r\n",
        )
        .await;
    assert!(matches!(out, SendOutcome::Rejected { .. }), "{out:?}");

    // Success: raw is base64url of exactly the given bytes.
    let out = p
        .send_raw(
            "erik@example.test",
            &["jan@client.example".into()],
            b"Subject: y\r\n\r\nhoi\r\n",
        )
        .await;
    assert!(
        matches!(out, SendOutcome::Accepted { provider_id: Some(ref id) } if id == "sent-1"),
        "{out:?}"
    );
    let body = st
        .lock()
        .map(|m| {
            m.requests
                .iter()
                .rev()
                .find(|(_, p, _)| p == "/me/messages/send")
                .map(|r| r.2.clone())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let v: Value = serde_json::from_str(&body).unwrap_or_default();
    let raw = URL_SAFE_NO_PAD
        .decode(v["raw"].as_str().unwrap_or(""))
        .unwrap_or_default();
    assert_eq!(raw, b"Subject: y\r\n\r\nhoi\r\n");
    // Bare LF is refused before contacting Gmail.
    assert!(matches!(
        p.send_raw("e@x.test", &["a@x.test".into()], b"x\n.\n")
            .await,
        SendOutcome::Rejected { .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_are_retried_on_503_and_401_refreshes() {
    let (p, st) = setup(Access::ReadOnly).await;
    st.lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .script
        .push(("/me/labels".into(), VecDeque::from([503, 401])));
    let f = ok(p.list_folders().await);
    assert!(f.iter().any(|x| x.role == FolderRole::Inbox));
    assert!(f.iter().any(|x| x.name == "Facturen"));
    let m = st.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        m.requests
            .iter()
            .filter(|(_, p, _)| p == "/me/labels")
            .count(),
        3,
        "503 retried, 401 refreshed"
    );
    assert_eq!(m.token_calls, 2, "token refreshed after 401");
}

#[tokio::test(flavor = "multi_thread")]
async fn scope_restrictions_are_enforced_locally() {
    let (p, st) = setup(Access::ReadOnly).await;
    let e = p
        .trash(&[key("a1")])
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::Authorization);
    assert!(matches!(
        p.send_raw(
            "e@x.test",
            &["a@x.test".into()],
            b"Subject: x\r\n\r\nhoi\r\n"
        )
        .await,
        SendOutcome::Rejected { .. }
    ));
    assert!(!p.capabilities().send);
    let n = st
        .lock()
        .map(|m| m.requests.iter().filter(|(m, _, _)| m == "POST").count())
        .unwrap_or(0);
    assert_eq!(n, 0, "nothing sent to Gmail");
}

#[tokio::test(flavor = "multi_thread")]
async fn reconciliation_and_folder_queries() {
    let (p, st) = setup(Access::Modify).await;
    assert_eq!(
        ok(p.sent_contains("<act.mailpilot@example.test>").await),
        Some(true)
    );
    assert_eq!(ok(p.sent_contains("geen-id").await), None);
    let _ = ok(p
        .list_messages(&MessageQuery {
            folder: Some(FolderSelector::Role(FolderRole::Trash)),
            limit: 5,
            ..Default::default()
        })
        .await);
    let reqs = st.lock().map(|m| m.requests.clone()).unwrap_or_default();
    assert!(
        reqs.iter()
            .any(|(_, p, _)| p.contains("rfc822msgid%3Aact.mailpilot%40example.test"))
    );
    assert!(
        reqs.iter()
            .any(|(_, p, _)| p.contains("labelIds=TRASH") && p.contains("includeSpamTrash=true"))
    );
}

fn gmail_draft(body: &str) -> DraftMessage {
    let addr = |s: &str| MailAddress::outgoing(s, None).unwrap_or_else(|e| panic!("{e}"));
    DraftMessage {
        account: AccountId::new("gmail").unwrap_or_else(|e| panic!("{e}")),
        from: addr("erik@example.test"),
        to: vec![addr("klant@client.example")],
        cc: vec![],
        bcc: vec![],
        subject: "Kennismaking".into(),
        body_text: body.into(),
        origin: DraftOrigin::New,
        in_reply_to: None,
        references: vec![],
        attachments: vec![],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_drafts_are_created_never_overwritten_or_deleted() {
    // Each push creates a new Gmail draft. An existing draft may have been edited in Gmail,
    // and drafts.delete is permanent: MailPilot never sends PUT or DELETE for drafts.
    let (p, st) = setup(Access::Compose).await;
    assert_eq!(
        ok(p.save_draft(&gmail_draft("Eerste versie")).await),
        "draft-1"
    );
    ok(p.save_draft(&gmail_draft("Tweede versie")).await);
    let reqs = st.lock().map(|m| m.requests.clone()).unwrap_or_default();
    let drafts: Vec<_> = reqs
        .iter()
        .filter(|(_, path, _)| path.contains("/drafts"))
        .collect();
    assert_eq!(drafts.len(), 2, "{reqs:?}");
    assert!(
        drafts
            .iter()
            .all(|(m, path, _)| m == "POST" && path == "/me/drafts")
    );
    let body: Value = serde_json::from_str(&drafts[0].2).unwrap_or_else(|e| panic!("{e}"));
    let raw = body["message"]["raw"].as_str().unwrap_or_default();
    let raw = URL_SAFE_NO_PAD
        .decode(raw.trim_end_matches('='))
        .unwrap_or_else(|e| panic!("{e}"));
    let raw = String::from_utf8_lossy(&raw);
    assert!(raw.contains("Subject: Kennismaking"), "{raw}");
    assert!(raw.contains("Eerste versie"), "{raw}");
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_drafts_need_the_compose_scope() {
    let (p, st) = setup(Access::ReadOnly).await;
    let e = p
        .save_draft(&gmail_draft("x"))
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::Authorization);
    assert!(st.lock().map(|m| m.requests.is_empty()).unwrap_or(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_draft_keeps_bcc_and_refuses_another_account() {
    let (p, st) = setup(Access::Compose).await;
    let mut d = gmail_draft("Met bcc");
    d.bcc = vec![
        MailAddress::outgoing("archief@client.example", None).unwrap_or_else(|e| panic!("{e}")),
    ];
    ok(p.save_draft(&d).await);
    let reqs = st.lock().map(|m| m.requests.clone()).unwrap_or_default();
    let body: Value =
        serde_json::from_str(&reqs[reqs.len() - 1].2).unwrap_or_else(|e| panic!("{e}"));
    let raw = body["message"]["raw"].as_str().unwrap_or_default();
    let raw = URL_SAFE_NO_PAD
        .decode(raw.trim_end_matches('='))
        .unwrap_or_else(|e| panic!("{e}"));
    let raw = String::from_utf8_lossy(&raw);
    assert!(
        raw.contains("Bcc:") && raw.contains("archief@client.example"),
        "{raw}"
    );

    let n = reqs.len();
    let mut other = gmail_draft("x");
    other.account = AccountId::new("ander").unwrap_or_else(|e| panic!("{e}"));
    let e = p
        .save_draft(&other)
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::PolicyViolation);
    assert_eq!(
        st.lock().map(|m| m.requests.len()).unwrap_or(0),
        n,
        "nothing sent"
    );
}
