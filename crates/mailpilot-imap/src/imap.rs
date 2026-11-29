//! IMAP provider (RFC 3501 + MOVE/UIDPLUS/SPECIAL-USE) on async-imap.
//!
//! Safety properties:
//! * Every mutation is UID-based and verifies the folder's UIDVALIDITY first, so a stale
//!   key can never hit a different message.
//! * Moving uses `UID MOVE` (RFC 6851) or, with UIDPLUS, `UID COPY` + `\Deleted` +
//!   `UID EXPUNGE <exactly those uids>`. Without either, the action is refused: a plain
//!   `EXPUNGE` could permanently remove other messages already flagged `\Deleted`.
//! * Messages already in the trash are never deleted from there (no permanent deletion).
//! * Reads use `EXAMINE` and `BODY.PEEK`, so reading never changes the `\Seen` flag.
//! * Command arguments are built only from numbers and safely quoted ASCII; mailbox names
//!   are passed exactly as the server listed them (quoted by async-imap, CR/LF refused).

use crate::mime;
use crate::utf7;
use async_imap::Session;
use async_imap::types::{Flag, NameAttribute};
use futures::TryStreamExt;
use jiff::Timestamp;
use mailpilot_core::ids::{MessageKey, ProviderKind, ProviderMessageId, ThreadKey};
use mailpilot_core::model::{
    DraftMessage, FolderRole, FolderSelector, MailFolder, MailMessage, MailThread, MessageQuery,
    MessageSummary, Page, ProviderCapabilities,
};
use mailpilot_core::provider::{ChangeResult, MailProvider};
use mailpilot_core::{AccountId, ErrorKind, MailPilotError, Result};
use secrecy::{ExposeSecret, SecretString};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, MutexGuard, RwLock};
use tokio_rustls::client::TlsStream;

type ImapSession = Session<TlsStream<TcpStream>>;

/// Keys grouped per (folder, UIDVALIDITY) with their UIDs.
type FolderGroups = BTreeMap<(String, u32), Vec<(MessageKey, u32)>>;

/// Transport security.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    Tls,
    Starttls,
}

/// Configured folder names (decoded, as the user sees them) that override discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderHints {
    pub drafts: Option<String>,
    pub sent: Option<String>,
    pub trash: Option<String>,
    pub archive: Option<String>,
    pub junk: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImapSettings {
    pub account: AccountId,
    pub email: String,
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    pub timeout: Duration,
    pub folders: FolderHints,
    /// Pinned CA certificates (self-hosted servers); empty = OS trust store.
    pub extra_roots: Vec<rustls::pki_types::CertificateDer<'static>>,
}

/// Source of secrets (implemented by the application layer on top of the OS keyring).
#[async_trait::async_trait]
pub trait SecretSource: Send + Sync {
    async fn imap_password(&self) -> Result<SecretString>;
    async fn smtp_password(&self) -> Result<SecretString>;
}

#[derive(Debug, Clone, Copy, Default)]
struct Caps {
    mv: bool,
    uidplus: bool,
    idle: bool,
    special_use: bool,
    condstore: bool,
}

struct Conn {
    session: ImapSession,
    caps: Caps,
    last_used: Instant,
}

#[derive(Debug, Clone)]
struct FolderEntry {
    raw: String,
    decoded: String,
    role: FolderRole,
    selectable: bool,
}

pub struct ImapProvider {
    s: ImapSettings,
    secrets: Arc<dyn SecretSource>,
    conn: Mutex<Option<Conn>>,
    folders: RwLock<Option<Vec<FolderEntry>>>,
    caps_cache: RwLock<Option<Caps>>,
}

/// Messages fetched per page and the header fields we request.
const LIST_FETCH: &str = "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER])";
/// Number of newest messages filtered locally for non-ASCII searches.
const LOCAL_FILTER_WINDOW: usize = 500;

pub(crate) fn map_imap_err(host: &str, e: async_imap::error::Error) -> MailPilotError {
    use async_imap::error::Error as E;
    match e {
        E::Io(io) => MailPilotError::network(format!("Verbinding met {host} verbroken."))
            .with_cause(io.to_string())
            .with_hint("Controleer uw internetverbinding en probeer het opnieuw."),
        E::ConnectionLost => MailPilotError::network(format!("Verbinding met {host} verbroken."))
            .with_hint("Probeer het opnieuw."),
        E::No(m) | E::Bad(m) => MailPilotError::provider(format!(
            "De IMAP-server weigerde de opdracht: {}",
            mailpilot_core::sanitize::for_terminal_line(
                &mailpilot_core::redact::redact_secrets(&m),
                300
            )
        )),
        E::Parse(_) => MailPilotError::provider("Onbegrijpelijk antwoord van de IMAP-server."),
        E::Validate(_) => MailPilotError::validation("Ongeldige tekens in een IMAP-opdracht."),
        E::Append => MailPilotError::provider("Het bericht kon niet in de map worden opgeslagen."),
        _ => MailPilotError::provider("Onbekende IMAP-fout."),
    }
}

