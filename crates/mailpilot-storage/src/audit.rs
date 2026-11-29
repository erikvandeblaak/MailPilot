//! Security audit log with a tamper-evident hash chain.
//!
//! Design adapted from AgentShield (ADR 0004): `hash = SHA-256(prev_hash ‖ "\n" ‖
//! record_json)`, genesis = 64 zeros, inserts in `BEGIN IMMEDIATE` so concurrent writers
//! (MCP server + TUI) keep one linear chain. Retention deletions are recorded as chain
//! breaks so verification can bridge them.
//!
//! Tamper-*evident*, not tamper-proof: a process running as the same user can rewrite the
//! whole chain. Records never contain message bodies or credentials; free-text detail is
//! passed through secret redaction before insertion.

use crate::{Store, db_err, ms};
use jiff::Timestamp;
use mailpilot_core::policy::{Interface, SecurityMode};
use mailpilot_core::{MailPilotError, Result};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Ok,
    Denied,
    Failed,
    Pending,
    Unknown,
}

impl AuditOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Denied => "denied",
            Self::Failed => "failed",
            Self::Pending => "pending",
            Self::Unknown => "unknown",
        }
    }
}

/// One audit event (what callers construct).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    /// e.g. `action.prepared`, `action.approved`, `action.executed`, `policy.denied`,
    /// `account.added`, `mcp.tool_call`.
    pub event: String,
    pub action_id: Option<String>,
    pub account_id: Option<String>,
    pub interface: Interface,
    pub mode: SecurityMode,
    pub outcome: AuditOutcome,
    pub error_code: Option<String>,
    pub correlation_id: Option<String>,
    /// Short, redacted description (no message bodies).
    pub detail: Option<String>,
}

/// A stored audit entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub ts_utc: String,
    #[serde(flatten)]
    pub event: AuditEvent,
    pub hash: String,
}

#[derive(Serialize)]
struct Record<'a> {
    ts_utc: &'a str,
    #[serde(flatten)]
    event: &'a AuditEvent,
}

fn chain_hash(prev: &str, record_json: &str) -> String {
    let mut h = Sha256::new();
    h.update(prev.as_bytes());
    h.update(b"\n");
    h.update(record_json.as_bytes());
    hex::encode(h.finalize())
}

/// Result of [`Store::verify_audit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChainReport {
    pub entries: u64,
    pub ok: bool,
    /// First entry id whose hash does not verify.
    pub first_bad_id: Option<i64>,
    pub recorded_breaks: u64,
}

