use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::util::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockViolation {
    pub file_path: String,
    pub module_path: String,
    pub locked_by: String,
    pub task_id: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockRecord {
    pub lock_id: i64,
    pub module_path: String,
    pub owner_session_id: Option<String>,
    pub task_id: Option<String>,
    pub locked_by: String,
    pub reason: String,
    pub expires_at: Option<i64>,
    pub created_at: i64,
}

pub fn normalize_module_path(p: &str) -> String {
    p.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_string()
}

pub fn module_matches_file(module_path: &str, file_path: &str) -> bool {
    let m = normalize_module_path(module_path);
    let f = normalize_module_path(file_path);
    if m.is_empty() || f.is_empty() {
        return false;
    }
    f == m || f.starts_with(&format!("{m}/"))
}

/// Check staged files on branch `gary/<task_id>` against active locks.
/// Violation occurs when an active lock matches `file` AND:
/// `locked_by == "human"` OR `lock.task_id.is_none()` OR `lock.task_id != task_id`.
pub fn check_staged_violations(
    conn: &Connection,
    task_id: Option<&str>,
    staged_files: &[String],
) -> anyhow::Result<Vec<LockViolation>> {
    let now = now_ms();
    let mut stmt = conn.prepare(
        "SELECT module_path, locked_by, task_id, reason
         FROM locks
         WHERE expires_at IS NULL OR expires_at > ?1
         ORDER BY lock_id ASC",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;

    let mut locks = Vec::new();
    for r in rows {
        locks.push(r?);
    }

    let mut violations = Vec::new();
    for file in staged_files {
        for (mod_path, locked_by, lock_task_id, reason) in &locks {
            if !module_matches_file(mod_path, file) {
                continue;
            }
            let owned_by_this_task = locked_by != "human"
                && match (lock_task_id.as_deref(), task_id) {
                    (Some(lt), Some(tt)) => lt == tt,
                    _ => false,
                };
            if !owned_by_this_task {
                violations.push(LockViolation {
                    file_path: file.clone(),
                    module_path: mod_path.clone(),
                    locked_by: locked_by.clone(),
                    task_id: lock_task_id.clone(),
                    reason: reason.clone(),
                });
            }
        }
    }
    Ok(violations)
}

pub fn insert_lock_tx(
    tx: &Transaction<'_>,
    module_path: &str,
    owner_session_id: Option<&str>,
    task_id: Option<&str>,
    locked_by: &str,
    reason: &str,
    expires_at: Option<i64>,
) -> anyhow::Result<i64> {
    let norm = normalize_module_path(module_path);
    let now = now_ms();
    tx.execute(
        "INSERT INTO locks (module_path, owner_session_id, task_id, locked_by, reason, expires_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![norm, owner_session_id, task_id, locked_by, reason, expires_at, now],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn release_task_locks_tx(tx: &Transaction<'_>, task_id: &str) -> anyhow::Result<usize> {
    let count = tx.execute("DELETE FROM locks WHERE task_id = ?1", [task_id])?;
    Ok(count)
}

/// Toggle a human lock on `module_path` (used by TUI `l` shortcut).
/// Returns `true` if a human lock is now active, `false` if it was removed.
pub fn toggle_human_lock(store: &mut Store, module_path: &str, reason: &str) -> anyhow::Result<bool> {
    let norm = normalize_module_path(module_path);
    let now = now_ms();
    store.tx(|tx| {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT lock_id FROM locks
                 WHERE module_path = ?1 AND locked_by = 'human'
                   AND (expires_at IS NULL OR expires_at > ?2)
                 LIMIT 1",
                params![norm, now],
                |r| r.get(0),
            )
            .ok();
        if let Some(lid) = existing {
            tx.execute("DELETE FROM locks WHERE lock_id = ?1", [lid])?;
            Ok(false)
        } else {
            insert_lock_tx(tx, &norm, None, None, "human", reason, None)?;
            Ok(true)
        }
    })
}

pub fn list_all_active_locks(conn: &Connection) -> anyhow::Result<Vec<LockRecord>> {
    let now = now_ms();
    let mut stmt = conn.prepare(
        "SELECT lock_id, module_path, owner_session_id, task_id, locked_by, reason, expires_at, created_at
         FROM locks
         WHERE expires_at IS NULL OR expires_at > ?1
         ORDER BY module_path, lock_id",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok(LockRecord {
            lock_id: r.get(0)?,
            module_path: r.get(1)?,
            owner_session_id: r.get(2)?,
            task_id: r.get(3)?,
            locked_by: r.get(4)?,
            reason: r.get(5)?,
            expires_at: r.get(6)?,
            created_at: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}
