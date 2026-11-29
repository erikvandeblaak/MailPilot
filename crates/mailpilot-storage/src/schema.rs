//! Forward-only migrations keyed on `PRAGMA user_version` (pattern from AgentShield ADR 0004).

use rusqlite::Connection;

pub const MIGRATIONS: &[&str] = &[
    // v1
    r#"
    CREATE TABLE meta (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );

    -- Local drafts. Bodies of the user's own drafts are stored (they are the user's work);
    -- received mail bodies are not stored by default.
    CREATE TABLE drafts (
        id          TEXT PRIMARY KEY,
        account_id  TEXT NOT NULL,
        draft_json  TEXT NOT NULL,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL,
        provider_draft_id TEXT
    );
    CREATE INDEX idx_drafts_account ON drafts(account_id, updated_at);

    CREATE TABLE pending_actions (
        id            TEXT PRIMARY KEY,
        account_id    TEXT NOT NULL,
        kind          TEXT NOT NULL,
        status        TEXT NOT NULL,
        action_json   TEXT NOT NULL,
        content_hash  TEXT NOT NULL,
        created_at    INTEGER NOT NULL,
        expires_at    INTEGER NOT NULL,
        updated_at    INTEGER NOT NULL,
        result_detail TEXT,
        error_code    TEXT
    );
    CREATE INDEX idx_actions_status ON pending_actions(status, created_at);
    CREATE INDEX idx_actions_account ON pending_actions(account_id, created_at);

    CREATE TABLE approvals (
        action_id      TEXT PRIMARY KEY REFERENCES pending_actions(id) ON DELETE CASCADE,
        approved_hash  TEXT NOT NULL,
        approved_at    INTEGER NOT NULL,
        valid_until    INTEGER NOT NULL,
        interface      TEXT NOT NULL,
        approval_nonce TEXT NOT NULL UNIQUE,
        used_at        INTEGER
    );

    -- Security audit log: append-only, hash-chained. No message bodies or credentials.
    CREATE TABLE audit (
        id             INTEGER PRIMARY KEY AUTOINCREMENT,
        ts_utc         TEXT NOT NULL,
        ts_ms          INTEGER NOT NULL,
        event          TEXT NOT NULL,
        action_id      TEXT,
        account_id     TEXT,
        interface      TEXT NOT NULL,
        mode           TEXT NOT NULL,
        outcome        TEXT NOT NULL,
        error_code     TEXT,
        correlation_id TEXT,
        record_json    TEXT NOT NULL,
        prev_hash      TEXT NOT NULL,
        hash           TEXT NOT NULL
    );
    CREATE INDEX idx_audit_ts ON audit(ts_ms);
    CREATE INDEX idx_audit_action ON audit(action_id);

    CREATE TABLE chain_breaks (
        id               INTEGER PRIMARY KEY AUTOINCREMENT,
        ts_utc           TEXT NOT NULL,
        reason           TEXT NOT NULL,
        from_id          INTEGER NOT NULL,
        to_id            INTEGER NOT NULL,
        deleted          INTEGER NOT NULL,
        bridge_prev_hash TEXT NOT NULL,
        bridge_last_hash TEXT NOT NULL
    );

    -- Message metadata cache (no bodies). Used for statistics, follow-ups and fast lists.
    CREATE TABLE messages (
        message_key  TEXT PRIMARY KEY,
        account_id   TEXT NOT NULL,
        folder       TEXT,
        thread_key   TEXT,
        message_id   TEXT,
        in_reply_to  TEXT,
        from_email   TEXT,
        from_name    TEXT,
        to_json      TEXT NOT NULL,
        subject      TEXT NOT NULL,
        date_ms      INTEGER,
        unread       INTEGER NOT NULL,
        flagged      INTEGER NOT NULL,
        has_attachments INTEGER NOT NULL,
        is_sent      INTEGER NOT NULL,
        labels_json  TEXT NOT NULL,
        seen_at      INTEGER NOT NULL
    );
    CREATE INDEX idx_messages_account_date ON messages(account_id, date_ms);
    CREATE INDEX idx_messages_msgid ON messages(message_id);
    CREATE INDEX idx_messages_inreplyto ON messages(in_reply_to);
    CREATE INDEX idx_messages_thread ON messages(thread_key);

    CREATE TABLE sync_state (
        account_id TEXT NOT NULL,
        scope      TEXT NOT NULL,
        cursor     TEXT NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (account_id, scope)
    );
    "#,
];

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > MIGRATIONS.len() as i64 {
        // A newer MailPilot created this database; never downgrade or guess.
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "database schema {current} is newer than this MailPilot version supports ({})",
            MIGRATIONS.len()
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let v = i as i64 + 1;
        if v > current {
            conn.execute_batch(&format!(
                "BEGIN IMMEDIATE; {sql}; PRAGMA user_version = {v}; COMMIT;"
            ))?;
        }
    }
    Ok(())
}

pub const LATEST: i64 = MIGRATIONS.len() as i64;
