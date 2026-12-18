//! MIME parsing (untrusted input → domain model) and building outgoing messages.
//!
//! Parsing uses `mail-parser` (RFC 5322/2045-2049/2047/2231, many charsets). HTML is
//! converted to plain text with `html2text` for display; it is never rendered and no remote
//! resource is ever fetched.
//!
//! Building uses `mail-builder`, which emits CRLF line endings and RFC 2047 encoded words.
//! BCC recipients are placed in the SMTP envelope only, never in the headers.

use jiff::Timestamp;
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BAddress;
use mail_parser::{Address, MessageParser, MimeHeaders};
use mailpilot_core::ids::{MessageKey, ThreadKey};
use mailpilot_core::model::{
    AttachmentMeta, DraftMessage, MailAddress, MailMessage, MessageSummary,
};
use mailpilot_core::{MailPilotError, Result};
use sha2::{Digest, Sha256};

/// Largest raw message MailPilot parses (protects memory on hostile input).
pub const MAX_RAW_MESSAGE: usize = 50 * 1024 * 1024;
/// Largest body text kept per part.
pub const MAX_BODY_CHARS: usize = 2_000_000;

/// Security-relevant headers kept verbatim (lowercase names).
const SECURITY_HEADERS: &[&str] = &[
    "authentication-results",
    "arc-authentication-results",
    "received-spf",
    "dkim-signature",
    "return-path",
    "list-unsubscribe",
    "list-id",
    "precedence",
    "auto-submitted",
    "x-mailer",
];

fn addr_list(a: Option<&Address<'_>>) -> Vec<MailAddress> {
    let Some(a) = a else { return Vec::new() };
    a.iter()
        .filter_map(|x| {
            let email = x.address.as_deref()?.trim();
            if email.is_empty() {
                return None;
            }
            Some(MailAddress {
                name: x
                    .name
                    .as_deref()
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty()),
                email: email.to_owned(),
            })
        })
        .take(500)
        .collect()
}

fn angle(id: &str) -> String {
    let id = id.trim();
    if id.starts_with('<') {
        id.to_owned()
    } else {
        format!("<{id}>")
    }
}

fn id_list(v: &mail_parser::HeaderValue<'_>) -> Vec<String> {
    match v {
        mail_parser::HeaderValue::Text(t) => vec![angle(t)],
        mail_parser::HeaderValue::TextList(l) => l.iter().map(|t| angle(t)).take(100).collect(),
        _ => Vec::new(),
    }
}

/// Stable conversation id for IMAP: hash of the root Message-ID (first References entry,
/// else In-Reply-To, else own Message-ID).
pub fn imap_thread_id(
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: &[String],
) -> Option<String> {
    let root = references
        .first()
        .map(String::as_str)
        .or(in_reply_to)
        .or(message_id)?;
    let digest = Sha256::digest(root.trim().as_bytes());
    Some(hex::encode(&digest[..12]))
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_owned(),
        None => s.to_owned(),
    }
}

/// Header-only parse → summary. `has_attachments` is a heuristic from Content-Type.
pub fn summary_from_headers(
    key: MessageKey,
    raw_header: &[u8],
    unread: bool,
    flagged: bool,
    size: Option<u64>,
    internal_date: Option<Timestamp>,
) -> MessageSummary {
    let parsed = MessageParser::default().parse_headers(raw_header);
    let (from, to, subject, date, mid, irt, refs, mixed) = match &parsed {
        Some(m) => {
            let mixed = m
                .content_type()
                .map(|ct| {
                    ct.ctype().eq_ignore_ascii_case("multipart")
                        && ct
                            .subtype()
                            .is_some_and(|s| s.eq_ignore_ascii_case("mixed"))
                })
                .unwrap_or(false);
            (
                addr_list(m.from()).into_iter().next(),
                addr_list(m.to()),
                m.subject().unwrap_or("").to_owned(),
                m.date()
                    .and_then(|d| Timestamp::from_second(d.to_timestamp()).ok()),
                m.message_id().map(angle),
                id_list(m.in_reply_to()).into_iter().next(),
                id_list(m.references()),
                mixed,
            )
        }
        None => (
            None,
            Vec::new(),
            String::new(),
            None,
            None,
            None,
            Vec::new(),
            false,
        ),
    };
    let thread = imap_thread_id(mid.as_deref(), irt.as_deref(), &refs).and_then(|t| {
        ThreadKey::new(
            key.account.clone(),
            mailpilot_core::ids::ProviderKind::ImapSmtp,
            &t,
        )
        .ok()
    });
    let folder = match &key.id {
        mailpilot_core::ids::ProviderMessageId::Imap { folder, .. } => Some(folder.clone()),
        _ => None,
    };
    MessageSummary {
        key,
        thread,
        from,
        to,
        subject: truncate_chars(&subject, 2000),
        date: date.or(internal_date),
        unread,
        flagged,
        has_attachments: mixed,
        folder,
        labels: Vec::new(),
        snippet: None,
        message_id: mid,
        in_reply_to: irt,
        size,
    }
}

