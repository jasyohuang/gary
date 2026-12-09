use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use ignore::WalkBuilder;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::core::sessions;
use crate::store::Store;
use crate::util::now_ms;

const TEST_RUNNER_MARKERS: &[&str] = &[
    "cargo test",
    "pytest",
    "jest",
    "vitest",
    "go test",
    "npm test",
    "pnpm test",
    "mvn",
    "gradle",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SweepStats {
    pub disconnected_sessions: usize,
    pub orphaned_tasks: usize,
}

/// Capture the OS start time (in seconds since boot/epoch per `sysinfo`) for `pid`.
pub fn current_proc_start_time(pid: u32) -> Option<u64> {
    let mut sys = System::new().ok()?;
    let spid = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[spid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.process(spid).map(|p| p.start_time())
}

/// Check whether `pid` is still alive and (when provided) has the expected start time
/// to guard against OS PID reuse.
pub fn pid_alive(pid: u32, expected_start_time: Option<u64>) -> bool {
    let Ok(mut sys) = System::new() else {
        return false;
    };
    let spid = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[spid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let Some(proc) = sys.process(spid) else {
        return false;
    };
    if let Some(expected) = expected_start_time
        && proc.start_time() != expected
    {
        return false;
    }
    true
}

/// Mark every non-disconnected session whose OS PID is dead as `disconnected`
/// and orphan its `in_progress` tasks (preserving worktrees).
pub fn sweep(store: &mut Store) -> anyhow::Result<SweepStats> {
    let mut candidates: Vec<(String, i64, Option<i64>)> = Vec::new();
    {
        let mut stmt = store.conn.prepare(
            "SELECT session_id, pid, proc_start_time
             FROM sessions
             WHERE status != 'disconnected'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for r in rows {
            candidates.push(r?);
        }
    }

    let mut sys = System::new()?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());

    let mut dead = Vec::new();
    for (sid, pid_i64, start_i64) in candidates {
        let alive = if pid_i64 <= 0 {
            false
        } else {
            let spid = Pid::from_u32(pid_i64 as u32);
            match sys.process(spid) {
                None => false,
                Some(p) => {
                    if let Some(exp) = start_i64 {
                        p.start_time() == exp as u64
                    } else {
                        true
                    }
                }
            }
        };
        if !alive {
            dead.push(sid);
        }
    }

    if dead.is_empty() {
        return Ok(SweepStats::default());
    }

    let mut stats = SweepStats::default();
    store.tx(|tx| {
        for sid in &dead {
            let orphaned = sessions::disconnect_in_tx(tx, sid)?;
            stats.disconnected_sessions += 1;
            stats.orphaned_tasks += orphaned;
        }
        Ok(())
    })?;

    Ok(stats)
}

/// Infer live worker status (`testing` | `coding` | `idle`) from descendant
/// test processes under `ppid` and recent file mtimes in the worker's worktree.
pub fn infer_status(store: &mut Store) -> anyhow::Result<()> {
    let mut workers: Vec<(String, i64, String, Option<String>)> = Vec::new();
    {
        let mut stmt = store.conn.prepare(
            "SELECT s.session_id, s.ppid, s.status, t.worktree_path
             FROM sessions s
             JOIN tasks t ON t.task_id = s.current_task_id
             WHERE s.status != 'disconnected'
               AND s.role = 'worker'
               AND t.status = 'in_progress'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        for r in rows {
            workers.push(r?);
        }
    }

    if workers.is_empty() {
        return Ok(());
    }

    let mut sys = System::new()?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );

    let mut children: HashMap<Pid, Vec<Pid>> = HashMap::new();
    for (pid, proc) in sys.processes() {
        if let Some(parent) = proc.parent() {
            children.entry(parent).or_default().push(*pid);
        }
    }

    let now = now_ms();
    let mut updates: Vec<(String, &'static str)> = Vec::new();
    for (sid, ppid_i64, cur_status, wt_path) in workers {
        let is_testing = if ppid_i64 > 0 {
            has_test_descendant(&sys, &children, Pid::from_u32(ppid_i64 as u32))
        } else {
            false
        };
        let next = if is_testing {
            "testing"
        } else if let Some(wt) = wt_path.as_deref()
            && recent_worktree_activity_ms(Path::new(wt))
                .is_some_and(|m| now.saturating_sub(m) <= 60_000)
        {
            "coding"
        } else {
            "idle"
        };

        if next != cur_status {
            updates.push((sid, next));
        }
    }

    if !updates.is_empty() {
        store.tx(|tx| {
            let mut stmt = tx.prepare(
                "UPDATE sessions SET status = ?1, last_seen = ?2 WHERE session_id = ?3",
            )?;
            for (sid, st) in &updates {
                stmt.execute(params![st, now, sid])?;
            }
            Ok(())
        })?;
    }

    Ok(())
}

fn has_test_descendant(
    sys: &System,
    children: &HashMap<Pid, Vec<Pid>>,
    root: Pid,
) -> bool {
    let mut stack = vec![root];
    let mut visited = HashSet::new();
    while let Some(pid) = stack.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if pid != root
            && let Some(proc) = sys.process(pid)
        {
            let name = proc.name().to_string_lossy().to_ascii_lowercase();
            let cmd = proc
                .cmd()
                .iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase();
            if TEST_RUNNER_MARKERS
                .iter()
                .any(|m| cmd.contains(m) || name.contains(m))
            {
                return true;
            }
        }
        if let Some(kids) = children.get(&pid) {
            stack.extend(kids.iter().copied());
        }
    }
    false
}

/// Return the newest file mtime (in unix ms) inside `wt`, walking at most 2000 files.
pub fn recent_worktree_activity_ms(wt: &Path) -> Option<i64> {
    if !wt.exists() {
        return None;
    }
    let mut newest: Option<i64> = None;
    let walker = WalkBuilder::new(wt)
        .filter_entry(|e| e.file_name().to_str() != Some(".git"))
        .build();
    for (seen, entry) in walker.flatten().enumerate() {
        if seen >= 2000 {
            break;
        }
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(UNIX_EPOCH)
        {
            let ms = dur.as_millis() as i64;
            newest = Some(newest.map_or(ms, |cur| cur.max(ms)));
        }
    }
    newest
}
