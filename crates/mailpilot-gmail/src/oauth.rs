//! OAuth 2.0 for installed applications (RFC 8252) with PKCE S256 (RFC 7636) and a
//! loopback redirect on 127.0.0.1 — as documented by Google for desktop apps.
//!
//! * The user's own Google Cloud OAuth client ("Desktop app") is used; its JSON file is
//!   read from disk. Google documents installed-app client secrets as non-confidential.
//! * The refresh token is returned to the caller, which stores it in the OS keyring. It
//!   is never logged, printed or written to configuration.
//! * The loopback listener only accepts a redirect with the expected random `state`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mailpilot_core::{MailPilotError, Result};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

pub const SCOPE_READONLY: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub const SCOPE_COMPOSE: &str = "https://www.googleapis.com/auth/gmail.compose";
pub const SCOPE_MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";

/// Least-privilege scope sets per required capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Read and search only (Observer Mode).
    ReadOnly,
    /// Read + drafts (Draft Mode). Note: `gmail.compose` technically also permits sending;
    /// MailPilot's policy still blocks it.
    Compose,
    /// Read, drafts, send, labels, archive, trash (Approval Mode).
    Modify,
}

impl Access {
    pub fn scopes(self) -> &'static [&'static str] {
        match self {
            Access::ReadOnly => &[SCOPE_READONLY],
            Access::Compose => &[SCOPE_READONLY, SCOPE_COMPOSE],
            Access::Modify => &[SCOPE_MODIFY],
        }
    }

    pub fn label_nl(self) -> &'static str {
        match self {
            Access::ReadOnly => "alleen lezen (gmail.readonly)",
            Access::Compose => "lezen en concepten (gmail.readonly + gmail.compose)",
            Access::Modify => "lezen, concepten, verzenden en ordenen (gmail.modify)",
        }
    }

    pub fn allows_modify(self) -> bool {
        matches!(self, Access::Modify)
    }

    pub fn allows_drafts(self) -> bool {
        !matches!(self, Access::ReadOnly)
    }
}

/// The relevant part of the downloaded client JSON (`{"installed": {...}}`).
#[derive(Debug, Clone, Deserialize)]
pub struct OAuthClient {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
}

#[derive(Deserialize)]
struct ClientFile {
    installed: Option<OAuthClient>,
}

impl OAuthClient {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            MailPilotError::config(format!(
                "OAuth-clientbestand {} kan niet worden gelezen: {e}",
                path.display()
            ))
        })?;
        let f: ClientFile = serde_json::from_str(&text).map_err(|_| {
            MailPilotError::config("Het OAuth-clientbestand is ongeldig.").with_hint(
                "Download het JSON-bestand van een OAuth-client van het type 'Desktop app'.",
            )
        })?;
        let c = f.installed.ok_or_else(|| {
            MailPilotError::config("Dit is geen OAuth-client van het type 'Desktop app'.").with_hint("Maak in Google Cloud een client van het type 'Desktop app' (zie docs/GMAIL_SETUP.md).")
        })?;
        if c.client_id.is_empty() || !c.client_id.ends_with(".apps.googleusercontent.com") {
            return Err(MailPilotError::config(
                "De client-id in het OAuth-bestand is ongeldig.",
            ));
        }
        Ok(c)
    }
}

