use anyhow::bail;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::graph::query::{ActiveLockInfo, GraphSlice, query_graph};
use crate::store::Store;
use crate::util::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub task_id: String,
    pub title: String,
    pub spec: String,
    pub acceptance_criteria: String,
    pub status: String,
    pub depends_on: Vec<String>,
    pub modules: Vec<String>,
    pub assigned_session_id: Option<String>,
    pub worktree_path: Option<String>,
    pub branch_name: Option<String>,
    pub priority: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub attempt_id: i64,
    pub task_id: String,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub outcome: String,
    pub summary: String,
    pub error_log: Option<String>,
    pub rejected_approach: Option<String>,
    pub diff_summary: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffBrief {
    pub task: TaskRecord,
    pub attempts: Vec<AttemptRecord>,
    pub locks: Vec<ActiveLockInfo>,
    pub graph_slices: Vec<GraphSlice>,
}

impl HandoffBrief {
    /// Format as a concise, model-agnostic Markdown handoff brief.
    pub fn to_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!("# Task {}: {}\n\n", self.task.task_id, self.task.title));
        md.push_str(&format!("- **Status:** `{}` (priority {})\n", self.task.status, self.task.priority));
        if !self.task.depends_on.is_empty() {
            md.push_str(&format!("- **Depends on:** {}\n", self.task.depends_on.join(", ")));
        }
        if !self.task.modules.is_empty() {
            md.push_str(&format!("- **Modules:** {}\n", self.task.modules.join(", ")));
        }
        if let Some(wt) = &self.task.worktree_path {
            md.push_str(&format!("- **Worktree:** `{wt}`\n"));
        }
        if let Some(br) = &self.task.branch_name {
            md.push_str(&format!("- **Branch:** `{br}`\n"));
        }

        if !self.task.spec.is_empty() {
            md.push_str("\n## Spec\n");
            md.push_str(&self.task.spec);
            md.push('\n');
        }

        if !self.task.acceptance_criteria.is_empty() {
            md.push_str("\n## Acceptance Criteria\n");
            md.push_str(&self.task.acceptance_criteria);
            md.push('\n');
        }

        if !self.locks.is_empty() {
            md.push_str("\n## Active Locks\n");
            for l in &self.locks {
                md.push_str(&format!(
                    "- `{}` (by `{}`{}): {}\n",
                    l.module_path,
                    l.locked_by,
                    l.task_id
                        .as_deref()
                        .map(|t| format!(", task {t}"))
                        .unwrap_or_default(),
                    l.reason
                ));
            }
        }

        if !self.attempts.is_empty() {
            md.push_str("\n## Attempts & Forensic Handoff Ledger\n");
            for a in &self.attempts {
                md.push_str(&format!(
                    "\n### Attempt #{} (`{}`{})\n",
                    a.attempt_id,
                    a.outcome,
                    a.model
                        .as_deref()
                        .map(|m| format!(", model: {m}"))
                        .unwrap_or_default()
                ));
                if !a.summary.is_empty() {
                    md.push_str(&format!("**Summary:** {}\n", a.summary));
                }
                if let Some(rej) = &a.rejected_approach
                    && !rej.is_empty()
                {
                    md.push_str(&format!("\n**Rejected Approach (DO NOT REPEAT):**\n```\n{rej}\n```\n"));
                }
                if let Some(err) = &a.error_log
                    && !err.is_empty()
                {
                    md.push_str(&format!("\n**Error Log:**\n```\n{err}\n```\n"));
                }
                if let Some(diff) = &a.diff_summary
                    && !diff.is_empty()
                {
                    md.push_str(&format!("\n**Diff Summary:** {diff}\n"));
                }
            }
        }

        if !self.graph_slices.is_empty() {
            md.push_str("\n## CodeGraph Context\n");
            for gs in &self.graph_slices {
                md.push_str(&format!(
                    "- **{}** (fan_in={}, fan_out={}): callers={}, callees={}, imports={}, imported_by={}\n",
                    gs.target,
                    gs.coupling.fan_in,
                    gs.coupling.fan_out,
                    gs.callers.len(),
                    gs.callees.len(),
                    gs.imports.len(),
                    gs.imported_by.len(),
                ));
            }
        }

        md
    }
}

