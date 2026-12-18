//! Integration tests of the real IMAP provider (async-imap over TLS) against a scripted
//! in-process IMAP server with a test CA. Exercises greeting, LOGIN, CAPABILITY, LIST,
//! STATUS, EXAMINE/SELECT, UID SEARCH/FETCH/STORE/MOVE, APPEND and the safety rules
//! (UIDVALIDITY check, no plain EXPUNGE, no permanent deletion). Synthetic data only.

use mailpilot_core::ids::{AccountId, MessageKey, ProviderMessageId};
use mailpilot_core::model::{
    DraftMessage, DraftOrigin, FolderRole, FolderSelector, MailAddress, MessageQuery,
};
use mailpilot_core::provider::MailProvider;
use mailpilot_core::{ErrorKind, Result};
use mailpilot_imap::{FolderHints, ImapProvider, ImapSettings, SecretSource, Security};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use secrecy::SecretString;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const UIDVALIDITY: u32 = 777;
const PASSWORD: &str = "fictief-wachtwoord";

#[derive(Clone)]
struct Msg {
    uid: u32,
    seen: bool,
    deleted: bool,
    raw: Vec<u8>,
}

#[derive(Default)]
struct State {
    folders: BTreeMap<String, Vec<Msg>>,
    commands: Vec<String>,
    next_uid: u32,
}

fn raw(subject: &str, from: &str, mid: &str, body: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: erik@example.test\r\nSubject: {subject}\r\nDate: Mon, 23 Nov 2026 09:42:00 +0100\r\nMessage-ID: {mid}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n"
    )
    .into_bytes()
}

fn header(r: &[u8]) -> &[u8] {
    let end = r
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .unwrap_or(r.len());
    &r[..end]
}

struct Ca {
    root: CertificateDer<'static>,
    leaf: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

fn make_ca() -> Ca {
    let ca_key = rcgen::KeyPair::generate().unwrap_or_else(|e| panic!("{e}"));
    let mut ca_params =
        rcgen::CertificateParams::new(Vec::<String>::new()).unwrap_or_else(|e| panic!("{e}"));
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "MailPilot Test CA");
    ca_params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    let ca_cert = ca_params
        .self_signed(&ca_key)
        .unwrap_or_else(|e| panic!("{e}"));
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let leaf_key = rcgen::KeyPair::generate().unwrap_or_else(|e| panic!("{e}"));
    let mut leaf_params = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    // Like real server certificates: AKI and serverAuth EKU (Windows CryptoAPI needs them to chain).
    leaf_params.use_authority_key_identifier_extension = true;
    leaf_params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    leaf_params.key_usages = vec![
        rcgen::KeyUsagePurpose::DigitalSignature,
        rcgen::KeyUsagePurpose::KeyEncipherment,
    ];
    let leaf = leaf_params
        .signed_by(&leaf_key, &issuer)
        .unwrap_or_else(|e| panic!("{e}"));
    Ca {
        root: ca_cert.der().clone(),
        leaf: leaf.der().clone(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
    }
}

/// Start the server; returns port and shared state.
async fn server(ca: &Ca, caps: &'static str) -> (u16, Arc<Mutex<State>>) {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap_or_else(|e| panic!("{e}"))
        .with_no_client_auth()
        .with_single_cert(vec![ca.leaf.clone()], ca.key.clone_key())
        .unwrap_or_else(|e| panic!("{e}"));
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("{e}"))
        .port();
    let state = Arc::new(Mutex::new(State::default()));
    {
        let mut st = state.lock().unwrap_or_else(|e| panic!("{e}"));
        st.folders.insert(
            "INBOX".into(),
            vec![
                Msg {
                    uid: 1,
                    seen: true,
                    deleted: false,
                    raw: raw(
                        "Vraag over hosting",
                        "Jan <jan@client.example>",
                        "<m1@client.example>",
                        "Kunt u de hosting verlengen?",
                    ),
                },
                Msg {
                    uid: 2,
                    seen: false,
                    deleted: false,
                    raw: raw(
                        "=?UTF-8?Q?Offerte_caf=C3=A9?=",
                        "boekhouding@client.example",
                        "<m2@client.example>",
                        "Hierbij de offerte.",
                    ),
                },
                Msg {
                    uid: 5,
                    seen: false,
                    deleted: false,
                    raw: raw(
                        "Nieuwsbrief",
                        "news@shop.example",
                        "<m5@shop.example>",
                        "Aanbiedingen",
                    ),
                },
            ],
        );
        for f in ["INBOX.Sent", "INBOX.Trash", "INBOX.Drafts", "INBOX.Archief"] {
            st.folders.insert(f.into(), vec![]);
        }
        st.next_uid = 10;
    }
    let st2 = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let st = st2.clone();
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(tcp).await {
                    let _ = session(tls, st, caps).await;
                }
            });
        }
    });
    (port, state)
}

