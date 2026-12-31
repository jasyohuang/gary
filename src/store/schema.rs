use rusqlite::{Connection, TransactionBehavior, params};

const SCHEMA_VERSION: i32 = 6;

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
        tx.pragma_update(None, "user_version", 3)?;
        tx.commit()?;
    }
    if version < 4 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V4)?;
        backfill_v4(&tx)?;
        tx.pragma_update(None, "user_version", 4)?;
        tx.commit()?;
    }
    if version < 5 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V5)?;
        tx.pragma_update(None, "user_version", 5)?;
        tx.commit()?;
    }
    if version < 6 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(MIGRATION_V6)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
    }
    Ok(())
}

fn backfill_v4(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<()> {
    let legacy_count: i64 =
        tx.query_row("SELECT COUNT(*) FROM tasks WHERE plan_id IS NULL", [], |r| {
            r.get(0)
        })?;
    if legacy_count > 0 {
        let now = crate::util::now_ms();
        let doc_json: Option<String> = tx
            .query_row(
                "SELECT value FROM meta WHERE key = 'mastermind_doc'",
                [],
                |r| r.get(0),
            )
            .ok();
        let goal = doc_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|v| v.get("project_goal").and_then(|g| g.as_str()).map(str::to_string))
            .unwrap_or_default();
        let title = goal
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(|l| {
                let mut chars = l.chars();
                let mut out: String = chars.by_ref().take(80).collect();
                if chars.next().is_some() {
                    out.push('…');
                }
                out
            })
            .unwrap_or_else(|| "Development Plan 1".to_string());

        let non_done: i64 = tx.query_row(
            "SELECT COUNT(*) FROM tasks WHERE status != 'done'",
            [],
            |r| r.get(0),
        )?;
        let status = if non_done == 0 { "completed" } else { "active" };
        let completed_at: Option<i64> = if non_done == 0 { Some(now) } else { None };
        let created_at: i64 = tx
            .query_row("SELECT COALESCE(MIN(created_at), ?1) FROM tasks", [now], |r| {
                r.get(0)
            })?;
        let updated_at: i64 = tx
            .query_row("SELECT COALESCE(MAX(updated_at), ?1) FROM tasks", [now], |r| {
                r.get(0)
            })?;

        tx.execute(
            "INSERT OR IGNORE INTO plans
             (plan_id, title, goal, status, blueprint_path, created_by_session_id, created_at, updated_at, completed_at)
             VALUES ('P001', ?1, ?2, ?3, NULL, NULL, ?4, ?5, ?6)",
            params![title, goal, status, created_at, updated_at, completed_at],
        )?;
        tx.execute(
            "UPDATE tasks SET plan_id = 'P001' WHERE plan_id IS NULL",
            [],
        )?;
    }

    tx.execute(
        "UPDATE sessions
         SET completed_tasks_count = (
                 SELECT COUNT(*) FROM attempts a
                 WHERE a.session_id = sessions.session_id AND a.outcome = 'submitted'
             ),
             last_completed_task_id = (
                 SELECT a.task_id FROM attempts a
                 WHERE a.session_id = sessions.session_id AND a.outcome = 'submitted'
                 ORDER BY a.created_at DESC, a.attempt_id DESC
                 LIMIT 1
             )
         WHERE EXISTS (
             SELECT 1 FROM attempts a
             WHERE a.session_id = sessions.session_id AND a.outcome = 'submitted'
         )",
        [],
    )?;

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

const MIGRATION_V4: &str = r#"
CREATE TABLE IF NOT EXISTS plans (
    plan_id               TEXT PRIMARY KEY,
    title                 TEXT NOT NULL,
    goal                  TEXT NOT NULL DEFAULT '',
    status                TEXT NOT NULL DEFAULT 'active'
                              CHECK (status IN ('active', 'completed', 'archived')),
    blueprint_path        TEXT NULL,
    created_by_session_id TEXT NULL,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    completed_at          INTEGER NULL
);

CREATE INDEX IF NOT EXISTS idx_plans_status ON plans(status, created_at DESC);

ALTER TABLE tasks ADD COLUMN plan_id TEXT NULL REFERENCES plans(plan_id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_plan ON tasks(plan_id);

ALTER TABLE sessions ADD COLUMN last_completed_task_id TEXT NULL;
ALTER TABLE sessions ADD COLUMN completed_tasks_count INTEGER NOT NULL DEFAULT 0;
"#;

const MIGRATION_V6: &str = r#"
-- `scope` is '' for the project itself, or the ID of a task that is not merged yet.
CREATE TABLE IF NOT EXISTS security_findings (
    scope       TEXT NOT NULL,
    finding_id  TEXT NOT NULL,
    rule_id     TEXT NOT NULL,
    source      TEXT NOT NULL,
    severity    TEXT NOT NULL CHECK (severity IN ('must_fix', 'should_fix')),
    title       TEXT NOT NULL,
    why         TEXT NOT NULL,
    fix         TEXT NOT NULL,
    owasp       TEXT NOT NULL,
    file_path   TEXT NOT NULL,
    line        INTEGER NULL,
    snippet     TEXT NOT NULL,
    task_id     TEXT NULL,
    from_before INTEGER NOT NULL,
    first_seen  INTEGER NOT NULL,
    fixed_at    INTEGER NULL,
    PRIMARY KEY (scope, finding_id)
);

CREATE TABLE IF NOT EXISTS security_ignores (
    finding_id TEXT PRIMARY KEY,
    reason     TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS security_reviews (
    task_id    TEXT PRIMARY KEY,
    model      TEXT NULL,
    summary    TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
"#;

const MIGRATION_V5: &str = r#"
ALTER TABLE graph_nodes ADD COLUMN signature TEXT NOT NULL DEFAULT '';
ALTER TABLE tasks ADD COLUMN complexity TEXT NULL
    CHECK (complexity IS NULL OR complexity IN ('low', 'medium', 'high'));
ALTER TABLE tasks ADD COLUMN recommended_model TEXT NULL;
DELETE FROM meta WHERE key = 'last_index_ms';
UPDATE graph_files SET file_hash = '';
"#;
