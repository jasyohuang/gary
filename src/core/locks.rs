use anyhow::{Context, bail};
use rusqlite::{Connection, Row, Transaction, params};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// A mastermind lock removed by [`release_mastermind_locks`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasedLock {
    pub module_path: String,
    pub task_id: Option<String>,
    pub reason: String,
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

/// Release every active mastermind lock (shared or tied to a task) whose module path
/// equals one of `module_paths` after normalization. Parent and child paths are untouched.
///
/// All paths are handled in one transaction: if any path has an active human lock or no
/// active mastermind lock, nothing is released and an error naming that path is returned.
pub fn release_mastermind_locks<S: AsRef<str>>(
    store: &mut Store,
    module_paths: &[S],
) -> anyhow::Result<Vec<ReleasedLock>> {
    let mut paths: Vec<String> = Vec::new();
    for p in module_paths {
        let norm = normalize_unlock_path(p.as_ref())?;
        if !paths.contains(&norm) {
            paths.push(norm);
        }
    }

    store.tx(|tx| {
        // Read the clock after the write lock is held, so waiting cannot make it stale.
        let now = now_ms();
        let mut released = Vec::new();
        for path in &paths {
            let locks = active_mastermind_locks(tx, path, now)?;
            released.extend(delete_locks_tx(tx, locks)?);
        }
        Ok(released)
    })
}

/// The active mastermind locks that releasing `module_path` would remove, for showing to a
/// person before [`release_confirmed_mastermind_locks`]. Fails like [`release_mastermind_locks`]
/// if the path has an active human lock or no active mastermind lock.
pub fn releasable_mastermind_locks(
    conn: &Connection,
    module_path: &str,
) -> anyhow::Result<Vec<LockRecord>> {
    let path = normalize_unlock_path(module_path)?;
    active_mastermind_locks(conn, &path, now_ms())
}

/// Release exactly the `confirmed` locks, as returned by [`releasable_mastermind_locks`].
/// If the active locks on the path are no longer the same, nothing is released.
pub fn release_confirmed_mastermind_locks(
    store: &mut Store,
    module_path: &str,
    confirmed: &[LockRecord],
) -> anyhow::Result<Vec<ReleasedLock>> {
    let path = normalize_unlock_path(module_path)?;
    store.tx(|tx| {
        let changed =
            format!("the locks on {path} changed before they were released, so nothing was released");
        let current = active_mastermind_locks(tx, &path, now_ms()).context(changed.clone())?;
        if current != confirmed {
            bail!("{changed}. Run the command again to review the current locks");
        }
        delete_locks_tx(tx, current)
    })
}

fn normalize_unlock_path(module_path: &str) -> anyhow::Result<String> {
    let norm = normalize_module_path(module_path);
    if norm.is_empty() {
        bail!("module path to unlock is empty");
    }
    Ok(norm)
}

/// Active mastermind locks on exactly `path` (already normalized). An active human lock on
/// it, or no active mastermind lock, is an error.
fn active_mastermind_locks(
    conn: &Connection,
    path: &str,
    now: i64,
) -> anyhow::Result<Vec<LockRecord>> {
    let mut stmt = conn.prepare(
        "SELECT lock_id, module_path, owner_session_id, task_id, locked_by, reason, expires_at, created_at
         FROM locks
         WHERE module_path = ?1 AND locked_by IN ('human', 'mastermind')
           AND (expires_at IS NULL OR expires_at > ?2)
         ORDER BY lock_id",
    )?;
    let locks = stmt
        .query_map(params![path, now], lock_record_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    if locks.iter().any(|l| l.locked_by == "human") {
        bail!(
            "{path} has a human lock, so nothing was released. Only a person can remove it: \
             in `gary tui`, open 3 Files, select {path} and press `l`; \
             or in the G.A.R.Y. Desktop App, open Files and click Unlock on {path}"
        );
    }
    if locks.is_empty() {
        bail!("no active mastermind lock on {path} (run `gary ask locks` to list active locks)");
    }
    Ok(locks)
}

fn delete_locks_tx(
    tx: &Transaction<'_>,
    locks: Vec<LockRecord>,
) -> anyhow::Result<Vec<ReleasedLock>> {
    let mut released = Vec::new();
    for lock in locks {
        tx.execute("DELETE FROM locks WHERE lock_id = ?1", [lock.lock_id])?;
        released.push(ReleasedLock {
            module_path: lock.module_path,
            task_id: lock.task_id,
            reason: lock.reason,
        });
    }
    Ok(released)
}

fn lock_record_from_row(r: &Row<'_>) -> rusqlite::Result<LockRecord> {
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
}

/// The locks in `active` that keep `path` locked: those on it and on its parent folders.
pub fn covering_locks<'a>(active: &'a [LockRecord], path: &str) -> Vec<&'a LockRecord> {
    active
        .iter()
        .filter(|l| module_matches_file(&l.module_path, path))
        .collect()
}