fn quoted_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inq = false;
    let mut esc = false;
    for c in s.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' && inq {
            esc = true;
        } else if c == '"' {
            inq = !inq;
            if !inq {
                out.push(std::mem::take(&mut cur));
            }
        } else if inq {
            cur.push(c);
        }
    }
    out
}

async fn session<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    stream: S,
    st: Arc<Mutex<State>>,
    caps: &'static str,
) -> std::io::Result<()> {
    let (r, mut w) = tokio::io::split(stream);
    let mut r = BufReader::new(r);
    w.write_all(b"* OK MailPilot test IMAP ready\r\n").await?;
    let mut selected: Option<String> = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let line = line.trim_end().to_owned();
        let (tag, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let tag = tag.to_owned();
        st.lock().map(|mut s| s.commands.push(rest.to_owned())).ok();
        let upper = rest.to_ascii_uppercase();
        let mut out = String::new();
        if upper.starts_with("LOGIN") {
            let args = quoted_args(rest);
            if args.get(1).map(String::as_str) == Some(PASSWORD) {
                out.push_str(&format!("{tag} OK LOGIN completed\r\n"));
            } else {
                out.push_str(&format!(
                    "{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n"
                ));
            }
        } else if upper.starts_with("CAPABILITY") {
            out.push_str(&format!(
                "* CAPABILITY IMAP4rev1 {caps}\r\n{tag} OK done\r\n"
            ));
        } else if upper.starts_with("LIST") {
            out.push_str("* LIST (\\HasNoChildren) \".\" \"INBOX\"\r\n");
            out.push_str("* LIST (\\HasNoChildren \\Sent) \".\" \"INBOX.Sent\"\r\n");
            out.push_str("* LIST (\\HasNoChildren \\Trash) \".\" \"INBOX.Trash\"\r\n");
            out.push_str("* LIST (\\HasNoChildren \\Drafts) \".\" \"INBOX.Drafts\"\r\n");
            out.push_str("* LIST (\\HasNoChildren) \".\" \"INBOX.Archief\"\r\n");
            out.push_str(&format!("{tag} OK LIST done\r\n"));
        } else if upper.starts_with("STATUS") {
            let name = quoted_args(rest).first().cloned().unwrap_or_default();
            let (n, u) = st
                .lock()
                .map(|s| {
                    s.folders
                        .get(&name)
                        .map(|v| (v.len(), v.iter().filter(|m| !m.seen).count()))
                        .unwrap_or((0, 0))
                })
                .unwrap_or((0, 0));
            out.push_str(&format!(
                "* STATUS \"{name}\" (MESSAGES {n} UNSEEN {u})\r\n{tag} OK done\r\n"
            ));
        } else if upper.starts_with("EXAMINE") || upper.starts_with("SELECT") {
            let name = quoted_args(rest).first().cloned().unwrap_or_default();
            let n = st
                .lock()
                .map(|s| s.folders.get(&name).map(Vec::len))
                .ok()
                .flatten();
            match n {
                Some(n) => {
                    selected = Some(name);
                    out.push_str(&format!("* FLAGS (\\Seen \\Deleted \\Draft)\r\n* {n} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY {UIDVALIDITY}] ok\r\n* OK [UIDNEXT 99] ok\r\n{tag} OK done\r\n"));
                }
                None => out.push_str(&format!("{tag} NO no such mailbox\r\n")),
            }
        } else if upper.starts_with("UID SEARCH") {
            let folder = selected.clone().unwrap_or_default();
            let s = st.lock().map_err(|_| std::io::Error::other("poison"))?;
            let msgs = s.folders.get(&folder).cloned().unwrap_or_default();
            let args = quoted_args(rest);
            let hits: Vec<String> = msgs
                .iter()
                .filter(|m| {
                    let text = String::from_utf8_lossy(&m.raw).to_lowercase();
                    (!upper.contains("UNSEEN") || !m.seen)
                        && args.iter().all(|a| text.contains(&a.to_lowercase()))
                })
                .map(|m| m.uid.to_string())
                .collect();
            out.push_str(&format!("* SEARCH {}\r\n{tag} OK done\r\n", hits.join(" ")));
        } else if upper.starts_with("UID FETCH") {
            let parts: Vec<&str> = rest.splitn(4, ' ').collect();
            let set: Vec<u32> = parts
                .get(2)
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default();
            let full = upper.contains("BODY.PEEK[]");
            let folder = selected.clone().unwrap_or_default();
            let msgs = st
                .lock()
                .map(|s| s.folders.get(&folder).cloned().unwrap_or_default())
                .unwrap_or_default();
            let mut buf: Vec<u8> = Vec::new();
            for (i, m) in msgs.iter().enumerate() {
                if !set.contains(&m.uid) {
                    continue;
                }
                if full {
                    buf.extend(
                        format!(
                            "* {} FETCH (UID {} BODY[] {{{}}}\r\n",
                            i + 1,
                            m.uid,
                            m.raw.len()
                        )
                        .as_bytes(),
                    );
                    buf.extend(&m.raw);
                    buf.extend(b")\r\n");
                } else {
                    let h = header(&m.raw);
                    let flags = if m.seen { "\\Seen" } else { "" };
                    buf.extend(format!("* {} FETCH (UID {} FLAGS ({flags}) RFC822.SIZE {} INTERNALDATE \"23-Nov-2026 09:42:00 +0100\" BODY[HEADER] {{{}}}\r\n", i + 1, m.uid, m.raw.len(), h.len()).as_bytes());
                    buf.extend(h);
                    buf.extend(b")\r\n");
                }
            }
            buf.extend(format!("{tag} OK FETCH done\r\n").as_bytes());
            w.write_all(&buf).await?;
            continue;
        } else if upper.starts_with("UID STORE") {
            let set: Vec<u32> = rest
                .split(' ')
                .nth(2)
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default();
            let folder = selected.clone().unwrap_or_default();
            if let Ok(mut s) = st.lock()
                && let Some(v) = s.folders.get_mut(&folder)
            {
                for m in v.iter_mut().filter(|m| set.contains(&m.uid)) {
                    if upper.contains("+FLAGS.SILENT (\\SEEN)") {
                        m.seen = true;
                    } else if upper.contains("-FLAGS.SILENT (\\SEEN)") {
                        m.seen = false;
                    } else if upper.contains("+FLAGS.SILENT (\\DELETED)") {
                        m.deleted = true;
                    }
                }
            }
            out.push_str(&format!("{tag} OK STORE done\r\n"));
        } else if upper.starts_with("UID EXPUNGE") {
            // Removes only the given uids that carry \Deleted (RFC 4315).
            let set: Vec<u32> = rest
                .split(' ')
                .nth(2)
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default();
            let folder = selected.clone().unwrap_or_default();
            if let Ok(mut s) = st.lock()
                && let Some(v) = s.folders.get_mut(&folder)
            {
                v.retain(|m| !(m.deleted && set.contains(&m.uid)));
            }
            out.push_str(&format!("{tag} OK EXPUNGE done\r\n"));
        } else if upper.starts_with("UID MOVE") {
            let set: Vec<u32> = rest
                .split(' ')
                .nth(2)
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default();
            let target = quoted_args(rest).first().cloned().unwrap_or_default();
            let folder = selected.clone().unwrap_or_default();
            if let Ok(mut s) = st.lock() {
                let moved: Vec<Msg> = s
                    .folders
                    .get_mut(&folder)
                    .map(|v| {
                        let (m, keep): (Vec<_>, Vec<_>) =
                            v.drain(..).partition(|m| set.contains(&m.uid));
                        *v = keep;
                        m
                    })
                    .unwrap_or_default();
                let mut next = s.next_uid;
                if let Some(t) = s.folders.get_mut(&target) {
                    for mut m in moved {
                        m.uid = next;
                        next += 1;
                        t.push(m);
                    }
                }
                s.next_uid = next;
            }
            out.push_str(&format!("{tag} OK MOVE done\r\n"));
        } else if upper.starts_with("APPEND") {
            let folder = quoted_args(rest).first().cloned().unwrap_or_default();
            let n: usize = rest
                .rsplit_once('{')
                .and_then(|(_, x)| x.trim_end_matches('}').parse().ok())
                .unwrap_or(0);
            w.write_all(b"+ Ready for literal data\r\n").await?;
            let mut data = vec![0u8; n];
            r.read_exact(&mut data).await?;
            let mut crlf = String::new();
            r.read_line(&mut crlf).await?;
            if let Ok(mut s) = st.lock() {
                let uid = s.next_uid;
                s.next_uid += 1;
                s.folders.entry(folder).or_default().push(Msg {
                    uid,
                    seen: true,
                    deleted: false,
                    raw: data,
                });
            }
            out.push_str(&format!(
                "{tag} OK [APPENDUID {UIDVALIDITY} 1] APPEND done\r\n"
            ));
        } else if upper.starts_with("NOOP") {
            out.push_str(&format!("{tag} OK NOOP\r\n"));
        } else if upper.starts_with("LOGOUT") {
            w.write_all(format!("* BYE\r\n{tag} OK bye\r\n").as_bytes())
                .await?;
            return Ok(());
        } else {
            out.push_str(&format!("{tag} BAD unsupported in test server\r\n"));
        }
        w.write_all(out.as_bytes()).await?;
    }
}