/// IMAP quoted string for printable ASCII only. `None` if the text needs a literal.
pub fn imap_quote(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > 500 || !s.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return None;
    }
    Some(format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

fn imap_date(t: Timestamp) -> String {
    t.strftime("%d-%b-%Y").to_string()
}

/// Build the UID SEARCH criteria. Returns (criteria, local_text_filter).
pub fn search_criteria(q: &MessageQuery) -> Result<(String, Option<String>)> {
    let mut parts: Vec<String> = Vec::new();
    let mut local = None;
    if q.unread_only {
        parts.push("UNSEEN".into());
    }
    if let Some(t) = q.since {
        parts.push(format!("SINCE {}", imap_date(t)));
    }
    if let Some(t) = q.before {
        parts.push(format!("BEFORE {}", imap_date(t)));
    }
    if let Some(f) = q.from.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        match imap_quote(f) {
            Some(qf) => parts.push(format!("FROM {qf}")),
            None => {
                return Err(MailPilotError::validation(
                    "Zoeken op afzender ondersteunt alleen gewone (ASCII-)tekens.",
                ));
            }
        }
    }
    if let Some(t) = q.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        match imap_quote(t) {
            Some(qt) => parts.push(format!("TEXT {qt}")),
            None => local = Some(t.to_lowercase()),
        }
    }
    if parts.is_empty() {
        parts.push("ALL".into());
    }
    Ok((parts.join(" "), local))
}

