use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::bail;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::config::load_workflow_config;
use crate::core::locks::{module_matches_file, normalize_module_path};
use crate::graph::query::{ActiveLockInfo, GraphSlice, query_graph};
use crate::store::Store;
use crate::util::now_ms;

/// Format a human-readable model-tier routing hint from optional `complexity`
/// and `recommended_model` task fields.
pub fn model_tier_hint(
    complexity: Option<&str>,
    recommended_model: Option<&str>,
) -> Option<String> {
    let comp = complexity.map(str::trim).filter(|s| !s.is_empty());
    let model = recommended_model.map(str::trim).filter(|s| !s.is_empty());
    match (comp, model) {
        (Some(c), Some(m)) => Some(format!("{c} · {m}")),
        (Some("low"), None) => Some("low · fast/cheap model".to_string()),
        (Some("medium"), None) => Some("medium · standard model".to_string()),
        (Some("high"), None) => Some("high · strong reasoning model".to_string()),
        (Some(c), None) => Some(c.to_string()),
        (None, Some(m)) => Some(m.to_string()),
        (None, None) => None,
    }
}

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
    #[serde(default)]
    pub plan_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complexity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_model: Option<String>,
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
                worktree_path, branch_name, priority, created_at, updated_at, plan_id,
                complexity, recommended_model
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
                worktree_path, branch_name, priority, created_at, updated_at, plan_id,
                complexity, recommended_model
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionWave {
    pub wave_number: usize,
    pub mode: String,
    pub task_ids: Vec<String>,
    pub blocked_by_waves: Vec<usize>,
    /// Unfinished tasks in this wave that own the same files, so they must run
    /// one after the other even though neither depends on the other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps: Vec<ModuleOverlap>,
}

/// Two tasks whose `modules` cover some of the same files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleOverlap {
    pub task_a: String,
    pub task_b: String,
    pub modules: Vec<String>,
}

/// What a task needs next. Unlike the stored `status`, this separates tasks
/// that can start now from `ready` tasks that still wait on something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TaskStage {
    Review,
    Stuck,
    InProgress,
    Ready,
    Waiting,
    Done,
}

impl TaskStage {
    pub fn label(self) -> &'static str {
        match self {
            TaskStage::Review => "REVIEW",
            TaskStage::Stuck => "STUCK",
            TaskStage::InProgress => "WORKING",
            TaskStage::Ready => "READY",
            TaskStage::Waiting => "WAITING",
            TaskStage::Done => "DONE",
        }
    }
}

/// Dependencies of `task` that are not merged yet.
pub fn unmet_dependencies(task: &TaskRecord, all: &[TaskRecord]) -> Vec<String> {
    task.depends_on
        .iter()
        .filter(|d| !all.iter().any(|t| &t.task_id == *d && t.status == "done"))
        .cloned()
        .collect()
}

/// Module paths owned by both tasks. A folder overlaps everything inside it.
pub fn overlapping_modules(a: &TaskRecord, b: &TaskRecord) -> Vec<String> {
    let mut shared = Vec::new();
    for x in &a.modules {
        for y in &b.modules {
            // Report the narrower path, which is what both tasks would edit.
            let hit = if module_matches_file(y, x) {
                Some(normalize_module_path(x))
            } else if module_matches_file(x, y) {
                Some(normalize_module_path(y))
            } else {
                None
            };
            if let Some(path) = hit
                && !shared.contains(&path)
            {
                shared.push(path);
            }
        }
    }
    shared
}

/// Tasks being worked on or reviewed whose files overlap an unstarted `task`.
/// Starting `task` before they merge risks a merge conflict.
pub fn active_overlaps(task: &TaskRecord, all: &[TaskRecord]) -> Vec<String> {
    if !matches!(task.status.as_str(), "ready" | "orphaned") {
        return Vec::new();
    }
    all.iter()
        .filter(|t| {
            t.task_id != task.task_id
                && matches!(t.status.as_str(), "in_progress" | "review")
                && !overlapping_modules(task, t).is_empty()
        })
        .map(|t| t.task_id.clone())
        .collect()
}

