use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::core::brief::{self, TaskRecord};
use crate::core::config::{self, WorkflowConfig};
use crate::core::mastermind::{self, MastermindDoc};
use crate::core::sessions::{self, Role, SessionRecord};
use crate::graph::query::ActiveLockInfo;
use crate::store::Store;

/// Worker attribution for a task in the development plan (either the live
/// assigned session or the last recorded contributor from `attempts`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanWorkerRef {
    pub session_id: Option<String>,
    pub client_name: Option<String>,
    pub model: Option<String>,
    pub status: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanTaskItem {
    pub task_id: String,
    pub title: String,
    pub status: String,
    pub priority: i64,
    pub wave: usize,
    pub depends_on: Vec<String>,
    pub modules: Vec<String>,
    pub spec: String,
    pub acceptance_criteria: String,
    pub branch_name: Option<String>,
    pub worker: Option<PlanWorkerRef>,
    pub attempts_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanWaveGroup {
    pub wave_number: usize,
    pub mode: String,
    pub blocked_by_waves: Vec<usize>,
    pub total: usize,
    pub done: usize,
    pub in_progress: usize,
    pub review: usize,
    pub ready: usize,
    pub blocked_or_orphaned: usize,
    pub percent_done: u8,
    pub tasks: Vec<PlanTaskItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanSummary {
    pub total: usize,
    pub done: usize,
    pub in_progress: usize,
    pub review: usize,
    pub ready: usize,
    pub blocked: usize,
    pub orphaned: usize,
    pub percent_done: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevelopmentPlan {
    pub repo_root: String,
    pub project_name: String,
    pub store_mode: String,
    pub mastermind_doc: MastermindDoc,
    pub workflow_config: WorkflowConfig,
    pub summary: PlanSummary,
    pub active_workers: Vec<SessionRecord>,
    pub waves: Vec<PlanWaveGroup>,
    pub active_locks: Vec<ActiveLockInfo>,
}

/// Resolve the live assigned session or latest attempt contributor for `task`.
pub fn resolve_task_worker(
    task: &TaskRecord,
    session_map: &HashMap<&str, &SessionRecord>,
    attempts: &[brief::AttemptRecord],
) -> Option<PlanWorkerRef> {
    if let Some(sid) = task.assigned_session_id.as_deref() {
        if let Some(sess) = session_map.get(sid) {
            return Some(PlanWorkerRef {
                session_id: Some(sess.session_id.clone()),
                client_name: Some(sess.client_name.clone()),
                model: sess.model.clone(),
                status: sess.status.clone(),
                is_active: sess.status != "disconnected",
            });
        }
        return Some(PlanWorkerRef {
            session_id: Some(sid.to_string()),
            client_name: None,
            model: None,
            status: "assigned".to_string(),
            is_active: false,
        });
    }

    for att in attempts.iter().rev() {
        if att.model.is_some() || att.session_id.is_some() {
            let client_name = att
                .session_id
                .as_deref()
                .and_then(|sid| session_map.get(sid))
                .map(|s| s.client_name.clone());
            return Some(PlanWorkerRef {
                session_id: att.session_id.clone(),
                client_name,
                model: att.model.clone(),
                status: att.outcome.clone(),
                is_active: false,
            });
        }
    }

    None
}

/// Aggregate the project's Mastermind continuity doc, topological waves,
/// completion percentages, and per-task worker attribution into a `DevelopmentPlan`.
pub fn build_development_plan(store: &Store) -> anyhow::Result<DevelopmentPlan> {
    let repo_root = store.paths.root.display().to_string();
    let project_name = store
        .paths
        .root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repository")
        .to_string();
    let store_mode = store.paths.mode.to_string();

    let mastermind_doc = mastermind::load_doc(&store.conn);
    let workflow_config = config::load_workflow_config(&store.conn);
    let tasks = brief::list_tasks(&store.conn)?;
    let sessions = sessions::list_sessions(&store.conn)?;
    let active_locks = brief::list_active_locks(&store.conn, None)?;
    let raw_waves = brief::compute_execution_waves(&tasks, workflow_config.max_parallel_workers);

    let session_map: HashMap<&str, &SessionRecord> = sessions
        .iter()
        .map(|s| (s.session_id.as_str(), s))
        .collect();
    let task_map: HashMap<&str, &TaskRecord> =
        tasks.iter().map(|t| (t.task_id.as_str(), t)).collect();

    let mut summary = PlanSummary {
        total: tasks.len(),
        ..Default::default()
    };
    for t in &tasks {
        match t.status.as_str() {
            "done" => summary.done += 1,
            "in_progress" => summary.in_progress += 1,
            "review" => summary.review += 1,
            "ready" => summary.ready += 1,
            "blocked" => summary.blocked += 1,
            "orphaned" => summary.orphaned += 1,
            _ => {}
        }
    }
    summary.percent_done = percent(summary.done, summary.total);

    let active_workers: Vec<SessionRecord> = sessions
        .iter()
        .filter(|s| {
            s.status != "disconnected" && (s.role == Role::Worker || s.current_task_id.is_some())
        })
        .cloned()
        .collect();

    let mut waves = Vec::with_capacity(raw_waves.len());
    for w in raw_waves {
        let mut wave_tasks = Vec::with_capacity(w.task_ids.len());
        let mut done = 0usize;
        let mut in_progress = 0usize;
        let mut review = 0usize;
        let mut ready = 0usize;
        let mut blocked_or_orphaned = 0usize;

        for tid in &w.task_ids {
            let Some(t) = task_map.get(tid.as_str()).copied() else {
                continue;
            };
            match t.status.as_str() {
                "done" => done += 1,
                "in_progress" => in_progress += 1,
                "review" => review += 1,
                "ready" => ready += 1,
                "blocked" | "orphaned" => blocked_or_orphaned += 1,
                _ => {}
            }
            let attempts = brief::list_attempts(&store.conn, &t.task_id)?;
            let worker = resolve_task_worker(t, &session_map, &attempts);
            wave_tasks.push(PlanTaskItem {
                task_id: t.task_id.clone(),
                title: t.title.clone(),
                status: t.status.clone(),
                priority: t.priority,
                wave: w.wave_number,
                depends_on: t.depends_on.clone(),
                modules: t.modules.clone(),
                spec: t.spec.clone(),
                acceptance_criteria: t.acceptance_criteria.clone(),
                branch_name: t.branch_name.clone(),
                worker,
                attempts_count: attempts.len(),
            });
        }

        let total = wave_tasks.len();
        waves.push(PlanWaveGroup {
            wave_number: w.wave_number,
            mode: w.mode,
            blocked_by_waves: w.blocked_by_waves,
            total,
            done,
            in_progress,
            review,
            ready,
            blocked_or_orphaned,
            percent_done: percent(done, total),
            tasks: wave_tasks,
        });
    }

    Ok(DevelopmentPlan {
        repo_root,
        project_name,
        store_mode,
        mastermind_doc,
        workflow_config,
        summary,
        active_workers,
        waves,
        active_locks,
    })
}

/// Filter a `DevelopmentPlan` copy in-place for `--wave` / `--status` JSON output.
pub fn filter_plan(
    mut plan: DevelopmentPlan,
    wave_filter: Option<usize>,
    status_filter: Option<&str>,
) -> DevelopmentPlan {
    let norm_status = status_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    plan.waves.retain(|w| {
        if let Some(wf) = wave_filter
            && w.wave_number != wf
        {
            return false;
        }
        true
    });

    if let Some(sf) = &norm_status {
        for w in &mut plan.waves {
            w.tasks
                .retain(|t| t.status.to_ascii_lowercase() == *sf);
        }
        plan.waves.retain(|w| !w.tasks.is_empty());
    }

    plan
}

/// Render a readable terminal roadmap showing project goal, progress bar,
/// active workers, and wave-by-wave task + worker attribution.
pub fn format_development_plan_text(
    plan: &DevelopmentPlan,
    wave_filter: Option<usize>,
    status_filter: Option<&str>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "=== G.A.R.Y. Development Plan: {} ({}) ===\n",
        plan.project_name, plan.store_mode
    ));
    out.push_str(&format!("Repo: {}\n", plan.repo_root));

    let doc = &plan.mastermind_doc;
    if !doc.project_goal.trim().is_empty() {
        out.push_str(&format!("Goal: {}\n", doc.project_goal.trim()));
    }
    if !doc.current_phase.trim().is_empty() {
        out.push_str(&format!("Phase: {}\n", doc.current_phase.trim()));
    }
    if !doc.architecture_overview.trim().is_empty() {
        out.push_str(&format!("Arch: {}\n", doc.architecture_overview.trim()));
    }
    if !doc.decisions.is_empty() {
        out.push_str(&format!("Decisions: {}\n", doc.decisions.join(" | ")));
    }
    if !doc.next_steps.is_empty() {
        out.push_str(&format!("Next Steps: {}\n", doc.next_steps.join(" -> ")));
    }

    let s = &plan.summary;
    out.push_str(&format!(
        "\nOverall Progress: {} {}/{} done ({}%) | {} active | {} review | {} ready | {} blocked/orphan\n",
        progress_bar(s.done, s.total, 16),
        s.done,
        s.total,
        s.percent_done,
        s.in_progress,
        s.review,
        s.ready,
        s.blocked + s.orphaned
    ));

    out.push_str("\nActive Workers:\n");
    if plan.active_workers.is_empty() {
        out.push_str("  (no active workers right now)\n");
    } else {
        for w in &plan.active_workers {
            let model = w.model.as_deref().unwrap_or("unknown");
            let task = w.current_task_id.as_deref().unwrap_or("idle");
            out.push_str(&format!(
                "  - {} · {} [{}] -> {}\n",
                w.client_name,
                model,
                w.status.to_ascii_uppercase(),
                task
            ));
        }
    }

    let norm_status = status_filter
        .map(|st| st.trim().to_ascii_lowercase())
        .filter(|st| !st.is_empty());

    if plan.waves.is_empty() {
        out.push_str("\nNo tasks planned yet. Ask Mastermind to run `plan_tasks`.\n");
        return out;
    }

    for w in &plan.waves {
        if let Some(wf) = wave_filter
            && w.wave_number != wf
        {
            continue;
        }
        let matching_tasks: Vec<&PlanTaskItem> = w
            .tasks
            .iter()
            .filter(|t| {
                norm_status
                    .as_ref()
                    .is_none_or(|sf| t.status.to_ascii_lowercase() == *sf)
            })
            .collect();
        if matching_tasks.is_empty() && norm_status.is_some() {
            continue;
        }

        let after = if w.blocked_by_waves.is_empty() {
            String::new()
        } else {
            format!(
                " (after Wave {})",
                w.blocked_by_waves
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        out.push_str(&format!(
            "\nWave {} [{}]{} — {}/{} done ({}%):\n",
            w.wave_number,
            w.mode.to_ascii_uppercase(),
            after,
            w.done,
            w.total,
            w.percent_done
        ));

        for t in matching_tasks {
            let worker_label = match &t.worker {
                Some(wk) => {
                    let client = wk
                        .client_name
                        .as_deref()
                        .filter(|c| *c != "unknown")
                        .map(|c| format!("{c} · "))
                        .unwrap_or_default();
                    let model = wk.model.as_deref().unwrap_or("unknown");
                    if wk.is_active {
                        format!("{client}{model} [{}]", wk.status.to_ascii_uppercase())
                    } else {
                        format!("last: {client}{model} ({})", wk.status)
                    }
                }
                None => "unassigned".to_string(),
            };
            let deps = if t.depends_on.is_empty() {
                String::new()
            } else {
                format!(" | deps: {}", t.depends_on.join(","))
            };
            let mods = if t.modules.is_empty() {
                String::new()
            } else {
                format!(" | modules: {}", t.modules.join(", "))
            };
            out.push_str(&format!(
                "  [{}] {} (p={}) — {}\n      Worker: {}{}{}\n",
                t.status.to_ascii_uppercase(),
                t.task_id,
                t.priority,
                t.title,
                worker_label,
                deps,
                mods
            ));
            let spec_line = single_line_preview(&t.spec, 110);
            if !spec_line.is_empty() {
                out.push_str(&format!("      Goal:   {spec_line}\n"));
            }
        }
    }

    if !plan.active_locks.is_empty() {
        out.push_str("\nActive Locks:\n");
        for l in &plan.active_locks {
            out.push_str(&format!(
                "  - {} [{}]{}: {}\n",
                l.module_path,
                l.locked_by,
                l.task_id
                    .as_deref()
                    .map(|tid| format!(" ({tid})"))
                    .unwrap_or_default(),
                l.reason
            ));
        }
    }

    out
}

pub fn progress_bar(done: usize, total: usize, width: usize) -> String {
    if total == 0 || width == 0 {
        return format!("[{}]", ".".repeat(width));
    }
    let filled = ((done * width) / total).min(width);
    format!("[{}{}]", "#".repeat(filled), ".".repeat(width - filled))
}

pub fn percent(done: usize, total: usize) -> u8 {
    (done.saturating_mul(100))
        .checked_div(total)
        .unwrap_or(0)
        .min(100) as u8
}

fn single_line_preview(text: &str, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}...")
    } else {
        out
    }
}