impl Store {
    pub fn append_audit(&mut self, mut ev: AuditEvent, now: Timestamp) -> Result<i64> {
        ev.detail = ev.detail.map(|d| {
            mailpilot_core::redact::redact_secrets(&d)
                .chars()
                .take(1000)
                .collect()
        });
        let ts = now.to_string();
        let record_json = serde_json::to_string(&Record {
            ts_utc: &ts,
            event: &ev,
        })
        .map_err(|e| MailPilotError::internal(format!("Auditrecord: {e}")))?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let prev: String = tx
            .query_row("SELECT hash FROM audit ORDER BY id DESC LIMIT 1", [], |r| {
                r.get(0)
            })
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    // Empty table: continue from the last recorded break, if any.
                    tx.query_row(
                        "SELECT bridge_last_hash FROM chain_breaks ORDER BY id DESC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .or(Ok(GENESIS.to_owned()))
                }
                e => Err(e),
            })
            .map_err(db_err)?;
        let hash = chain_hash(&prev, &record_json);
        tx.execute(
            "INSERT INTO audit(ts_utc, event, action_id, account_id, interface, mode, outcome, error_code, correlation_id, record_json, prev_hash, hash, ts_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                ts,
                ev.event,
                ev.action_id,
                ev.account_id,
                ev.interface.as_str(),
                ev.mode.as_str(),
                ev.outcome.as_str(),
                ev.error_code,
                ev.correlation_id,
                record_json,
                prev,
                hash,
                ms(now)
            ],
        )
        .map_err(db_err)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(db_err)?;
        Ok(id)
    }

    /// Newest first.
    pub fn list_audit(&self, limit: u32, action_id: Option<&str>) -> Result<Vec<AuditEntry>> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT id, ts_utc, record_json, hash FROM audit WHERE (?1 IS NULL OR action_id = ?1) ORDER BY id DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![action_id, limit.min(10_000)], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, ts, json, hash) = row.map_err(db_err)?;
            let event: AuditEvent = serde_json::from_str(&json)
                .map_err(|e| MailPilotError::database(format!("Auditrecord onleesbaar: {e}")))?;
            out.push(AuditEntry {
                id,
                ts_utc: ts,
                event,
                hash,
            });
        }
        Ok(out)
    }

    /// Recompute the chain, bridging recorded retention breaks.
    pub fn verify_audit(&self) -> Result<ChainReport> {
        let breaks: Vec<(i64, i64, String, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT from_id, to_id, bridge_prev_hash, bridge_last_hash FROM chain_breaks ORDER BY id")
                .map_err(db_err)?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(db_err)?
                .collect::<rusqlite::Result<_>>()
                .map_err(db_err)?
        };
        let mut stmt = self
            .conn()
            .prepare("SELECT id, record_json, prev_hash, hash FROM audit ORDER BY id")
            .map_err(db_err)?;
        let mut rows = stmt.query([]).map_err(db_err)?;
        let mut expected_prev = GENESIS.to_owned();
        let mut last_id = 0i64;
        let mut n = 0u64;
        let mut first_bad = None;
        while let Some(r) = rows.next().map_err(db_err)? {
            let id: i64 = r.get(0).map_err(db_err)?;
            let json: String = r.get(1).map_err(db_err)?;
            let prev: String = r.get(2).map_err(db_err)?;
            let hash: String = r.get(3).map_err(db_err)?;
            n += 1;
            // Bridge gaps with recorded breaks. Several consecutive retention runs leave
            // several adjacent breaks, so walk them one by one.
            while first_bad.is_none() && id != last_id + 1 {
                match breaks.iter().find(|(from, to, bprev, _)| {
                    *from == last_id + 1 && *to < id && *bprev == expected_prev
                }) {
                    Some((_, to, _, blast)) => {
                        last_id = *to;
                        expected_prev = blast.clone();
                    }
                    None => first_bad = Some(id),
                }
            }
            if first_bad.is_none() && (prev != expected_prev || chain_hash(&prev, &json) != hash) {
                first_bad = Some(id);
            }
            expected_prev = hash;
            last_id = id;
        }
        Ok(ChainReport {
            entries: n,
            ok: first_bad.is_none(),
            first_bad_id: first_bad,
            recorded_breaks: breaks.len() as u64,
        })
    }

    /// Delete audit entries older than `days`, recording a chain break. Returns count.
    pub fn apply_audit_retention(&mut self, days: u32, now: Timestamp) -> Result<u64> {
        let cutoff = ms(now) - i64::from(days) * 86_400_000;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        // Only a contiguous prefix of old entries is removed: everything before the first
        // entry that is still within the retention period. A newer entry never gets deleted,
        // even if the clock went backwards for later entries.
        let first: Option<i64> = tx
            .query_row("SELECT MIN(id) FROM audit", [], |r| r.get(0))
            .map_err(db_err)?;
        let first_kept: Option<i64> = tx
            .query_row(
                "SELECT MIN(id) FROM audit WHERE ts_ms >= ?1",
                [cutoff],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let last: Option<i64> = tx
            .query_row("SELECT MAX(id) FROM audit", [], |r| r.get(0))
            .map_err(db_err)?;
        let (Some(from), Some(last)) = (first, last) else {
            tx.commit().map_err(db_err)?;
            return Ok(0);
        };
        let to = first_kept.map(|k| k - 1).unwrap_or(last);
        if to < from {
            tx.commit().map_err(db_err)?;
            return Ok(0);
        }
        let bridge_prev: String = tx
            .query_row("SELECT prev_hash FROM audit WHERE id = ?1", [from], |r| {
                r.get(0)
            })
            .map_err(db_err)?;
        let bridge_last: String = tx
            .query_row("SELECT hash FROM audit WHERE id = ?1", [to], |r| r.get(0))
            .map_err(db_err)?;
        let deleted = tx
            .execute(
                "DELETE FROM audit WHERE id BETWEEN ?1 AND ?2",
                params![from, to],
            )
            .map_err(db_err)?;
        tx.execute(
            "INSERT INTO chain_breaks(ts_utc, reason, from_id, to_id, deleted, bridge_prev_hash, bridge_last_hash)
             VALUES (?1, 'retention', ?2, ?3, ?4, ?5, ?6)",
            params![now.to_string(), from, to, deleted as i64, bridge_prev, bridge_last],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(deleted as u64)
    }
}