pub fn list_tasks(conn: &Connection) -> anyhow::Result<Vec<TaskRecord>> {
    let mut stmt = conn.prepare(
        "SELECT task_id, title, spec, acceptance_criteria, status,
                depends_on_json, modules_json, assigned_session_id,
                worktree_path, branch_name, priority, created_at, updated_at
         FROM tasks
         ORDER BY priority DESC, created_at ASC, task_id ASC",
    )?;
    let rows = stmt.query_map([], map_task_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn get_task(conn: &Connection, task_id: &str) -> anyhow::Result<Option<TaskRecord>> {
    let mut stmt = conn.prepare(
        "SELECT task_id, title, spec, acceptance_criteria, status,
                depends_on_json, modules_json, assigned_session_id,
                worktree_path, branch_name, priority, created_at, updated_at
         FROM tasks
         WHERE task_id = ?1",
    )?;
    let mut rows = stmt.query_map([task_id], map_task_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

pub fn list_attempts(conn: &Connection, task_id: &str) -> anyhow::Result<Vec<AttemptRecord>> {
    let mut stmt = conn.prepare(
        "SELECT attempt_id, task_id, session_id, model, outcome,
                summary, error_log, rejected_approach, diff_summary, created_at
         FROM attempts
         WHERE task_id = ?1
         ORDER BY attempt_id ASC",
    )?;
    let rows = stmt.query_map([task_id], |r| {
        Ok(AttemptRecord {
            attempt_id: r.get(0)?,
            task_id: r.get(1)?,
            session_id: r.get(2)?,
            model: r.get(3)?,
            outcome: r.get(4)?,
            summary: r.get(5)?,
            error_log: r.get(6)?,
            rejected_approach: r.get(7)?,
            diff_summary: r.get(8)?,
            created_at: r.get(9)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn list_active_locks(
    conn: &Connection,
    filter_path: Option<&str>,
) -> anyhow::Result<Vec<ActiveLockInfo>> {
    let now = now_ms();
    let mut stmt = conn.prepare(
        "SELECT lock_id, module_path, locked_by, task_id, reason
         FROM locks
         WHERE expires_at IS NULL OR expires_at > ?1
         ORDER BY module_path, lock_id",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok(ActiveLockInfo {
            lock_id: r.get(0)?,
            module_path: r.get(1)?,
            locked_by: r.get(2)?,
            task_id: r.get(3)?,
            reason: r.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    let needle = filter_path.map(|s| s.trim().trim_end_matches('/'));
    for r in rows {
        let lock = r?;
        if let Some(n) = needle
            && !n.is_empty()
        {
            let m = lock.module_path.trim_end_matches('/');
            if !(m == n || n.starts_with(&format!("{m}/")) || m.starts_with(&format!("{n}/"))) {
                continue;
            }
        }
        out.push(lock);
    }
    Ok(out)
}

pub fn handoff_brief(store: &Store, task_id: &str) -> anyhow::Result<HandoffBrief> {
    let Some(task) = get_task(&store.conn, task_id)? else {
        bail!("task '{task_id}' not found");
    };
    let attempts = list_attempts(&store.conn, task_id)?;
    let locks = list_active_locks(&store.conn, None)?;
    let mut graph_slices = Vec::new();
    for module in task.modules.iter().take(5) {
        graph_slices.push(query_graph(&store.conn, module, 1)?);
    }
    Ok(HandoffBrief {
        task,
        attempts,
        locks,
        graph_slices,
    })
}

fn map_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    let deps_raw: String = r.get(5)?;
    let mods_raw: String = r.get(6)?;
    let depends_on: Vec<String> = serde_json::from_str(&deps_raw).unwrap_or_default();
    let modules: Vec<String> = serde_json::from_str(&mods_raw).unwrap_or_default();
    Ok(TaskRecord {
        task_id: r.get(0)?,
        title: r.get(1)?,
        spec: r.get(2)?,
        acceptance_criteria: r.get(3)?,
        status: r.get(4)?,
        depends_on,
        modules,
        assigned_session_id: r.get(7)?,
        worktree_path: r.get(8)?,
        branch_name: r.get(9)?,
        priority: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}