/// In-Reply-To of a raw header block (for follow-up tracking).
pub fn in_reply_to_from_headers(raw_header: &[u8]) -> Option<String> {
    let m = MessageParser::default().parse_headers(raw_header)?;
    id_list(m.in_reply_to()).into_iter().next()
}

/// Full parse of a raw RFC 5322 message.
pub fn parse_full(summary: MessageSummary, raw: &[u8]) -> Result<MailMessage> {
    if raw.len() > MAX_RAW_MESSAGE {
        return Err(MailPilotError::validation(
            "Bericht is te groot om veilig te verwerken.",
        ));
    }
    let m = MessageParser::default().parse(raw).ok_or_else(|| {
        MailPilotError::provider("Het bericht kan niet worden gelezen (ongeldige MIME-structuur).")
    })?;

    let text_body = m.body_text(0).map(|t| truncate_chars(&t, MAX_BODY_CHARS));
    let html_body = m.body_html(0).map(|h| truncate_chars(&h, MAX_BODY_CHARS));

    let attachments = m
        .attachments()
        .enumerate()
        .take(200)
        .map(|(i, p)| AttachmentMeta {
            part_id: i.to_string(),
            filename: p.attachment_name().map(|n| truncate_chars(n, 255)),
            mime_type: p
                .content_type()
                .map(|ct| match ct.subtype() {
                    Some(s) => format!("{}/{}", ct.ctype(), s),
                    None => ct.ctype().to_owned(),
                })
                .unwrap_or_else(|| "application/octet-stream".into()),
            size: Some(p.len() as u64),
            inline: p
                .content_disposition()
                .map(|d| d.ctype().eq_ignore_ascii_case("inline"))
                .unwrap_or(false),
        })
        .collect::<Vec<_>>();

    let security_headers = m
        .headers_raw()
        .filter(|(n, _)| SECURITY_HEADERS.contains(&n.to_ascii_lowercase().as_str()))
        .map(|(n, v)| (n.to_owned(), truncate_chars(v.trim(), 4000)))
        .take(50)
        .collect();

    let mut summary = summary;
    summary.has_attachments = attachments.iter().any(|a| !a.inline);
    if summary.message_id.is_none() {
        summary.message_id = m.message_id().map(angle);
    }
    let preview_src = text_body
        .clone()
        .or_else(|| html_body.as_deref().map(html_to_text))
        .unwrap_or_default();
    summary.snippet = Some(snippet(&preview_src));

    Ok(MailMessage {
        reply_to: addr_list(m.reply_to()),
        cc: addr_list(m.cc()),
        bcc: addr_list(m.bcc()),
        in_reply_to: id_list(m.in_reply_to()).into_iter().next(),
        references: id_list(m.references()),
        text_body,
        html_body,
        attachments,
        security_headers,
        summary,
    })
}

/// Collapse whitespace and cut to 200 characters.
pub fn snippet(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s = truncate_chars(&joined, 200);
    if joined.chars().count() > 200 {
        s.push('…');
    }
    s
}

/// HTML → readable plain text. No network, no scripts, no images.
pub fn html_to_text(html: &str) -> String {
    let html = truncate_chars(html, MAX_BODY_CHARS);
    html2text::from_read(html.as_bytes(), 100).unwrap_or_else(|_| {
        // Fallback: strip tags crudely.
        let mut out = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                c if !in_tag => out.push(c),
                _ => {}
            }
        }
        out
    })
}

/// A message ready for SMTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    pub envelope_from: String,
    /// To + Cc + Bcc (deduplicated, lowercase-compared).
    pub recipients: Vec<String>,
    /// RFC 5322 bytes with CRLF line endings; contains no Bcc header.
    pub rfc5322: Vec<u8>,
    pub message_id: String,
}