/// Release exactly the locks a person was shown, whoever set them. Only for the dashboards,
/// where a person acts; agents go through [`release_mastermind_locks`], which refuses human
/// locks. If any of them is no longer active, nothing is released.
pub fn release_locks_by_person(store: &mut Store, lock_ids: &[i64]) -> anyhow::Result<usize> {
    if lock_ids.is_empty() {
        bail!("no locks to release");
    }
    store.tx(|tx| {
        let now = now_ms();
        for id in lock_ids {
            let deleted = tx.execute(
                "DELETE FROM locks
                 WHERE lock_id = ?1 AND (expires_at IS NULL OR expires_at > ?2)",
                params![id, now],
            )?;
            if deleted == 0 {
                bail!("the locks changed in the meantime, so nothing was unlocked. Try again");
            }
        }
        Ok(lock_ids.len())
    })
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
    let rows = stmt.query_map([now], lock_record_from_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ProjectPaths, StoreMode, schema};

    fn memory_store(locks: &[(&str, &str)]) -> Store {
        let mut conn = Connection::open_in_memory().unwrap();
        schema::migrate(&mut conn).unwrap();
        let paths = ProjectPaths {
            mode: StoreMode::Local,
            root: Default::default(),
            repo_hash: String::new(),
            state_dir: Default::default(),
            db_path: Default::default(),
            worktrees_dir: Default::default(),
            logs_dir: Default::default(),
        };
        let mut store = Store { paths, conn };
        store
            .tx(|tx| {
                for (path, locked_by) in locks {
                    insert_lock_tx(tx, path, None, None, locked_by, "why", None)?;
                }
                Ok(())
            })
            .unwrap();
        store
    }

    #[test]
    fn a_person_releases_exactly_the_locks_they_were_shown() {
        let mut store = memory_store(&[
            ("src", "mastermind"),
            ("src/a.rs", "human"),
            ("src/ab.rs", "mastermind"),
        ]);
        let active = list_all_active_locks(&store.conn).unwrap();
        let covering: Vec<i64> =
            covering_locks(&active, "src/a.rs").iter().map(|l| l.lock_id).collect();
        assert_eq!(covering.len(), 2, "the file's own lock and its folder's");

        // One lock that is already gone: the others stay.
        release_locks_by_person(&mut store, &[covering[0], 999]).unwrap_err();
        assert_eq!(list_all_active_locks(&store.conn).unwrap().len(), 3);

        assert_eq!(release_locks_by_person(&mut store, &covering).unwrap(), 2);
        let left = list_all_active_locks(&store.conn).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].module_path, "src/ab.rs");
    }

    #[test]
    fn releasing_several_paths_is_all_or_nothing() {
        let mut store = memory_store(&[("a", "mastermind"), ("b", "mastermind"), ("h", "human")]);

        for bad in ["h", "missing", " "] {
            release_mastermind_locks(&mut store, &["a", bad]).unwrap_err();
            assert_eq!(list_all_active_locks(&store.conn).unwrap().len(), 3, "{bad:?}");
        }

        // The same path spelled twice is released once and is not an error.
        let released = release_mastermind_locks(&mut store, &["a", "./a/", "b"]).unwrap();
        let expected = ["a", "b"].map(|p| ReleasedLock {
            module_path: p.into(),
            task_id: None,
            reason: "why".into(),
        });
        assert_eq!(released, expected);
        let left = list_all_active_locks(&store.conn).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].module_path, "h");
    }
}
