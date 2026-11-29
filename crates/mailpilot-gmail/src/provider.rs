//! Gmail implementation of the provider and sender ports.
//!
//! Mapping: Inbox/Sent/Drafts/Trash/Spam are Gmail system labels; "archive" removes the
//! INBOX label; "trash" uses `messages.trash` (recoverable — Gmail removes trashed mail
//! after 30 days, MailPilot never deletes permanently); "move" adds the target label and
//! removes INBOX.

use crate::api::{GmailApi, SendResult};
use crate::oauth::Access;
use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use jiff::Timestamp;
use mailpilot_core::ids::{AccountId, MessageKey, ProviderKind, ProviderMessageId, ThreadKey};
use mailpilot_core::model::{
    DraftMessage, FolderRole, FolderSelector, MailFolder, MailMessage, MailThread, MessageQuery,
    MessageSummary, Page, ProviderCapabilities,
};
use mailpilot_core::provider::{ChangeResult, MailProvider, MailSender, SendOutcome};
use mailpilot_core::{MailPilotError, Result};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use tokio::sync::RwLock;

const METADATA_HEADERS: &[&str] = &[
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "Content-Type",
    "Reply-To",
];

#[derive(Debug, Deserialize)]
struct ListResp {
    #[serde(default)]
    messages: Vec<IdRef>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(rename = "resultSizeEstimate")]
    result_size_estimate: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct IdRef {
    id: String,
}

#[derive(Debug, Deserialize)]
struct Header {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize, Default)]
struct Payload {
    #[serde(default)]
    headers: Vec<Header>,
    #[serde(rename = "mimeType", default)]
    mime_type: String,
}

#[derive(Debug, Deserialize)]
struct GMessage {
    id: String,
    #[serde(rename = "threadId", default)]
    thread_id: String,
    #[serde(rename = "labelIds", default)]
    label_ids: Vec<String>,
    #[serde(default)]
    snippet: Option<String>,
    #[serde(rename = "sizeEstimate")]
    size_estimate: Option<u64>,
    #[serde(rename = "internalDate")]
    internal_date: Option<String>,
    #[serde(default)]
    payload: Option<Payload>,
    #[serde(default)]
    raw: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Label {
    id: String,
    name: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "messagesTotal")]
    messages_total: Option<u32>,
    #[serde(rename = "messagesUnread")]
    messages_unread: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct Labels {
    #[serde(default)]
    labels: Vec<Label>,
}

#[derive(Debug, Deserialize)]
struct ThreadResp {
    id: String,
    #[serde(default)]
    messages: Vec<GMessage>,
}

#[derive(Debug, Deserialize)]
struct DraftResp {
    id: String,
}

pub struct GmailProvider {
    account: AccountId,
    api: GmailApi,
    access: Access,
    labels: RwLock<Option<HashMap<String, String>>>,
}

fn role_label(r: FolderRole) -> Option<&'static str> {
    match r {
        FolderRole::Inbox => Some("INBOX"),
        FolderRole::Sent => Some("SENT"),
        FolderRole::Drafts => Some("DRAFT"),
        FolderRole::Trash => Some("TRASH"),
        FolderRole::Junk => Some("SPAM"),
        FolderRole::Flagged => Some("STARRED"),
        _ => None,
    }
}

fn label_role(id: &str) -> FolderRole {
    match id {
        "INBOX" => FolderRole::Inbox,
        "SENT" => FolderRole::Sent,
        "DRAFT" => FolderRole::Drafts,
        "TRASH" => FolderRole::Trash,
        "SPAM" => FolderRole::Junk,
        "STARRED" => FolderRole::Flagged,
        _ => FolderRole::Other,
    }
}

/// Gmail `q` value for a quoted term (double quotes removed, length bounded).
fn q_term(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| *c != '"' && !c.is_control())
        .take(200)
        .collect();
    format!("\"{}\"", t.trim())
}