fn baddr(a: &MailAddress) -> BAddress<'static> {
    BAddress::new_address(a.name.clone(), a.email.clone())
}

fn blist(v: &[MailAddress]) -> BAddress<'static> {
    BAddress::new_list(v.iter().map(baddr).collect())
}

/// Build the outgoing message. `message_id` is supplied by the caller (derived from the
/// action id so a send with unknown outcome can be reconciled by searching for it).
pub fn build_outgoing(
    draft: &DraftMessage,
    message_id: &str,
    signature: Option<&str>,
    date: Timestamp,
) -> Result<OutgoingMessage> {
    if !draft.has_recipients() {
        return Err(MailPilotError::validation(
            "Het bericht heeft geen ontvangers.",
        ));
    }
    build(draft, message_id, signature, date, false)
}

/// Build the copy of a draft that is stored in the provider's Drafts folder (`drafts push`).
/// Unlike [`build_outgoing`] it keeps the Bcc recipients as a `Bcc` header — a draft has no
/// SMTP envelope, and the mail client that later sends it reads Bcc from the header — and it
/// accepts a draft without recipients (a draft may be unfinished). Never use this for sending.
pub fn build_draft_copy(
    draft: &DraftMessage,
    message_id: &str,
    date: Timestamp,
) -> Result<Vec<u8>> {
    Ok(build(draft, message_id, None, date, true)?.rfc5322)
}

