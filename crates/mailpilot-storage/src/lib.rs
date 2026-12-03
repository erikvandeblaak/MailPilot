//! Local SQLite storage for MailPilot.
//!
//! * WAL mode, foreign keys, 5 s busy timeout, `secure_delete`.
//! * Pending actions move through the approval state machine with compare-and-swap updates
//!   inside `BEGIN IMMEDIATE` transactions, so two processes (e.g. the MCP server and the
//!   TUI) can never both approve or execute the same action.
//! * The audit log is hash-chained (tamper-evident, not tamper-proof; see THREAT_MODEL).
//! * Message bodies of received mail are not stored; the cache holds metadata only.

mod audit;
mod schema;

pub use audit::{AuditEntry, AuditEvent, AuditOutcome, ChainReport};
pub use schema::LATEST as SCHEMA_VERSION;

use jiff::Timestamp;
use mailpilot_core::approval::{ActionStatus, ApprovalRecord, PendingAction, check_executable};
use mailpilot_core::model::{DraftMessage, MessageSummary};
use mailpilot_core::policy::{ActionKind, Interface};
use mailpilot_core::{AccountId, MailPilotError, Result};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;
use uuid::Uuid;

pub(crate) fn db_err(e: rusqlite::Error) -> MailPilotError {
    MailPilotError::database(format!("Databasefout: {e}"))
        .with_hint("Voer 'mailpilot doctor' uit om de database te controleren.")
}

fn json_err(e: serde_json::Error) -> MailPilotError {
    MailPilotError::database(format!("Opgeslagen gegevens zijn onleesbaar: {e}"))
}

pub(crate) fn ms(t: Timestamp) -> i64 {
    t.as_millisecond()
}

fn from_ms(v: i64) -> Result<Timestamp> {
    Timestamp::from_millisecond(v)
        .map_err(|_| MailPilotError::database("Ongeldig tijdstip in database."))
}

/// A locally stored draft.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LocalDraft {
    pub id: String,
    pub draft: DraftMessage,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub provider_draft_id: Option<String>,
}

/// A sent message without an observed reply (see [`Store::sent_without_reply`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SentAwaitingReply {
    pub message_key: String,
    pub subject: String,
    /// JSON array of recipient addresses.
    pub to_json: String,
    pub date_ms: Option<i64>,
}