pub fn task_stage(task: &TaskRecord, all: &[TaskRecord]) -> TaskStage {
    match task.status.as_str() {
        "done" => TaskStage::Done,
        "review" => TaskStage::Review,
        "in_progress" => TaskStage::InProgress,
        // "blocked" means rejected three times, so nobody can claim it.
        "orphaned" | "blocked" => TaskStage::Stuck,
        _ if unmet_dependencies(task, all).is_empty() && active_overlaps(task, all).is_empty() => {
            TaskStage::Ready
        }
        _ => TaskStage::Waiting,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterPrompt {
    pub task_id: String,
    pub title: String,
    pub wave: usize,
    pub execution_mode: String,
    pub can_start_now: bool,
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complexity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_model: Option<String>,
    pub prompt_text: String,
}

/// Compute 1-based topological wave numbers for every task in `tasks`.
pub fn task_wave_map(tasks: &[TaskRecord]) -> HashMap<String, usize> {
    let by_id: HashMap<&str, &TaskRecord> =
        tasks.iter().map(|t| (t.task_id.as_str(), t)).collect();
    let mut memo: HashMap<String, usize> = HashMap::new();

    fn depth<'a>(
        id: &'a str,
        by_id: &HashMap<&'a str, &'a TaskRecord>,
        memo: &mut HashMap<String, usize>,
        visiting: &mut HashSet<&'a str>,
    ) -> usize {
        if let Some(&w) = memo.get(id) {
            return w;
        }
        if !visiting.insert(id) {
            return 1;
        }
        let max_dep = by_id
            .get(id)
            .map(|t| {
                t.depends_on
                    .iter()
                    .map(|d| depth(d.as_str(), by_id, memo, visiting))
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        visiting.remove(id);
        let w = max_dep + 1;
        memo.insert(id.to_string(), w);
        w
    }

    let mut visiting = HashSet::new();
    for t in tasks {
        depth(t.task_id.as_str(), &by_id, &mut memo, &mut visiting);
    }
    memo
}

/// Group tasks into topological execution waves with parallel/serial guidance.
pub fn compute_execution_waves(
    tasks: &[TaskRecord],
    max_parallel_workers: usize,
) -> Vec<ExecutionWave> {
    let wave_of = task_wave_map(tasks);
    let mut grouped: BTreeMap<usize, Vec<&TaskRecord>> = BTreeMap::new();
    for t in tasks {
        let w = wave_of.get(&t.task_id).copied().unwrap_or(1);
        grouped.entry(w).or_default().push(t);
    }

    grouped
        .into_iter()
        .map(|(wave_number, mut list)| {
            list.sort_by(|a, b| {
                b.priority
                    .cmp(&a.priority)
                    .then_with(|| a.created_at.cmp(&b.created_at))
                    .then_with(|| a.task_id.cmp(&b.task_id))
            });
            let mut dep_waves: Vec<usize> = list
                .iter()
                .flat_map(|t| t.depends_on.iter())
                .filter_map(|d| wave_of.get(d).copied())
                .filter(|&w| w < wave_number)
                .collect();
            dep_waves.sort_unstable();
            dep_waves.dedup();

            let unfinished: Vec<&TaskRecord> =
                list.iter().copied().filter(|t| t.status != "done").collect();
            let mut overlaps = Vec::new();
            let mut has_independent_pair = false;
            for (i, a) in unfinished.iter().enumerate() {
                for b in &unfinished[i + 1..] {
                    let modules = overlapping_modules(a, b);
                    if modules.is_empty() {
                        has_independent_pair = true;
                    } else {
                        overlaps.push(ModuleOverlap {
                            task_a: a.task_id.clone(),
                            task_b: b.task_id.clone(),
                            modules,
                        });
                    }
                }
            }
            let mode = if has_independent_pair && max_parallel_workers > 1 {
                "parallel".to_string()
            } else {
                "serial".to_string()
            };
            let task_ids = list.into_iter().map(|t| t.task_id.clone()).collect();
            ExecutionWave {
                wave_number,
                mode,
                task_ids,
                blocked_by_waves: dep_waves,
                overlaps,
            }
        })
        .collect()
}

/// Generate a copy-paste-ready Starter Prompt for launching a worker LLM session on `task_id`.
pub fn build_starter_prompt(store: &Store, task_id: &str) -> anyhow::Result<StarterPrompt> {
    let all_tasks = list_tasks(&store.conn)?;
    let Some(task) = all_tasks.iter().find(|t| t.task_id == task_id).cloned() else {
        bail!("task '{task_id}' not found");
    };
    let cfg = load_workflow_config(&store.conn);
    let waves = compute_execution_waves(&all_tasks, cfg.max_parallel_workers);
    let wave_map = task_wave_map(&all_tasks);
    let wave = wave_map.get(&task.task_id).copied().unwrap_or(1);

    // Peers in the same wave, split by whether they touch this task's files.
    let (overlapping_peers, independent_peers): (Vec<&TaskRecord>, Vec<&TaskRecord>) = waves
        .iter()
        .find(|w| w.wave_number == wave)
        .map(|w| w.task_ids.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|id| *id != &task.task_id)
        .filter_map(|id| all_tasks.iter().find(|t| &t.task_id == id))
        .filter(|t| t.status != "done")
        .partition(|t| !overlapping_modules(&task, t).is_empty());
    let task_ids = |list: &[&TaskRecord]| -> String {
        list.iter()
            .map(|t| t.task_id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let execution_mode = if cfg.max_parallel_workers > 1 && !independent_peers.is_empty() {
        "parallel"
    } else {
        "serial"
    }
    .to_string();

    let active_overlap_ids = active_overlaps(&task, &all_tasks);
    let can_start_now = matches!(task.status.as_str(), "ready" | "orphaned")
        && unmet_dependencies(&task, &all_tasks).is_empty()
        && active_overlap_ids.is_empty();

    let repo_str = store.paths.root.display().to_string();
    let tier_hint = model_tier_hint(
        task.complexity.as_deref(),
        task.recommended_model.as_deref(),
    );
    let compact_summary = compact_spec_preview(&task.spec, 240);

    let mut p = String::new();
    p.push_str(&format!(
        "Use the `gary-worker` skill for repository `{repo_str}`.\n\n"
    ));
    p.push_str(&format!(
        "1. Call `register_session(role=\"worker\", model=\"<your-model-id>\", repo_path=\"{repo_str}\")` and save the returned `session_id`.\n"
    ));
    p.push_str(&format!(
        "2. Call `claim_task(task_id=\"{}\", session_id=\"<your-session-id>\")`.\n\n",
        task.task_id
    ));
    p.push_str(&format!("## Task {}: {}\n", task.task_id, task.title));

    if execution_mode == "parallel" {
        p.push_str(&format!(
            "- **Schedule:** Wave {wave} (**PARALLEL** — safe alongside {})\n",
            task_ids(&independent_peers)
        ));
    } else if !task.depends_on.is_empty() {
        p.push_str(&format!(
            "- **Schedule:** Wave {wave} (**SERIAL** — after {})\n",
            task.depends_on.join(", ")
        ));
    } else {
        p.push_str(&format!("- **Schedule:** Wave {wave} (standalone)\n"));
    }
    if !active_overlap_ids.is_empty() {
        p.push_str(&format!(
            "- **Wait:** {} is changing the same files. Start only after it is merged.\n",
            active_overlap_ids.join(", ")
        ));
    } else if !overlapping_peers.is_empty() {
        p.push_str(&format!(
            "- **Not alongside:** {} (same files; run one after the other)\n",
            task_ids(&overlapping_peers)
        ));
    }

    if let Some(hint) = &tier_hint {
        p.push_str(&format!("- **Model Routing:** {hint}\n"));
    }
    if !task.modules.is_empty() {
        p.push_str(&format!("- **Target Modules:** {}\n", task.modules.join(", ")));
    }
    if !compact_summary.is_empty() {
        p.push_str(&format!("- **Summary:** {compact_summary}\n"));
    }
    if !cfg.test_command.trim().is_empty() {
        p.push_str(&format!("- **Verification:** `{}`\n", cfg.test_command.trim()));
    }
    p.push_str("- **Context:** Full spec, acceptance criteria, repo conventions, active locks, CodeGraph signatures, and prior dead ends are returned automatically by `claim_task()`.\n");

    p.push_str(&format!(
        "\nWhen tests pass inside `worktree_path`, call `submit_or_review(task_id=\"{}\", action=\"submit\", session_id=\"<your-session-id>\", notes=\"...\")` and finish.\n",
        task.task_id
    ));

    Ok(StarterPrompt {
        task_id: task.task_id,
        title: task.title,
        wave,
        execution_mode,
        can_start_now,
        depends_on: task.depends_on,
        complexity: task.complexity,
        recommended_model: task.recommended_model,
        prompt_text: p,
    })
}

fn compact_spec_preview(raw: &str, max_chars: usize) -> String {
    let single = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.is_empty() {
        return String::new();
    }
    let mut chars = single.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

/// Build Starter Prompts for all non-done tasks, ordered by wave and priority.
pub fn build_all_starter_prompts(store: &Store) -> anyhow::Result<Vec<StarterPrompt>> {
    let tasks = list_tasks(&store.conn)?;
    let mut prompts = Vec::new();
    for t in &tasks {
        if t.status != "done" {
            prompts.push(build_starter_prompt(store, &t.task_id)?);
        }
    }
    prompts.sort_by_key(|sp| (sp.wave, !sp.can_start_now));
    Ok(prompts)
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
        plan_id: r.get(13)?,
        complexity: r.get(14)?,
        recommended_model: r.get(15)?,
    })
}