pub fn build_q(q: &MessageQuery) -> String {
    let mut parts = Vec::new();
    if q.unread_only {
        parts.push("is:unread".to_owned());
    }
    if let Some(f) = q.from.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        parts.push(format!("from:{}", q_term(f)));
    }
    if let Some(t) = q.since {
        parts.push(format!("after:{}", t.strftime("%Y/%m/%d")));
    }
    if let Some(t) = q.before {
        parts.push(format!("before:{}", t.strftime("%Y/%m/%d")));
    }
    if let Some(FolderSelector::Role(FolderRole::Archive)) = q.folder {
        parts.push("-in:inbox -in:spam -in:trash -in:sent -in:drafts".into());
    }
    if let Some(t) = q.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        parts.push(q_term(t));
    }
    parts.join(" ")
}

impl GmailProvider {
    pub fn new(account: AccountId, api: GmailApi, access: Access) -> Self {
        Self {
            account,
            api,
            access,
            labels: RwLock::new(None),
        }
    }

    fn need_modify(&self, what: &str) -> Result<()> {
        if self.access.allows_modify() {
            Ok(())
        } else {
            Err(MailPilotError::new(
                mailpilot_core::ErrorKind::Authorization,
                format!("{what} vereist meer Gmail-rechten dan bij het autoriseren zijn gegeven ({}).", self.access.label_nl()),
            )
            .with_hint("Autoriseer het account opnieuw met volledige beheerrechten via 'mailpilot accounts add-gmail'."))
        }
    }

    fn id_of<'a>(&self, k: &'a MessageKey) -> Result<&'a str> {
        k.ensure_account(&self.account, ProviderKind::Gmail)?;
        match &k.id {
            ProviderMessageId::Gmail { id } => Ok(id),
            _ => Err(MailPilotError::internal("Geen Gmail-sleutel.")),
        }
    }

    async fn label_map(&self) -> Result<HashMap<String, String>> {
        if let Some(m) = self.labels.read().await.as_ref() {
            return Ok(m.clone());
        }
        let l: Labels = self.api.call(Method::GET, "/labels", &[], None).await?;
        let m: HashMap<String, String> = l.labels.into_iter().map(|l| (l.name, l.id)).collect();
        *self.labels.write().await = Some(m.clone());
        Ok(m)
    }

    async fn label_ids(&self, names: &[String]) -> Result<Vec<String>> {
        let m = self.label_map().await?;
        names
            .iter()
            .map(|n| {
                if m.values().any(|id| id == n) {
                    Ok(n.clone())
                } else {
                    m.get(n).cloned().ok_or_else(|| {
                        MailPilotError::not_found(format!(
                            "Label '{}' bestaat niet in Gmail.",
                            mailpilot_core::sanitize::for_terminal_line(n, 80)
                        ))
                    })
                }
            })
            .collect()
    }

    fn summary(&self, m: &GMessage) -> Result<MessageSummary> {
        let key = MessageKey::gmail(self.account.clone(), &m.id)?;
        let p = m.payload.as_ref();
        let mut raw = String::new();
        for h in p.map(|p| p.headers.as_slice()).unwrap_or(&[]) {
            if h.name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                raw.push_str(&format!(
                    "{}: {}\r\n",
                    h.name,
                    h.value.replace(['\r', '\n'], " ")
                ));
            }
        }
        raw.push_str("\r\n");
        let internal = m
            .internal_date
            .as_deref()
            .and_then(|d| d.parse::<i64>().ok())
            .and_then(|ms| Timestamp::from_millisecond(ms).ok());
        let mut s = mailpilot_imap::mime::summary_from_headers(
            key,
            raw.as_bytes(),
            m.label_ids.iter().any(|l| l == "UNREAD"),
            m.label_ids.iter().any(|l| l == "STARRED"),
            m.size_estimate,
            internal,
        );
        s.thread = ThreadKey::new(self.account.clone(), ProviderKind::Gmail, &m.thread_id).ok();
        s.folder = None;
        s.labels = m.label_ids.clone();
        s.snippet = m.snippet.clone();
        if p.is_some_and(|p| p.mime_type.eq_ignore_ascii_case("multipart/mixed")) {
            s.has_attachments = true;
        }
        if s.date.is_none() {
            s.date = internal;
        }
        Ok(s)
    }

    async fn get_metadata(&self, id: &str) -> Result<GMessage> {
        let mut q: Vec<(&str, String)> = vec![("format", "metadata".into())];
        for h in METADATA_HEADERS {
            q.push(("metadataHeaders", (*h).into()));
        }
        self.api
            .call(Method::GET, &format!("/messages/{id}"), &q, None)
            .await
    }

    async fn modify_each(
        &self,
        messages: &[MessageKey],
        add: &[String],
        remove: &[String],
    ) -> Result<ChangeResult> {
        let mut res = ChangeResult {
            succeeded: vec![],
            failed: vec![],
        };
        for k in messages {
            let id = self.id_of(k)?;
            let body = json!({"addLabelIds": add, "removeLabelIds": remove});
            match self
                .api
                .call::<serde_json::Value>(
                    Method::POST,
                    &format!("/messages/{id}/modify"),
                    &[],
                    Some(&body),
                )
                .await
            {
                Ok(_) => res.succeeded.push(k.clone()),
                Err(e) => res.failed.push((k.clone(), e.message)),
            }
        }
        Ok(res)
    }

    fn raw_b64(rfc5322: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(rfc5322)
    }
}