/// A received message without an observed reply (see [`Store::received_without_reply`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReceivedAwaitingReply {
    pub message_key: String,
    pub account_id: String,
    pub from_email: Option<String>,
    pub from_name: Option<String>,
    pub subject: String,
    pub date_ms: Option<i64>,
    pub unread: bool,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (and create/migrate) the database at `path`.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                MailPilotError::database(format!("Kan de datamap niet aanmaken: {e}"))
            })?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        Self::init(conn, true)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(db_err)?;
        Self::init(conn, false)
    }

    fn init(conn: Connection, wal: bool) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(db_err)?;
        if wal {
            conn.pragma_update(None, "journal_mode", "WAL")
                .map_err(db_err)?;
        }
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(db_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(db_err)?;
        conn.pragma_update(None, "secure_delete", "ON")
            .map_err(db_err)?;
        schema::migrate(&conn).map_err(db_err)?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)
    }

    /// SQLite `quick_check`.
    pub fn quick_check(&self) -> Result<String> {
        self.conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(db_err)
    }

    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(db_err)
    }

    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    // ---------------------------------------------------------------- drafts

    /// Create (`id = None`) or update a local draft.
    pub fn save_draft(
        &mut self,
        id: Option<&str>,
        draft: &DraftMessage,
        now: Timestamp,
    ) -> Result<LocalDraft> {
        draft.validate()?;
        let json = serde_json::to_string(draft).map_err(json_err)?;
        match id {
            None => {
                let id = Uuid::new_v4().to_string();
                self.conn
                    .execute(
                        "INSERT INTO drafts(id, account_id, draft_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                        params![id, draft.account.as_str(), json, ms(now)],
                    )
                    .map_err(db_err)?;
                self.get_draft(&id)?
                    .ok_or_else(|| MailPilotError::internal("Concept verdwenen na opslaan."))
            }
            Some(id) => {
                let existing = self.get_draft(id)?.ok_or_else(|| {
                    MailPilotError::not_found(format!("Concept {id} bestaat niet."))
                })?;
                if existing.draft.account != draft.account {
                    return Err(MailPilotError::policy(
                        "Een concept kan niet naar een ander account worden verplaatst. Maak een nieuw concept.",
                    ));
                }
                self.conn
                    .execute(
                        "UPDATE drafts SET draft_json = ?2, updated_at = ?3 WHERE id = ?1",
                        params![id, json, ms(now)],
                    )
                    .map_err(db_err)?;
                self.get_draft(id)?
                    .ok_or_else(|| MailPilotError::internal("Concept verdwenen na opslaan."))
            }
        }
    }

    pub fn set_provider_draft_id(&self, id: &str, provider_id: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE drafts SET provider_draft_id = ?2 WHERE id = ?1",
                params![id, provider_id],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<LocalDraft>> {
        self.conn
            .query_row(
                "SELECT id, draft_json, created_at, updated_at, provider_draft_id FROM drafts WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(db_err)?
            .map(Self::draft_row)
            .transpose()
    }

    fn draft_row(row: (String, String, i64, i64, Option<String>)) -> Result<LocalDraft> {
        Ok(LocalDraft {
            id: row.0,
            draft: serde_json::from_str(&row.1).map_err(json_err)?,
            created_at: from_ms(row.2)?,
            updated_at: from_ms(row.3)?,
            provider_draft_id: row.4,
        })
    }

    pub fn list_drafts(&self, account: Option<&AccountId>, limit: u32) -> Result<Vec<LocalDraft>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, draft_json, created_at, updated_at, provider_draft_id FROM drafts
                 WHERE (?1 IS NULL OR account_id = ?1) ORDER BY updated_at DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![account.map(|a| a.as_str()), limit.min(1000)], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .map_err(db_err)?;
        rows.map(|r| r.map_err(db_err).and_then(Self::draft_row))
            .collect()
    }

    /// Delete a local draft (local data only; never touches the provider).
    pub fn delete_draft(&self, id: &str) -> Result<bool> {
        self.conn
            .execute("DELETE FROM drafts WHERE id = ?1", [id])
            .map(|n| n > 0)
            .map_err(db_err)
    }

    // ------------------------------------------------------- pending actions

    pub fn insert_action(&mut self, a: &PendingAction) -> Result<()> {
        // New actions always start in AwaitingApproval; any other status would skip the
        // approval step of the state machine.
        if a.status != ActionStatus::AwaitingApproval {
            return Err(MailPilotError::policy(
                "Een nieuwe actie moet de status 'wacht op goedkeuring' hebben.",
            ));
        }
        if !a.integrity_ok() {
            return Err(MailPilotError::internal(
                "Actie heeft een ongeldige integriteitshash.",
            ));
        }
        let json = serde_json::to_string(a).map_err(json_err)?;
        self.conn
            .execute(
                "INSERT INTO pending_actions(id, account_id, kind, status, action_json, content_hash, created_at, expires_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7)",
                params![
                    a.id.to_string(),
                    a.account.as_str(),
                    a.kind.as_str(),
                    a.status.as_str(),
                    json,
                    a.content_hash,
                    ms(a.created_at),
                    ms(a.expires_at)
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Load an action. The stored status column is authoritative (the JSON copy holds the
    /// status at creation time).
    pub fn get_action(&self, id: &Uuid) -> Result<Option<PendingAction>> {
        Self::get_action_in(&self.conn, id)
    }

    fn get_action_in(conn: &Connection, id: &Uuid) -> Result<Option<PendingAction>> {
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT action_json, status, content_hash FROM pending_actions WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((json, status, hash)) = row else {
            return Ok(None);
        };
        let mut a: PendingAction = serde_json::from_str(&json).map_err(json_err)?;
        a.status = ActionStatus::parse(&status)
            .ok_or_else(|| MailPilotError::database("Onbekende actiestatus in database."))?;
        // The hash column and the JSON copy must agree; otherwise somebody edited the row.
        if a.content_hash != hash {
            return Err(MailPilotError::policy(
                "Actie in de database is inconsistent (hash wijkt af). De actie is geblokkeerd.",
            ));
        }
        Ok(Some(a))
    }

    pub fn list_actions(
        &self,
        statuses: &[ActionStatus],
        limit: u32,
    ) -> Result<Vec<PendingAction>> {
        // Filter in SQL so older matching rows are never hidden behind newer ones.
        let wanted: Vec<&'static str> = if statuses.is_empty() {
            mailpilot_core::approval::ALL_STATUSES
                .iter()
                .map(|s| s.as_str())
                .collect()
        } else {
            statuses.iter().map(|s| s.as_str()).collect()
        };
        let placeholders = (0..wanted.len())
            .map(|i| format!("?{}", i + 2))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT id FROM pending_actions WHERE status IN ({placeholders}) ORDER BY created_at DESC, id LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let mut params: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(i64::from(limit.min(10_000)))];
        for w in &wanted {
            params.push(Box::new(*w));
        }
        let ids: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), |r| r.get(0))
            .map_err(db_err)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_err)?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let id = Uuid::parse_str(&id)
                .map_err(|_| MailPilotError::database("Ongeldige actie-id."))?;
            // Rows that fail the consistency check are skipped here (they can never be
            // approved or executed); `get_action` reports them explicitly.
            if let Ok(Some(a)) = self.get_action(&id) {
                out.push(a);
            }
        }
        Ok(out)
    }

    /// Actions stuck in `Executing` (e.g. after a crash or power loss) longer than
    /// `older_than` are moved to `UnknownOutcome`: they are never retried automatically and
    /// require reconciliation or a user decision. Returns the affected ids.
    pub fn recover_stale_executing(
        &mut self,
        older_than: jiff::SignedDuration,
        now: Timestamp,
    ) -> Result<Vec<Uuid>> {
        let cutoff = ms(now) - older_than.as_millis() as i64;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let ids: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT id FROM pending_actions WHERE status = 'executing' AND updated_at <= ?1")
                .map_err(db_err)?;
            stmt.query_map([cutoff], |r| r.get(0))
                .map_err(db_err)?
                .collect::<rusqlite::Result<_>>()
                .map_err(db_err)?
        };
        let mut out = Vec::new();
        for id in ids {
            let Ok(uuid) = Uuid::parse_str(&id) else {
                continue;
            };
            if Self::cas(
                &tx,
                &uuid,
                ActionStatus::Executing,
                ActionStatus::UnknownOutcome,
                now,
            )? {
                tx.execute(
                    "UPDATE pending_actions SET result_detail = 'Uitvoering onderbroken (proces gestopt); uitkomst onbekend.', error_code = 'uncertain_outcome' WHERE id = ?1",
                    [&id],
                )
                .map_err(db_err)?;
                out.push(uuid);
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(out)
    }

    /// Compare-and-swap status transition validated against the state machine.
    fn cas(
        conn: &Connection,
        id: &Uuid,
        from: ActionStatus,
        to: ActionStatus,
        now: Timestamp,
    ) -> Result<bool> {
        if !from.can_transition_to(to) {
            return Err(MailPilotError::policy(format!(
                "Ongeldige statusovergang: {} → {}.",
                from.label_nl(),
                to.label_nl()
            )));
        }
        let n = conn
            .execute(
                "UPDATE pending_actions SET status = ?3, updated_at = ?4 WHERE id = ?1 AND status = ?2",
                params![id.to_string(), from.as_str(), to.as_str(), ms(now)],
            )
            .map_err(db_err)?;
        Ok(n == 1)
    }

    /// Cancel an action that has not started executing. Allowed from any interface: it
    /// can only make things safer.
    pub fn cancel_action(&mut self, id: &Uuid, now: Timestamp) -> Result<ActionStatus> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let a = Self::get_action_in(&tx, id)?
            .ok_or_else(|| MailPilotError::not_found("Actie niet gevonden."))?;
        if !a.status.can_transition_to(ActionStatus::Cancelled) {
            return Err(MailPilotError::policy(format!(
                "Actie kan niet meer worden geannuleerd (status: {}).",
                a.status.label_nl()
            )));
        }
        Self::cas(&tx, id, a.status, ActionStatus::Cancelled, now)?;
        tx.commit().map_err(db_err)?;
        Ok(ActionStatus::Cancelled)
    }

    /// Reject an action (trusted interface only).
    pub fn reject_action(&mut self, id: &Uuid, interface: Interface, now: Timestamp) -> Result<()> {
        if !interface.may_approve() {
            return Err(MailPilotError::policy(
                "Afwijzen kan alleen in de vertrouwde lokale interface.",
            ));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        if !Self::cas(
            &tx,
            id,
            ActionStatus::AwaitingApproval,
            ActionStatus::Rejected,
            now,
        )? {
            return Err(MailPilotError::policy(
                "Actie wacht niet (meer) op goedkeuring.",
            ));
        }
        tx.commit().map_err(db_err)
    }

    /// Store a human approval and move `AwaitingApproval → Approved` atomically.
    ///
    /// `displayed_hash` is the hash of the action as rendered to the user. The action is
    /// re-read inside the transaction, so a modification between display and approval is
    /// detected.
    pub fn approve_action(
        &mut self,
        id: &Uuid,
        displayed_hash: &str,
        interface: Interface,
        now: Timestamp,
        validity: jiff::SignedDuration,
    ) -> Result<ApprovalRecord> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let a = Self::get_action_in(&tx, id)?
            .ok_or_else(|| MailPilotError::not_found("Actie niet gevonden."))?;
        let rec = ApprovalRecord::grant(&a, displayed_hash, interface, now, validity)?;
        if !Self::cas(
            &tx,
            id,
            ActionStatus::AwaitingApproval,
            ActionStatus::Approved,
            now,
        )? {
            return Err(MailPilotError::policy(
                "Actie is intussen door een ander proces gewijzigd.",
            ));
        }
        tx.execute(
            "INSERT INTO approvals(action_id, approved_hash, approved_at, valid_until, interface, approval_nonce)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                rec.action_id.to_string(),
                rec.approved_hash,
                ms(rec.approved_at),
                ms(rec.valid_until),
                rec.interface.as_str(),
                rec.approval_nonce
            ],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(rec)
    }

    fn get_approval_in(
        conn: &Connection,
        id: &Uuid,
    ) -> Result<Option<(ApprovalRecord, Option<i64>)>> {
        let row: Option<(String, i64, i64, String, String, Option<i64>)> = conn
            .query_row(
                "SELECT approved_hash, approved_at, valid_until, interface, approval_nonce, used_at FROM approvals WHERE action_id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((hash, at, until, iface, nonce, used)) = row else {
            return Ok(None);
        };
        let interface = match iface.as_str() {
            "tui" => Interface::Tui,
            "cli_interactive" => Interface::CliInteractive,
            "gui" => Interface::Gui,
            // Any other value cannot have been written by `approve_action`.
            _ => {
                return Err(MailPilotError::policy(
                    "Goedkeuring met onbekende herkomst. Geblokkeerd.",
                ));
            }
        };
        Ok(Some((
            ApprovalRecord {
                action_id: *id,
                approved_hash: hash,
                approved_at: from_ms(at)?,
                valid_until: from_ms(until)?,
                interface,
                approval_nonce: nonce,
            },
            used,
        )))
    }

    /// Final gate: verify the approval and move `Approved → Executing` (single use).
    /// Returns the action to execute.
    pub fn begin_execution(&mut self, id: &Uuid, now: Timestamp) -> Result<PendingAction> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let a = Self::get_action_in(&tx, id)?
            .ok_or_else(|| MailPilotError::not_found("Actie niet gevonden."))?;
        let (rec, used) = Self::get_approval_in(&tx, id)?
            .ok_or_else(|| MailPilotError::policy("Er is geen goedkeuring voor deze actie."))?;
        if used.is_some() {
            return Err(MailPilotError::policy("Deze goedkeuring is al gebruikt."));
        }
        check_executable(&a, &rec, now)?;
        if !Self::cas(
            &tx,
            id,
            ActionStatus::Approved,
            ActionStatus::Executing,
            now,
        )? {
            return Err(MailPilotError::policy(
                "Actie wordt al uitgevoerd of is gewijzigd.",
            ));
        }
        tx.execute(
            "UPDATE approvals SET used_at = ?2 WHERE action_id = ?1 AND used_at IS NULL",
            params![id.to_string(), ms(now)],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        let mut a = a;
        a.status = ActionStatus::Executing;
        Ok(a)
    }

    /// Record the result of an execution (`Executing → Succeeded|Failed|UnknownOutcome`) or
    /// of a reconciliation (`UnknownOutcome → Succeeded|Failed`).
    pub fn finish_execution(
        &mut self,
        id: &Uuid,
        to: ActionStatus,
        detail: Option<&str>,
        error_code: Option<&str>,
        now: Timestamp,
    ) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let a = Self::get_action_in(&tx, id)?
            .ok_or_else(|| MailPilotError::not_found("Actie niet gevonden."))?;
        if !matches!(
            a.status,
            ActionStatus::Executing | ActionStatus::UnknownOutcome
        ) {
            return Err(MailPilotError::policy("Actie is niet in uitvoering."));
        }
        if !Self::cas(&tx, id, a.status, to, now)? {
            return Err(MailPilotError::policy("Actiestatus is intussen gewijzigd."));
        }
        let detail = detail.map(|d| {
            mailpilot_core::redact::redact_secrets(d)
                .chars()
                .take(2000)
                .collect::<String>()
        });
        tx.execute(
            "UPDATE pending_actions SET result_detail = ?2, error_code = ?3 WHERE id = ?1",
            params![id.to_string(), detail, error_code],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)
    }

    /// Result detail and error code recorded by `finish_execution`.
    pub fn action_result(&self, id: &Uuid) -> Result<Option<(Option<String>, Option<String>)>> {
        self.conn
            .query_row(
                "SELECT result_detail, error_code FROM pending_actions WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)
    }

    /// Expire actions whose time has passed. Returns the ids that were expired.
    pub fn expire_due(&mut self, now: Timestamp) -> Result<Vec<Uuid>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let ids: Vec<(String, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, status FROM pending_actions WHERE expires_at <= ?1 AND status IN ('awaiting_approval', 'approved')",
                )
                .map_err(db_err)?;
            stmt.query_map([ms(now)], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db_err)?
                .collect::<rusqlite::Result<_>>()
                .map_err(db_err)?
        };
        let mut out = Vec::new();
        for (id, st) in ids {
            let (Ok(uuid), Some(st)) = (Uuid::parse_str(&id), ActionStatus::parse(&st)) else {
                continue;
            };
            if Self::cas(&tx, &uuid, st, ActionStatus::Expired, now)? {
                out.push(uuid);
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(out)
    }

    pub fn count_actions(&self, status: ActionStatus) -> Result<u64> {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM pending_actions WHERE status = ?1",
                [status.as_str()],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as u64)
            .map_err(db_err)
    }

    // ------------------------------------------------------- metadata cache

    /// Insert or update message metadata (no bodies).
    pub fn upsert_messages(
        &mut self,
        items: &[MessageSummary],
        is_sent: bool,
        now: Timestamp,
    ) -> Result<()> {
        let tx = self.conn.transaction().map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO messages(message_key, account_id, folder, thread_key, message_id, in_reply_to, from_email, from_name,
                        to_json, subject, date_ms, unread, flagged, has_attachments, is_sent, labels_json, seen_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?17, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                     ON CONFLICT(message_key) DO UPDATE SET
                        folder = excluded.folder, thread_key = excluded.thread_key, in_reply_to = COALESCE(excluded.in_reply_to, messages.in_reply_to), unread = excluded.unread,
                        flagged = excluded.flagged, labels_json = excluded.labels_json, seen_at = excluded.seen_at,
                        is_sent = MAX(messages.is_sent, excluded.is_sent)",
                )
                .map_err(db_err)?;
            for m in items {
                let to: Vec<&str> = m.to.iter().map(|a| a.email.as_str()).collect();
                stmt.execute(params![
                    m.key.to_string(),
                    m.key.account.as_str(),
                    m.folder,
                    m.thread.as_ref().map(|t| t.to_string()),
                    m.message_id,
                    m.from.as_ref().map(|a| a.email.to_ascii_lowercase()),
                    m.from.as_ref().and_then(|a| a.name.clone()),
                    serde_json::to_string(&to).map_err(json_err)?,
                    m.subject,
                    m.date.map(ms),
                    m.unread,
                    m.flagged,
                    m.has_attachments,
                    is_sent,
                    serde_json::to_string(&m.labels).map_err(json_err)?,
                    ms(now),
                    m.in_reply_to,
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    /// Record the In-Reply-To header of a cached message (used for follow-up detection).
    pub fn set_in_reply_to(&self, message_key: &str, in_reply_to: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE messages SET in_reply_to = ?2 WHERE message_key = ?1",
                params![message_key, in_reply_to],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Received/sent counts per local day (UTC day boundaries) for the last `days` days.
    pub fn daily_counts(
        &self,
        account: Option<&AccountId>,
        days: u32,
        now: Timestamp,
    ) -> Result<Vec<(i64, u64, u64)>> {
        let day_ms: i64 = 86_400_000;
        let since = ms(now) - i64::from(days) * day_ms;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT date_ms / ?1 AS d, SUM(1 - is_sent), SUM(is_sent) FROM messages
                 WHERE date_ms >= ?2 AND (?3 IS NULL OR account_id = ?3) GROUP BY d ORDER BY d",
            )
            .map_err(db_err)?;
        stmt.query_map(params![day_ms, since, account.map(|a| a.as_str())], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?.max(0) as u64,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)
    }

    /// Cached message counts: (total, unread) per account.
    pub fn message_counts(&self) -> Result<Vec<(String, u64, u64)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT account_id, COUNT(*), SUM(unread) FROM messages WHERE is_sent = 0 GROUP BY account_id ORDER BY account_id")
            .map_err(db_err)?;
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0).max(0) as u64,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)
    }

    /// Sent messages older than `min_age` without an observed reply (a cached message whose
    /// In-Reply-To equals the sent Message-ID, or a later received message in the same thread).
    pub fn sent_without_reply(
        &self,
        account: Option<&AccountId>,
        min_age: jiff::SignedDuration,
        max_age: jiff::SignedDuration,
        now: Timestamp,
        limit: u32,
    ) -> Result<Vec<SentAwaitingReply>> {
        let newest = ms(now) - min_age.as_millis() as i64;
        let oldest = ms(now) - max_age.as_millis() as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.message_key, s.subject, s.to_json, s.date_ms FROM messages s
                 WHERE s.is_sent = 1 AND s.date_ms <= ?1 AND s.date_ms >= ?2 AND (?3 IS NULL OR s.account_id = ?3)
                   AND s.message_id IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM messages r WHERE r.in_reply_to = s.message_id AND r.is_sent = 0)
                   AND NOT EXISTS (SELECT 1 FROM messages r WHERE r.thread_key = s.thread_key AND r.is_sent = 0
                                   AND s.thread_key IS NOT NULL AND r.date_ms > s.date_ms)
                 ORDER BY s.date_ms DESC LIMIT ?4",
            )
            .map_err(db_err)?;
        stmt.query_map(
            params![newest, oldest, account.map(|a| a.as_str()), limit.min(500)],
            |r| {
                Ok(SentAwaitingReply {
                    message_key: r.get(0)?,
                    subject: r.get(1)?,
                    to_json: r.get(2)?,
                    date_ms: r.get(3)?,
                })
            },
        )
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)
    }

    /// Received messages from the last `within` period to which no sent message replies
    /// (no cached sent message with In-Reply-To = its Message-ID, and no later sent message
    /// in the same thread). Newest first.
    pub fn received_without_reply(
        &self,
        account: Option<&AccountId>,
        within: jiff::SignedDuration,
        now: Timestamp,
        limit: u32,
    ) -> Result<Vec<ReceivedAwaitingReply>> {
        let oldest = ms(now) - within.as_millis() as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.message_key, r.account_id, r.from_email, r.from_name, r.subject, r.date_ms, r.unread FROM messages r
                 WHERE r.is_sent = 0 AND r.date_ms >= ?1 AND (?2 IS NULL OR r.account_id = ?2)
                   AND (r.folder IS NULL OR r.folder = 'INBOX')
                   AND NOT EXISTS (SELECT 1 FROM messages s WHERE s.is_sent = 1 AND r.message_id IS NOT NULL AND s.in_reply_to = r.message_id)
                   AND NOT EXISTS (SELECT 1 FROM messages s WHERE s.is_sent = 1 AND r.thread_key IS NOT NULL AND s.thread_key = r.thread_key AND s.date_ms > r.date_ms)
                 ORDER BY r.date_ms DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        stmt.query_map(
            params![oldest, account.map(|a| a.as_str()), limit.min(500)],
            |r| {
                Ok(ReceivedAwaitingReply {
                    message_key: r.get(0)?,
                    account_id: r.get(1)?,
                    from_email: r.get(2)?,
                    from_name: r.get(3)?,
                    subject: r.get(4)?,
                    date_ms: r.get(5)?,
                    unread: r.get::<_, i64>(6)? != 0,
                })
            },
        )
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)
    }

    /// Cached message keys of a conversation, oldest first.
    pub fn thread_message_keys(&self, thread_key: &str, limit: u32) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT message_key FROM messages WHERE thread_key = ?1 ORDER BY date_ms ASC LIMIT ?2")
            .map_err(db_err)?;
        stmt.query_map(params![thread_key, limit.min(500)], |r| r.get(0))
            .map_err(db_err)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_err)
    }

    /// Cached metadata rows (newest first) for statistics/briefing: (key, account, from,
    /// subject, date_ms, unread, is_sent).
    pub fn recent_cached(
        &self,
        account: Option<&AccountId>,
        since_ms: i64,
        limit: u32,
    ) -> Result<Vec<ReceivedAwaitingReply>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT message_key, account_id, from_email, from_name, subject, date_ms, unread FROM messages
                 WHERE is_sent = 0 AND date_ms >= ?1 AND (?2 IS NULL OR account_id = ?2) ORDER BY date_ms DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        stmt.query_map(
            params![since_ms, account.map(|a| a.as_str()), limit.min(5000)],
            |r| {
                Ok(ReceivedAwaitingReply {
                    message_key: r.get(0)?,
                    account_id: r.get(1)?,
                    from_email: r.get(2)?,
                    from_name: r.get(3)?,
                    subject: r.get(4)?,
                    date_ms: r.get(5)?,
                    unread: r.get::<_, i64>(6)? != 0,
                })
            },
        )
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)
    }

    pub fn sync_cursor(&self, account: &AccountId, scope: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT cursor FROM sync_state WHERE account_id = ?1 AND scope = ?2",
                params![account.as_str(), scope],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)
    }

    pub fn set_sync_cursor(
        &self,
        account: &AccountId,
        scope: &str,
        cursor: &str,
        now: Timestamp,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO sync_state(account_id, scope, cursor, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account_id, scope) DO UPDATE SET cursor = excluded.cursor, updated_at = excluded.updated_at",
                params![account.as_str(), scope, cursor, ms(now)],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Drop the message cache and sync cursors of an account (after its server or mailbox
    /// changed: cached UIDs would point into another mailbox). Drafts, actions and audit
    /// entries are kept.
    pub fn reset_message_cache(&mut self, account: &AccountId) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        for sql in [
            "DELETE FROM messages WHERE account_id = ?1",
            "DELETE FROM sync_state WHERE account_id = ?1",
        ] {
            tx.execute(sql, [account.as_str()]).map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    /// Remove all cached data of an account (on account removal). Audit entries remain.
    pub fn forget_account(&mut self, account: &AccountId) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        for sql in [
            "DELETE FROM messages WHERE account_id = ?1",
            "DELETE FROM sync_state WHERE account_id = ?1",
            "DELETE FROM drafts WHERE account_id = ?1",
        ] {
            tx.execute(sql, [account.as_str()]).map_err(db_err)?;
        }
        // Pending actions go through the state machine (cancelled, updated_at set).
        let ids: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT id, status FROM pending_actions WHERE account_id = ?1 AND status IN ('awaiting_approval','approved','prepared')")
                .map_err(db_err)?;
            stmt.query_map([account.as_str()], |r| {
                Ok(format!(
                    "{}|{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?
                ))
            })
            .map_err(db_err)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_err)?
        };
        let now = Timestamp::now();
        for row in ids {
            let Some((id, st)) = row.split_once('|') else {
                continue;
            };
            if let (Ok(uuid), Some(st)) = (Uuid::parse_str(id), ActionStatus::parse(st)) {
                Self::cas(&tx, &uuid, st, ActionStatus::Cancelled, now)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

/// Kinds that the executor knows; helps callers render statistics.
pub fn action_kinds() -> &'static [ActionKind] {
    &[
        ActionKind::Send,
        ActionKind::Archive,
        ActionKind::Trash,
        ActionKind::Restore,
        ActionKind::Move,
        ActionKind::MarkRead,
        ActionKind::MarkUnread,
        ActionKind::Label,
    ]
}

#[cfg(test)]
mod tests;
