use rusqlite::{Connection, TransactionBehavior};

const SCHEMA_VERSION: i32 = 3;

/// Apply standard WAL / concurrency / foreign-key pragmas on a SQLite connection.
pub fn apply_pragmas(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA busy_timeout = 5000;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;
        ",
    )?;
    Ok(())
}

/// Run idempotent schema migrations keyed on `PRAGMA user_version`.
pub fn migrate(conn: &mut Connection) -> anyhow::Result<()> {
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version < 1 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V1)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    if version < 2 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V2)?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
    }
    if version < 3 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V3)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
    }
    Ok(())
}

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    session_id      TEXT PRIMARY KEY,
    client_name     TEXT NOT NULL,
    client_version  TEXT NOT NULL,
    model           TEXT,
    pid             INTEGER NOT NULL,
    ppid            INTEGER NOT NULL,
    role            TEXT NOT NULL DEFAULT 'unassigned'
                        CHECK (role IN ('unassigned', 'mastermind', 'worker')),
    status          TEXT NOT NULL DEFAULT 'connected'
                        CHECK (status IN ('connected', 'coding', 'testing', 'idle', 'disconnected')),
    current_task_id TEXT NULL,
    started_at      INTEGER NOT NULL,
    last_seen       INTEGER NOT NULL,
    proc_start_time INTEGER NULL
);