fn random_token(bytes: usize) -> String {
    let mut out = Vec::with_capacity(bytes);
    while out.len() < bytes {
        out.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    out.truncate(bytes);
    URL_SAFE_NO_PAD.encode(out)
}

/// PKCE verifier (RFC 7636: 43–128 unreserved characters) and its S256 challenge.
pub fn pkce_pair() -> (SecretString, String) {
    let verifier = random_token(48); // 64 characters
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (SecretString::from(verifier), challenge)
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn auth_url(
    client: &OAuthClient,
    redirect: &str,
    scopes: &[&str],
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
) -> String {
    let scope = scopes.join(" ");
    let mut pairs = vec![
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", scope.as_str()),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ];
    if let Some(h) = login_hint {
        pairs.push(("login_hint", h));
    }
    format!("{AUTH_URL}?{}", form_encode(&pairs))
}

/// Parse `GET /?code=..&state=.. HTTP/1.1` from a loopback request.
pub fn parse_redirect(request: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let line = request.lines().next()?;
    let path = line.strip_prefix("GET ")?.split(' ').next()?;
    let query = path.split_once('?').map(|(_, q)| q)?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let v = url_decode(v);
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            _ => {}
        }
    }
    Some((code, state, error))
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16)
                {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Tokens from the code exchange.
pub struct Tokens {
    pub access_token: SecretString,
    pub refresh_token: SecretString,
    pub expires_in: Duration,
}

/// Run the interactive flow: open the consent page, wait for the loopback redirect,
/// exchange the code. `open` receives the URL (open the browser and/or print it).
pub async fn authorize(
    http: &reqwest::Client,
    client: &OAuthClient,
    access: Access,
    login_hint: Option<&str>,
    open: impl FnOnce(&str),
    timeout: Duration,
) -> Result<Tokens> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| {
            MailPilotError::internal(format!(
                "Lokale poort voor de aanmelding kan niet worden geopend: {e}"
            ))
        })?;
    let port = listener
        .local_addr()
        .map_err(|e| MailPilotError::internal(e.to_string()))?
        .port();
    let redirect = format!("http://127.0.0.1:{port}");
    let (verifier, challenge) = pkce_pair();
    let state = random_token(24);
    open(&auth_url(
        client,
        &redirect,
        access.scopes(),
        &challenge,
        &state,
        login_hint,
    ));

    let wait = async {
        loop {
            let (mut sock, peer) = listener
                .accept()
                .await
                .map_err(|e| MailPilotError::internal(e.to_string()))?;
            if !peer.ip().is_loopback() {
                continue;
            }
            let mut buf = vec![0u8; 8192];
            let n = tokio::time::timeout(Duration::from_secs(10), sock.read(&mut buf))
                .await
                .unwrap_or(Ok(0))
                .unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let Some((code, st, err)) = parse_redirect(&req) else {
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                continue;
            };
            if st.as_deref() != Some(state.as_str()) {
                let _ = sock.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue; // not our flow (or a forged redirect): keep waiting
            }
            let (status, body) = if err.is_some() || code.is_none() {
                (
                    "400 Bad Request",
                    "Aanmelding geweigerd of mislukt. U kunt dit venster sluiten en terugkeren naar MailPilot.",
                )
            } else {
                (
                    "200 OK",
                    "Aanmelding gelukt. U kunt dit venster sluiten en terugkeren naar MailPilot.",
                )
            };
            let html = format!(
                "<!doctype html><meta charset=\"utf-8\"><title>MailPilot</title><p style=\"font-family:sans-serif\">{body}</p>"
            );
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                html.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
            return match (code, err) {
                (Some(c), None) => Ok(SecretString::from(c)),
                (_, Some(e)) => Err(MailPilotError::auth(format!(
                    "Google meldt: {}",
                    mailpilot_core::sanitize::for_terminal_line(&e, 100)
                ))),
                _ => Err(MailPilotError::auth("Geen autorisatiecode ontvangen.")),
            };
        }
    };
    let code = tokio::time::timeout(timeout, wait)
        .await
        .map_err(|_| MailPilotError::auth("De aanmelding is niet binnen de tijd afgerond."))??;

    let mut form: Vec<(&str, &str)> = vec![
        ("code", code.expose_secret()),
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", verifier.expose_secret()),
    ];
    if let Some(s) = &client.client_secret {
        form.push(("client_secret", s.as_str()));
    }
    let t = token_request(http, TOKEN_URL, &form).await?;
    let refresh = t.refresh_token.ok_or_else(|| {
        MailPilotError::auth("Google gaf geen vernieuwingstoken terug.").with_hint(
            "Trek de toegang in via myaccount.google.com/permissions en probeer opnieuw.",
        )
    })?;
    Ok(Tokens {
        access_token: SecretString::from(t.access_token.unwrap_or_default()),
        refresh_token: SecretString::from(refresh),
        expires_in: Duration::from_secs(t.expires_in.unwrap_or(3600)),
    })
}

async fn token_request(
    http: &reqwest::Client,
    url: &str,
    form: &[(&str, &str)],
) -> Result<TokenResponseOk> {
    let resp = http
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_encode(form))
        .send()
        .await
        .map_err(|e| {
            MailPilotError::network("Google is niet bereikbaar.")
                .with_cause(mailpilot_core::redact::redact_secrets(&e.to_string()).into_owned())
        })?;
    let status = resp.status();
    let t: TokenResponse = resp.json().await.map_err(|_| {
        MailPilotError::provider("Onverwacht antwoord van Google bij het ophalen van een token.")
    })?;
    if let Some(err) = t.error {
        let e = MailPilotError::auth(format!(
            "Google weigerde de autorisatie ({}).",
            mailpilot_core::sanitize::for_terminal_line(&err, 60)
        ))
        .with_cause(mailpilot_core::sanitize::for_terminal_line(
            &t.error_description.unwrap_or_default(),
            200,
        ));
        return Err(if err == "invalid_grant" {
            e.with_hint("De toegang is verlopen of ingetrokken. Autoriseer opnieuw met 'mailpilot accounts add-gmail'.")
                .with_hint("Bij een Google Cloud-project in de status 'Testing' verlopen tokens na 7 dagen; gebruik 'Personal' of 'In production' (zie docs/GMAIL_SETUP.md).")
        } else {
            e
        });
    }
    if !status.is_success() {
        return Err(MailPilotError::auth(format!(
            "Tokenaanvraag mislukt (HTTP {status})."
        )));
    }
    Ok(TokenResponseOk {
        access_token: t.access_token,
        refresh_token: t.refresh_token,
        expires_in: t.expires_in,
    })
}

