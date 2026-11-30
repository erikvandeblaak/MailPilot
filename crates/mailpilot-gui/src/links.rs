//! Links in the opened message (GUI_DESIGN § 4, decision D4).
//!
//! Rust finds the web addresses in the plain text that is shown (HTML mail becomes text with
//! its addresses as footnotes), and keeps the list of the open message itself. The page only
//! ever says "open link number N of message X"; Rust opens nothing that is not in that list,
//! only `http`/`https`, and only in the trusted window. The page shows the real domain and asks
//! for confirmation first; nothing is opened by a click inside the mail text.

use crate::commands::{AppState, nl};
use serde::Serialize;
use tauri::State;

/// At most this many links per message are listed.
pub const MAX_LINKS: usize = 100;
/// Longer addresses are not listed (they cannot be checked by reading them anyway).
pub const MAX_URL_CHARS: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    /// The address exactly as the browser will receive it (normalised by `url`).
    pub url: String,
    /// The real host, in ASCII (an international domain shows as `xn--…`).
    pub domain: String,
    /// Plain `http`: not encrypted.
    pub insecure: bool,
    /// The host is an international domain name (can imitate a familiar name).
    pub idn: bool,
    /// The address has text before an `@` (`https://bank.example@other.example/`): the real
    /// domain is the part after it.
    pub userinfo: bool,
    /// The host is a bare IP address instead of a name.
    pub ip: bool,
}

/// The links of the message the app has open: (message id, links). Only Rust writes it.
pub type OpenLinks = std::sync::Mutex<Option<(String, Vec<Link>)>>;

/// At most this many candidate addresses are examined per message (invalid ones and
/// duplicates included), so a crafted mail cannot make the scan expensive.
pub const MAX_CANDIDATES: usize = 1000;

/// Find `http`/`https` addresses in plain text, in order, without duplicates.
///
/// One pass over the text: every byte is looked at a bounded number of times, whatever the
/// input (security review 2026-11-30, finding 1).
pub fn extract(text: &str) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut pos = 0;
    let mut examined = 0;
    while out.len() < MAX_LINKS && examined < MAX_CANDIDATES {
        // The next "http" only: the search never runs past it.
        let Some(i) = lower.get(pos..).and_then(|rest| rest.find("http")) else {
            break;
        };
        let start = pos + i;
        let rest = &lower[start..];
        if !(rest.starts_with("https://") || rest.starts_with("http://")) {
            pos = start + 4;
            continue;
        }
        examined += 1;
        let end = text[start..]
            .char_indices()
            .find(|(_, c)| ends_url(*c))
            .map_or(text.len(), |(i, _)| start + i);
        pos = end.max(start + 4);
        let raw = &text[start..end];
        // Far too long to check by reading it: not listed, and not trimmed either.
        if raw.len() > MAX_URL_CHARS * 4 {
            continue;
        }
        if let Some(link) = parse(trim_trailing(raw))
            && !out.iter().any(|l| l.url == link.url)
        {
            out.push(link);
        }
    }
    out
}

/// For a shortened text: leave out the last word, which may be an address cut in half
/// (security review finding 4).
pub fn without_cut_tail(text: &str) -> &str {
    match text.trim_end().rfind(char::is_whitespace) {
        Some(i) => &text[..i],
        None => "",
    }
}

fn ends_url(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '\'' | '`' | '[' | ']' | '{' | '}' | '|' | '\\' | '^')
        // Direction overrides and invisible characters: they make an address look different
        // from what it is.
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Drop punctuation that ends a sentence rather than the address; keep a closing parenthesis
/// that belongs to the address (`…/Foo_(bar)`). Parentheses are counted once.
fn trim_trailing(s: &str) -> &str {
    let mut s = s;
    let opens = s.matches('(').count();
    let mut closes = s.matches(')').count();
    while let Some(last) = s.chars().last() {
        let drop = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' => true,
            ')' => opens < closes,
            _ => false,
        };
        if !drop {
            break;
        }
        if last == ')' {
            closes -= 1;
        }
        s = &s[..s.len() - last.len_utf8()];
    }
    s
}