CREATE TABLE IF NOT EXISTS tasks (
    task_id             TEXT PRIMARY KEY,
    title               TEXT NOT NULL,
    spec                TEXT NOT NULL DEFAULT '',
    acceptance_criteria TEXT NOT NULL DEFAULT '',
    status              TEXT NOT NULL DEFAULT 'ready'
                            CHECK (status IN ('ready', 'in_progress', 'review', 'blocked', 'done', 'orphaned')),
    depends_on_json     TEXT NOT NULL DEFAULT '[]',
    modules_json        TEXT NOT NULL DEFAULT '[]',
    assigned_session_id TEXT NULL REFERENCES sessions(session_id) ON DELETE SET NULL,
    worktree_path       TEXT,
    branch_name         TEXT,
    priority            INTEGER NOT NULL DEFAULT 100,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS attempts (
    attempt_id        INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id           TEXT NOT NULL REFERENCES tasks(task_id) ON DELETE CASCADE,
    session_id        TEXT NULL,
    model             TEXT,
    outcome           TEXT NOT NULL
                          CHECK (outcome IN ('checkpoint', 'failed', 'abandoned', 'submitted', 'rejected')),
    summary           TEXT NOT NULL DEFAULT '',
    error_log         TEXT,
    rejected_approach TEXT,
    diff_summary      TEXT,
    created_at        INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS locks (
    lock_id          INTEGER PRIMARY KEY AUTOINCREMENT,
    module_path      TEXT NOT NULL,
    owner_session_id TEXT NULL,
    task_id          TEXT NULL,
    locked_by        TEXT NOT NULL CHECK (locked_by IN ('mastermind', 'human', 'worker')),
    reason           TEXT NOT NULL DEFAULT '',
    expires_at       INTEGER NULL,
    created_at       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS graph_files (
    file_path  TEXT PRIMARY KEY,
    file_hash  TEXT NOT NULL,
    language   TEXT NOT NULL,
    indexed_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS graph_nodes (
    node_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    file_path   TEXT NOT NULL REFERENCES graph_files(file_path) ON DELETE CASCADE,
    file_hash   TEXT NOT NULL,
    symbol_name TEXT NOT NULL,
    kind        TEXT NOT NULL,
    start_line  INTEGER NOT NULL,
    end_line    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS graph_edges (
    edge_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    src_node_id INTEGER NOT NULL REFERENCES graph_nodes(node_id) ON DELETE CASCADE,
    dst_node_id INTEGER NULL REFERENCES graph_nodes(node_id) ON DELETE SET NULL,
    dst_name    TEXT NOT NULL,
    edge_kind   TEXT NOT NULL CHECK (edge_kind IN ('calls', 'imports', 'references'))
);

CREATE VIRTUAL TABLE IF NOT EXISTS graph_fts USING fts5(
    symbol_name,
    file_path,
    content='graph_nodes',
    content_rowid='node_id'
);

CREATE TRIGGER IF NOT EXISTS graph_nodes_ai AFTER INSERT ON graph_nodes BEGIN
    INSERT INTO graph_fts(rowid, symbol_name, file_path)
    VALUES (new.node_id, new.symbol_name, new.file_path);
END;

CREATE TRIGGER IF NOT EXISTS graph_nodes_ad AFTER DELETE ON graph_nodes BEGIN
    INSERT INTO graph_fts(graph_fts, rowid, symbol_name, file_path)
    VALUES ('delete', old.node_id, old.symbol_name, old.file_path);
END;

CREATE TRIGGER IF NOT EXISTS graph_nodes_au AFTER UPDATE ON graph_nodes BEGIN
    INSERT INTO graph_fts(graph_fts, rowid, symbol_name, file_path)
    VALUES ('delete', old.node_id, old.symbol_name, old.file_path);
    INSERT INTO graph_fts(rowid, symbol_name, file_path)
    VALUES (new.node_id, new.symbol_name, new.file_path);
END;

CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS idx_graph_nodes_symbol ON graph_nodes(symbol_name);
CREATE INDEX IF NOT EXISTS idx_graph_nodes_file ON graph_nodes(file_path);
CREATE INDEX IF NOT EXISTS idx_graph_edges_src ON graph_edges(src_node_id);
CREATE INDEX IF NOT EXISTS idx_graph_edges_dst ON graph_edges(dst_node_id);
CREATE INDEX IF NOT EXISTS idx_graph_edges_dst_name ON graph_edges(dst_name);
"#;

const MIGRATION_V2: &str = r#"
CREATE TABLE IF NOT EXISTS mastermind_log (
    entry_id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id        TEXT NULL,
    model             TEXT NULL,
    event_kind        TEXT NOT NULL
                          CHECK (event_kind IN ('registered', 'takeover', 'checkpoint', 'plan_update', 'handoff')),
    from_session_id   TEXT NULL,
    from_model        TEXT NULL,
    summary           TEXT NOT NULL DEFAULT '',
    doc_revision      INTEGER NOT NULL DEFAULT 0,
    doc_snapshot_json TEXT NULL,
    created_at        INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mastermind_log_created ON mastermind_log(created_at DESC, entry_id DESC);
"#;

const MIGRATION_V3: &str = r#"
UPDATE sessions
SET role = 'unassigned'
WHERE role = 'mastermind'
  AND status != 'disconnected'
  AND session_id NOT IN (
      SELECT session_id
      FROM sessions
      WHERE role = 'mastermind' AND status != 'disconnected'
      ORDER BY last_seen DESC, started_at DESC
      LIMIT 1
  );

CREATE UNIQUE INDEX IF NOT EXISTS idx_single_active_mastermind
    ON sessions(role)
    WHERE role = 'mastermind' AND status != 'disconnected';

CREATE TABLE IF NOT EXISTS mastermind_takeovers (
    request_id            INTEGER PRIMARY KEY AUTOINCREMENT,
    challenger_session_id TEXT NOT NULL,
    challenger_client     TEXT NOT NULL DEFAULT 'unknown',
    challenger_model      TEXT NOT NULL DEFAULT 'unknown',
    current_session_id    TEXT NOT NULL,
    current_client        TEXT NOT NULL DEFAULT 'unknown',
    current_model         TEXT NULL,
    reason                TEXT NOT NULL DEFAULT '',
    status                TEXT NOT NULL DEFAULT 'pending'
                              CHECK (status IN ('pending', 'approved', 'denied', 'cancelled', 'expired')),
    created_at            INTEGER NOT NULL,
    decided_at            INTEGER NULL
);

CREATE INDEX IF NOT EXISTS idx_mastermind_takeovers_status
    ON mastermind_takeovers(status, request_id DESC);
"#;