struct TokenResponseOk {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

/// Exchange a refresh token for a fresh access token.
pub async fn refresh(
    http: &reqwest::Client,
    token_url: &str,
    client: &OAuthClient,
    refresh_token: &SecretString,
) -> Result<(SecretString, Duration)> {
    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", client.client_id.as_str()),
        ("refresh_token", refresh_token.expose_secret()),
        ("grant_type", "refresh_token"),
    ];
    if let Some(s) = &client.client_secret {
        form.push(("client_secret", s.as_str()));
    }
    let t = token_request(http, token_url, &form).await?;
    let at = t
        .access_token
        .ok_or_else(|| MailPilotError::auth("Google gaf geen toegangstoken terug."))?;
    Ok((
        SecretString::from(at),
        Duration::from_secs(t.expires_in.unwrap_or(3600)),
    ))
}

/// The e-mail address of the account that was actually authorised (Gmail profile).
pub async fn profile_email(http: &reqwest::Client, access_token: &SecretString) -> Result<String> {
    #[derive(Deserialize)]
    struct Profile {
        #[serde(rename = "emailAddress")]
        email_address: String,
    }
    let r = http
        .get(format!("{}/profile", crate::api::API_BASE))
        .bearer_auth(access_token.expose_secret())
        .send()
        .await
        .map_err(|_| MailPilotError::network("Gmail is niet bereikbaar."))?;
    if !r.status().is_success() {
        return Err(MailPilotError::auth(format!(
            "Gmail-profiel kan niet worden gelezen (HTTP {}).",
            r.status()
        )));
    }
    let p: Profile = r
        .json()
        .await
        .map_err(|_| MailPilotError::provider("Onverwacht antwoord van Gmail."))?;
    Ok(p.email_address)
}

/// Revoke a token at Google (best effort, used when removing an account).
pub async fn revoke(http: &reqwest::Client, token: &SecretString) -> Result<()> {
    let r = http
        .post(REVOKE_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_encode(&[("token", token.expose_secret())]))
        .send()
        .await
        .map_err(|_| {
            MailPilotError::network("Google is niet bereikbaar om de toegang in te trekken.")
        })?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err(MailPilotError::provider(format!(
            "Intrekken mislukt (HTTP {}).",
            r.status()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_is_rfc7636_s256() {
        let (v, c) = pkce_pair();
        let v = v.expose_secret();
        assert!((43..=128).contains(&v.len()));
        assert!(
            v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        );
        assert_eq!(c, URL_SAFE_NO_PAD.encode(Sha256::digest(v.as_bytes())));
        // RFC 7636 appendix B test vector.
        assert_eq!(
            URL_SAFE_NO_PAD.encode(Sha256::digest(
                b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
            )),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn auth_url_has_required_parameters() {
        let c = OAuthClient {
            client_id: "123-abc.apps.googleusercontent.com".into(),
            client_secret: None,
        };
        let u = auth_url(
            &c,
            "http://127.0.0.1:5555",
            Access::Modify.scopes(),
            "CH",
            "ST",
            Some("erik@example.com"),
        );
        assert!(u.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        for p in [
            "client_id=123-abc.apps.googleusercontent.com",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A5555",
            "response_type=code",
            "code_challenge=CH",
            "code_challenge_method=S256",
            "state=ST",
            "scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fgmail.modify",
            "login_hint=erik%40example.com",
        ] {
            assert!(u.contains(p), "missing {p} in {u}");
        }
    }

    #[test]
    fn redirect_parsing() {
        let r = parse_redirect(
            "GET /?state=ST&code=4%2F0Abc-def&scope=x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        assert_eq!(
            r,
            Some((Some("4/0Abc-def".into()), Some("ST".into()), None))
        );
        let r = parse_redirect("GET /?error=access_denied&state=ST HTTP/1.1\r\n\r\n");
        assert_eq!(
            r,
            Some((None, Some("ST".into()), Some("access_denied".into())))
        );
        assert_eq!(parse_redirect("GET /favicon.ico HTTP/1.1\r\n"), None);
        assert_eq!(parse_redirect("POST /?code=x HTTP/1.1\r\n"), None);
    }

    #[test]
    fn client_file_validation() {
        let dir = std::env::temp_dir().join(format!("mp-oauth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let ok = dir.join("ok.json");
        std::fs::write(&ok, r#"{"installed":{"client_id":"1-x.apps.googleusercontent.com","client_secret":"GOCSPX-fictief","redirect_uris":["http://localhost"]}}"#).unwrap_or_else(|e| panic!("{e}"));
        assert!(OAuthClient::load(&ok).is_ok());
        let web = dir.join("web.json");
        std::fs::write(
            &web,
            r#"{"web":{"client_id":"1-x.apps.googleusercontent.com"}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(OAuthClient::load(&web).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scopes_are_least_privilege() {
        assert_eq!(Access::ReadOnly.scopes(), &[SCOPE_READONLY]);
        assert!(!Access::ReadOnly.allows_drafts());
        assert!(Access::Compose.allows_drafts() && !Access::Compose.allows_modify());
        assert!(
            !Access::Modify
                .scopes()
                .contains(&"https://mail.google.com/"),
            "never full access"
        );
    }
}
