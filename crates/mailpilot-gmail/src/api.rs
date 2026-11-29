//! Minimal Gmail REST client (users.me) with token refresh and safe retries.
//!
//! * TLS: the same rustls configuration as IMAP/SMTP (ring + OS trust store).
//! * Retries (429, 5xx, 403 rate limit) with exponential backoff and jitter — only for
//!   idempotent requests. `messages.send` and `drafts.create` are never retried.
//! * A 401 triggers one token refresh.

use crate::oauth::{self, OAuthClient};
use mailpilot_core::{ErrorKind, MailPilotError, Result};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const API_BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";

#[async_trait::async_trait]
pub trait RefreshTokenSource: Send + Sync {
    async fn refresh_token(&self) -> Result<SecretString>;
}

pub struct GmailApi {
    http: reqwest::Client,
    base: String,
    token_url: String,
    client: OAuthClient,
    refresh: Arc<dyn RefreshTokenSource>,
    token: Mutex<Option<(SecretString, Instant)>>,
}

/// Outcome of a non-retried send-type request.
pub enum SendResult<T> {
    Ok(T),
    /// The server answered with an error: the request was not carried out.
    Rejected(String),
    /// No (complete) answer: the request may or may not have been carried out.
    Unknown(String),
}

pub fn http_client(timeout: Duration) -> Result<reqwest::Client> {
    let mut cfg = (*mailpilot_imap::tls::client_config()?).clone();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    reqwest::Client::builder()
        .tls_backend_preconfigured(cfg)
        .timeout(timeout)
        .user_agent(concat!("MailPilot/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| MailPilotError::internal(format!("HTTP-client kan niet worden gemaakt: {e}")))
}

#[derive(Deserialize)]
struct ApiErrorBody {
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    errors: Vec<ApiErrorItem>,
}

#[derive(Deserialize)]
struct ApiErrorItem {
    #[serde(default)]
    reason: String,
}

fn map_status(status: u16, body: &str) -> MailPilotError {
    let parsed: Option<ApiError> = serde_json::from_str::<ApiErrorBody>(body)
        .ok()
        .and_then(|b| b.error);
    let msg = parsed
        .as_ref()
        .map(|e| {
            mailpilot_core::sanitize::for_terminal_line(
                &mailpilot_core::redact::redact_secrets(&e.message),
                200,
            )
        })
        .unwrap_or_default();
    match status {
        401 => MailPilotError::auth("Gmail weigert de toegang (token ongeldig).").with_hint("Autoriseer opnieuw met 'mailpilot accounts add-gmail'."),
        403 => MailPilotError::new(ErrorKind::Authorization, format!("Gmail staat deze actie niet toe: {msg}"))
            .with_hint("Mogelijk heeft MailPilot voor deze modus meer rechten nodig; autoriseer opnieuw met het juiste toegangsniveau."),
        404 => MailPilotError::not_found("Niet gevonden bij Gmail (mogelijk verwijderd of verplaatst)."),
        429 => MailPilotError::provider("Gmail-limiet bereikt; probeer het later opnieuw."),
        s => MailPilotError::provider(format!("Gmail-fout (HTTP {s}): {msg}")),
    }
}

fn retryable(status: u16, body: &str) -> bool {
    match status {
        429 | 500 | 502 | 503 | 504 => true,
        403 => serde_json::from_str::<ApiErrorBody>(body)
            .ok()
            .and_then(|b| b.error)
            .is_some_and(|e| {
                e.errors
                    .iter()
                    .any(|i| i.reason == "rateLimitExceeded" || i.reason == "userRateLimitExceeded")
            }),
        _ => false,
    }
}

fn jitter_ms() -> u64 {
    u64::from(uuid::Uuid::new_v4().as_bytes()[0]) * 2
}

impl GmailApi {
    pub fn new(
        http: reqwest::Client,
        client: OAuthClient,
        refresh: Arc<dyn RefreshTokenSource>,
    ) -> Self {
        Self::with_endpoints(
            http,
            client,
            refresh,
            API_BASE.into(),
            oauth::TOKEN_URL.into(),
        )
    }

    /// Custom endpoints (tests run against a local mock server).
    pub fn with_endpoints(
        http: reqwest::Client,
        client: OAuthClient,
        refresh: Arc<dyn RefreshTokenSource>,
        base: String,
        token_url: String,
    ) -> Self {
        Self {
            http,
            base,
            token_url,
            client,
            refresh,
            token: Mutex::new(None),
        }
    }

    async fn access_token(&self, force: bool) -> Result<SecretString> {
        let mut g = self.token.lock().await;
        if !force
            && let Some((t, exp)) = g.as_ref()
            && Instant::now() + Duration::from_secs(60) < *exp
        {
            return Ok(t.clone());
        }
        let rt = self.refresh.refresh_token().await?;
        let (at, ttl) = oauth::refresh(&self.http, &self.token_url, &self.client, &rt).await?;
        *g = Some((at.clone(), Instant::now() + ttl));
        Ok(at)
    }

    async fn send_once(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&serde_json::Value>,
        force_refresh: bool,
    ) -> Result<std::result::Result<(u16, String), String>> {
        let token = self.access_token(force_refresh).await?;
        let mut req = self
            .http
            .request(method, format!("{}{}", self.base, path))
            .bearer_auth(token.expose_secret())
            .query(query);
        if let Some(b) = body {
            req = req.json(b);
        }
        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                match resp.text().await {
                    Ok(t) => Ok(Ok((status, t))),
                    Err(e) => Ok(Err(
                        mailpilot_core::redact::redact_secrets(&e.to_string()).into_owned()
                    )),
                }
            }
            Err(e) => Ok(Err(
                mailpilot_core::redact::redact_secrets(&e.to_string()).into_owned()
            )),
        }
    }

    /// Idempotent request with refresh-on-401 and bounded retries.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&serde_json::Value>,
    ) -> Result<T> {
        let mut refreshed = false;
        let mut delay = Duration::from_secs(1);
        for attempt in 0..4 {
            match self
                .send_once(method.clone(), path, query, body, false)
                .await?
            {
                Ok((401, _)) if !refreshed => {
                    refreshed = true;
                    self.access_token(true).await?;
                }
                Ok((s, text)) if (200..300).contains(&s) => {
                    let text = if text.trim().is_empty() {
                        "{}".to_owned()
                    } else {
                        text
                    };
                    return serde_json::from_str(&text).map_err(|e| {
                        MailPilotError::provider(format!("Onverwacht antwoord van Gmail: {e}"))
                    });
                }
                Ok((s, text)) if retryable(s, &text) && attempt < 3 => {
                    tokio::time::sleep(delay + Duration::from_millis(jitter_ms())).await;
                    delay *= 2;
                }
                Ok((s, text)) => return Err(map_status(s, &text)),
                Err(e) if attempt < 3 => {
                    tracing::debug!("gmail netwerkfout, opnieuw: {e}");
                    tokio::time::sleep(delay + Duration::from_millis(jitter_ms())).await;
                    delay *= 2;
                }
                Err(e) => {
                    return Err(MailPilotError::network("Gmail is niet bereikbaar.").with_cause(e));
                }
            }
        }
        Err(MailPilotError::provider(
            "Gmail reageert niet na meerdere pogingen.",
        ))
    }

    /// Non-idempotent request (send / create): never retried after it may have reached
    /// Gmail. Only a 401 before execution triggers one refresh + retry (safe: a 401
    /// means the request was not processed).
    pub async fn call_once<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<SendResult<T>> {
        let mut r = self
            .send_once(method.clone(), path, &[], Some(body), false)
            .await?;
        if matches!(r, Ok((401, _))) {
            self.access_token(true).await?;
            r = self.send_once(method, path, &[], Some(body), false).await?;
        }
        Ok(match r {
            Ok((s, text)) if (200..300).contains(&s) => match serde_json::from_str(&text) {
                Ok(v) => SendResult::Ok(v),
                Err(e) => SendResult::Unknown(format!("Onleesbaar antwoord van Gmail: {e}")),
            },
            // 5xx: the server may have processed it before failing.
            Ok((s, text)) if s >= 500 => SendResult::Unknown(format!(
                "Gmail-serverfout (HTTP {s}): {}",
                map_status(s, &text).message
            )),
            Ok((s, text)) => SendResult::Rejected(map_status(s, &text).message),
            Err(e) => SendResult::Unknown(format!("Verbinding verbroken: {e}")),
        })
    }
}