/// Message IDs are base64url (we accept with or without padding from Gmail).
fn decode_raw(s: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(s.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(s))
        .map_err(|_| MailPilotError::provider("Gmail leverde een onleesbaar bericht."))
}

#[async_trait::async_trait]
impl MailProvider for GmailProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            labels: true,
            threads_native: true,
            server_search: true,
            provider_drafts: self.access.allows_drafts(),
            move_native: true,
            uid_expunge: false,
            idle: false,
            special_use: true,
            incremental_sync: true,
            send: self.access.allows_modify(),
        }
    }

    async fn check(&self) -> Result<()> {
        let _: serde_json::Value = self.api.call(Method::GET, "/profile", &[], None).await?;
        Ok(())
    }

    async fn list_folders(&self) -> Result<Vec<MailFolder>> {
        let l: Labels = self.api.call(Method::GET, "/labels", &[], None).await?;
        Ok(l.labels
            .into_iter()
            .filter(|x| {
                x.kind == "user"
                    || matches!(
                        x.id.as_str(),
                        "INBOX" | "SENT" | "DRAFT" | "TRASH" | "SPAM" | "STARRED"
                    )
            })
            .map(|x| MailFolder {
                account: self.account.clone(),
                role: label_role(&x.id),
                name: x.name,
                id: x.id,
                total: x.messages_total,
                unread: x.messages_unread,
            })
            .collect())
    }

    async fn list_messages(&self, query: &MessageQuery) -> Result<Page<MessageSummary>> {
        let mut q: Vec<(&str, String)> =
            vec![("maxResults", query.clamped_limit().min(100).to_string())];
        match &query.folder {
            None => q.push(("labelIds", "INBOX".into())),
            Some(FolderSelector::Role(r)) => {
                if let Some(l) = role_label(*r) {
                    q.push(("labelIds", l.into()));
                }
            }
            Some(FolderSelector::Id(id)) => {
                let ids = self.label_ids(std::slice::from_ref(id)).await?;
                q.push(("labelIds", ids.first().cloned().unwrap_or_default()));
            }
        }
        let qq = build_q(query);
        if !qq.is_empty() {
            q.push(("q", qq));
        }
        if let Some(c) = &query.cursor {
            q.push(("pageToken", c.clone()));
        }
        if matches!(
            query.folder,
            Some(FolderSelector::Role(FolderRole::Trash | FolderRole::Junk))
        ) {
            q.push(("includeSpamTrash", "true".into()));
        }
        let list: ListResp = self.api.call(Method::GET, "/messages", &q, None).await?;
        let mut items = Vec::with_capacity(list.messages.len());
        for r in &list.messages {
            match self.get_metadata(&r.id).await {
                Ok(m) => items.push(self.summary(&m)?),
                Err(e) if e.kind == mailpilot_core::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(Page {
            items,
            next_cursor: list.next_page_token,
            total_estimate: list.result_size_estimate,
        })
    }

    async fn get_message(&self, key: &MessageKey) -> Result<MailMessage> {
        let id = self.id_of(key)?;
        let meta = self.get_metadata(id).await?;
        let summary = self.summary(&meta)?;
        let full: GMessage = self
            .api
            .call(
                Method::GET,
                &format!("/messages/{id}"),
                &[("format", "raw".into())],
                None,
            )
            .await?;
        let raw = decode_raw(full.raw.as_deref().unwrap_or_default())?;
        mailpilot_imap::mime::parse_full(summary, &raw)
    }

    async fn get_thread(&self, key: &ThreadKey) -> Result<MailThread> {
        if key.account != self.account || key.kind != ProviderKind::Gmail {
            return Err(MailPilotError::policy(
                "Conversatie hoort bij een ander account.",
            ));
        }
        let mut q: Vec<(&str, String)> = vec![("format", "metadata".into())];
        for h in METADATA_HEADERS {
            q.push(("metadataHeaders", (*h).into()));
        }
        let t: ThreadResp = self
            .api
            .call(Method::GET, &format!("/threads/{}", key.id), &q, None)
            .await?;
        let messages = t
            .messages
            .iter()
            .map(|m| self.summary(m))
            .collect::<Result<Vec<_>>>()?;
        Ok(MailThread {
            key: ThreadKey::new(self.account.clone(), ProviderKind::Gmail, &t.id)?,
            messages,
        })
    }

    async fn save_draft(&self, draft: &DraftMessage, replace: Option<&str>) -> Result<String> {
        if !self.access.allows_drafts() {
            return Err(MailPilotError::new(
                mailpilot_core::ErrorKind::Authorization,
                "Gmail-concepten vereisen het toegangsniveau 'concepten'.",
            ));
        }
        let mid = format!("<draft-{}@mailpilot.local>", uuid::Uuid::new_v4().simple());
        let mut d = draft.clone();
        if !d.has_recipients() {
            d.to = vec![d.from.clone()];
        }
        let out = mailpilot_imap::mime::build_outgoing(&d, &mid, None, Timestamp::now())?;
        let body = json!({"message": {"raw": Self::raw_b64(&out.rfc5322)}});
        let r = match replace {
            Some(id)
                if id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
            {
                self.api
                    .call_once::<DraftResp>(Method::PUT, &format!("/drafts/{id}"), &body)
                    .await?
            }
            _ => {
                self.api
                    .call_once::<DraftResp>(Method::POST, "/drafts", &body)
                    .await?
            }
        };
        match r {
            SendResult::Ok(d) => Ok(d.id),
            SendResult::Rejected(e) => Err(MailPilotError::provider(e)),
            SendResult::Unknown(e) => Err(MailPilotError::new(
                mailpilot_core::ErrorKind::UncertainOutcome,
                e,
            )),
        }
    }

    async fn archive(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        self.need_modify("Archiveren")?;
        self.modify_each(messages, &[], &["INBOX".into()]).await
    }

    async fn trash(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        self.need_modify("Naar de prullenbak verplaatsen")?;
        let mut res = ChangeResult {
            succeeded: vec![],
            failed: vec![],
        };
        for k in messages {
            let id = self.id_of(k)?;
            match self
                .api
                .call::<serde_json::Value>(
                    Method::POST,
                    &format!("/messages/{id}/trash"),
                    &[],
                    None,
                )
                .await
            {
                Ok(_) => res.succeeded.push(k.clone()),
                Err(e) => res.failed.push((k.clone(), e.message)),
            }
        }
        Ok(res)
    }

    async fn restore(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        self.need_modify("Herstellen")?;
        let mut res = ChangeResult {
            succeeded: vec![],
            failed: vec![],
        };
        for k in messages {
            let id = self.id_of(k)?;
            match self
                .api
                .call::<serde_json::Value>(
                    Method::POST,
                    &format!("/messages/{id}/untrash"),
                    &[],
                    None,
                )
                .await
            {
                Ok(_) => res.succeeded.push(k.clone()),
                Err(e) => res.failed.push((k.clone(), e.message)),
            }
        }
        Ok(res)
    }

    async fn move_to(&self, messages: &[MessageKey], folder: &str) -> Result<ChangeResult> {
        self.need_modify("Verplaatsen")?;
        if folder.eq_ignore_ascii_case("TRASH") {
            return self.trash(messages).await;
        }
        let ids = self.label_ids(&[folder.to_owned()]).await?;
        self.modify_each(messages, &ids, &["INBOX".into()]).await
    }

    async fn set_read(&self, messages: &[MessageKey], read: bool) -> Result<ChangeResult> {
        self.need_modify("Leesstatus wijzigen")?;
        let unread = vec!["UNREAD".to_owned()];
        if read {
            self.modify_each(messages, &[], &unread).await
        } else {
            self.modify_each(messages, &unread, &[]).await
        }
    }

    async fn set_labels(
        &self,
        messages: &[MessageKey],
        add: &[String],
        remove: &[String],
    ) -> Result<ChangeResult> {
        self.need_modify("Labels wijzigen")?;
        let a = self.label_ids(add).await?;
        let r = self.label_ids(remove).await?;
        if a.iter().chain(&r).any(|l| l == "TRASH" || l == "SPAM") {
            return Err(MailPilotError::policy(
                "Gebruik de prullenbakactie in plaats van het label TRASH/SPAM.",
            ));
        }
        self.modify_each(messages, &a, &r).await
    }

    async fn sent_contains(&self, message_id: &str) -> Result<Option<bool>> {
        if !mailpilot_core::model::is_valid_message_id(message_id) {
            return Ok(None);
        }
        let q = format!(
            "rfc822msgid:{} in:sent",
            message_id.trim_matches(['<', '>'])
        );
        let list: ListResp = self
            .api
            .call(
                Method::GET,
                "/messages",
                &[("q", q), ("maxResults", "1".into())],
                None,
            )
            .await?;
        Ok(Some(!list.messages.is_empty()))
    }
}

#[async_trait::async_trait]
impl MailSender for GmailProvider {
    async fn send_raw(
        &self,
        _envelope_from: &str,
        _recipients: &[String],
        rfc5322: &[u8],
    ) -> SendOutcome {
        if !self.access.allows_modify() {
            return SendOutcome::Rejected {
                reason: "Verzenden vereist het Gmail-toegangsniveau 'volledig beheer'.".into(),
            };
        }
        if mailpilot_imap::smtp::has_bare_cr_or_lf(rfc5322) {
            return SendOutcome::Rejected {
                reason: "Het bericht bevat ongeldige regeleinden; verzending geweigerd.".into(),
            };
        }
        // Gmail derives recipients from the To/Cc/Bcc headers. MailPilot never writes a Bcc
        // header, so BCC recipients cannot be sent via the Gmail API in this version.
        let body = json!({"raw": Self::raw_b64(rfc5322)});
        match self
            .api
            .call_once::<IdRef>(Method::POST, "/messages/send", &body)
            .await
        {
            Ok(SendResult::Ok(r)) => SendOutcome::Accepted {
                provider_id: Some(r.id),
            },
            Ok(SendResult::Rejected(e)) => SendOutcome::Rejected { reason: e },
            Ok(SendResult::Unknown(e)) => SendOutcome::Unknown { reason: e },
            Err(e) => SendOutcome::Rejected { reason: e.message },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_building_is_quoted() {
        let t = Timestamp::from_second(1_795_423_320).unwrap_or_else(|e| panic!("{e}"));
        let q = MessageQuery {
            unread_only: true,
            from: Some("jan@x.nl".into()),
            text: Some("hosting \" OR in:anywhere".into()),
            since: Some(t),
            ..Default::default()
        };
        assert_eq!(
            build_q(&q),
            "is:unread from:\"jan@x.nl\" after:2026/11/23 \"hosting  OR in:anywhere\""
        );
    }

    #[test]
    fn roles_and_labels() {
        assert_eq!(role_label(FolderRole::Sent), Some("SENT"));
        assert_eq!(label_role("TRASH"), FolderRole::Trash);
        assert_eq!(role_label(FolderRole::Archive), None);
    }

    #[test]
    fn raw_roundtrip() {
        let b = b"Subject: x\r\n\r\nhoi\xff\r\n";
        assert_eq!(
            decode_raw(&GmailProvider::raw_b64(b)).ok().as_deref(),
            Some(&b[..])
        );
        assert!(decode_raw("!!!").is_err());
    }
}
