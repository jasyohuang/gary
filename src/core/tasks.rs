use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use anyhow::bail;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::core::brief::{
    self, AttemptRecord, ExecutionWave, StarterPrompt, TaskRecord,
};
use crate::core::config::{self, WorkflowConfig};
use crate::core::liveness;
use crate::core::locks;
use crate::core::mastermind::{self, MastermindDoc, MastermindDocPatch, MastermindLogEntry};
use crate::core::plan::{self, PlanRecord};
use crate::core::sessions::{self, Role, SessionRecord, TakeoverRequest};
use crate::graph::overview::{self, RepoOverview};
use crate::graph::query::{ActiveLockInfo, GraphSlice, query_graph_capped};
use crate::security::{self, gate, guidance, store as findings};
use crate::store::Store;
use crate::util::now_ms;
use crate::worktree;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskInput {
    pub task_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub spec: String,
    #[serde(default)]
    pub acceptance_criteria: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub modules: Vec<String>,
    pub priority: Option<i64>,
    #[serde(default)]
    pub complexity: Option<String>,
    #[serde(default)]
    pub recommended_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockInput {
    pub module_path: String,
    pub reason: String,
    pub task_id: Option<String>,
    pub expires_in_minutes: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanSpec {
    pub plan_id: Option<String>,
    pub plan_title: Option<String>,
    pub plan_goal: Option<String>,
    #[serde(default)]
    pub new_plan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanResult {
    pub plan_id: String,
    pub plan_title: String,
    pub created_new_plan: bool,
    pub task_ids: Vec<String>,
    pub lock_ids: Vec<i64>,
    pub waves: Vec<ExecutionWave>,
    pub starter_prompts: Vec<StarterPrompt>,
    pub mastermind_doc: MastermindDoc,
}

/// Compact repository context injected into `claim_task()` so workers inherit
/// conventions and architectural constraints without scanning unrelated files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRepoContext {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub architecture_overview: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conventions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub risks_and_constraints: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub test_command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project_notes: String,
}

impl WorkerRepoContext {
    fn is_empty(&self) -> bool {
        self.architecture_overview.trim().is_empty()
            && self.conventions.is_empty()
            && self.risks_and_constraints.is_empty()
            && self.test_command.trim().is_empty()
            && self.project_notes.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimResult {
    pub task: TaskRecord,
    pub worktree_path: String,
    pub branch: String,
    /// Branch the task started from and merges into. Absent if it was not recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    pub attempts: Vec<AttemptRecord>,
    pub locks: Vec<ActiveLockInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_context: Option<WorkerRepoContext>,
    /// Set when another unmerged task owns some of the same files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap_warning: Option<String>,
    /// Security rules that fit this task.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_rules: Vec<String>,
    /// What the blueprint says the app must protect.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_needs: Vec<String>,
    /// Problems that earlier work on this task left open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_findings: Vec<String>,
    /// By far the longest field, so it stays last: clients may cut off long replies.
    pub graph_slices: Vec<GraphSlice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RethinkResult {
    pub task_id: String,
    pub attempt_id: i64,
    pub diff_summary: Option<String>,
    pub stashed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncTaskBrief {
    pub task_id: String,
    pub title: String,
    pub status: String,
    pub assigned_session_id: Option<String>,
}

/// A task waiting for review, with what the reviewer compares its diff with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReviewBrief {
    #[serde(flatten)]
    pub task: SyncTaskBrief,
    pub spec: String,
    pub acceptance_criteria: String,
    /// Branch the task started from and merges into. Absent if it was not recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// What the automatic security check found in this task's changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_findings: Vec<String>,
    /// Whether an AI already recorded its security review of this submission.
    #[serde(default)]
    pub security_reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncFailureBrief {
    pub attempt_id: i64,
    pub task_id: String,
    pub outcome: String,
    pub model: Option<String>,
    pub summary: String,
    pub error_log: Option<String>,
    pub rejected_approach: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStateResult {
    pub since: i64,
    pub now: i64,
    pub tasks_changed: Vec<SyncTaskBrief>,
    pub failures: Vec<SyncFailureBrief>,
    pub orphaned: Vec<SyncTaskBrief>,
    pub review_queue: Vec<SyncReviewBrief>,
    pub dirty_modules: BTreeMap<String, Vec<String>>,
    pub active_locks: Vec<ActiveLockInfo>,
    pub sessions: Vec<SessionRecord>,
    pub counts: BTreeMap<String, usize>,
    pub workflow_config: WorkflowConfig,
    pub waves: Vec<ExecutionWave>,
    pub mastermind_doc: MastermindDoc,
    pub mastermind_log: Vec<MastermindLogEntry>,
    pub pending_takeover: Option<TakeoverRequest>,
    #[serde(default)]
    pub plans: Vec<PlanRecord>,
    #[serde(default)]
    pub active_plan_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_overview: Option<RepoOverview>,
    #[serde(default)]
    pub mastermind_doc_unchanged: bool,
    #[serde(default)]
    pub last_seen_log_id: i64,
}

/// Create/update DAG tasks and optional module locks (`Mastermind` only).
pub fn plan_tasks(
    store: &mut Store,
    session_id: &str,
    tasks: Vec<TaskInput>,
    locks_in: Vec<LockInput>,
) -> anyhow::Result<PlanResult> {
    plan_tasks_with_doc(store, session_id, tasks, locks_in, None)
}

/// Create/update DAG tasks, module locks, and optional Mastermind continuity doc
/// (`Mastermind` only).
pub fn plan_tasks_with_doc(
    store: &mut Store,
    session_id: &str,
    tasks: Vec<TaskInput>,
    locks_in: Vec<LockInput>,
    doc_patch: Option<&MastermindDocPatch>,
) -> anyhow::Result<PlanResult> {
    plan_tasks_with_options(store, session_id, tasks, locks_in, doc_patch, None)
}

/// Create/update DAG tasks, module locks, optional continuity doc, and explicit or
/// automatic multi-plan selection (`Mastermind` only).
pub fn plan_tasks_with_options(
    store: &mut Store,
    session_id: &str,
    tasks: Vec<TaskInput>,
    locks_in: Vec<LockInput>,
    doc_patch: Option<&MastermindDocPatch>,
    plan_spec: Option<&PlanSpec>,
) -> anyhow::Result<PlanResult> {
    let sess = sessions::require_role(&store.conn, session_id, Role::Mastermind, "plan_tasks")?;
    let sess_model = sess.model;
    let now = now_ms();

    let (assigned_ids, lock_ids, mastermind_doc, resolved_plan_id, resolved_plan_title, created_new_plan) =
        store.tx(|tx| {
        // 1. Mark any active plan whose tasks are all done as completed so new features roll over.
        auto_complete_finished_plans_tx(tx, now)?;

        // 2. Resolve or create the target plan.
        let (target_plan_id, target_plan_title, created_new_plan) = resolve_or_create_plan_tx(
            tx,
            session_id,
            &tasks,
            doc_patch,
            plan_spec,
            now,
        )?;

        // Determine next T-number for auto-generated task IDs.
        let mut next_num = next_task_number(tx)?;
        let mut assigned_ids = Vec::with_capacity(tasks.len());

        for t in &tasks {
            let tid = if let Some(explicit) = &t.task_id {
                worktree::validate_task_id(explicit)?;
                explicit.clone()
            } else {
                loop {
                    let cand = format!("T{next_num:03}");
                    next_num += 1;
                    let exists: bool = tx.query_row(
                        "SELECT COUNT(*) > 0 FROM tasks WHERE task_id = ?1",
                        [&cand],
                        |r| r.get(0),
                    )?;
                    if !exists {
                        break cand;
                    }
                }
            };
            assigned_ids.push(tid);
        }

        for (t, tid) in tasks.iter().zip(assigned_ids.iter()) {
            let deps_json = serde_json::to_string(&t.depends_on)?;
            let mods_json = serde_json::to_string(&t.modules)?;
            let prio = t.priority.unwrap_or(100);
            let complexity: Option<String> = match t.complexity.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => {
                    let norm = raw.to_ascii_lowercase();
                    if !matches!(norm.as_str(), "low" | "medium" | "high") {
                        bail!("invalid complexity '{raw}' for task '{tid}': expected 'low', 'medium', or 'high'");
                    }
                    Some(norm)
                }
                None => None,
            };
            let recommended_model: Option<String> = t
                .recommended_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let existing_status: Option<String> = tx
                .query_row(
                    "SELECT status FROM tasks WHERE task_id = ?1",
                    [tid],
                    |r| r.get(0),
                )
                .ok();

            match existing_status.as_deref() {
                None => {
                    tx.execute(
                        "INSERT INTO tasks
                         (task_id, title, spec, acceptance_criteria, status,
                          depends_on_json, modules_json, priority, created_at, updated_at, plan_id,
                          complexity, recommended_model)
                         VALUES (?1, ?2, ?3, ?4, 'ready', ?5, ?6, ?7, ?8, ?8, ?9, ?10, ?11)",
                        params![
                            tid,
                            t.title,
                            t.spec,
                            t.acceptance_criteria,
                            deps_json,
                            mods_json,
                            prio,
                            now,
                            target_plan_id,
                            complexity,
                            recommended_model
                        ],
                    )?;
                }
                Some(_) => {
                    // Do not alter status of existing tasks; update text/routing fields only.
                    tx.execute(
                        "UPDATE tasks
                         SET title = ?1, spec = ?2, acceptance_criteria = ?3,
                             depends_on_json = ?4, modules_json = ?5, priority = ?6,
                             updated_at = ?7, plan_id = COALESCE(plan_id, ?8),
                             complexity = COALESCE(?9, complexity),
                             recommended_model = COALESCE(?10, recommended_model)
                         WHERE task_id = ?11",
                        params![
                            t.title,
                            t.spec,
                            t.acceptance_criteria,
                            deps_json,
                            mods_json,
                            prio,
                            now,
                            target_plan_id,
                            complexity,
                            recommended_model,
                            tid
                        ],
                    )?;
                }
            }
        }

        // Re-sync plan status after upserts (if an existing completed plan got a new unfinished task, reopen it).
        sync_plan_status_tx(tx, &target_plan_id, now)?;

        // Validate all dependency references exist and the full graph is acyclic.
        validate_dag_tx(tx)?;

        let mut lock_ids = Vec::with_capacity(locks_in.len());
        for l in &locks_in {
            if let Some(tid) = &l.task_id {
                worktree::validate_task_id(tid)?;
            }
            let expires_at = l
                .expires_in_minutes
                .map(|m| now + m.saturating_mul(60_000));
            let lid = locks::insert_lock_tx(
                tx,
                &l.module_path,
                Some(session_id),
                l.task_id.as_deref(),
                "mastermind",
                &l.reason,
                expires_at,
            )?;
            lock_ids.push(lid);
        }

        let doc_after = if let Some(patch) = doc_patch
            && !patch.is_empty()
        {
            let summary = format!(
                "Updated plan ({} task(s), {} lock(s)) + continuity doc",
                assigned_ids.len(),
                lock_ids.len()
            );
            let (doc, _) = mastermind::apply_patch_tx(
                tx,
                session_id,
                sess_model.as_deref(),
                Some(patch),
                "plan_update",
                &summary,
                now,
            )?;
            doc
        } else {
            let current = mastermind::load_doc_tx(tx);
            if !assigned_ids.is_empty() || !lock_ids.is_empty() {
                let preview = if assigned_ids.len() <= 5 {
                    assigned_ids.join(", ")
                } else {
                    format!(
                        "{}, ... (+{})",
                        assigned_ids[..5].join(", "),
                        assigned_ids.len() - 5
                    )
                };
                let summary = format!(
                    "Planned {} task(s) [{}], {} lock(s)",
                    assigned_ids.len(),
                    preview,
                    lock_ids.len()
                );
                mastermind::record_event_tx(
                    tx,
                    Some(session_id),
                    sess_model.as_deref(),
                    "plan_update",
                    None,
                    None,
                    &summary,
                    current.revision,
                    None,
                    now,
                )?;
            }
            current
        };

        Ok((
            assigned_ids,
            lock_ids,
            doc_after,
            target_plan_id,
            target_plan_title,
            created_new_plan,
        ))
    })?;

    let all_tasks = brief::list_tasks(&store.conn)?;
    let scoped_tasks: Vec<TaskRecord> = all_tasks
        .into_iter()
        .filter(|t| t.plan_id.as_deref() == Some(resolved_plan_id.as_str()))
        .collect();
    let cfg = config::load_workflow_config(&store.conn);
    let waves = brief::compute_execution_waves(&scoped_tasks, cfg.max_parallel_workers);
    let mut starter_prompts = Vec::new();
    for tid in &assigned_ids {
        if let Ok(sp) = brief::build_starter_prompt(store, tid) {
            starter_prompts.push(sp);
        }
    }

    Ok(PlanResult {
        plan_id: resolved_plan_id,
        plan_title: resolved_plan_title,
        created_new_plan,
        task_ids: assigned_ids,
        lock_ids,
        waves,
        starter_prompts,
        mastermind_doc,
    })
}

fn auto_complete_finished_plans_tx(
    tx: &rusqlite::Transaction<'_>,
    now: i64,
) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE plans
         SET status = 'completed',
             completed_at = COALESCE(completed_at, ?1),
             updated_at = ?1
         WHERE status = 'active'
           AND EXISTS (SELECT 1 FROM tasks t WHERE t.plan_id = plans.plan_id)
           AND NOT EXISTS (
               SELECT 1 FROM tasks t
               WHERE t.plan_id = plans.plan_id AND t.status != 'done'
           )",
        [now],
    )?;
    Ok(())
}

fn sync_plan_status_tx(
    tx: &rusqlite::Transaction<'_>,
    plan_id: &str,
    now: i64,
) -> anyhow::Result<()> {
    let (total, non_done): (i64, i64) = tx.query_row(
        "SELECT COUNT(*), COALESCE(SUM(CASE WHEN status != 'done' THEN 1 ELSE 0 END), 0)
         FROM tasks WHERE plan_id = ?1",
        [plan_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if total == 0 {
        return Ok(());
    }
    if non_done == 0 {
        tx.execute(
            "UPDATE plans
             SET status = 'completed',
                 completed_at = COALESCE(completed_at, ?1),
                 updated_at = ?1
             WHERE plan_id = ?2 AND status != 'archived'",
            params![now, plan_id],
        )?;
    } else {
        tx.execute(
            "UPDATE plans
             SET status = 'active',
                 completed_at = NULL,
                 updated_at = ?1
             WHERE plan_id = ?2 AND status != 'archived'",
            params![now, plan_id],
        )?;
    }
    Ok(())
}

fn next_plan_number_tx(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<u64> {
    let mut stmt = tx.prepare("SELECT plan_id FROM plans")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut max_n = 0u64;
    for r in rows {
        let id = r?;
        if let Some(rest) = id.strip_prefix('P')
            && let Ok(n) = rest.parse::<u64>()
        {
            max_n = max_n.max(n);
        }
    }
    Ok(max_n + 1)
}

fn derive_plan_title(
    next_num: u64,
    tasks: &[TaskInput],
    doc_patch: Option<&MastermindDocPatch>,
    plan_spec: Option<&PlanSpec>,
) -> String {
    let candidate = plan_spec
        .and_then(|s| s.plan_title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            plan_spec
                .and_then(|s| s.plan_goal.as_deref())
                .and_then(|g| g.lines().map(str::trim).find(|l| !l.is_empty()))
        })
        .or_else(|| {
            doc_patch
                .and_then(|d| d.project_goal.as_deref())
                .and_then(|g| g.lines().map(str::trim).find(|l| !l.is_empty()))
        })
        .or_else(|| {
            tasks
                .first()
                .map(|t| t.title.trim())
                .filter(|s| !s.is_empty())
        });

    match candidate {
        Some(raw) => {
            let mut chars = raw.chars();
            let mut out: String = chars.by_ref().take(80).collect();
            if chars.next().is_some() {
                out.push('…');
            }
            out
        }
        None => format!("Development Plan {next_num}"),
    }
}

fn resolve_or_create_plan_tx(
    tx: &rusqlite::Transaction<'_>,
    session_id: &str,
    tasks: &[TaskInput],
    doc_patch: Option<&MastermindDocPatch>,
    plan_spec: Option<&PlanSpec>,
    now: i64,
) -> anyhow::Result<(String, String, bool)> {
    let explicit_id = plan_spec
        .and_then(|s| s.plan_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let force_new = plan_spec.is_some_and(|s| s.new_plan);
    let explicit_title = plan_spec
        .and_then(|s| s.plan_title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let explicit_goal = plan_spec
        .and_then(|s| s.plan_goal.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(pid) = explicit_id {
        worktree::validate_task_id(pid)?;
        let existing: Option<String> = tx
            .query_row("SELECT title FROM plans WHERE plan_id = ?1", [pid], |r| {
                r.get(0)
            })
            .ok();
        if let Some(cur_title) = existing {
            let final_title = explicit_title.unwrap_or(&cur_title).to_string();
            if explicit_title.is_some() || explicit_goal.is_some() {
                tx.execute(
                    "UPDATE plans
                     SET title = ?1,
                         goal = COALESCE(?2, goal),
                         updated_at = ?3
                     WHERE plan_id = ?4",
                    params![final_title, explicit_goal, now, pid],
                )?;
            }
            return Ok((pid.to_string(), final_title, false));
        }
        let next_n = next_plan_number_tx(tx)?;
        let title = derive_plan_title(next_n, tasks, doc_patch, plan_spec);
        let goal = explicit_goal
            .or_else(|| doc_patch.and_then(|d| d.project_goal.as_deref()))
            .unwrap_or("")
            .trim()
            .to_string();
        tx.execute(
            "INSERT INTO plans
             (plan_id, title, goal, status, blueprint_path, created_by_session_id, created_at, updated_at, completed_at)
             VALUES (?1, ?2, ?3, 'active', NULL, ?4, ?5, ?5, NULL)",
            params![pid, title, goal, session_id, now],
        )?;
        return Ok((pid.to_string(), title, true));
    }

    if !force_new {
        let active: Option<(String, String)> = tx
            .query_row(
                "SELECT plan_id, title FROM plans
                 WHERE status = 'active'
                 ORDER BY created_at DESC, plan_id DESC
                 LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((pid, cur_title)) = active {
            let final_title = explicit_title.unwrap_or(&cur_title).to_string();
            if explicit_title.is_some() || explicit_goal.is_some() {
                tx.execute(
                    "UPDATE plans
                     SET title = ?1,
                         goal = COALESCE(?2, goal),
                         updated_at = ?3
                     WHERE plan_id = ?4",
                    params![final_title, explicit_goal, now, pid],
                )?;
            }
            return Ok((pid, final_title, false));
        }
    }

    let next_n = next_plan_number_tx(tx)?;
    let pid = format!("P{next_n:03}");
    let title = derive_plan_title(next_n, tasks, doc_patch, plan_spec);
    let goal = explicit_goal
        .or_else(|| doc_patch.and_then(|d| d.project_goal.as_deref()))
        .unwrap_or("")
        .trim()
        .to_string();
    tx.execute(
        "INSERT INTO plans
         (plan_id, title, goal, status, blueprint_path, created_by_session_id, created_at, updated_at, completed_at)
         VALUES (?1, ?2, ?3, 'active', NULL, ?4, ?5, ?5, NULL)",
        params![pid, title, goal, session_id, now],
    )?;
    Ok((pid, title, true))
}

fn next_task_number(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<u64> {
    let mut stmt = tx.prepare("SELECT task_id FROM tasks")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut max_n = 0u64;
    for r in rows {
        let id = r?;
        if let Some(rest) = id.strip_prefix('T')
            && let Ok(n) = rest.parse::<u64>()
        {
            max_n = max_n.max(n);
        }
    }
    Ok(max_n + 1)
}

fn validate_dag_tx(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<()> {
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    {
        let mut stmt = tx.prepare("SELECT task_id, depends_on_json FROM tasks")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            let (id, deps_raw) = r?;
            let deps: Vec<String> = serde_json::from_str(&deps_raw).unwrap_or_default();
            graph.insert(id, deps);
        }
    }

    for (id, deps) in &graph {
        for dep in deps {
            if !graph.contains_key(dep) {
                bail!("task '{id}' depends on unknown task '{dep}'");
            }
        }
    }

    // 0 = unvisited, 1 = visiting, 2 = visited
    let mut state: HashMap<&str, u8> = HashMap::new();
    for id in graph.keys() {
        if state.get(id.as_str()).copied().unwrap_or(0) == 0 {
            dfs_cycle(id.as_str(), &graph, &mut state)?;
        }
    }
    Ok(())
}

fn dfs_cycle<'a>(
    node: &'a str,
    graph: &'a HashMap<String, Vec<String>>,
    state: &mut HashMap<&'a str, u8>,
) -> anyhow::Result<()> {
    state.insert(node, 1);
    if let Some(deps) = graph.get(node) {
        for dep in deps {
            match state.get(dep.as_str()).copied().unwrap_or(0) {
                1 => bail!("dependency cycle detected involving '{node}' -> '{dep}'"),
                0 => dfs_cycle(dep.as_str(), graph, state)?,
                _ => {}
            }
        }
    }
    state.insert(node, 2);
    Ok(())
}

/// Claim a requested or next unblocked `ready`/`orphaned` task (`Worker` only).
/// Idempotent if the worker already holds an `in_progress` task.
pub fn claim_task(
    store: &mut Store,
    session_id: &str,
    requested_task_id: Option<&str>,
) -> anyhow::Result<ClaimResult> {
    sessions::require_role(&store.conn, session_id, Role::Worker, "claim_task")?;
    // Free tasks held by crashed workers even when no dashboard is running.
    let _ = liveness::sweep(store);
    let now = now_ms();
    let paths = store.paths.clone();
    let all_tasks = brief::list_tasks(&store.conn)?;
    let before = |id: &str| all_tasks.iter().find(|t| t.task_id == id);

    let task = store.tx(|tx| {
        // Idempotent check: does this worker already hold an in_progress task?
        let already: Option<String> = tx
            .query_row(
                "SELECT task_id FROM tasks
                 WHERE assigned_session_id = ?1 AND status = 'in_progress'
                 LIMIT 1",
                [session_id],
                |r| r.get(0),
            )
            .ok();

        if let Some(existing_id) = already {
            if let Some(req) = requested_task_id
                && req != existing_id
            {
                bail!(
                    "worker session already has in_progress task '{existing_id}'; submit or abandon it before claiming '{req}'"
                );
            }
            return get_task_tx(tx, &existing_id)?
                .ok_or_else(|| anyhow::anyhow!("task '{existing_id}' vanished"));
        }

        // Load statuses of all tasks to evaluate dependency satisfaction.
        let mut status_map: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = tx.prepare("SELECT task_id, status FROM tasks")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for r in rows {
                let (id, st) = r?;
                status_map.insert(id, st);
            }
        }

        let chosen_id = if let Some(req) = requested_task_id {
            let Some(t) = get_task_tx(tx, req)? else {
                bail!("task '{req}' not found");
            };
            if t.status != "ready" && t.status != "orphaned" {
                bail!("task '{req}' is '{}' (must be 'ready' or 'orphaned')", t.status);
            }
            if let Some(blocking) = t
                .depends_on
                .iter()
                .find(|d| status_map.get(*d).map(String::as_str) != Some("done"))
            {
                bail!("task '{req}' is blocked by unfinished dependency '{blocking}'");
            }
            req.to_string()
        } else {
            let mut stmt = tx.prepare(
                "SELECT task_id, depends_on_json
                 FROM tasks
                 WHERE status IN ('ready', 'orphaned')
                 ORDER BY priority DESC, created_at ASC, task_id ASC",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut picked = None;
            let mut waiting_on_files = None;
            for r in rows {
                let (tid, deps_raw) = r?;
                let deps: Vec<String> = serde_json::from_str(&deps_raw).unwrap_or_default();
                let unblocked = deps
                    .iter()
                    .all(|d| status_map.get(d).map(String::as_str) == Some("done"));
                if !unblocked {
                    continue;
                }
                let overlaps = before(&tid)
                    .map(|t| brief::active_overlaps(t, &all_tasks))
                    .unwrap_or_default();
                if overlaps.is_empty() {
                    picked = Some(tid);
                    break;
                }
                waiting_on_files.get_or_insert((tid, overlaps.join(", ")));
            }
            if picked.is_none()
                && let Some((tid, owners)) = waiting_on_files
            {
                bail!(
                    "no task can start yet: '{tid}' changes the same files as {owners}, which is not merged. This worker session is complete and does not need to wait; to start '{tid}' anyway, claim it by task_id"
                );
            }
            picked.ok_or_else(|| {
                anyhow::anyhow!(
                    "no unblocked ready or orphaned tasks available — worker session is complete and does not need to wait"
                )
            })?
        };

        let branch = format!("gary/{chosen_id}");
        let wt_path = paths.worktrees_dir.join(&chosen_id);
        let wt_str = wt_path.to_string_lossy().into_owned();

        tx.execute(
            "UPDATE tasks
             SET status = 'in_progress', assigned_session_id = ?1,
                 worktree_path = ?2, branch_name = ?3, updated_at = ?4
             WHERE task_id = ?5",
            params![session_id, wt_str, branch, now, chosen_id],
        )?;
        tx.execute(
            "UPDATE sessions
             SET current_task_id = ?1, status = 'coding', last_seen = ?2
             WHERE session_id = ?3",
            params![chosen_id, now, session_id],
        )?;

        get_task_tx(tx, &chosen_id)?
            .ok_or_else(|| anyhow::anyhow!("task '{chosen_id}' vanished"))
    })?;

    // Provision worktree and install pre-commit hook outside the SQLite transaction.
    let (wt_path, branch) = match worktree::ensure_worktree(&store.paths, &task.task_id) {
        Ok(created) => created,
        Err(e) => {
            // Without a worktree nobody can work on it, so give the task back.
            if let Some(prev) = before(&task.task_id).filter(|t| t.status != "in_progress") {
                release_failed_claim(store, session_id, prev)?;
            }
            return Err(e.context(format!(
                "could not create a worktree for '{}'; the task was released and can be claimed again",
                task.task_id
            )));
        }
    };
    let _ = worktree::install_hook(&store.paths);
    let overlap_warning = before(&task.task_id).and_then(|t| {
        let owners = brief::active_overlaps(t, &all_tasks);
        (!owners.is_empty()).then(|| {
            format!(
                "{} is changing the same files and is not merged yet. Expect a merge conflict; keep edits to the shared files minimal.",
                owners.join(", ")
            )
        })
    });

    let base_branch = store.get_meta(&worktree::base_branch_key(&task.task_id))?;
    let attempts = brief::list_attempts(&store.conn, &task.task_id)?;
    let locks = brief::list_active_locks(&store.conn, None)?;
    let mut graph_slices = Vec::new();
    for module in task.modules.iter().take(5) {
        graph_slices.push(query_graph_capped(&store.conn, module, 1, 20)?);
    }

    let doc = mastermind::load_doc(&store.conn);
    let wf = config::load_workflow_config(&store.conn);
    let ctx = WorkerRepoContext {
        architecture_overview: truncate_chars(doc.architecture_overview.trim(), 1200),
        conventions: doc.conventions.into_iter().take(12).collect(),
        risks_and_constraints: doc.risks_and_constraints.into_iter().take(8).collect(),
        test_command: wf.test_command.trim().to_string(),
        project_notes: truncate_chars(wf.project_notes.trim(), 600),
    };
    let repo_context = if ctx.is_empty() { None } else { Some(ctx) };

    let security_rules = guidance::rules_for(&task);
    let security_needs = guidance::needs(&store.paths.root);
    let security_findings = finding_lines(&store.conn, &task.task_id)?;

    Ok(ClaimResult {
        task,
        worktree_path: wt_path.to_string_lossy().into_owned(),
        branch,
        base_branch,
        attempts,
        locks,
        repo_context,
        overlap_warning,
        security_rules,
        security_needs,
        security_findings,
        graph_slices,
    })
}

/// The open findings of a task, one line each. Those a person ignored are left out.
fn finding_lines(conn: &Connection, task_id: &str) -> anyhow::Result<Vec<String>> {
    let open = findings::task_findings(conn, task_id)?;
    Ok(open.iter().filter(|f| f.ignored_reason.is_none()).map(|f| f.for_agent()).collect())
}

/// Undo a claim whose worktree could not be created.
fn release_failed_claim(
    store: &mut Store,
    session_id: &str,
    prev: &TaskRecord,
) -> anyhow::Result<()> {
    let now = now_ms();
    store.tx(|tx| {
        tx.execute(
            "UPDATE tasks
             SET status = ?1, assigned_session_id = ?2, worktree_path = ?3,
                 branch_name = ?4, updated_at = ?5
             WHERE task_id = ?6 AND assigned_session_id = ?7",
            params![
                prev.status,
                prev.assigned_session_id,
                prev.worktree_path,
                prev.branch_name,
                now,
                prev.task_id,
                session_id
            ],
        )?;
        tx.execute(
            "UPDATE sessions SET current_task_id = NULL, status = 'idle', last_seen = ?1
             WHERE session_id = ?2",
            params![now, session_id],
        )?;
        Ok(())
    })
}

/// Log an incremental checkpoint, failure, or abandonment (`Worker` only).
pub fn log_checkpoint(
    store: &mut Store,
    session_id: &str,
    task_id: &str,
    outcome: &str,
    summary: &str,
    error_log: Option<&str>,
    rejected_approach: Option<&str>,
) -> anyhow::Result<i64> {
    sessions::require_role(&store.conn, session_id, Role::Worker, "log_checkpoint")?;
    if !matches!(outcome, "checkpoint" | "failed" | "abandoned") {
        bail!("invalid checkpoint outcome '{outcome}': expected checkpoint, failed, or abandoned");
    }

    let task = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found"))?;
    if task.assigned_session_id.as_deref() != Some(session_id) {
        bail!("task '{task_id}' is not assigned to session '{session_id}'");
    }

    let diff_summary = best_effort_diff_stat(store, &task);
    let sess = sessions::get_session(&store.conn, session_id)?;
    let model = sess.and_then(|s| s.model);
    let now = now_ms();

    store.tx(|tx| {
        tx.execute(
            "INSERT INTO attempts
             (task_id, session_id, model, outcome, summary, error_log, rejected_approach, diff_summary, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                task_id,
                session_id,
                model,
                outcome,
                summary,
                error_log,
                rejected_approach,
                diff_summary,
                now
            ],
        )?;
        let attempt_id = tx.last_insert_rowid();

        if outcome == "abandoned" {
            tx.execute(
                "UPDATE tasks
                 SET status = 'ready', assigned_session_id = NULL, updated_at = ?1
                 WHERE task_id = ?2",
                params![now, task_id],
            )?;
            tx.execute(
                "UPDATE sessions
                 SET current_task_id = NULL, status = 'idle', last_seen = ?1
                 WHERE session_id = ?2",
                params![now, session_id],
            )?;
        } else {
            tx.execute(
                "UPDATE tasks SET updated_at = ?1 WHERE task_id = ?2",
                params![now, task_id],
            )?;
        }

        Ok(attempt_id)
    })
}

/// Submit a task for review (`Worker` only). Commits dirty worktree edits first
/// (which runs the pre-commit lock guard hook).
pub fn submit(
    store: &mut Store,
    session_id: &str,
    task_id: &str,
    notes: Option<&str>,
) -> anyhow::Result<TaskRecord> {
    sessions::require_role(&store.conn, session_id, Role::Worker, "submit_or_review(submit)")?;
    let task = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found"))?;
    if task.assigned_session_id.as_deref() != Some(session_id) {
        bail!("task '{task_id}' is not assigned to session '{session_id}'");
    }
    if task.status != "in_progress" {
        bail!("task '{task_id}' is '{}', expected 'in_progress'", task.status);
    }

    let wt_path = task
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| store.paths.worktrees_dir.join(task_id));

    if worktree::is_dirty(&wt_path)? {
        worktree::commit_all(&wt_path, &format!("gary({task_id}): {}", task.title))?;
    }

    // A submission with no changes and no explanation is almost always work done
    // in the wrong folder, so catch it before someone reviews an empty diff.
    let has_notes = notes.is_some_and(|n| !n.trim().is_empty());
    let branch = task.branch_name.as_deref().unwrap_or("HEAD");
    let recorded = store.get_meta(&worktree::base_branch_key(task_id))?;
    if !has_notes
        && worktree::changed_files(&wt_path, &store.paths.root, branch, recorded.as_deref())
            .is_ok_and(|files| files.is_empty())
    {
        bail!(
            "task '{task_id}' has no changes in {}. Make the edits there and submit again, or pass notes explaining why no change was needed",
            wt_path.display()
        );
    }

    // Before the task leaves the worker, so that the one who wrote a problem also fixes it.
    let own_branch = task.branch_name.clone().unwrap_or_else(|| format!("gary/{task_id}"));
    gate::before_submit(store, task_id, &own_branch)?;

    let diff_summary = best_effort_diff_stat(store, &task);
    let sess = sessions::get_session(&store.conn, session_id)?;
    let model = sess.and_then(|s| s.model);
    let summary = notes.unwrap_or("submitted for review");
    let now = now_ms();

    store.tx(|tx| {
        tx.execute(
            "INSERT INTO attempts
             (task_id, session_id, model, outcome, summary, diff_summary, created_at)
             VALUES (?1, ?2, ?3, 'submitted', ?4, ?5, ?6)",
            params![task_id, session_id, model, summary, diff_summary, now],
        )?;
        tx.execute(
            "UPDATE tasks SET status = 'review', updated_at = ?1 WHERE task_id = ?2",
            params![now, task_id],
        )?;
        tx.execute(
            "UPDATE sessions
             SET status = 'idle',
                 current_task_id = NULL,
                 last_completed_task_id = ?1,
                 completed_tasks_count = completed_tasks_count + 1,
                 last_seen = ?2
             WHERE session_id = ?3",
            params![task_id, now, session_id],
        )?;
        get_task_tx(tx, task_id)?.ok_or_else(|| anyhow::anyhow!("task '{task_id}' vanished"))
    })
}

/// Name of the branch that approving `task_id` merges into: the branch the task started
/// from, or, for a task without that record, the one checked out in the main checkout.
pub fn merge_target(store: &Store, task_id: &str) -> anyhow::Result<String> {
    if let Some(recorded) = store.get_meta(&worktree::base_branch_key(task_id))? {
        return Ok(recorded);
    }
    let current = worktree::checked_out_branch(&store.paths.root)?;
    Ok(current.unwrap_or_else(|| "detached HEAD".to_string()))
}

/// Record what the mastermind found when it reviewed a submission for security (`Mastermind`
/// only). Serious findings stop the merge like those of the automatic check.
pub fn record_security_review(
    store: &mut Store,
    session_id: &str,
    task_id: &str,
    summary: &str,
    found: &[findings::AiFinding],
) -> anyhow::Result<Vec<security::Finding>> {
    let session =
        sessions::require_role(&store.conn, session_id, Role::Mastermind, "submit_or_review(security_review)")?;
    let task = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found"))?;
    if task.status != "review" {
        bail!("task '{task_id}' is '{}', expected 'review'", task.status);
    }
    findings::save_ai_review(store, task_id, session.model.as_deref(), summary, found)
}

/// Approve a `review` task and merge it into the branch it started from (`Mastermind` or
/// human `None`). Refuses if another branch is checked out in the main checkout.
/// A mastermind session may approve only when `merge_policy` is `mastermind_approve`.
pub fn approve(
    store: &mut Store,
    actor_session_id: Option<&str>,
    task_id: &str,
    notes: Option<&str>,
) -> anyhow::Result<TaskRecord> {
    approve_with_override(store, actor_session_id, task_id, notes, None)
}

/// [`approve`], for a person who decided to merge although serious security problems are open.
/// A mastermind session can never use `accepted`.
pub fn approve_with_override(
    store: &mut Store,
    actor_session_id: Option<&str>,
    task_id: &str,
    notes: Option<&str>,
    accepted: Option<&gate::Override>,
) -> anyhow::Result<TaskRecord> {
    if let Some(sid) = actor_session_id {
        sessions::require_role(&store.conn, sid, Role::Mastermind, "submit_or_review(approve)")?;
        // Checked before any git or database change. An unreadable config loads as the
        // default `tui_gate`, so everything but the exact opt-in value fails closed.
        let policy = config::load_workflow_config(&store.conn).merge_policy;
        if policy != "mastermind_approve" {
            bail!(
                "merge_policy is '{policy}', so a human must approve task '{task_id}': \
                 ask the user to approve it in the Review view of `gary tui` or the G.A.R.Y. Desktop App"
            );
        }
    }
    let task = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found"))?;
    if task.status != "review" {
        bail!("task '{task_id}' is '{}', expected 'review'", task.status);
    }

    let branch = task
        .branch_name
        .clone()
        .unwrap_or_else(|| format!("gary/{task_id}"));
    let wt_path = task
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| store.paths.worktrees_dir.join(task_id));

    let override_reason =
        gate::before_merge(store, task_id, &branch, actor_session_id.is_none(), accepted)?;

    let recorded = store.get_meta(&worktree::base_branch_key(task_id))?;
    worktree::merge_task_branch(&store.paths, &branch, recorded.as_deref())?;
    worktree::remove_worktree(&store.paths, &wt_path)?;

    let now = now_ms();
    let merged = store.tx(|tx| {
        tx.execute(
            "UPDATE tasks
             SET status = 'done', assigned_session_id = NULL, updated_at = ?1
             WHERE task_id = ?2",
            params![now, task_id],
        )?;
        locks::release_task_locks_tx(tx, task_id)?;
        if let Some(pid) = task.plan_id.as_deref() {
            sync_plan_status_tx(tx, pid, now)?;
        }
        if let Some(n) = notes
            && !n.trim().is_empty()
        {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![format!("review_note:{task_id}"), n.trim()],
            )?;
        }
        findings::after_merge_tx(tx, task_id, override_reason.as_deref())?;
        get_task_tx(tx, task_id)?.ok_or_else(|| anyhow::anyhow!("task '{task_id}' vanished"))
    })?;
    // The merge is done, so a check that fails must not look like a failed merge.
    if let Err(e) = security::overview::run_quick_check(store) {
        tracing::warn!("security check after merging {task_id} failed: {e:#}");
    }
    Ok(merged)
}

/// Reject a `review` task (`Mastermind` or human `None`). After 3 rejections,
/// transitions to `blocked`; otherwise returns to `ready`. Keeps the worktree.
pub fn reject(
    store: &mut Store,
    actor_session_id: Option<&str>,
    task_id: &str,
    notes: &str,
) -> anyhow::Result<TaskRecord> {
    if let Some(sid) = actor_session_id {
        sessions::require_role(&store.conn, sid, Role::Mastermind, "submit_or_review(reject)")?;
    }
    let task = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found"))?;
    if task.status != "review" {
        bail!("task '{task_id}' is '{}', expected 'review'", task.status);
    }

    let diff_summary = best_effort_diff_stat(store, &task);
    let model = actor_session_id
        .and_then(|sid| sessions::get_session(&store.conn, sid).ok().flatten())
        .and_then(|s| s.model);
    let now = now_ms();

    store.tx(|tx| {
        tx.execute(
            "INSERT INTO attempts
             (task_id, session_id, model, outcome, summary, rejected_approach, diff_summary, created_at)
             VALUES (?1, ?2, ?3, 'rejected', ?4, ?4, ?5, ?6)",
            params![task_id, actor_session_id, model, notes, diff_summary, now],
        )?;
        let rejected_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM attempts WHERE task_id = ?1 AND outcome = 'rejected'",
            [task_id],
            |r| r.get(0),
        )?;
        let next_status = if rejected_count >= 3 {
            "blocked"
        } else {
            "ready"
        };
        tx.execute(
            "UPDATE tasks
             SET status = ?1, assigned_session_id = NULL, updated_at = ?2
             WHERE task_id = ?3",
            params![next_status, now, task_id],
        )?;
        if let Some(pid) = task.plan_id.as_deref() {
            sync_plan_status_tx(tx, pid, now)?;
        }
        get_task_tx(tx, task_id)?.ok_or_else(|| anyhow::anyhow!("task '{task_id}' vanished"))
    })
}

/// Resolve which task `rethink` should target when `--task` is omitted.
pub fn select_rethink_candidate(conn: &Connection) -> anyhow::Result<TaskRecord> {
    let mut stmt = conn.prepare(
        "SELECT task_id, title, spec, acceptance_criteria, status,
                depends_on_json, modules_json, assigned_session_id,
                worktree_path, branch_name, priority, created_at, updated_at, plan_id,
                complexity, recommended_model
         FROM tasks
         WHERE status IN ('in_progress', 'orphaned')
         ORDER BY updated_at ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        let deps_raw: String = r.get(5)?;
        let mods_raw: String = r.get(6)?;
        Ok(TaskRecord {
            task_id: r.get(0)?,
            title: r.get(1)?,
            spec: r.get(2)?,
            acceptance_criteria: r.get(3)?,
            status: r.get(4)?,
            depends_on: serde_json::from_str(&deps_raw).unwrap_or_default(),
            modules: serde_json::from_str(&mods_raw).unwrap_or_default(),
            assigned_session_id: r.get(7)?,
            worktree_path: r.get(8)?,
            branch_name: r.get(9)?,
            priority: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
            plan_id: r.get(13)?,
            complexity: r.get(14)?,
            recommended_model: r.get(15)?,
        })
    })?;
    let mut active = Vec::new();
    for r in rows {
        active.push(r?);
    }

    match active.len() {
        0 => bail!("no active (in_progress or orphaned) tasks to rethink"),
        1 => Ok(active.remove(0)),
        _ => {
            let list = active
                .iter()
                .map(|t| format!("{} [{}] {}", t.task_id, t.status, t.title))
                .collect::<Vec<_>>()
                .join(", ");
            bail!("multiple active tasks found ({list}); specify --task <ID>")
        }
    }
}

/// Freeze a stalled attempt: capture worktree diff + last error into `attempts`
/// (`outcome = 'abandoned'`), stash dirty edits cleanly, and reset task to `ready`.
pub fn rethink(
    store: &mut Store,
    task_id: Option<&str>,
    note: &str,
) -> anyhow::Result<RethinkResult> {
    let task = if let Some(id) = task_id {
        brief::get_task(&store.conn, id)?
            .ok_or_else(|| anyhow::anyhow!("task '{id}' not found"))?
    } else {
        select_rethink_candidate(&store.conn)?
    };
    if task.status == "done" {
        bail!(
            "task '{}' is already merged, so it can't be rethought. Plan a follow-up task instead",
            task.task_id
        );
    }

    let wt_path = task
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| store.paths.worktrees_dir.join(&task.task_id));
    let branch = task
        .branch_name
        .clone()
        .unwrap_or_else(|| format!("gary/{}", task.task_id));

    let recorded = store.get_meta(&worktree::base_branch_key(&task.task_id))?;
    let recorded = recorded.as_deref();
    let raw_diff =
        worktree::diff_text(&wt_path, &store.paths.root, &branch, recorded).unwrap_or_default();
    let diff_stat_str = worktree::diff_stat(&wt_path, &store.paths.root, &branch, recorded).ok();
    let diff_summary = diff_stat_str.filter(|s| !s.trim().is_empty());

    let rejected_approach = {
        let mut s = String::new();
        if !note.trim().is_empty() {
            s.push_str(note.trim());
        }
        if !raw_diff.trim().is_empty() {
            if !s.is_empty() {
                s.push_str("\n\n");
            }
            s.push_str(&truncate_chars(&raw_diff, 8000));
        }
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    };

    let last_error: Option<String> = store
        .conn
        .query_row(
            "SELECT error_log FROM attempts
             WHERE task_id = ?1 AND outcome = 'failed' AND error_log IS NOT NULL
             ORDER BY attempt_id DESC LIMIT 1",
            [&task.task_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let stashed = if worktree::is_dirty(&wt_path)? {
        worktree::stash(&wt_path, &format!("gary rethink {}", task.task_id))?;
        true
    } else {
        false
    };

    let prev_owner = task.assigned_session_id.clone();
    let model = prev_owner
        .as_deref()
        .and_then(|sid| sessions::get_session(&store.conn, sid).ok().flatten())
        .and_then(|s| s.model);
    let summary = format!("rethink: {}", note.trim());
    let now = now_ms();

    let attempt_id = store.tx(|tx| {
        tx.execute(
            "INSERT INTO attempts
             (task_id, session_id, model, outcome, summary, error_log, rejected_approach, diff_summary, created_at)
             VALUES (?1, ?2, ?3, 'abandoned', ?4, ?5, ?6, ?7, ?8)",
            params![
                task.task_id,
                prev_owner,
                model,
                summary,
                last_error,
                rejected_approach,
                diff_summary,
                now
            ],
        )?;
        let aid = tx.last_insert_rowid();

        tx.execute(
            "UPDATE tasks
             SET status = 'ready', assigned_session_id = NULL, updated_at = ?1
             WHERE task_id = ?2",
            params![now, task.task_id],
        )?;
        tx.execute(
            "UPDATE sessions
             SET current_task_id = NULL,
                 status = CASE WHEN status = 'disconnected' THEN 'disconnected' ELSE 'idle' END,
                 last_seen = ?1
             WHERE current_task_id = ?2",
            params![now, task.task_id],
        )?;
        Ok(aid)
    })?;

    Ok(RethinkResult {
        task_id: task.task_id,
        attempt_id,
        diff_summary,
        stashed,
    })
}

/// Return compressed state delta since the Mastermind's last `sync_state` call.
pub fn sync_state(store: &mut Store, session_id: &str) -> anyhow::Result<SyncStateResult> {
    sync_state_with_checkpoint(store, session_id, None, None, false)
}

/// Optionally persist a Mastermind continuity checkpoint/handoff and return
/// the compressed state delta plus living `mastermind_doc` and `mastermind_log`.
pub fn sync_state_with_checkpoint(
    store: &mut Store,
    session_id: &str,
    checkpoint: Option<&MastermindDocPatch>,
    checkpoint_summary: Option<&str>,
    handoff: bool,
) -> anyhow::Result<SyncStateResult> {
    let sess = sessions::require_role(&store.conn, session_id, Role::Mastermind, "sync_state")?;
    let _ = liveness::sweep(store);
    let sess_model = sess.model;
    let meta_key = format!("last_sync:{session_id}");
    let since: i64 = store
        .get_meta(&meta_key)?
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let now = now_ms();

    let has_patch = checkpoint.is_some_and(|p| !p.is_empty());
    let has_summary = checkpoint_summary.is_some_and(|s| !s.trim().is_empty());
    if has_patch || has_summary || handoff {
        let event_kind = if handoff { "handoff" } else { "checkpoint" };
        let summary = checkpoint_summary
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if handoff {
                "Mastermind handoff checkpoint prepared for takeover"
            } else {
                "Mastermind continuity checkpoint"
            });
        store.tx(|tx| {
            mastermind::apply_patch_tx(
                tx,
                session_id,
                sess_model.as_deref(),
                checkpoint,
                event_kind,
                summary,
                now,
            )?;
            Ok(())
        })?;
    }

    let all_tasks = brief::list_tasks(&store.conn)?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut tasks_changed = Vec::new();
    let mut orphaned = Vec::new();
    let mut review_queue = Vec::new();
    let mut in_progress_tasks = Vec::new();

    for t in &all_tasks {
        *counts.entry(t.status.clone()).or_insert(0) += 1;
        let sb = SyncTaskBrief {
            task_id: t.task_id.clone(),
            title: t.title.clone(),
            status: t.status.clone(),
            assigned_session_id: t.assigned_session_id.clone(),
        };
        if t.updated_at > since {
            tasks_changed.push(sb.clone());
        }
        if t.status == "orphaned" {
            orphaned.push(sb);
        } else if t.status == "review" {
            review_queue.push(SyncReviewBrief {
                task: sb,
                spec: t.spec.clone(),
                acceptance_criteria: t.acceptance_criteria.clone(),
                base_branch: store.get_meta(&worktree::base_branch_key(&t.task_id))?,
                security_findings: finding_lines(&store.conn, &t.task_id)?,
                security_reviewed: findings::is_reviewed(&store.conn, &t.task_id)?,
            });
        } else if t.status == "in_progress" {
            in_progress_tasks.push(t);
        }
    }

    let mut failures = Vec::new();
    {
        let mut stmt = store.conn.prepare(
            "SELECT attempt_id, task_id, outcome, model, summary, error_log, rejected_approach, created_at
             FROM attempts
             WHERE outcome IN ('failed', 'abandoned', 'rejected')
               AND created_at > ?1
             ORDER BY attempt_id ASC",
        )?;
        let rows = stmt.query_map([since], |r| {
            let err: Option<String> = r.get(5)?;
            Ok(SyncFailureBrief {
                attempt_id: r.get(0)?,
                task_id: r.get(1)?,
                outcome: r.get(2)?,
                model: r.get(3)?,
                summary: r.get(4)?,
                error_log: err.map(|e| truncate_chars(&e, 1500)),
                rejected_approach: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?;
        for r in rows {
            failures.push(r?);
        }
    }

    let mut dirty_modules = BTreeMap::new();
    for t in in_progress_tasks {
        let wt = t
            .worktree_path
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| store.paths.worktrees_dir.join(&t.task_id));
        let branch = t
            .branch_name
            .as_deref()
            .unwrap_or("HEAD");
        let recorded = store.get_meta(&worktree::base_branch_key(&t.task_id))?;
        let mut files =
            worktree::changed_files(&wt, &store.paths.root, branch, recorded.as_deref())
                .unwrap_or_default();
        if files.len() > 30 {
            files.truncate(30);
        }
        dirty_modules.insert(t.task_id.clone(), files);
    }

    let active_locks = brief::list_active_locks(&store.conn, None)?;
    let sessions = sessions::list_sessions(&store.conn)?
        .into_iter()
        .filter(|s| s.status != "disconnected")
        .collect();

    let workflow_config = config::load_workflow_config(&store.conn);
    let plans = plan::list_plans(&store.conn)?;
    let active_plan_id = plan::active_or_latest_plan_id(&plans);
    let wave_tasks: Vec<TaskRecord> = match active_plan_id.as_deref() {
        Some(pid) => all_tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(pid))
            .cloned()
            .collect(),
        None => all_tasks.clone(),
    };
    let waves = brief::compute_execution_waves(&wave_tasks, workflow_config.max_parallel_workers);
    let mastermind_doc = mastermind::load_doc(&store.conn);
    let mastermind_log = mastermind::list_log(&store.conn, 20)?;
    let pending_takeover = sessions::latest_pending_takeover(&store.conn)?;

    let doc_rev_key = format!("last_sync_doc_rev:{session_id}");
    let log_id_key = format!("last_sync_log_id:{session_id}");
    let last_doc_rev: Option<u64> = store
        .get_meta(&doc_rev_key)?
        .and_then(|s| s.parse::<u64>().ok());
    let last_seen_log_id: i64 = store
        .get_meta(&log_id_key)?
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let mastermind_doc_unchanged = since > 0
        && !has_patch
        && !has_summary
        && !handoff
        && mastermind_doc.revision > 0
        && last_doc_rev == Some(mastermind_doc.revision);

    let repo_overview = if mastermind_doc.revision == 0 {
        let _ = crate::graph::ensure_fresh(store, 30_000);
        let indexed_count: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM graph_files", [], |r| r.get(0))
            .unwrap_or(0);
        if indexed_count > 0 {
            overview::build_repo_overview(store).ok()
        } else {
            None
        }
    } else {
        None
    };

    let newest_log_id = mastermind_log
        .iter()
        .map(|e| e.entry_id)
        .max()
        .unwrap_or(last_seen_log_id);

    store.set_meta(&meta_key, &now.to_string())?;
    store.set_meta(&doc_rev_key, &mastermind_doc.revision.to_string())?;
    store.set_meta(&log_id_key, &newest_log_id.to_string())?;

    Ok(SyncStateResult {
        since,
        now,
        tasks_changed,
        failures,
        orphaned,
        review_queue,
        dirty_modules,
        active_locks,
        sessions,
        counts,
        workflow_config,
        waves,
        mastermind_doc,
        mastermind_log,
        pending_takeover,
        plans,
        active_plan_id,
        repo_overview,
        mastermind_doc_unchanged,
        last_seen_log_id,
    })
}

fn best_effort_diff_stat(store: &Store, task: &TaskRecord) -> Option<String> {
    let wt = task.worktree_path.as_deref()?;
    let branch = task.branch_name.as_deref()?;
    let recorded = store.get_meta(&worktree::base_branch_key(&task.task_id)).ok()?;
    worktree::diff_stat(std::path::Path::new(wt), &store.paths.root, branch, recorded.as_deref())
        .ok()
        .filter(|s| !s.trim().is_empty())
}

fn get_task_tx(tx: &rusqlite::Transaction<'_>, task_id: &str) -> anyhow::Result<Option<TaskRecord>> {
    let mut stmt = tx.prepare(
        "SELECT task_id, title, spec, acceptance_criteria, status,
                depends_on_json, modules_json, assigned_session_id,
                worktree_path, branch_name, priority, created_at, updated_at, plan_id,
                complexity, recommended_model
         FROM tasks WHERE task_id = ?1",
    )?;
    let mut rows = stmt.query_map([task_id], |r| {
        let deps_raw: String = r.get(5)?;
        let mods_raw: String = r.get(6)?;
        Ok(TaskRecord {
            task_id: r.get(0)?,
            title: r.get(1)?,
            spec: r.get(2)?,
            acceptance_criteria: r.get(3)?,
            status: r.get(4)?,
            depends_on: serde_json::from_str(&deps_raw).unwrap_or_default(),
            modules: serde_json::from_str(&mods_raw).unwrap_or_default(),
            assigned_session_id: r.get(7)?,
            worktree_path: r.get(8)?,
            branch_name: r.get(9)?,
            priority: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
            plan_id: r.get(13)?,
            complexity: r.get(14)?,
            recommended_model: r.get(15)?,
        })
    })?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}\n...[truncated]")
    } else {
        collected
    }
}
