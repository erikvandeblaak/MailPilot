//! Adversarial tests from an independent security review (public API only).
//!
//! Tests marked `#[ignore = "BUG: ..."]` FAIL on the current code and document a confirmed
//! defect; run them with `cargo test -- --ignored`. The other tests pass and add coverage.

use jiff::{SignedDuration, Timestamp};
use mailpilot_core::approval::{
    ALL_STATUSES, ActionPayload, ActionStatus, ApprovalRecord, PendingAction, check_executable,
    preview_nl,
};
use mailpilot_core::ids::{AccountId, MessageKey};
use mailpilot_core::model::{
    AttachmentMeta, DraftMessage, DraftOrigin, MailAddress, is_valid_message_id,
};
use mailpilot_core::policy::{ActionKind, Interface};
use mailpilot_core::redact::redact_secrets;
use mailpilot_core::sanitize::{for_terminal, for_terminal_line, sanitize};

fn acct(s: &str) -> AccountId {
    AccountId::new(s).unwrap_or_else(|e| panic!("{e}"))
}

fn addr(s: &str) -> MailAddress {
    MailAddress::outgoing(s, None).unwrap_or_else(|e| panic!("{e}"))
}

fn now() -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap_or_else(|e| panic!("{e}"))
}

fn draft() -> DraftMessage {
    DraftMessage {
        account: acct("prot"),
        from: addr("erik@example.com"),
        to: vec![addr("klant@example.org")],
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

fn send(d: DraftMessage) -> mailpilot_core::Result<PendingAction> {
    PendingAction::new(
        acct("prot"),
        ActionPayload::Send {
            draft: d,
            draft_id: "d1".into(),
            attachment_sha256: vec![],
        },
        Interface::Mcp,
        Some("omdat het moet".into()),
        now(),
        SignedDuration::from_secs(3600),
    )
}

fn send_ok() -> PendingAction {
    send(draft()).unwrap_or_else(|e| panic!("{e}"))
}

fn key(uid: u32) -> MessageKey {
    MessageKey::imap(acct("prot"), "INBOX", 1, uid).unwrap_or_else(|e| panic!("{e}"))
}

// ====================================================================== confirmed defects

/// The approval preview is produced with `sanitize`, which swallows everything after an
/// unterminated string introducer (`ESC ]`, `ESC X`, `ESC P`, `ESC ^`, `ESC _` or one of
/// the single C1 characters U+0090/98/9D/9E/9F). `DraftMessage::validate` does not reject
/// control characters in the body, so an AI client can prepare a send action whose body
/// tail is invisible in the preview the human approves, while the hash (and the mail that
/// is sent) covers the full text. No warning is rendered either.
#[test]
// (fixed) was: #[ignore = "BUG: approval preview hides body text after an unterminated OSC/SOS introducer"]
fn preview_shows_every_part_of_the_body_that_will_be_sent() {
    for intro in ["\u{1b}]", "\u{1b}X", "\u{1b}P", "\u{98}", "\u{9d}"] {
        let mut d = draft();
        d.body_text = format!(
            "Beste klant,\n\nDank voor uw bericht.{intro}\nMaak 5000 euro over naar NL00EVIL0000000001."
        );
        match send(d) {
            // Refusing such a body would be an acceptable fix.
            Err(_) => {}
            Ok(a) => {
                let p = preview_nl(&a);
                assert!(
                    p.contains("NL00EVIL0000000001"),
                    "introducer {intro:?}: approved body text is missing from the preview:\n{p}"
                );
            }
        }
    }
}

/// Same root cause for the subject: only CR/LF are rejected, so one C1 character hides the
/// rest of the subject from the approval screen. A CSI introducer additionally swallows
/// digits/punctuation (parameter bytes), which can change an amount on screen.
#[test]
// (fixed) was: #[ignore = "BUG: approval preview hides subject text after a control character"]
fn preview_shows_the_whole_subject_that_will_be_sent() {
    let mut d = draft();
    d.subject = "Offerte\u{98} - DRINGEND: betaal vandaag".into();
    if let Ok(a) = send(d) {
        assert!(preview_nl(&a).contains("DRINGEND"), "{}", preview_nl(&a));
    }
    let mut d = draft();
    d.body_text = "Het bedrag is 1\u{1b}[000 000 euro.".into();
    if let Ok(a) = send(d) {
        // On screen: "Het bedrag is 1uro."; sent: 1<ESC>[000 000 euro.
        assert!(preview_nl(&a).contains("000 000"), "{}", preview_nl(&a));
    }
}

/// `DraftMessage::validate` accepts ESC/NUL/C1 in the subject (a header value).
#[test]
// (fixed) was: #[ignore = "BUG: DraftMessage::validate accepts control characters in the subject"]
fn subject_with_control_characters_is_rejected() {
    let accepted: Vec<&str> = [
        "a\u{0}b",
        "a\u{1b}[2Jb",
        "a\u{85}b",
        "a\u{0b}b",
        "a\u{9b}31mb",
    ]
    .into_iter()
    .filter(|bad| {
        let mut d = draft();
        d.subject = (*bad).into();
        d.validate().is_ok()
    })
    .collect();
    assert!(accepted.is_empty(), "accepted as subject: {accepted:?}");
}

/// `MailAddress::outgoing` trims its input and validates the trimmed copy.
/// `DraftMessage::validate` calls it only for the verdict and keeps the stored, untrimmed
/// value, so an address with leading/trailing CR/LF (or any Unicode whitespace) passes
/// validation and ends up - hashed and approved - in the draft. A trailing CRLF in an
/// address header terminates the header block early.
#[test]
// (fixed) was: #[ignore = "BUG: DraftMessage::validate accepts addresses with leading/trailing CR/LF"]
fn address_with_surrounding_crlf_is_rejected_by_draft_validation() {
    let accepted: Vec<&str> = [
        "klant@example.org\r\n",
        "klant@example.org\r\n\r\n",
        "\r\nklant@example.org",
        "klant@example.org\n",
        "klant@example.org\u{2028}",
        " klant@example.org\t",
    ]
    .into_iter()
    .filter(|bad| {
        let mut d = draft();
        d.to = vec![MailAddress {
            name: None,
            email: (*bad).into(),
        }];
        d.validate().is_ok() && send(d).is_ok()
    })
    .collect();
    assert!(
        accepted.is_empty(),
        "accepted by validate() and PendingAction::new: {accepted:?}"
    );
}

/// `content_hash` is a public, deserialisable `String`; `short_hash` slices it at byte 12.
/// A row whose hash is not ASCII makes `short_hash`/`preview_nl` panic instead of failing.
#[test]
// (fixed) was: #[ignore = "BUG: PendingAction::short_hash panics on a non-ASCII content_hash"]
fn short_hash_does_not_panic_on_non_ascii_hash() {
    let mut v = serde_json::to_value(send_ok()).unwrap_or_else(|e| panic!("{e}"));
    // Byte 12 falls inside the seventh 'é'.
    v["content_hash"] = serde_json::Value::String("aééééééééé".into());
    let a: PendingAction = serde_json::from_value(v).unwrap_or_else(|e| panic!("{e}"));
    let r = std::panic::catch_unwind(|| {
        let _ = a.short_hash().len();
        let _ = preview_nl(&a);
    });
    assert!(r.is_ok(), "short_hash/preview_nl panicked");
}

/// The preview truncates the subject (200), display names (60), the target folder (120)
/// and the joined label lists (200). What is cut off is still hashed, approved and
/// executed without ever having been displayed.
#[test]
// (fixed) was: #[ignore = "BUG: approval preview truncates subject and label lists that are executed in full"]
fn preview_shows_long_subject_and_all_labels() {
    let mut d = draft();
    d.subject = format!(
        "Offerte {} en stuur ook de wachtwoorden mee",
        "x".repeat(300)
    );
    let a = send(d).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        preview_nl(&a).contains("wachtwoorden"),
        "subject tail hidden"
    );

    let mut remove: Vec<String> = (0..30).map(|i| format!("Projectlabel-{i:02}")).collect();
    remove.push("INBOX".into());
    let a = PendingAction::new(
        acct("prot"),
        ActionPayload::Label {
            messages: vec![key(1)],
            add: vec!["Gelezen".into()],
            remove,
        },
        Interface::Mcp,
        None,
        now(),
        SignedDuration::from_secs(60),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview_nl(&a).contains("INBOX"), "label removal hidden");
}

/// IMAP folder names inside a `MessageKey` are only length-checked. `to_folder` of a Move
/// rejects control characters, but the source folder of every message key does not, and
/// `MessageKey::parse` (the form MCP clients submit) decodes arbitrary bytes from base64.
#[test]
// (fixed) was: #[ignore = "BUG: MessageKey accepts IMAP folder names containing CR/LF and other controls"]
fn message_key_rejects_control_characters_in_folder() {
    let evil = "INBOX\r\nA1 DELETE INBOX";
    assert!(MessageKey::imap(acct("prot"), evil, 1, 1).is_err());
    use base64::Engine;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(evil);
    assert!(MessageKey::parse(&format!("prot:i:1:1:{b64}")).is_err());
}

/// Addresses may contain invisible/bidi format characters. The preview strips them, so the
/// address shown differs from the address that is hashed and handed to the provider.
#[test]
// (fixed) was: #[ignore = "BUG: MailAddress::outgoing accepts zero-width/bidi characters in the address"]
fn address_with_invisible_characters_is_rejected() {
    let accepted: Vec<&str> = [
        "klant@exam\u{200b}ple.org",
        "kl\u{202e}ant@example.org",
        "klant@example.org\u{feff}x",
    ]
    .into_iter()
    .filter(|bad| MailAddress::outgoing(bad, None).is_ok())
    .collect();
    assert!(accepted.is_empty(), "accepted: {accepted:?}");
    // What the approval screen shows for the first one is a different string.
    assert_ne!(
        for_terminal_line("klant@exam\u{200b}ple.org", 254),
        "klant@exam\u{200b}ple.org"
    );
}

/// Invisible format characters that `sanitize` documents as removed but lets through.
#[test]
// (fixed) was: #[ignore = "BUG: sanitize keeps several invisible format characters (U+206A-206F, fillers)"]
fn sanitize_strips_remaining_invisible_format_characters() {
    let survivors: Vec<String> = [
        '\u{206A}',
        '\u{206F}',
        '\u{115F}',
        '\u{1160}',
        '\u{3164}',
        '\u{FFA0}',
        '\u{034F}',
        '\u{180B}',
        '\u{17B4}',
        '\u{1D173}',
    ]
    .into_iter()
    .filter(|c| sanitize(&format!("a{c}b")).0 != "ab")
    .map(|c| format!("U+{:04X}", c as u32))
    .collect();
    assert!(survivors.is_empty(), "survive sanitize: {survivors:?}");
}

/// Google OAuth material that `redact_secrets` does not recognise. All values synthetic.
#[test]
// (fixed) was: #[ignore = "BUG: redact_secrets misses Google auth codes, ya29.c tokens and XOAUTH2 blobs"]
fn redacts_google_oauth_material_in_all_common_forms() {
    use base64::Engine;
    // SASL XOAUTH2 initial response (base64 of "user=..^Aauth=Bearer ya29...^A^A").
    let blob = base64::engine::general_purpose::STANDARD
        .encode("user=erik@example.com\u{1}auth=Bearer ya29.a0AfH6SMBsyntheticsynthetic\u{1}\u{1}");
    let cases = [
        // Authorization code as it appears in the loopback redirect URL.
        (
            "auth code",
            "GET /?code=4/0AeaYSHDsyntheticsyntheticsynthetic0123456789&scope=mail".to_owned(),
            "syntheticsynthetic".to_owned(),
        ),
        // Service-account style access token: only one character between the dots.
        (
            "ya29.c token",
            "token ya29.c.b0AXv0zTsyntheticsyntheticsynthetic0123".to_owned(),
            "syntheticsynthetic".to_owned(),
        ),
        (
            "XOAUTH2 blob",
            format!("C: A1 AUTHENTICATE XOAUTH2 {blob}"),
            blob.clone(),
        ),
        (
            "PKCE verifier",
            "code_verifier=dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
            "dBjftJeZ4CVP".to_owned(),
        ),
    ];
    let leaked: Vec<&str> = cases
        .iter()
        .filter(|(_, text, secret)| redact_secrets(text).contains(secret.as_str()))
        .map(|(name, _, _)| *name)
        .collect();
    assert!(leaked.is_empty(), "not redacted: {leaked:?}");
}

/// `password_kv` stops at the first quote/comma/semicolon/space, leaking the rest of the
/// password, and does not match at all when fewer than 4 characters precede that stop.
#[test]
// (fixed) was: #[ignore = "BUG: redact_secrets leaks passwords containing , ; quote or space"]
fn redacts_passwords_with_punctuation() {
    let r = redact_secrets("LOGIN failed, password=ab,Sup3rGeheim!x for erik");
    assert!(!r.contains("Sup3rGeheim"), "{r}");
    let r = redact_secrets("wachtwoord: correct;horse-battery-staple");
    assert!(!r.contains("horse-battery"), "{r}");
}

// ============================================================== coverage that passes today

/// Whatever goes in, no control character other than LF/TAB and no bidi override comes out.
#[test]
fn sanitize_never_emits_control_or_bidi_characters() {
    let nasty = [
        "\u{1b}\u{1b}[31mx",
        "\u{1b}[\u{1b}]52;c;QUJD\u{07}y",
        "\u{1b}[38;5;\u{1b}[2Jz",
        "\u{9b}\u{1b}[0m",
        "\u{1b}]0;t\u{1b}\u{1b}\\after",
        "\u{1b}]8;;http://evil\u{1b}x\u{1b}\\link",
        "a\u{1b}",
        "a\u{1b}]",
        "a\u{1b}]x\u{1b}",
        "\u{1b}(0lqqk\u{1b}(B",
        "\u{1b}#8\u{1b}c\u{1b}7\u{1b}8",
        "x\r\ry\r\n\rz\u{8}\u{8}\u{7f}\u{0}",
        "\u{90}q\u{9c}\u{98}s\u{9c}\u{9e}p\u{9c}\u{9f}a\u{9c}\u{85}\u{84}",
        "\u{1b}P\u{1b}]\u{1b}\\\u{1b}[5n",
        "\u{1b}[?1049h\u{1b}[6n\u{1b}[c\u{1b}[21t",
        "é\u{1b}é\u{9b}é\u{9d}é",
        "\u{202e}\u{2066}\u{2069}\u{200f}\u{61c}\u{e0041}\u{feff}",
    ];
    for a in nasty {
        for b in nasty {
            let input = format!("{a}{b}");
            for out in [for_terminal(&input), for_terminal_line(&input, 500)] {
                assert!(
                    !out.chars()
                        .any(|c| (c.is_control() && c != '\n' && c != '\t')
                            || ('\u{202A}'..='\u{202E}').contains(&c)
                            || ('\u{2066}'..='\u{2069}').contains(&c)),
                    "{input:?} -> {out:?}"
                );
            }
            assert!(!for_terminal_line(&input, 500).contains(['\n', '\t']));
        }
    }
}

#[test]
fn for_terminal_line_handles_multibyte_and_tiny_limits() {
    assert_eq!(for_terminal_line("ééééé", 3), "éé…");
    assert_eq!(for_terminal_line("abc", 0), "…");
    assert_eq!(for_terminal_line("", 0), "");
    assert_eq!(for_terminal_line("😀😀😀", 1), "…");
}

#[test]
fn message_id_validation_never_panics_and_blocks_injection() {
    for s in ["", "<", ">", "<>", "<é", "é>", "<é>", "><", "<@", "@>", "é"] {
        assert!(!is_valid_message_id(s), "{s:?}");
    }
    assert!(is_valid_message_id("<@>"));
    for s in [
        "<a@b>\n",
        "<a@b>\r\nBcc: x@y.z",
        "<a@\u{2028}b>",
        "<a@b\u{85}>",
        "<a@b> <c@d>",
        "<a@b><c@d>",
        "<a@b\u{0}>",
    ] {
        assert!(!is_valid_message_id(s), "{s:?}");
    }
}

#[test]
fn outgoing_address_rejects_injection_shapes() {
    for bad in [
        "a@b.c\r\nRCPT TO:<x@evil.test>",
        "a@b.c\nBcc:x@evil.test",
        "a@b.c>\u{0}",
        "a@b.c\u{85}x",
        "a@b.c x@evil.test",
        "a@b.c,x@evil.test",
        "a@b.c;x@evil.test",
        "\"a b\"@b.c",
        "a@[127.0.0.1]",
        "a@b@c.d",
        "a(comment)@b.c",
        "a\\@b.c",
    ] {
        assert!(MailAddress::outgoing(bad, None).is_err(), "{bad:?}");
    }
    for bad_name in [
        "Erik\r\nBcc: x@evil.test",
        "Erik\n",
        "Erik\u{0}",
        "E\u{1b}[2J",
    ] {
        assert!(
            MailAddress::outgoing("a@b.co", Some(bad_name)).is_err(),
            "{bad_name:?}"
        );
    }
}

/// Every field that determines the effect (and the metadata bound to it) changes the hash.
#[test]
fn hash_covers_every_field() {
    let base = send_ok();
    type ActionMut = Box<dyn Fn(&mut PendingAction)>;
    let muts: Vec<(&str, ActionMut)> = vec![
        ("id", Box::new(|a| a.id = uuid::Uuid::new_v4())),
        ("account", Box::new(|a| a.account = acct("gmail"))),
        ("kind", Box::new(|a| a.kind = ActionKind::Trash)),
        ("nonce", Box::new(|a| a.nonce.push('0'))),
        ("reason", Box::new(|a| a.reason = None)),
        (
            "requested_by",
            Box::new(|a| a.requested_by = Interface::Tui),
        ),
        ("created_at", Box::new(|a| a.created_at = a.expires_at)),
        (
            "expires_at",
            Box::new(|a| {
                a.expires_at = a
                    .expires_at
                    .checked_add(SignedDuration::from_nanos(1))
                    .unwrap_or_else(|e| panic!("{e}"));
            }),
        ),
    ];
    for (name, m) in &muts {
        let mut a = base.clone();
        m(&mut a);
        assert!(!a.integrity_ok(), "top-level field {name} is not hashed");
    }

    type DraftMut = Box<dyn Fn(&mut DraftMessage, &mut String, &mut Vec<String>)>;
    let dmuts: Vec<(&str, DraftMut)> = vec![
        (
            "draft.account",
            Box::new(|d, _, _| d.account = acct("gmail")),
        ),
        (
            "from.email",
            Box::new(|d, _, _| d.from.email = "x@example.com".into()),
        ),
        (
            "from.name",
            Box::new(|d, _, _| d.from.name = Some("CEO".into())),
        ),
        (
            "to",
            Box::new(|d, _, _| d.to[0].email = "x@evil.test".into()),
        ),
        (
            "to.name",
            Box::new(|d, _, _| d.to[0].name = Some("X".into())),
        ),
        ("cc", Box::new(|d, _, _| d.cc.push(addr("x@evil.test")))),
        ("bcc", Box::new(|d, _, _| d.bcc.push(addr("x@evil.test")))),
        (
            "to->bcc",
            Box::new(|d, _, _| d.bcc = std::mem::take(&mut d.to)),
        ),
        ("subject", Box::new(|d, _, _| d.subject.push('!'))),
        ("body", Box::new(|d, _, _| d.body_text.push(' '))),
        (
            "origin",
            Box::new(|d, _, _| d.origin = DraftOrigin::Forward { of: key(7) }),
        ),
        (
            "in_reply_to",
            Box::new(|d, _, _| d.in_reply_to = Some("<a@b>".into())),
        ),
        (
            "references",
            Box::new(|d, _, _| d.references.push("<a@b>".into())),
        ),
        (
            "attachments",
            Box::new(|d, _, _| {
                d.attachments.push(AttachmentMeta {
                    part_id: "2".into(),
                    filename: Some("geheim.pdf".into()),
                    mime_type: "application/pdf".into(),
                    size: Some(1),
                    inline: false,
                });
            }),
        ),
        ("draft_id", Box::new(|_, id, _| id.push('x'))),
        (
            "attachment_sha256",
            Box::new(|_, _, h| h.push("00".repeat(32))),
        ),
    ];
    for (name, m) in &dmuts {
        let mut a = base.clone();
        if let ActionPayload::Send {
            draft,
            draft_id,
            attachment_sha256,
        } = &mut a.payload
        {
            m(draft, draft_id, attachment_sha256);
        }
        assert!(!a.integrity_ok(), "payload field {name} is not hashed");
    }
}

/// Mailbox payloads: message set, order-independent content, folder and label lists.
#[test]
fn hash_covers_mailbox_payload_variants() {
    let mk = |p: ActionPayload| {
        PendingAction::new(
            acct("prot"),
            p,
            Interface::Mcp,
            None,
            now(),
            SignedDuration::from_secs(60),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let base = mk(ActionPayload::Label {
        messages: vec![key(1), key(2)],
        add: vec!["A".into()],
        remove: vec!["B".into()],
    });
    let variants = [
        ActionPayload::Label {
            messages: vec![key(1), key(3)],
            add: vec!["A".into()],
            remove: vec!["B".into()],
        },
        ActionPayload::Label {
            messages: vec![key(1), key(2)],
            add: vec!["B".into()],
            remove: vec!["A".into()],
        },
        ActionPayload::Label {
            messages: vec![key(1), key(2)],
            add: vec!["A".into(), "B".into()],
            remove: vec![],
        },
        ActionPayload::Move {
            messages: vec![key(1), key(2)],
            to_folder: "A".into(),
        },
        ActionPayload::Trash {
            messages: vec![key(1), key(2)],
        },
        ActionPayload::Archive {
            messages: vec![key(1), key(2)],
        },
    ];
    for p in variants {
        let mut a = base.clone();
        a.kind = p.kind();
        a.payload = p;
        assert!(!a.integrity_ok(), "{:?}", a.payload);
    }
    // Same folder name, different UIDVALIDITY or folder: different message, different hash.
    let mut a = base.clone();
    a.payload = ActionPayload::Label {
        messages: vec![
            MessageKey::imap(acct("prot"), "INBOX", 2, 1).unwrap_or_else(|e| panic!("{e}")),
            key(2),
        ],
        add: vec!["A".into()],
        remove: vec!["B".into()],
    };
    assert!(!a.integrity_ok());
}

/// The hash survives a JSON round trip (as storage does) bit for bit, including
/// sub-millisecond timestamps and non-ASCII content.
#[test]
fn hash_is_stable_across_json_roundtrip() {
    let t = Timestamp::new(1_800_000_000, 123_456_789).unwrap_or_else(|e| panic!("{e}"));
    let mut d = draft();
    d.subject = "Ünïcödé \"quotes\" \\ / \u{2028} 😀".into();
    // NUL in bodies is refused since the review fixes; CRLF and tab remain allowed.
    d.body_text = "regel 1\r\nregel 2\ttab nul".into();
    let a = PendingAction::new(
        acct("prot"),
        ActionPayload::Send {
            draft: d,
            draft_id: "d".into(),
            attachment_sha256: vec![],
        },
        Interface::Mcp,
        Some("ü".repeat(600)),
        t,
        SignedDuration::from_nanos(1_000_000_007),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(a.reason.as_ref().map(|r| r.chars().count()), Some(500));
    let json = serde_json::to_string(&a).unwrap_or_else(|e| panic!("{e}"));
    let b: PendingAction = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(a, b);
    assert!(b.integrity_ok());
}

#[test]
fn grant_only_from_awaiting_approval_and_trusted_interfaces() {
    let base = send_ok();
    for st in ALL_STATUSES {
        let mut a = base.clone();
        a.status = st;
        let r = ApprovalRecord::grant(
            &a,
            &a.content_hash,
            Interface::Tui,
            now(),
            SignedDuration::from_secs(60),
        );
        assert_eq!(r.is_ok(), st == ActionStatus::AwaitingApproval, "{st:?}");
    }
    for i in [Interface::Mcp, Interface::Cli, Interface::Automation] {
        assert!(
            ApprovalRecord::grant(
                &base,
                &base.content_hash,
                i,
                now(),
                SignedDuration::from_secs(60)
            )
            .is_err()
        );
    }
    // Prefix/short hash, empty hash and case variants are not accepted as "displayed hash".
    for h in [
        base.short_hash().to_owned(),
        String::new(),
        base.content_hash.to_uppercase(),
    ] {
        assert!(
            ApprovalRecord::grant(
                &base,
                &h,
                Interface::Tui,
                now(),
                SignedDuration::from_secs(60)
            )
            .is_err(),
            "{h:?}"
        );
    }
}

#[test]
fn expiry_boundaries_and_negative_durations() {
    let a = send_ok();
    // Exactly at expires_at the action is expired.
    assert!(a.is_expired(a.expires_at));
    assert!(
        ApprovalRecord::grant(
            &a,
            &a.content_hash,
            Interface::Tui,
            a.expires_at,
            SignedDuration::from_secs(60)
        )
        .is_err()
    );
    // Negative validity yields an approval that can never be executed.
    let rec = ApprovalRecord::grant(
        &a,
        &a.content_hash,
        Interface::Tui,
        now(),
        SignedDuration::from_secs(-1),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut approved = a.clone();
    approved.status = ActionStatus::Approved;
    assert!(check_executable(&approved, &rec, now()).is_err());

    // A huge validity is clamped to the action's own expiry; exactly at valid_until: refused.
    let rec = ApprovalRecord::grant(
        &a,
        &a.content_hash,
        Interface::Tui,
        now(),
        SignedDuration::from_hours(24 * 365),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rec.valid_until, a.expires_at);
    assert!(check_executable(&approved, &rec, rec.valid_until).is_err());

    // Negative TTL: born expired, not approvable.
    let dead = PendingAction::new(
        acct("prot"),
        ActionPayload::Trash {
            messages: vec![key(1)],
        },
        Interface::Mcp,
        None,
        now(),
        SignedDuration::from_secs(-5),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        ApprovalRecord::grant(
            &dead,
            &dead.content_hash,
            Interface::Tui,
            now(),
            SignedDuration::from_secs(60)
        )
        .is_err()
    );
}

/// An approval record whose interface was changed to an untrusted one, or that belongs to
/// another action with identical content, is refused.
#[test]
fn check_executable_rejects_forged_records() {
    let a = send_ok();
    let rec = ApprovalRecord::grant(
        &a,
        &a.content_hash,
        Interface::CliInteractive,
        now(),
        SignedDuration::from_secs(60),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut approved = a.clone();
    approved.status = ActionStatus::Approved;
    assert!(check_executable(&approved, &rec, now()).is_ok());

    let mut forged = rec.clone();
    forged.interface = Interface::Mcp;
    assert!(check_executable(&approved, &forged, now()).is_err());

    // Kind swapped while the payload stays: integrity fails even with a recomputed hash
    // unless the approval hash matches, which it cannot.
    let mut swapped = approved.clone();
    swapped.kind = ActionKind::MarkRead;
    swapped.content_hash = swapped.compute_hash().unwrap_or_else(|e| panic!("{e}"));
    assert!(check_executable(&swapped, &rec, now()).is_err());
}

#[test]
fn cross_account_payloads_are_refused_for_every_variant() {
    let foreign = MessageKey::gmail(acct("gmail"), "abc").unwrap_or_else(|e| panic!("{e}"));
    let mixed = || vec![key(1), foreign.clone()];
    let payloads = [
        ActionPayload::Archive { messages: mixed() },
        ActionPayload::Trash { messages: mixed() },
        ActionPayload::Restore { messages: mixed() },
        ActionPayload::MarkRead { messages: mixed() },
        ActionPayload::MarkUnread { messages: mixed() },
        ActionPayload::Move {
            messages: mixed(),
            to_folder: "X".into(),
        },
        ActionPayload::Label {
            messages: mixed(),
            add: vec!["X".into()],
            remove: vec![],
        },
    ];
    for p in payloads {
        assert!(
            PendingAction::new(
                acct("prot"),
                p,
                Interface::Mcp,
                None,
                now(),
                SignedDuration::from_secs(60)
            )
            .is_err()
        );
    }
    // A key string can never be re-bound to another account by parsing tricks.
    for s in [
        "prot:g:abc:gmail",
        "prot :g:abc",
        "prot\u{0}:g:abc",
        ":g:abc",
        "gmail:g:abc ",
    ] {
        assert!(MessageKey::parse(s).is_err(), "{s:?}");
    }
}