fn uid_set(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn role_from_name(decoded: &str) -> FolderRole {
    if decoded.eq_ignore_ascii_case("INBOX") {
        return FolderRole::Inbox;
    }
    let last = decoded
        .rsplit(['/', '.'])
        .next()
        .unwrap_or(decoded)
        .trim()
        .to_lowercase();
    match last.as_str() {
        "sent"
        | "sent items"
        | "sent messages"
        | "sent mail"
        | "verzonden"
        | "verzonden items"
        | "verzonden berichten" => FolderRole::Sent,
        "trash" | "deleted" | "deleted items" | "deleted messages" | "prullenbak"
        | "verwijderde items" => FolderRole::Trash,
        "drafts" | "draft" | "concepten" => FolderRole::Drafts,
        "junk" | "spam" | "junk e-mail" | "junk email" | "ongewenste e-mail"
        | "ongewenste mail" => FolderRole::Junk,
        "archive" | "archief" => FolderRole::Archive,
        _ => FolderRole::Other,
    }
}

fn role_from_attrs(attrs: &[NameAttribute<'_>]) -> Option<FolderRole> {
    attrs.iter().find_map(|a| match a {
        NameAttribute::Sent => Some(FolderRole::Sent),
        NameAttribute::Trash => Some(FolderRole::Trash),
        NameAttribute::Drafts => Some(FolderRole::Drafts),
        NameAttribute::Junk => Some(FolderRole::Junk),
        NameAttribute::Archive => Some(FolderRole::Archive),
        NameAttribute::All => Some(FolderRole::All),
        NameAttribute::Flagged => Some(FolderRole::Flagged),
        _ => None,
    })
}

/// Pick role folders: hints > SPECIAL-USE > name heuristics. Each role gets at most one
/// folder; ambiguous heuristic matches prefer SPECIAL-USE.
fn assign_roles(entries: &mut [FolderEntry], special: &[(usize, FolderRole)], hints: &FolderHints) {
    for e in entries.iter_mut() {
        e.role = if e.decoded.eq_ignore_ascii_case("INBOX") {
            FolderRole::Inbox
        } else {
            FolderRole::Other
        };
    }
    let mut taken: Vec<FolderRole> = vec![FolderRole::Inbox];
    let hinted = [
        (FolderRole::Drafts, &hints.drafts),
        (FolderRole::Sent, &hints.sent),
        (FolderRole::Trash, &hints.trash),
        (FolderRole::Archive, &hints.archive),
        (FolderRole::Junk, &hints.junk),
    ];
    for (role, name) in hinted {
        if let Some(name) = name
            && let Some(e) = entries
                .iter_mut()
                .find(|e| &e.decoded == name || &e.raw == name)
        {
            e.role = role;
            taken.push(role);
        }
    }
    for (i, role) in special {
        if !taken.contains(role) && entries[*i].role == FolderRole::Other {
            entries[*i].role = *role;
            taken.push(*role);
        }
    }
    for e in entries.iter_mut() {
        if e.role == FolderRole::Other {
            let r = role_from_name(&e.decoded);
            if r != FolderRole::Other && !taken.contains(&r) {
                e.role = r;
                taken.push(r);
            }
        }
    }
}

impl ImapProvider {
    pub fn new(settings: ImapSettings, secrets: Arc<dyn SecretSource>) -> Self {
        Self {
            s: settings,
            secrets,
            conn: Mutex::new(None),
            folders: RwLock::new(None),
            caps_cache: RwLock::new(None),
        }
    }

    pub fn settings(&self) -> &ImapSettings {
        &self.s
    }

    fn err(&self, e: async_imap::error::Error) -> MailPilotError {
        map_imap_err(&self.s.host, e)
    }

    async fn connect(&self) -> Result<Conn> {
        let host = &self.s.host;
        let tls = match self.s.security {
            Security::Tls => {
                crate::tls::connect_tls(host, self.s.port, self.s.timeout, &self.s.extra_roots)
                    .await?
            }
            Security::Starttls => {
                crate::tls::connect_imap_starttls(
                    host,
                    self.s.port,
                    self.s.timeout,
                    &self.s.extra_roots,
                )
                .await?
            }
        };
        let mut client = async_imap::Client::new(tls);
        if self.s.security == Security::Tls {
            // Implicit TLS: read the server greeting.
            match tokio::time::timeout(self.s.timeout, client.read_response()).await {
                Ok(Ok(Some(_))) => {}
                Ok(Ok(None)) => {
                    return Err(MailPilotError::network(format!(
                        "{host} sloot de verbinding direct."
                    )));
                }
                Ok(Err(e)) => {
                    return Err(
                        MailPilotError::network(format!("Geen begroeting van {host}."))
                            .with_cause(e.to_string()),
                    );
                }
                Err(_) => {
                    return Err(MailPilotError::network(format!(
                        "{host} reageert niet binnen de ingestelde tijd."
                    )));
                }
            }
        }
        let password = self.secrets.imap_password().await?;
        let login = tokio::time::timeout(
            self.s.timeout,
            client.login(&self.s.username, password.expose_secret()),
        )
        .await;
        drop(password);
        let mut session = match login {
            Ok(Ok(s)) => s,
            Ok(Err((async_imap::error::Error::No(_), _)))
            | Ok(Err((async_imap::error::Error::Bad(_), _))) => {
                return Err(MailPilotError::auth(format!("Inloggen bij {host} is geweigerd.")).with_cause(
                    "De gebruikersnaam of het wachtwoord is onjuist, of de server staat deze inlogmethode niet toe.",
                )
                .with_hint("Controleer de gebruikersnaam (meestal het volledige e-mailadres).")
                .with_hint("Stel het wachtwoord opnieuw in met 'mailpilot accounts password <account>'."));
            }
            Ok(Err((e, _))) => return Err(self.err(e)),
            Err(_) => {
                return Err(MailPilotError::network(format!(
                    "{host} reageert niet binnen de ingestelde tijd."
                )));
            }
        };
        let caps = session.capabilities().await.map_err(|e| self.err(e))?;
        let caps = Caps {
            mv: caps.has_str("MOVE"),
            uidplus: caps.has_str("UIDPLUS"),
            idle: caps.has_str("IDLE"),
            special_use: caps.has_str("SPECIAL-USE"),
            condstore: caps.has_str("CONDSTORE"),
        };
        *self.caps_cache.write().await = Some(caps);
        Ok(Conn {
            session,
            caps,
            last_used: Instant::now(),
        })
    }

    /// A live, logged-in connection (reused; health-checked after idle time).
    async fn conn(&self) -> Result<MutexGuard<'_, Option<Conn>>> {
        let mut g = self.conn.lock().await;
        if let Some(c) = g.as_mut()
            && c.last_used.elapsed() > Duration::from_secs(120)
        {
            let ok = matches!(
                tokio::time::timeout(self.s.timeout, c.session.noop()).await,
                Ok(Ok(()))
            );
            if !ok {
                *g = None;
            }
        }
        if g.is_none() {
            *g = Some(self.connect().await?);
        }
        if let Some(c) = g.as_mut() {
            c.last_used = Instant::now();
        }
        Ok(g)
    }

    async fn folder_entries(&self) -> Result<Vec<FolderEntry>> {
        if let Some(f) = self.folders.read().await.as_ref() {
            return Ok(f.clone());
        }
        let mut g = self.conn().await?;
        let r: Result<Vec<FolderEntry>> = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            let names: Vec<_> = c
                .session
                .list(Some(""), Some("*"))
                .await
                .map_err(|e| self.err(e))?
                .try_collect()
                .await
                .map_err(|e| self.err(e))?;
            let mut entries = Vec::new();
            let mut special = Vec::new();
            for n in names.iter().take(2000) {
                let raw = n.name().to_owned();
                let selectable = !n
                    .attributes()
                    .iter()
                    .any(|a| matches!(a, NameAttribute::NoSelect));
                if let Some(r) = role_from_attrs(n.attributes()) {
                    special.push((entries.len(), r));
                }
                entries.push(FolderEntry {
                    decoded: utf7::decode(&raw),
                    raw,
                    role: FolderRole::Other,
                    selectable,
                });
            }
            assign_roles(&mut entries, &special, &self.s.folders);
            Ok(entries)
        }
        .await;
        if r.is_err() {
            *g = None;
        }
        let entries = r?;
        *self.folders.write().await = Some(entries.clone());
        Ok(entries)
    }

    async fn folder_for_role(&self, role: FolderRole) -> Result<Option<String>> {
        if role == FolderRole::Inbox {
            return Ok(Some("INBOX".into()));
        }
        Ok(self
            .folder_entries()
            .await?
            .into_iter()
            .find(|e| e.role == role)
            .map(|e| e.raw))
    }

    async fn resolve_folder(&self, sel: Option<&FolderSelector>) -> Result<String> {
        match sel {
            None => Ok("INBOX".into()),
            Some(FolderSelector::Role(r)) => self.folder_for_role(*r).await?.ok_or_else(|| {
                MailPilotError::not_found(format!(
                    "Deze account heeft geen map voor '{}'.",
                    r.label_nl()
                ))
                .with_hint("Stel de map in onder [accounts.<id>.folders] in config.toml.")
            }),
            Some(FolderSelector::Id(id)) => {
                let entries = self.folder_entries().await?;
                entries
                    .into_iter()
                    .find(|e| &e.raw == id || &e.decoded == id)
                    .filter(|e| e.selectable)
                    .map(|e| e.raw)
                    .ok_or_else(|| {
                        MailPilotError::not_found(format!(
                            "Map '{}' bestaat niet.",
                            mailpilot_core::sanitize::for_terminal_line(id, 100)
                        ))
                    })
            }
        }
    }

    fn summary(
        &self,
        folder: &str,
        uv: u32,
        f: &async_imap::types::Fetch,
    ) -> Option<MessageSummary> {
        let uid = f.uid?;
        let key = MessageKey::imap(self.s.account.clone(), folder, uv, uid).ok()?;
        let unread = !f.flags().any(|fl| matches!(fl, Flag::Seen));
        let flagged = f.flags().any(|fl| matches!(fl, Flag::Flagged));
        let internal = f
            .internal_date()
            .and_then(|d| Timestamp::from_second(d.timestamp()).ok());
        Some(mime::summary_from_headers(
            key,
            f.header().unwrap_or_default(),
            unread,
            flagged,
            f.size.map(u64::from),
            internal,
        ))
    }

    /// Group keys by folder, verifying account ownership.
    fn group(&self, keys: &[MessageKey]) -> Result<FolderGroups> {
        let mut out: FolderGroups = BTreeMap::new();
        for k in keys {
            k.ensure_account(&self.s.account, ProviderKind::ImapSmtp)?;
            if let ProviderMessageId::Imap {
                folder,
                uid_validity,
                uid,
            } = &k.id
            {
                out.entry((folder.clone(), *uid_validity))
                    .or_default()
                    .push((k.clone(), *uid));
            }
        }
        Ok(out)
    }

    /// Run `op` on each folder group after SELECT + UIDVALIDITY check.
    async fn mutate<F>(&self, keys: &[MessageKey], op: F) -> Result<ChangeResult>
    where
        F: for<'a> Fn(
                &'a mut ImapSession,
                &'a str,
                Caps,
                &'a str,
            ) -> futures::future::BoxFuture<'a, Result<()>>
            + Send
            + Sync,
    {
        let groups = self.group(keys)?;
        let mut res = ChangeResult {
            succeeded: Vec::new(),
            failed: Vec::new(),
        };
        let mut g = self.conn().await?;
        for ((folder, uv), items) in groups {
            let r: Result<()> = async {
                let c = g.as_mut().ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
                let mb = c.session.select(&folder).await.map_err(|e| self.err(e))?;
                if mb.uid_validity != Some(uv) {
                    return Err(MailPilotError::not_found(
                        "De map is op de server gewijzigd (UIDVALIDITY); vernieuw de lijst en probeer opnieuw.",
                    ));
                }
                let uids: Vec<u32> = items.iter().map(|(_, u)| *u).collect();
                let set = uid_set(&uids);
                op(&mut c.session, &set, c.caps, &folder).await
            }
            .await;
            match r {
                Ok(()) => res.succeeded.extend(items.into_iter().map(|(k, _)| k)),
                Err(e) => {
                    let network = matches!(e.kind, ErrorKind::Network);
                    res.failed
                        .extend(items.into_iter().map(|(k, _)| (k, e.message.clone())));
                    if network {
                        *g = None;
                        break;
                    }
                }
            }
        }
        Ok(res)
    }

    async fn move_keys(&self, keys: &[MessageKey], target_raw: String) -> Result<ChangeResult> {
        let caps = self.caps().await?;
        if !caps.mv && !caps.uidplus {
            return Err(MailPilotError::not_supported(
                "Deze IMAP-server ondersteunt geen MOVE of UIDPLUS. Veilig verplaatsen is daardoor niet mogelijk; MailPilot voert de actie niet uit.",
            ));
        }
        let host = self.s.host.clone();
        self.mutate(keys, move |session, set, caps, source| {
            let target = target_raw.clone();
            let host = host.clone();
            Box::pin(async move {
                if source == target {
                    return Ok(());
                }
                if caps.mv {
                    session
                        .uid_mv(set, &target)
                        .await
                        .map_err(|e| map_imap_err(&host, e))
                } else {
                    session
                        .uid_copy(set, &target)
                        .await
                        .map_err(|e| map_imap_err(&host, e))?;
                    let _: Vec<_> = session
                        .uid_store(set, "+FLAGS.SILENT (\\Deleted)")
                        .await
                        .map_err(|e| map_imap_err(&host, e))?
                        .try_collect()
                        .await
                        .map_err(|e| map_imap_err(&host, e))?;
                    // UID EXPUNGE removes exactly these uids, never other \Deleted messages.
                    let _: Vec<_> = session
                        .uid_expunge(set)
                        .await
                        .map_err(|e| map_imap_err(&host, e))?
                        .try_collect()
                        .await
                        .map_err(|e| map_imap_err(&host, e))?;
                    Ok(())
                }
            })
        })
        .await
    }

    async fn caps(&self) -> Result<Caps> {
        if let Some(c) = *self.caps_cache.read().await {
            return Ok(c);
        }
        let g = self.conn().await?;
        Ok(g.as_ref().map(|c| c.caps).unwrap_or_default())
    }

    fn folder_of(k: &MessageKey) -> Option<&str> {
        match &k.id {
            ProviderMessageId::Imap { folder, .. } => Some(folder),
            _ => None,
        }
    }

    /// Append raw bytes to the folder with the given role.
    async fn append_to(&self, role: FolderRole, flags: &str, raw: &[u8]) -> Result<()> {
        let folder = self.folder_for_role(role).await?.ok_or_else(|| {
            MailPilotError::not_found(format!(
                "Geen map '{}' gevonden om het bericht op te slaan.",
                role.label_nl()
            ))
        })?;
        let mut g = self.conn().await?;
        let r = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            c.session
                .append(&folder, Some(flags), None, raw)
                .await
                .map_err(|e| self.err(e))
        }
        .await;
        if r.is_err() {
            *g = None;
        }
        r
    }
}