struct Pw(&'static str);
#[async_trait::async_trait]
impl SecretSource for Pw {
    async fn imap_password(&self) -> Result<SecretString> {
        Ok(SecretString::from(self.0.to_owned()))
    }
    async fn smtp_password(&self) -> Result<SecretString> {
        Ok(SecretString::from(self.0.to_owned()))
    }
}

fn acct() -> AccountId {
    AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"))
}

fn provider(port: u16, ca: Option<&Ca>, pw: &'static str) -> ImapProvider {
    ImapProvider::new(
        ImapSettings {
            account: acct(),
            email: "erik@example.test".into(),
            host: "localhost".into(),
            port,
            security: Security::Tls,
            username: "erik@example.test".into(),
            timeout: Duration::from_secs(5),
            folders: FolderHints {
                archive: Some("INBOX.Archief".into()),
                ..Default::default()
            },
            extra_roots: ca.map(|c| vec![c.root.clone()]).unwrap_or_default(),
        },
        Arc::new(Pw(pw)),
    )
}

fn ok<T>(r: Result<T>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.render_nl()))
}

#[tokio::test(flavor = "multi_thread")]
async fn read_list_search_and_folders() {
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE IDLE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    ok(p.check().await);

    let folders = ok(p.list_folders().await);
    let role = |r: FolderRole| folders.iter().find(|f| f.role == r).map(|f| f.id.clone());
    assert_eq!(role(FolderRole::Sent).as_deref(), Some("INBOX.Sent"));
    assert_eq!(role(FolderRole::Trash).as_deref(), Some("INBOX.Trash"));
    assert_eq!(
        role(FolderRole::Archive).as_deref(),
        Some("INBOX.Archief"),
        "configured hint"
    );
    assert_eq!(
        folders
            .iter()
            .find(|f| f.id == "INBOX")
            .and_then(|f| f.total),
        Some(3)
    );

    let page = ok(p
        .list_messages(&MessageQuery {
            limit: 50,
            ..Default::default()
        })
        .await);
    assert_eq!(page.items.len(), 3);
    let subjects: Vec<&str> = page.items.iter().map(|m| m.subject.as_str()).collect();
    assert!(
        subjects.contains(&"Offerte café"),
        "RFC 2047 decoded: {subjects:?}"
    );
    let m1 = page
        .items
        .iter()
        .find(|m| m.subject == "Vraag over hosting")
        .unwrap_or_else(|| panic!("m1"));
    assert!(!m1.unread);
    match &m1.key.id {
        ProviderMessageId::Imap {
            uid_validity,
            uid,
            folder,
        } => {
            assert_eq!(
                (*uid_validity, *uid, folder.as_str()),
                (UIDVALIDITY, 1, "INBOX")
            );
        }
        _ => panic!("imap key"),
    }

    let unread = ok(p
        .list_messages(&MessageQuery {
            unread_only: true,
            limit: 50,
            ..Default::default()
        })
        .await);
    assert_eq!(unread.items.len(), 2);
    let found = ok(p
        .list_messages(&MessageQuery {
            text: Some("hosting".into()),
            limit: 50,
            ..Default::default()
        })
        .await);
    assert_eq!(found.items.len(), 1);

    // Paging.
    let p1 = ok(p
        .list_messages(&MessageQuery {
            limit: 2,
            ..Default::default()
        })
        .await);
    assert_eq!(p1.items.len(), 2);
    let cur = p1.next_cursor.clone().unwrap_or_else(|| panic!("cursor"));
    let p2 = ok(p
        .list_messages(&MessageQuery {
            limit: 2,
            cursor: Some(cur),
            ..Default::default()
        })
        .await);
    assert_eq!(p2.items.len(), 1);

    let full = ok(p.get_message(&m1.key).await);
    assert!(
        full.text_body
            .as_deref()
            .unwrap_or("")
            .contains("hosting verlengen")
    );

    let cmds = state.lock().map(|s| s.commands.clone()).unwrap_or_default();
    assert!(
        cmds.iter()
            .all(|c| !c.to_ascii_uppercase().starts_with("SELECT")),
        "reads use EXAMINE only: {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| c.contains("BODY.PEEK")),
        "reads never set \\Seen"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn mailbox_changes_are_safe() {
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let key = |uid| ok(MessageKey::imap(acct(), "INBOX", UIDVALIDITY, uid));

    // Read flag.
    let r = ok(p.set_read(&[key(2)], true).await);
    assert_eq!(r.succeeded.len(), 1);
    assert!(
        state
            .lock()
            .map(|s| s.folders["INBOX"]
                .iter()
                .find(|m| m.uid == 2)
                .is_some_and(|m| m.seen))
            .unwrap_or(false)
    );

    // Trash moves (never deletes).
    let r = ok(p.trash(&[key(5)]).await);
    assert_eq!(r.succeeded.len(), 1);
    let (inbox, trash) = state
        .lock()
        .map(|s| (s.folders["INBOX"].len(), s.folders["INBOX.Trash"].len()))
        .unwrap_or((0, 0));
    assert_eq!((inbox, trash), (2, 1));

    // A message already in the trash is never deleted permanently.
    let in_trash = ok(MessageKey::imap(acct(), "INBOX.Trash", UIDVALIDITY, 10));
    let e = p
        .trash(std::slice::from_ref(&in_trash))
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::PolicyViolation);
    // Restore.
    ok(p.restore(&[in_trash]).await);
    assert_eq!(
        state.lock().map(|s| s.folders["INBOX"].len()).unwrap_or(0),
        3
    );

    // Archive via configured folder.
    let r = ok(p.archive(&[key(1)]).await);
    assert_eq!(r.succeeded.len(), 1);

    // Stale UIDVALIDITY: refused per message, nothing moved.
    let stale = ok(MessageKey::imap(acct(), "INBOX", UIDVALIDITY + 1, 2));
    let r = ok(p.trash(&[stale]).await);
    assert_eq!(r.succeeded.len(), 0);
    assert_eq!(r.failed.len(), 1);

    // Foreign account keys are refused before any network command.
    let foreign = ok(MessageKey::imap(
        AccountId::new("other").unwrap_or_else(|e| panic!("{e}")),
        "INBOX",
        UIDVALIDITY,
        2,
    ));
    assert!(p.trash(&[foreign]).await.is_err());

    let cmds = state.lock().map(|s| s.commands.clone()).unwrap_or_default();
    assert!(
        !cmds
            .iter()
            .any(|c| c.trim().eq_ignore_ascii_case("EXPUNGE")),
        "plain EXPUNGE is never sent: {cmds:?}"
    );
    assert!(
        !cmds
            .iter()
            .any(|c| c.to_ascii_uppercase().starts_with("DELETE")),
        "no mailbox deletion"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sent_copy_and_reconciliation() {
    let ca = make_ca();
    let (port, _state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let msg = raw(
        "Re: Vraag",
        "erik@example.test",
        "<act-42.mailpilot@example.test>",
        "Is geregeld.",
    );
    ok(p.store_sent_copy(&msg).await);
    assert_eq!(
        ok(p.sent_contains("<act-42.mailpilot@example.test>").await),
        Some(true)
    );
    assert_eq!(
        ok(p.sent_contains("<nope@example.test>").await),
        Some(false)
    );
    let sent = ok(p
        .list_messages(&MessageQuery {
            folder: Some(FolderSelector::Role(FolderRole::Sent)),
            limit: 10,
            ..Default::default()
        })
        .await);
    assert_eq!(sent.items.len(), 1);
    assert_eq!(sent.items[0].subject, "Re: Vraag");
}

fn draft(account: AccountId, to: &[&str], subject: &str, body: &str) -> DraftMessage {
    let addr = |s: &str| MailAddress::outgoing(s, None).unwrap_or_else(|e| panic!("{e}"));
    DraftMessage {
        account,
        from: addr("erik@example.test"),
        to: to.iter().map(|s| addr(s)).collect(),
        cc: vec![],
        bcc: vec![],
        subject: subject.into(),
        body_text: body.into(),
        origin: DraftOrigin::New,
        in_reply_to: None,
        references: vec![],
        attachments: vec![],
    }
}

fn drafts_folder(state: &Arc<Mutex<State>>) -> Vec<String> {
    state
        .lock()
        .map(|s| {
            s.folders["INBOX.Drafts"]
                .iter()
                .map(|m| String::from_utf8_lossy(&m.raw).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_draft_lands_in_the_drafts_folder() {
    // `mailpilot drafts push`: the draft must end up in the server's Drafts folder (found via
    // SPECIAL-USE) with the \Draft flag, so other mail clients show it as a draft.
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let d = draft(
        acct(),
        &["klant@client.example"],
        "Kennismaking",
        "Beste klant,\n\nGraag maak ik kennis.\n\n-- \nErik",
    );
    let mid = ok(p.save_draft(&d, None).await);

    let drafts = drafts_folder(&state);
    assert_eq!(drafts.len(), 1);
    let raw = &drafts[0];
    assert!(raw.contains("Subject: Kennismaking"), "{raw}");
    assert!(raw.contains("klant@client.example"), "{raw}");
    assert!(raw.contains("Graag maak ik kennis."), "{raw}");
    assert!(
        raw.contains(mid.trim_matches(['<', '>'])),
        "Message-ID returned: {raw}"
    );
    let cmds = state.lock().map(|s| s.commands.clone()).unwrap_or_default();
    let append = cmds
        .iter()
        .find(|c| c.to_ascii_uppercase().starts_with("APPEND"))
        .unwrap_or_else(|| panic!("no APPEND: {cmds:?}"));
    assert!(append.contains("INBOX.Drafts"), "{append}");
    assert!(append.contains("\\Draft"), "draft flag: {append}");
    // Nothing else is touched: no other folder grows, nothing is sent or deleted.
    let s = state.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.folders["INBOX"].len(), 3);
    assert!(s.folders["INBOX.Sent"].is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_draft_without_recipients_is_still_stored() {
    // A draft may be incomplete; the sender is used as placeholder recipient for building only.
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    ok(
        p.save_draft(&draft(acct(), &[], "Nog geen ontvanger", "Tekst"), None)
            .await,
    );
    let drafts = drafts_folder(&state);
    assert_eq!(drafts.len(), 1);
    assert!(
        drafts[0].contains("To: <erik@example.test>")
            || drafts[0].contains("To: erik@example.test"),
        "{}",
        drafts[0]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pushing_again_replaces_only_the_previous_version() {
    // A second push replaces the earlier copy MailPilot stored (found by its Message-ID) with
    // UID EXPUNGE of exactly that uid; other drafts in the folder stay.
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    if let Ok(mut s) = state.lock() {
        let other = raw(
            "Eigen concept",
            "erik@example.test",
            "<eigen@example.test>",
            "Zelf geschreven in een andere mailclient.",
        );
        if let Some(v) = s.folders.get_mut("INBOX.Drafts") {
            v.push(Msg {
                uid: 3,
                seen: true,
                deleted: false,
                raw: other,
            });
        }
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let first = ok(p
        .save_draft(
            &draft(acct(), &["klant@client.example"], "Versie", "Eerste versie"),
            None,
        )
        .await);
    let second = ok(p
        .save_draft(
            &draft(acct(), &["klant@client.example"], "Versie", "Tweede versie"),
            Some(&first),
        )
        .await);
    assert_ne!(first, second);

    let drafts = drafts_folder(&state);
    assert_eq!(drafts.len(), 2, "{drafts:?}");
    assert!(drafts.iter().any(|d| d.contains("Tweede versie")));
    assert!(!drafts.iter().any(|d| d.contains("Eerste versie")));
    assert!(drafts.iter().any(|d| d.contains("Zelf geschreven")));
    let cmds = state.lock().map(|s| s.commands.clone()).unwrap_or_default();
    assert!(
        !cmds
            .iter()
            .any(|c| c.trim().eq_ignore_ascii_case("EXPUNGE")),
        "plain EXPUNGE is never sent: {cmds:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn provider_draft_of_another_account_is_refused() {
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE UIDPLUS SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let other = AccountId::new("ander").unwrap_or_else(|e| panic!("{e}"));
    let e = p
        .save_draft(&draft(other, &["klant@client.example"], "x", "y"), None)
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::PolicyViolation, "{}", e.render_nl());
    assert!(drafts_folder(&state).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_move_or_uidplus_moving_is_refused() {
    let ca = make_ca();
    let (port, state) = server(&ca, "SPECIAL-USE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let key = ok(MessageKey::imap(acct(), "INBOX", UIDVALIDITY, 5));
    let e = p
        .trash(&[key])
        .await
        .err()
        .unwrap_or_else(|| panic!("must refuse"));
    assert_eq!(e.kind, ErrorKind::NotSupported, "{}", e.render_nl());
    assert_eq!(
        state.lock().map(|s| s.folders["INBOX"].len()).unwrap_or(0),
        3
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_password_is_authentication_error() {
    let ca = make_ca();
    let (port, _s) = server(&ca, "MOVE").await;
    if intercepted(port, &ca).await {
        return;
    }
    let p = provider(port, Some(&ca), "verkeerd");
    let e = p.check().await.err().unwrap_or_else(|| panic!("must fail"));
    assert_eq!(e.kind, ErrorKind::Authentication);
    assert!(
        !e.render_nl().contains("verkeerd"),
        "password never in error text"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn untrusted_certificate_is_rejected() {
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE").await;
    // No extra root: the test CA is not trusted by the OS store.
    let p = provider(port, None, PASSWORD);
    let e = p.check().await.err().unwrap_or_else(|| panic!("must fail"));
    assert_eq!(e.kind, ErrorKind::Tls, "{}", e.render_nl());
    assert!(
        state.lock().map(|s| s.commands.is_empty()).unwrap_or(false),
        "no credentials sent to an untrusted server"
    );
}

/// Accept-all verifier used ONLY to detect TLS interception in the test environment.
#[derive(Debug)]
struct Capture(Arc<Mutex<Vec<Vec<u8>>>>);
impl rustls::client::danger::ServerCertVerifier for Capture {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        self.0
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .push(end.to_vec());
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// True if something between client and server (e.g. antivirus "mail shield") replaces
/// the server certificate. Observed on Windows with Norton Web/Mail Shield.
async fn intercepted(port: u16, ca: &Ca) -> bool {
    let seen = Arc::new(Mutex::new(vec![]));
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap_or_else(|e| panic!("{e}"))
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(Capture(seen.clone())))
    .with_no_client_auth();
    let Ok(tcp) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else {
        return false;
    };
    let name =
        rustls::pki_types::ServerName::try_from("localhost").unwrap_or_else(|e| panic!("{e}"));
    let _ = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(name, tcp)
        .await;
    let g = seen.lock().unwrap_or_else(|e| panic!("{e}"));
    let hit = g.first().is_some_and(|c| c.as_slice() != ca.leaf.as_ref());
    if hit {
        eprintln!(
            "LET OP: TLS-interceptie gedetecteerd (bijv. antivirus 'Mail Shield'); protocoltest overgeslagen op deze machine."
        );
    }
    hit
}

#[tokio::test(flavor = "multi_thread")]
async fn intercepted_tls_is_refused_for_pinned_server() {
    let ca = make_ca();
    let (port, state) = server(&ca, "MOVE").await;
    if !intercepted(port, &ca).await {
        return; // no interceptor present: nothing to verify here
    }
    let p = provider(port, Some(&ca), PASSWORD);
    let e = p
        .check()
        .await
        .err()
        .unwrap_or_else(|| panic!("an intercepted connection must be refused"));
    assert_eq!(e.kind, ErrorKind::Tls);
    let _ = state;
}