fn parse(candidate: &str) -> Option<Link> {
    if candidate.chars().count() > MAX_URL_CHARS {
        return None;
    }
    let u = url::Url::parse(candidate).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host()?;
    let domain = u.host_str()?.to_owned();
    let ip = !matches!(host, url::Host::Domain(_));
    let url = u.as_str().to_owned();
    if url.chars().count() > MAX_URL_CHARS {
        return None;
    }
    Some(Link {
        insecure: u.scheme() == "http",
        idn: domain.split('.').any(|l| l.starts_with("xn--")),
        userinfo: !u.username().is_empty() || u.password().is_some(),
        ip,
        domain,
        url,
    })
}

/// Remember the links of the message that was just opened (called by `read_message`).
pub fn remember(state: &AppState, id: &str, links: &[Link]) {
    if let Ok(mut g) = state.open_links.lock() {
        *g = Some((id.to_owned(), links.to_vec()));
    }
}

/// The link the user confirmed: only one from the list Rust made for the open message.
fn chosen(open: &Option<(String, Vec<Link>)>, id: &str, index: usize, url: &str) -> Option<Link> {
    let (open_id, links) = open.as_ref()?;
    if open_id != id {
        return None;
    }
    links.get(index).filter(|l| l.url == url).cloned()
}

/// Open a link of the open message in the default browser, after the user confirmed it in
/// the app. The page passes the address it showed; it must match exactly.
#[tauri::command]
pub fn open_link(
    state: State<'_, AppState>,
    id: String,
    index: usize,
    url: String,
) -> Result<(), String> {
    // Refused in limited mode (an app started from an AI agent only reads).
    state.svc_for_changes()?;
    let link = {
        let g = state
            .open_links
            .lock()
            .map_err(|_| "Interne fout: de linklijst is niet beschikbaar.".to_owned())?;
        chosen(&g, &id, index, &url)
    }
    .ok_or_else(|| {
        "Deze link hoort niet bij het geopende bericht; er is niets geopend.".to_owned()
    })?;
    #[cfg(feature = "selftest")]
    if state.selftest_ui {
        // The UI self-test checks the whole path up to here but never starts a browser.
        crate::selftest_ui::record_opened_link(&link.url);
        return Ok(());
    }
    open::that_detached(&link.url).map_err(|e| {
        nl(mailpilot_core::MailPilotError::internal(format!(
            "De browser kon niet worden gestart: {e}"
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<String> {
        extract(text).into_iter().map(|l| l.url).collect()
    }

    #[test]
    fn finds_addresses_in_plain_text_and_footnotes() {
        let t = "Zie https://www.example.com/pad?a=1&b=2. En [Klik hier][1]\n\n[1]: http://shop.example/actie";
        assert_eq!(
            urls(t),
            vec![
                "https://www.example.com/pad?a=1&b=2",
                "http://shop.example/actie"
            ]
        );
    }

    #[test]
    fn sentence_punctuation_is_not_part_of_the_address() {
        assert_eq!(
            urls("(zie https://example.com/a), of https://example.com/b!"),
            vec!["https://example.com/a", "https://example.com/b"]
        );
        // A parenthesis that belongs to the address stays.
        assert_eq!(
            urls("https://en.example.org/wiki/Foo_(bar)."),
            vec!["https://en.example.org/wiki/Foo_(bar)"]
        );
        assert_eq!(
            urls("<https://example.com/x>"),
            vec!["https://example.com/x"]
        );
    }

    #[test]
    fn only_http_and_https_are_links() {
        assert!(
            urls("javascript:alert(1) file:///C:/x mailto:a@example.com ftp://example.com")
                .is_empty()
        );
        assert!(urls("https:// en http://").is_empty());
    }

    #[test]
    fn duplicates_are_listed_once_and_the_list_is_bounded() {
        assert_eq!(urls("https://a.example https://a.example").len(), 1);
        let many: String = (0..150).map(|i| format!("https://h{i}.example ")).collect();
        assert_eq!(extract(&many).len(), MAX_LINKS);
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL_CHARS));
        assert!(extract(&long).is_empty());
    }

    #[test]
    fn the_real_domain_and_warnings_are_reported() {
        let l = &extract("https://bank.example@evil.example/login")[0];
        assert_eq!(l.domain, "evil.example");
        assert!(l.userinfo);
        let l = &extract("http://192.0.2.7/x")[0];
        assert!(l.ip && l.insecure);
        let l = &extract("https://pаypal.example/")[0]; // Cyrillic 'а'
        assert!(l.idn, "{l:?}");
        assert!(l.domain.starts_with("xn--"), "{}", l.domain);
        let l = &extract("https://WWW.Example.COM/Pad")[0];
        assert_eq!(l.domain, "www.example.com");
        assert!(!l.insecure && !l.idn && !l.userinfo && !l.ip);
    }

    #[test]
    fn hostile_text_cannot_smuggle_another_address() {
        // Quotes, angle brackets and control characters end the address.
        assert_eq!(
            urls("https://ok.example/\"onclick=x https://ok.example/\u{202e}gpj.exe"),
            vec!["https://ok.example/"]
        );
        // Spaces inside are impossible: the browser gets exactly the normalised address.
        let l = &extract("https://ok.example/a%20b")[0];
        assert_eq!(l.url, "https://ok.example/a%20b");
    }

    #[test]
    fn crafted_text_cannot_make_the_scan_slow() {
        // Inputs that took seconds to hours before (review finding 1), at the 2 MB body limit.
        let parens = format!("https://a.example/{}", ")".repeat(2_000_000));
        let prefixes = "http:// ".repeat(250_000);
        let near_misses = "httpx ".repeat(330_000);
        let invalid = "https://[ ".repeat(200_000);
        for text in [parens, prefixes, near_misses, invalid] {
            let t = std::time::Instant::now();
            let _ = extract(&text);
            assert!(
                t.elapsed().as_secs() < 2,
                "{:?} for {} bytes",
                t.elapsed(),
                text.len()
            );
        }
    }

    #[test]
    fn the_scan_examines_a_bounded_number_of_candidates() {
        let mut text = "https://x.example/ ".repeat(MAX_CANDIDATES + 10);
        text.push_str("https://late.example/");
        // Duplicates count as examined: the late, unique address is not reached.
        assert_eq!(urls(&text), vec!["https://x.example/"]);
    }

    #[test]
    fn a_cut_address_at_the_end_of_a_shortened_text_is_left_out() {
        let t = "Zie https://bank.example/ en https://bank.example/pa";
        assert_eq!(urls(without_cut_tail(t)), vec!["https://bank.example/"]);
        assert_eq!(without_cut_tail("https://only.example/x"), "");
    }

    #[test]
    fn only_a_listed_link_of_the_open_message_can_be_chosen() {
        let links = extract("https://a.example/ https://b.example/");
        let open = Some(("acc:1".to_owned(), links));
        assert_eq!(
            chosen(&open, "acc:1", 1, "https://b.example/").map(|l| l.domain),
            Some("b.example".into())
        );
        // Wrong message, wrong index, other address, nothing open: refused.
        assert!(chosen(&open, "acc:2", 1, "https://b.example/").is_none());
        assert!(chosen(&open, "acc:1", 0, "https://b.example/").is_none());
        assert!(chosen(&open, "acc:1", 5, "https://b.example/").is_none());
        assert!(chosen(&open, "acc:1", 1, "https://evil.example/").is_none());
        assert!(chosen(&None, "acc:1", 0, "https://a.example/").is_none());
    }
}