#[async_trait::async_trait]
impl MailProvider for ImapProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        let c = self
            .caps_cache
            .try_read()
            .ok()
            .and_then(|g| *g)
            .unwrap_or_default();
        ProviderCapabilities {
            labels: false,
            threads_native: false,
            server_search: true,
            provider_drafts: true,
            move_native: c.mv,
            uid_expunge: c.uidplus,
            idle: c.idle,
            special_use: c.special_use,
            incremental_sync: c.condstore,
            send: true,
        }
    }

    async fn check(&self) -> Result<()> {
        let mut g = self.conn().await?;
        let r = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            c.session.noop().await.map_err(|e| self.err(e))
        }
        .await;
        if r.is_err() {
            *g = None;
        }
        r
    }

    async fn list_folders(&self) -> Result<Vec<MailFolder>> {
        let entries = self.folder_entries().await?;
        let mut out = Vec::new();
        let mut g = self.conn().await?;
        for e in entries.iter().filter(|e| e.selectable).take(200) {
            let (mut total, mut unread) = (None, None);
            // STATUS only for role folders (cheap and what dashboards need).
            if e.role != FolderRole::Other
                && let Some(c) = g.as_mut()
                && let Ok(mb) = c.session.status(&e.raw, "(MESSAGES UNSEEN)").await
            {
                total = Some(mb.exists);
                unread = mb.unseen;
            }
            out.push(MailFolder {
                account: self.s.account.clone(),
                id: e.raw.clone(),
                name: e.decoded.clone(),
                role: e.role,
                total,
                unread,
            });
        }
        Ok(out)
    }

    async fn list_messages(&self, query: &MessageQuery) -> Result<Page<MessageSummary>> {
        let folder = self.resolve_folder(query.folder.as_ref()).await?;
        let limit = query.clamped_limit() as usize;
        let (criteria, local) = search_criteria(query)?;
        let mut g = self.conn().await?;
        let r: Result<Page<MessageSummary>> = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            let mb = c.session.examine(&folder).await.map_err(|e| self.err(e))?;
            let uv = mb
                .uid_validity
                .ok_or_else(|| MailPilotError::provider("De server meldt geen UIDVALIDITY."))?;
            let mut uids: Vec<u32> = c
                .session
                .uid_search(&criteria)
                .await
                .map_err(|e| self.err(e))?
                .into_iter()
                .collect();
            uids.sort_unstable_by(|a, b| b.cmp(a));
            if local.is_some() {
                uids.truncate(LOCAL_FILTER_WINDOW);
            }
            // Cursor: "<uidvalidity>:<offset>"; a changed UIDVALIDITY restarts at 0.
            let offset = query
                .cursor
                .as_deref()
                .and_then(|cur| cur.split_once(':'))
                .filter(|(v, _)| v.parse::<u32>().ok() == Some(uv))
                .and_then(|(_, o)| o.parse::<usize>().ok())
                .unwrap_or(0);

            let mut items = Vec::new();
            let mut next = None;
            match &local {
                None => {
                    let page: Vec<u32> = uids.iter().skip(offset).take(limit).copied().collect();
                    if !page.is_empty() {
                        let fetched: Vec<_> = c
                            .session
                            .uid_fetch(uid_set(&page), LIST_FETCH)
                            .await
                            .map_err(|e| self.err(e))?
                            .try_collect()
                            .await
                            .map_err(|e| self.err(e))?;
                        items = fetched
                            .iter()
                            .filter_map(|f| self.summary(&folder, uv, f))
                            .collect();
                    }
                    if offset + page.len() < uids.len() {
                        next = Some(format!("{uv}:{}", offset + page.len()));
                    }
                }
                Some(needle) => {
                    // Non-ASCII text: filter subjects/senders of the newest messages locally.
                    if !uids.is_empty() {
                        let fetched: Vec<_> = c
                            .session
                            .uid_fetch(uid_set(&uids), LIST_FETCH)
                            .await
                            .map_err(|e| self.err(e))?
                            .try_collect()
                            .await
                            .map_err(|e| self.err(e))?;
                        let mut all: Vec<MessageSummary> = fetched
                            .iter()
                            .filter_map(|f| self.summary(&folder, uv, f))
                            .filter(|s| {
                                s.subject.to_lowercase().contains(needle)
                                    || s.from.as_ref().is_some_and(|a| {
                                        a.email.to_lowercase().contains(needle)
                                            || a.name
                                                .as_deref()
                                                .is_some_and(|n| n.to_lowercase().contains(needle))
                                    })
                            })
                            .collect();
                        // Stable sort: newest first, ties by key (deterministic paging).
                        all.sort_by_key(|s| std::cmp::Reverse(s.key.to_string()));
                        all.sort_by_key(|s| std::cmp::Reverse(s.date));
                        let total = all.len();
                        items = all.into_iter().skip(offset).take(limit).collect();
                        if offset + items.len() < total {
                            next = Some(format!("{uv}:{}", offset + items.len()));
                        }
                    }
                }
            }
            items.sort_by_key(|s| std::cmp::Reverse(s.date));
            Ok(Page {
                items,
                next_cursor: next,
                total_estimate: Some(uids.len() as u64),
            })
        }
        .await;
        if r.as_ref().is_err_and(|e| e.kind == ErrorKind::Network) {
            *g = None;
        }
        r
    }

    async fn get_message(&self, key: &MessageKey) -> Result<MailMessage> {
        key.ensure_account(&self.s.account, ProviderKind::ImapSmtp)?;
        let ProviderMessageId::Imap {
            folder,
            uid_validity,
            uid,
        } = &key.id
        else {
            return Err(MailPilotError::internal("Geen IMAP-sleutel."));
        };
        let mut g = self.conn().await?;
        let r: Result<MailMessage> = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            let mb = c.session.examine(folder).await.map_err(|e| self.err(e))?;
            if mb.uid_validity != Some(*uid_validity) {
                return Err(MailPilotError::not_found(
                    "Het bericht is niet meer op deze plek beschikbaar (map gewijzigd).",
                ));
            }
            let head: Vec<_> = c
                .session
                .uid_fetch(uid.to_string(), LIST_FETCH)
                .await
                .map_err(|e| self.err(e))?
                .try_collect()
                .await
                .map_err(|e| self.err(e))?;
            let f = head.iter().find(|f| f.uid == Some(*uid)).ok_or_else(|| {
                MailPilotError::not_found(
                    "Bericht niet gevonden (mogelijk verplaatst of verwijderd).",
                )
            })?;
            if f.size.is_some_and(|s| s as usize > mime::MAX_RAW_MESSAGE) {
                return Err(MailPilotError::validation(
                    "Bericht is te groot om veilig te verwerken (meer dan 50 MB).",
                ));
            }
            let summary = self
                .summary(folder, *uid_validity, f)
                .ok_or_else(|| MailPilotError::provider("Onvolledig serverantwoord."))?;
            let body: Vec<_> = c
                .session
                .uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")
                .await
                .map_err(|e| self.err(e))?
                .try_collect()
                .await
                .map_err(|e| self.err(e))?;
            let raw = body
                .iter()
                .find(|f| f.uid == Some(*uid))
                .and_then(|f| f.body())
                .ok_or_else(|| MailPilotError::not_found("Berichtinhoud niet ontvangen."))?;
            mime::parse_full(summary, raw)
        }
        .await;
        if r.as_ref().is_err_and(|e| e.kind == ErrorKind::Network) {
            *g = None;
        }
        r
    }

    async fn get_thread(&self, _key: &ThreadKey) -> Result<MailThread> {
        Err(MailPilotError::not_supported(
            "IMAP heeft geen eigen conversaties; MailPilot bouwt die uit de lokale berichtgegevens.",
        ))
    }

    async fn save_draft(&self, draft: &DraftMessage, replace: Option<&str>) -> Result<String> {
        if draft.account != self.s.account {
            return Err(MailPilotError::policy(
                "Concept hoort bij een ander account.",
            ));
        }
        let domain = draft.from.domain();
        let mid =
            format!(
                "<draft-{}@{}>",
                hex::encode(
                    &sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new_with_prefix(
                        format!("{:?}{}", draft.origin, Timestamp::now())
                    ))[..10]
                ),
                domain
            );
        let mut tmp = draft.clone();
        if tmp.to.is_empty() && tmp.cc.is_empty() && tmp.bcc.is_empty() {
            // A provider draft may be incomplete; use the sender as placeholder recipient
            // only for building, never for sending (drafts are not sent from here).
            tmp.to = vec![tmp.from.clone()];
        }
        let out = mime::build_outgoing(&tmp, &mid, None, Timestamp::now())?;
        self.append_to(FolderRole::Drafts, "(\\Draft \\Seen)", &out.rfc5322)
            .await?;
        if let Some(old) = replace
            && let Some(old_q) = imap_quote(old)
            && self.caps().await?.uidplus
            && let Some(drafts) = self.folder_for_role(FolderRole::Drafts).await?
        {
            let mut g = self.conn().await?;
            if let Some(c) = g.as_mut()
                && c.session.select(&drafts).await.is_ok()
                && let Ok(found) = c
                    .session
                    .uid_search(format!("HEADER Message-ID {old_q}"))
                    .await
                && !found.is_empty()
            {
                let set = uid_set(&found.into_iter().collect::<Vec<_>>());
                if let Ok(s) = c.session.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await {
                    let _: std::result::Result<Vec<_>, _> = s.try_collect().await;
                }
                if let Ok(s) = c.session.uid_expunge(&set).await {
                    let _: std::result::Result<Vec<_>, _> = s.try_collect().await;
                }
            }
        }
        Ok(mid)
    }

    async fn archive(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        let target = self.folder_for_role(FolderRole::Archive).await?.ok_or_else(|| {
            MailPilotError::not_supported("Deze account heeft geen archiefmap.")
                .with_hint("Stel een archiefmap in onder [accounts.<id>.folders] archive = \"...\" in config.toml.")
        })?;
        self.move_keys(messages, target).await
    }

    async fn trash(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        let target = self.folder_for_role(FolderRole::Trash).await?.ok_or_else(|| {
            MailPilotError::not_supported("Geen prullenbak gevonden; MailPilot verwijdert nooit definitief.")
                .with_hint("Stel de prullenbak in onder [accounts.<id>.folders] trash = \"...\" in config.toml.")
        })?;
        if let Some(k) = messages
            .iter()
            .find(|k| Self::folder_of(k) == Some(target.as_str()))
        {
            return Err(MailPilotError::policy(format!(
                "Bericht {k} staat al in de prullenbak. Definitief verwijderen is in MailPilot niet mogelijk."
            )));
        }
        self.move_keys(messages, target).await
    }

    async fn restore(&self, messages: &[MessageKey]) -> Result<ChangeResult> {
        let trash = self.folder_for_role(FolderRole::Trash).await?;
        if let Some(k) = messages
            .iter()
            .find(|k| Self::folder_of(k) != trash.as_deref())
        {
            return Err(MailPilotError::validation(format!(
                "Bericht {k} staat niet in de prullenbak."
            )));
        }
        self.move_keys(messages, "INBOX".into()).await
    }

    async fn move_to(&self, messages: &[MessageKey], folder: &str) -> Result<ChangeResult> {
        let target = self
            .resolve_folder(Some(&FolderSelector::Id(folder.to_owned())))
            .await?;
        let trash = self.folder_for_role(FolderRole::Trash).await?;
        if trash.as_deref() == Some(target.as_str()) {
            return self.trash(messages).await;
        }
        self.move_keys(messages, target).await
    }

    async fn set_read(&self, messages: &[MessageKey], read: bool) -> Result<ChangeResult> {
        let host = self.s.host.clone();
        let q = if read {
            "+FLAGS.SILENT (\\Seen)"
        } else {
            "-FLAGS.SILENT (\\Seen)"
        };
        self.mutate(messages, move |session, set, _caps, _folder| {
            let host = host.clone();
            Box::pin(async move {
                let _: Vec<_> = session
                    .uid_store(set, q)
                    .await
                    .map_err(|e| map_imap_err(&host, e))?
                    .try_collect()
                    .await
                    .map_err(|e| map_imap_err(&host, e))?;
                Ok(())
            })
        })
        .await
    }

    async fn set_labels(
        &self,
        _m: &[MessageKey],
        _a: &[String],
        _r: &[String],
    ) -> Result<ChangeResult> {
        Err(MailPilotError::not_supported(
            "Labels worden bij IMAP-accounts niet ondersteund; gebruik mappen.",
        ))
    }

    async fn store_sent_copy(&self, rfc5322: &[u8]) -> Result<()> {
        self.append_to(FolderRole::Sent, "(\\Seen)", rfc5322).await
    }

    async fn sent_contains(&self, message_id: &str) -> Result<Option<bool>> {
        let Some(q) = imap_quote(message_id) else {
            return Ok(None);
        };
        let Some(sent) = self.folder_for_role(FolderRole::Sent).await? else {
            return Ok(None);
        };
        let mut g = self.conn().await?;
        let r = async {
            let c = g
                .as_mut()
                .ok_or_else(|| MailPilotError::internal("Geen IMAP-verbinding."))?;
            c.session.examine(&sent).await.map_err(|e| self.err(e))?;
            let found = c
                .session
                .uid_search(format!("HEADER Message-ID {q}"))
                .await
                .map_err(|e| self.err(e))?;
            Ok(Some(!found.is_empty()))
        }
        .await;
        if r.is_err() {
            *g = None;
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_is_safe() {
        assert_eq!(imap_quote("factuur").as_deref(), Some("\"factuur\""));
        assert_eq!(imap_quote(r#"a"b\c"#).as_deref(), Some(r#""a\"b\\c""#));
        assert_eq!(imap_quote("a\r\nA1 DELETE INBOX"), None);
        assert_eq!(imap_quote("café"), None);
        assert_eq!(imap_quote(""), None);
    }

    #[test]
    fn criteria() {
        let q = MessageQuery {
            unread_only: true,
            text: Some("hosting".into()),
            limit: 10,
            ..Default::default()
        };
        assert_eq!(
            search_criteria(&q).ok(),
            Some(("UNSEEN TEXT \"hosting\"".to_owned(), None))
        );
        let q = MessageQuery {
            text: Some("Café".into()),
            ..Default::default()
        };
        assert_eq!(
            search_criteria(&q).ok(),
            Some(("ALL".to_owned(), Some("café".to_owned())))
        );
        let t = Timestamp::from_second(1_795_423_320).unwrap_or_else(|e| panic!("{e}"));
        let q = MessageQuery {
            since: Some(t),
            ..Default::default()
        };
        assert_eq!(
            search_criteria(&q).ok().map(|c| c.0),
            Some("SINCE 23-Nov-2026".to_owned())
        );
        let q = MessageQuery {
            from: Some("ü@x".into()),
            ..Default::default()
        };
        assert!(search_criteria(&q).is_err());
    }

    fn entry(raw: &str) -> FolderEntry {
        FolderEntry {
            raw: raw.into(),
            decoded: utf7::decode(raw),
            role: FolderRole::Other,
            selectable: true,
        }
    }

    #[test]
    fn role_assignment_priorities() {
        // Plesk/Dovecot style with INBOX. prefix and a SPECIAL-USE Trash elsewhere.
        let mut e = vec![
            entry("INBOX"),
            entry("INBOX.Sent"),
            entry("INBOX.Trash"),
            entry("INBOX.Deleted Items"),
            entry("INBOX.Drafts"),
            entry("INBOX.Spam"),
            entry("INBOX.Facturen"),
        ];
        assign_roles(&mut e, &[(3, FolderRole::Trash)], &FolderHints::default());
        let role = |n: &str| e.iter().find(|x| x.raw == n).map(|x| x.role);
        assert_eq!(role("INBOX"), Some(FolderRole::Inbox));
        assert_eq!(role("INBOX.Sent"), Some(FolderRole::Sent));
        assert_eq!(
            role("INBOX.Deleted Items"),
            Some(FolderRole::Trash),
            "SPECIAL-USE wins"
        );
        assert_eq!(
            role("INBOX.Trash"),
            Some(FolderRole::Other),
            "only one trash"
        );
        assert_eq!(role("INBOX.Drafts"), Some(FolderRole::Drafts));
        assert_eq!(role("INBOX.Spam"), Some(FolderRole::Junk));
        assert_eq!(role("INBOX.Facturen"), Some(FolderRole::Other));

        // A configured hint beats everything.
        let mut e2 = vec![entry("INBOX"), entry("INBOX.Trash"), entry("Prullenbak")];
        let hints = FolderHints {
            trash: Some("Prullenbak".into()),
            ..Default::default()
        };
        assign_roles(&mut e2, &[(1, FolderRole::Trash)], &hints);
        assert_eq!(e2[2].role, FolderRole::Trash);
        assert_eq!(e2[1].role, FolderRole::Other);
    }

    #[test]
    fn dutch_folder_names() {
        assert_eq!(role_from_name("Verzonden items"), FolderRole::Sent);
        assert_eq!(role_from_name("Ongewenste e-mail"), FolderRole::Junk);
        assert_eq!(role_from_name("Concepten"), FolderRole::Drafts);
        assert_eq!(role_from_name("Verwijderde items"), FolderRole::Trash);
        assert_eq!(role_from_name("inbox"), FolderRole::Inbox);
    }

    #[test]
    fn uid_sets() {
        assert_eq!(uid_set(&[3, 1, 20]), "3,1,20");
    }
}
