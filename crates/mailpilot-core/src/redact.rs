//! Redaction of secrets and (optionally) personal data.
//!
//! Secret patterns are adapted from AgentShield's `secret-detector` (same author, see
//! docs/adr/0002-hergebruik-agentshield.md). Two levels:
//!
//! * [`redact_secrets`] — always applied to logs, audit records and error text: API keys,
//!   tokens, private keys, passwords in URLs/connection strings, bearer tokens.
//! * [`redact_personal`] — optional, per privacy settings, applied to content handed to AI
//!   clients: e-mail addresses, phone numbers, IBANs, plus everything from
//!   [`redact_secrets`].
//!
//! Automatic redaction never finds everything; documentation says so explicitly.

use regex::Regex;
use std::borrow::Cow;
use std::sync::OnceLock;

struct Pattern {
    kind: &'static str,
    re: Regex,
    /// Capture group holding the secret value (0 = whole match).
    group: usize,
}

fn build(list: &[(&'static str, &str, usize)]) -> Vec<Pattern> {
    list.iter()
        .map(|(kind, re, group)| Pattern {
            kind,
            re: Regex::new(re).unwrap_or_else(|e| panic!("bad builtin regex {kind}: {e}")),
            group: *group,
        })
        .collect()
}

fn secret_patterns() -> &'static [Pattern] {
    static P: OnceLock<Vec<Pattern>> = OnceLock::new();
    P.get_or_init(|| {
        build(&[
            ("private_key", r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----|$)", 0),
            ("anthropic_api_key", r"\bsk-ant-[a-z0-9]{2,10}-[A-Za-z0-9_\-]{20,}", 0),
            ("openai_api_key", r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{20,}", 0),
            ("aws_access_key_id", r"(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b", 0),
            ("github_token", r"(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{22,255})\b", 0),
            ("gitlab_token", r"glpat-[A-Za-z0-9_\-]{20,}\b", 0),
            ("slack_token", r"xox[abposr]-[A-Za-z0-9\-]{10,}\b", 0),
            ("stripe_key", r"(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}\b", 0),
            ("google_api_key", r"AIza[0-9A-Za-z_\-]{35}\b", 0),
            ("google_oauth_token", r"\bya29\.[0-9A-Za-z_.\-]{20,}", 0),
            // Authorization code in the OAuth loopback redirect (`code=4/0A...`).
            ("google_auth_code", r"\b4/[0-9A-Za-z_\-]{20,}", 0),
            // SASL XOAUTH2 initial response: base64 of "user=...\x01auth=Bearer ...".
            ("xoauth2", r"\bdXNlcj[0-9A-Za-z+/]{20,}={0,2}", 0),
            ("oauth_param", r"(?i)\b(?:code_verifier|code|id_token)=([0-9A-Za-z_.~/\-]{16,})", 1),
            ("google_refresh_token", r"\b1//[0-9A-Za-z_\-]{30,}", 0),
            ("google_client_secret", r"\bGOCSPX-[0-9A-Za-z_\-]{20,}", 0),
            ("jwt", r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}", 0),
            ("bearer_token", r"(?i)\bbearer\s+([A-Za-z0-9._~+/\-]{20,}=*)", 1),
            ("basic_auth_url", r"\b[a-z][a-z0-9+.\-]*://[^\s:/@]+:([^\s@/]{3,})@", 1),
            // Quoted values may contain spaces; unquoted run until whitespace (commas and
            // semicolons can be part of a password, so over-redaction is preferred).
            ("password_kv", r#"(?i)\b(?:password|passwd|pwd|wachtwoord|client_secret|refresh_token|access_token)\b["']?\s*[=:]\s*"([^"\r\n]+)""#, 1),
            ("password_kv", r#"(?i)\b(?:password|passwd|pwd|wachtwoord|client_secret|refresh_token|access_token)\b["']?\s*[=:]\s*'([^'\r\n]+)'"#, 1),
            ("password_kv", r#"(?i)\b(?:password|passwd|pwd|wachtwoord|client_secret|refresh_token|access_token)\b["']?\s*[=:]\s*([^\s"'\[][^\s"']*)"#, 1),
        ])
    })
}

fn personal_patterns() -> &'static [Pattern] {
    static P: OnceLock<Vec<Pattern>> = OnceLock::new();
    P.get_or_init(|| {
        build(&[
            // IBAN: country code, 2 check digits, 11-30 alphanumerics (optionally grouped).
            ("iban", r"\b[A-Z]{2}[0-9]{2}(?:[ ]?[A-Z0-9]{4}){2,7}(?:[ ]?[A-Z0-9]{1,4})?\b", 0),
            ("email", r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b", 0),
            // Phone numbers: international (+31 ...) or Dutch national (06-..., 010-...).
            ("phone", r"(?:\+|00)[1-9][0-9]{0,2}[ \-]?(?:\(0\)[ \-]?)?[0-9](?:[ \-]?[0-9]){6,12}\b|\b0[1-9](?:[ \-]?[0-9]){8}\b", 0),
        ])
    })
}

fn apply<'a>(text: &'a str, patterns: &[Pattern]) -> Cow<'a, str> {
    let mut out: Cow<'a, str> = Cow::Borrowed(text);
    for p in patterns {
        if !p.re.is_match(&out) {
            continue;
        }
        let replaced =
            p.re.replace_all(&out, |c: &regex::Captures<'_>| {
                let whole = c.get(0).map(|m| m.as_str()).unwrap_or_default();
                match c.get(p.group) {
                    Some(g) if p.group != 0 => {
                        let start = g.start() - c.get(0).map(|m| m.start()).unwrap_or(0);
                        let end = start + g.as_str().len();
                        format!(
                            "{}[VERWIJDERD:{}]{}",
                            &whole[..start],
                            p.kind,
                            &whole[end..]
                        )
                    }
                    _ => format!("[VERWIJDERD:{}]", p.kind),
                }
            })
            .into_owned();
        out = Cow::Owned(replaced);
    }
    out
}

/// Replace credentials with `[VERWIJDERD:<kind>]`.
pub fn redact_secrets(text: &str) -> Cow<'_, str> {
    apply(text, secret_patterns())
}

/// Secrets plus e-mail addresses, phone numbers and IBANs.
pub fn redact_personal(text: &str) -> String {
    let s = redact_secrets(text);
    apply(&s, personal_patterns()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // All values below are synthetic test data.

    #[test]
    fn redacts_tokens() {
        let t = "token ya29.a0AfH6SMBxxxxxxxxxxxxxxxxxxxxxxxx en refresh 1//0gabcdefghijklmnopqrstuvwxyz0123456789";
        let r = redact_secrets(t);
        assert!(!r.contains("ya29.a0"));
        assert!(!r.contains("1//0gabc"));
        assert!(r.contains("[VERWIJDERD:google_oauth_token]"));
    }

    #[test]
    fn redacts_password_values_keeping_key() {
        let r = redact_secrets("password=Sup3rGeheim! en wachtwoord: hunter22");
        assert_eq!(
            r,
            "password=[VERWIJDERD:password_kv] en wachtwoord: [VERWIJDERD:password_kv]"
        );
    }

    #[test]
    fn redacts_url_credentials() {
        let r = redact_secrets("imaps://erik:geheim123@mail.example.com");
        assert_eq!(
            r,
            "imaps://erik:[VERWIJDERD:basic_auth_url]@mail.example.com"
        );
    }

    #[test]
    fn personal_data() {
        let r = redact_personal(
            "Mail jan@example.nl, bel 06-12345678 of +31 20 123 4567, IBAN NL91 ABNA 0417 1643 00.",
        );
        assert!(!r.contains("jan@example.nl"));
        assert!(!r.contains("06-12345678"));
        assert!(!r.contains("123 4567"));
        assert!(!r.contains("0417"));
        assert!(r.contains("[VERWIJDERD:email]"));
        assert!(r.contains("[VERWIJDERD:iban]"));
    }

    #[test]
    fn leaves_normal_text_alone() {
        let t = "De vergadering is om 10:30 in zaal 2. Factuur 2026-114 bedraagt € 1.250,00.";
        assert_eq!(redact_secrets(t), t);
        assert_eq!(redact_personal(t), t);
    }
}