fn build(
    draft: &DraftMessage,
    message_id: &str,
    signature: Option<&str>,
    date: Timestamp,
    bcc_header: bool,
) -> Result<OutgoingMessage> {
    draft.validate()?;
    if !mailpilot_core::model::is_valid_message_id(message_id) {
        return Err(MailPilotError::internal(
            "Ongeldige Message-ID gegenereerd.",
        ));
    }
    // Normalise line endings in the body: mail-builder encodes the body, but bare CR/LF in
    // user text must never reach SMTP unencoded (cf. RUSTSEC-2026-0561).
    let mut body = draft.body_text.replace("\r\n", "\n").replace('\r', "\n");
    if let Some(sig) = signature.filter(|s| !s.trim().is_empty()) {
        body.push_str("\n\n-- \n");
        body.push_str(&sig.replace("\r\n", "\n").replace('\r', "\n"));
    }
    let strip = |s: &str| {
        s.trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .to_owned()
    };

    let mut b = MessageBuilder::new()
        .from(baddr(&draft.from))
        .subject(draft.subject.clone())
        .date(date.as_second())
        .message_id(strip(message_id))
        .text_body(body);
    if !draft.to.is_empty() {
        b = b.to(blist(&draft.to));
    }
    if !draft.cc.is_empty() {
        b = b.cc(blist(&draft.cc));
    }
    if bcc_header && !draft.bcc.is_empty() {
        b = b.bcc(blist(&draft.bcc));
    }
    if let Some(irt) = &draft.in_reply_to {
        b = b.in_reply_to(strip(irt));
    }
    if !draft.references.is_empty() {
        b = b.references(
            draft
                .references
                .iter()
                .map(|r| strip(r))
                .collect::<Vec<_>>(),
        );
    }
    let rfc5322 = b
        .write_to_vec()
        .map_err(|e| MailPilotError::internal(format!("Bericht kan niet worden opgebouwd: {e}")))?;

    let mut recipients: Vec<String> = Vec::new();
    for a in draft.to.iter().chain(&draft.cc).chain(&draft.bcc) {
        if !recipients.iter().any(|r| r.eq_ignore_ascii_case(&a.email)) {
            recipients.push(a.email.clone());
        }
    }
    Ok(OutgoingMessage {
        envelope_from: draft.from.email.clone(),
        recipients,
        rfc5322,
        message_id: message_id.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailpilot_core::AccountId;
    use mailpilot_core::model::DraftOrigin;

    fn acct() -> AccountId {
        AccountId::new("prot").unwrap_or_else(|e| panic!("{e}"))
    }

    fn key(uid: u32) -> MessageKey {
        MessageKey::imap(acct(), "INBOX", 7, uid).unwrap_or_else(|e| panic!("{e}"))
    }

    const RAW: &[u8] = b"From: =?UTF-8?Q?J=C3=A1n_de_Vri=C3=ABs?= <jan@example.org>\r\n\
To: Erik <erik@example.nl>, info@example.nl\r\n\
Cc: boekhouding@example.nl\r\n\
Reply-To: other@evil.example\r\n\
Subject: =?UTF-8?B?T2ZmZXJ0ZSB2b29yIGjDqXQgcHJvamVjdA==?=\r\n\
Date: Mon, 23 Nov 2026 09:42:00 +0100\r\n\
Message-ID: <abc123@example.org>\r\n\
In-Reply-To: <root@example.nl>\r\n\
References: <root@example.nl> <mid@example.org>\r\n\
Authentication-Results: mx.example.nl; spf=pass smtp.mailfrom=example.org; dkim=pass\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"B1\"\r\n\
\r\n\
--B1\r\n\
Content-Type: multipart/alternative; boundary=\"B2\"\r\n\
\r\n\
--B2\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
\r\n\
Beste Erik,=0D=0A=0D=0AHierbij de offerte. Caf=C3=A9 =E2=82=AC 1.250,00.\r\n\
--B2\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Beste Erik,</p><img src=\"https://tracker.example/p.gif\"><p>Hierbij de offerte.</p>\r\n\
--B2--\r\n\
--B1\r\n\
Content-Type: application/pdf; name=\"offerte.pdf\"\r\n\
Content-Disposition: attachment; filename=\"offerte.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--B1--\r\n";

    #[test]
    fn parses_headers_with_encoded_words() {
        let header_end = RAW.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0) + 4;
        let s = summary_from_headers(key(1), &RAW[..header_end], true, false, Some(1234), None);
        assert_eq!(
            s.from.as_ref().map(|a| a.email.as_str()),
            Some("jan@example.org")
        );
        assert_eq!(
            s.from.as_ref().and_then(|a| a.name.as_deref()),
            Some("Ján de Vriës")
        );
        assert_eq!(s.subject, "Offerte voor hét project");
        assert_eq!(s.to.len(), 2);
        assert_eq!(s.message_id.as_deref(), Some("<abc123@example.org>"));
        assert!(s.has_attachments);
        assert!(s.unread);
        assert_eq!(s.date.map(|d| d.as_second()), Some(1_795_423_320));
        // Thread root = first References entry.
        let expected = imap_thread_id(None, None, &["<root@example.nl>".to_owned()]);
        assert_eq!(s.thread.map(|t| t.id), expected);
    }

    #[test]
    fn parses_full_message() {
        let header_end = RAW.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0) + 4;
        let s = summary_from_headers(key(1), &RAW[..header_end], true, false, None, None);
        let m = parse_full(s, RAW).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            m.text_body
                .as_deref()
                .unwrap_or("")
                .contains("Café € 1.250,00")
        );
        assert!(
            m.html_body
                .as_deref()
                .unwrap_or("")
                .contains("tracker.example")
        );
        assert_eq!(m.reply_to[0].email, "other@evil.example");
        assert_eq!(m.cc[0].email, "boekhouding@example.nl");
        assert_eq!(m.references, vec!["<root@example.nl>", "<mid@example.org>"]);
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].filename.as_deref(), Some("offerte.pdf"));
        assert_eq!(m.attachments[0].mime_type, "application/pdf");
        assert!(
            m.security_headers
                .iter()
                .any(|(n, v)| n.eq_ignore_ascii_case("authentication-results")
                    && v.contains("dkim=pass"))
        );
        assert!(
            m.summary
                .snippet
                .as_deref()
                .unwrap_or("")
                .starts_with("Beste Erik,")
        );
    }

    #[test]
    fn garbage_does_not_panic() {
        for raw in [
            &b""[..],
            b"\xff\xfe\x00garbage",
            b"From: \r\n\r\n",
            b"Content-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\n--x",
        ] {
            let s = summary_from_headers(key(2), raw, false, false, None, None);
            let _ = parse_full(s, raw);
        }
    }

    #[test]
    fn html_to_text_drops_markup_and_does_not_fetch() {
        let t = html_to_text(
            "<p>Hallo <b>wereld</b></p><script>alert(1)</script><img src=\"https://x/y.png\">",
        );
        assert!(t.contains("Hallo"));
        assert!(t.contains("wereld"));
        assert!(!t.contains("<script>"));
    }

    fn draft() -> DraftMessage {
        let a = |e: &str, n: Option<&str>| {
            MailAddress::outgoing(e, n).unwrap_or_else(|e| panic!("{e}"))
        };
        DraftMessage {
            account: acct(),
            from: a("erik@example.nl", Some("Erik van de Blaak")),
            to: vec![a("jan@example.org", Some("Ján de Vriës"))],
            cc: vec![a("info@example.nl", None)],
            bcc: vec![a("archief@example.nl", None), a("JAN@example.org", None)],
            subject: "Re: Offerte voor hét project".into(),
            body_text: "Beste Ján,\nDank!\r\nRegel met bare CR\rhier.\n.\nPunt-regel hierboven."
                .into(),
            origin: DraftOrigin::Reply {
                to: key(1),
                all: false,
            },
            in_reply_to: Some("<abc123@example.org>".into()),
            references: vec!["<root@example.nl>".into(), "<abc123@example.org>".into()],
            attachments: vec![],
        }
    }

    #[test]
    fn draft_copy_keeps_bcc_as_header_and_allows_no_recipients() {
        // `drafts push`: the mail client that sends the draft later reads Bcc from the header.
        let now = Timestamp::from_second(1_800_000_000).unwrap_or_else(|e| panic!("{e}"));
        let raw = build_draft_copy(&draft(), "<draft-1@example.nl>", now)
            .unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8_lossy(&raw);
        assert!(
            text.contains("Bcc: <archief@example.nl>") || text.contains("Bcc: archief@example.nl"),
            "{text}"
        );
        assert!(text.contains("Message-ID: <draft-1@example.nl>"), "{text}");

        let mut empty = draft();
        empty.to.clear();
        empty.cc.clear();
        empty.bcc.clear();
        let raw =
            build_draft_copy(&empty, "<draft-2@example.nl>", now).unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8_lossy(&raw);
        let headers = text
            .split("\r\n\r\n")
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert!(
            !headers.contains("\nto:") && !headers.starts_with("to:"),
            "no placeholder recipient: {text}"
        );
        // Sending still refuses a message without recipients.
        assert!(build_outgoing(&empty, "<act-2@example.nl>", None, now).is_err());
    }

    #[test]
    fn builds_threaded_message_without_bcc_header() {
        let now = Timestamp::from_second(1_800_000_000).unwrap_or_else(|e| panic!("{e}"));
        let out = build_outgoing(
            &draft(),
            "<act-1@example.nl>",
            Some("Erik\r\nvoorbeeld.example"),
            now,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8_lossy(&out.rfc5322);
        assert!(
            !text.to_ascii_lowercase().contains("\nbcc:"),
            "Bcc must not be in headers"
        );
        assert!(!text.contains("archief@example.nl"));
        assert!(text.contains("In-Reply-To: <abc123@example.org>"));
        assert!(text.contains("<root@example.nl>"));
        assert!(text.contains("Message-ID: <act-1@example.nl>"));
        // Every LF is part of CRLF.
        let bytes = &out.rfc5322;
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' {
                assert!(i > 0 && bytes[i - 1] == b'\r', "bare LF at {i}");
            }
            if *b == b'\r' {
                assert!(bytes.get(i + 1) == Some(&b'\n'), "bare CR at {i}");
            }
        }
        // Envelope: to + cc + bcc, deduplicated case-insensitively.
        assert_eq!(
            out.recipients,
            vec!["jan@example.org", "info@example.nl", "archief@example.nl"]
        );
        assert_eq!(out.envelope_from, "erik@example.nl");

        // Roundtrip through the parser: content survives.
        let parsed = MessageParser::default()
            .parse(&out.rfc5322)
            .unwrap_or_else(|| panic!("parse"));
        assert_eq!(parsed.subject(), Some("Re: Offerte voor hét project"));
        let body = parsed.body_text(0).unwrap_or_default();
        assert!(body.contains("Beste Ján,"));
        assert!(body.contains("voorbeeld.example"));
    }

    #[test]
    fn build_rejects_header_injection() {
        let now = Timestamp::from_second(1_800_000_000).unwrap_or_else(|e| panic!("{e}"));
        let mut d = draft();
        d.subject = "Hoi\r\nBcc: evil@example.net".into();
        assert!(build_outgoing(&d, "<a@b.nl>", None, now).is_err());
        let d = draft();
        assert!(build_outgoing(&d, "geen-id", None, now).is_err());
    }
}
