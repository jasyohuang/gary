use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::core::brief::{
    AttemptRecord, ExecutionWave, TaskRecord, compute_execution_waves, list_active_locks,
    list_tasks,
};
use crate::core::config::{WorkflowConfig, load_workflow_config};
use crate::core::sessions::{self, Role, SessionRecord};
use crate::graph::query::ActiveLockInfo;
use crate::store::Store;

const MASTERMIND_DOC_META_KEY: &str = "mastermind_doc";

/// Persistent architectural & continuity documentation owned by the Mastermind
/// so any model/agent can seamlessly take over if the current Mastermind runs
/// out of tokens or exits.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MastermindDoc {
    pub revision: u64,
    pub updated_by_session_id: Option<String>,
    pub updated_by_model: Option<String>,
    pub updated_at: i64,
    pub project_goal: String,
    pub architecture_overview: String,
    pub decisions: Vec<String>,
    pub conventions: Vec<String>,
    pub dispatch_mode: String,
    pub current_phase: String,
    pub completed_summary: String,
    pub open_questions: Vec<String>,
    pub next_steps: Vec<String>,
    pub risks_and_constraints: Vec<String>,
    pub takeover_notes: String,
}

impl MastermindDoc {
    pub fn is_empty(&self) -> bool {
        self.revision == 0
            && self.project_goal.trim().is_empty()
            && self.architecture_overview.trim().is_empty()
            && self.decisions.is_empty()
            && self.conventions.is_empty()
            && self.dispatch_mode.trim().is_empty()
            && self.current_phase.trim().is_empty()
            && self.completed_summary.trim().is_empty()
            && self.open_questions.is_empty()
            && self.next_steps.is_empty()
            && self.risks_and_constraints.is_empty()
            && self.takeover_notes.trim().is_empty()
    }
}

/// Partial update patch for `MastermindDoc`: `None` fields preserve prior values.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MastermindDocPatch {
    pub project_goal: Option<String>,
    pub architecture_overview: Option<String>,
    pub decisions: Option<Vec<String>>,
    pub conventions: Option<Vec<String>>,
    pub dispatch_mode: Option<String>,
    pub current_phase: Option<String>,
    pub completed_summary: Option<String>,
    pub open_questions: Option<Vec<String>>,
    pub next_steps: Option<Vec<String>>,
    pub risks_and_constraints: Option<Vec<String>>,
    pub takeover_notes: Option<String>,
}

impl MastermindDocPatch {
    pub fn is_empty(&self) -> bool {
        self.project_goal.is_none()
            && self.architecture_overview.is_none()
            && self.decisions.is_none()
            && self.conventions.is_none()
            && self.dispatch_mode.is_none()
            && self.current_phase.is_none()
            && self.completed_summary.is_none()
            && self.open_questions.is_none()
            && self.next_steps.is_none()
            && self.risks_and_constraints.is_none()
            && self.takeover_notes.is_none()
    }

    pub fn apply_to(&self, doc: &mut MastermindDoc) {
        if let Some(v) = &self.project_goal {
            doc.project_goal = v.clone();
        }
        if let Some(v) = &self.architecture_overview {
            doc.architecture_overview = v.clone();
        }
        if let Some(v) = &self.decisions {
            doc.decisions = v.clone();
        }
        if let Some(v) = &self.conventions {
            doc.conventions = v.clone();
        }
        if let Some(v) = &self.dispatch_mode {
            doc.dispatch_mode = v.clone();
        }
        if let Some(v) = &self.current_phase {
            doc.current_phase = v.clone();
        }
        if let Some(v) = &self.completed_summary {
            doc.completed_summary = v.clone();
        }
        if let Some(v) = &self.open_questions {
            doc.open_questions = v.clone();
        }
        if let Some(v) = &self.next_steps {
            doc.next_steps = v.clone();
        }
        if let Some(v) = &self.risks_and_constraints {
            doc.risks_and_constraints = v.clone();
        }
        if let Some(v) = &self.takeover_notes {
            doc.takeover_notes = v.clone();
        }
    }
}

/// Audit log row capturing Mastermind registrations, takeovers, checkpoints,
/// plan updates, and explicit handoffs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MastermindLogEntry {
    pub entry_id: i64,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub event_kind: String,
    pub from_session_id: Option<String>,
    pub from_model: Option<String>,
    pub summary: String,
    pub doc_revision: u64,
    pub created_at: i64,
}

/// Complete, model-agnostic handoff package for a replacement Mastermind agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MastermindTakeoverBrief {
    pub repo_root: String,
    pub active_mastermind: Option<SessionRecord>,
    pub doc: MastermindDoc,
    pub recent_log: Vec<MastermindLogEntry>,
    pub workflow_config: WorkflowConfig,
    pub waves: Vec<ExecutionWave>,
    pub tasks: Vec<TaskRecord>,
    pub active_locks: Vec<ActiveLockInfo>,
    pub recent_failures: Vec<AttemptRecord>,
    pub prompt_text: String,
}

pub fn load_doc(conn: &Connection) -> MastermindDoc {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [MASTERMIND_DOC_META_KEY],
            |r| r.get(0),
        )
        .ok();
    raw.and_then(|s| serde_json::from_str::<MastermindDoc>(&s).ok())
        .unwrap_or_default()
}

pub fn load_doc_tx(tx: &Transaction<'_>) -> MastermindDoc {
    let raw: Option<String> = tx
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [MASTERMIND_DOC_META_KEY],
            |r| r.get(0),
        )
        .ok();
    raw.and_then(|s| serde_json::from_str::<MastermindDoc>(&s).ok())
        .unwrap_or_default()
}

pub fn list_log(conn: &Connection, limit: usize) -> anyhow::Result<Vec<MastermindLogEntry>> {
    let lim = (limit.max(1) as i64).min(500);
    let mut stmt = conn.prepare(
        "SELECT entry_id, session_id, model, event_kind, from_session_id,
                from_model, summary, doc_revision, created_at
         FROM mastermind_log
         ORDER BY entry_id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([lim], |r| {
        Ok(MastermindLogEntry {
            entry_id: r.get(0)?,
            session_id: r.get(1)?,
            model: r.get(2)?,
            event_kind: r.get(3)?,
            from_session_id: r.get(4)?,
            from_model: r.get(5)?,
            summary: r.get(6)?,
            doc_revision: r.get::<_, i64>(7)?.max(0) as u64,
            created_at: r.get(8)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn latest_mastermind_holder_tx(
    tx: &Transaction<'_>,
) -> anyhow::Result<Option<(String, Option<String>)>> {
    let mut stmt = tx.prepare(
        "SELECT session_id, model
         FROM mastermind_log
         WHERE session_id IS NOT NULL
         ORDER BY entry_id DESC
         LIMIT 1",
    )?;
    let mut rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    if let Some(row) = rows.next() {
        Ok(Some(row?))
    } else {
        Ok(None)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn record_event_tx(
    tx: &Transaction<'_>,
    session_id: Option<&str>,
    model: Option<&str>,
    event_kind: &str,
    from_session_id: Option<&str>,
    from_model: Option<&str>,
    summary: &str,
    doc_revision: u64,
    doc_snapshot_json: Option<&str>,
    now: i64,
) -> anyhow::Result<i64> {
    tx.execute(
        "INSERT INTO mastermind_log
         (session_id, model, event_kind, from_session_id, from_model, summary,
          doc_revision, doc_snapshot_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            session_id,
            model,
            event_kind,
            from_session_id,
            from_model,
            summary,
            doc_revision as i64,
            doc_snapshot_json,
            now
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn apply_patch_tx(
    tx: &Transaction<'_>,
    session_id: &str,
    model: Option<&str>,
    patch: Option<&MastermindDocPatch>,
    event_kind: &str,
    summary: &str,
    now: i64,
) -> anyhow::Result<(MastermindDoc, i64)> {
    let mut doc = load_doc_tx(tx);
    if let Some(p) = patch {
        p.apply_to(&mut doc);
    }
    doc.revision = doc.revision.saturating_add(1);
    doc.updated_by_session_id = Some(session_id.to_string());
    doc.updated_by_model = model.map(|s| s.to_string());
    doc.updated_at = now;

    let json = serde_json::to_string(&doc)?;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![MASTERMIND_DOC_META_KEY, json],
    )?;

    let entry_id = record_event_tx(
        tx,
        Some(session_id),
        model,
        event_kind,
        None,
        None,
        summary,
        doc.revision,
        Some(&json),
        now,
    )?;

    Ok((doc, entry_id))
}

fn list_recent_failures(conn: &Connection, limit: usize) -> anyhow::Result<Vec<AttemptRecord>> {
    let lim = (limit.max(1) as i64).min(100);
    let mut stmt = conn.prepare(
        "SELECT attempt_id, task_id, session_id, model, outcome,
                summary, error_log, rejected_approach, diff_summary, created_at
         FROM attempts
         WHERE outcome IN ('failed', 'abandoned', 'rejected')
         ORDER BY attempt_id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([lim], |r| {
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

pub fn build_takeover_brief(store: &Store) -> anyhow::Result<MastermindTakeoverBrief> {
    let repo_root = store.paths.root.display().to_string();
    let doc = load_doc(&store.conn);
    let recent_log = list_log(&store.conn, 15)?;
    let workflow_config = load_workflow_config(&store.conn);
    let tasks = list_tasks(&store.conn)?;
    let waves = compute_execution_waves(&tasks, workflow_config.max_parallel_workers);
    let active_locks = list_active_locks(&store.conn, None)?;
    let recent_failures = list_recent_failures(&store.conn, 10)?;

    let sessions = sessions::list_sessions(&store.conn)?;
    let active_mastermind = sessions
        .into_iter()
        .find(|s| s.role == Role::Mastermind && s.status != "disconnected");

    let mut p = String::new();
    p.push_str("# G.A.R.Y. Mastermind Takeover Prompt\n\n");
    p.push_str(&format!(
        "You are taking over the **Mastermind** role for repository `{repo_root}`.\n"
    ));
    if let Some(mm) = &active_mastermind {
        p.push_str(&format!(
            "A live Mastermind session exists (`{}`, model `{}`). Pass `force_takeover=true` to request an overtake — G.A.R.Y. will prompt the user in `gary tui` to confirm (`y`) before transferring the lease so only 1 Mastermind is active.\n\n",
            mm.session_id,
            mm.model.as_deref().unwrap_or("unknown")
        ));
    } else {
        p.push_str("No live Mastermind currently holds the lease (previous session disconnected or exited). Claim the lease and continue seamlessly.\n\n");
    }

    p.push_str("## Step 1 — Acquire Mastermind Lease & Sync State\n");
    p.push_str(&format!(
        "1. Call `register_session(role=\"mastermind\", model=\"<your-model-id>\", repo_path=\"{repo_root}\", force_takeover=true, reason=\"Mastermind takeover\")` and **save the returned `session_id`**.\n"
    ));
    p.push_str(
        "2. Immediately call `sync_state(session_id=\"<your-session-id>\")` to load live state, tasks, waves, review queue, and Mastermind continuity.\n",
    );
    p.push_str(
        "3. **Do NOT edit implementation files directly**, and do **NOT** re-ask questions already resolved below or duplicate `done` tasks.\n\n",
    );

    p.push_str(&format!(
        "## Step 2 — Living Mastermind Continuity Doc (rev #{})\n",
        doc.revision
    ));
    if let Some(m) = &doc.updated_by_model {
        p.push_str(&format!(
            "- **Last Updated By:** `{}` (session `{}`)\n",
            m,
            doc.updated_by_session_id.as_deref().unwrap_or("-")
        ));
    }
    if !doc.project_goal.trim().is_empty() {
        p.push_str(&format!("- **Project Goal:** {}\n", doc.project_goal.trim()));
    }
    if !doc.dispatch_mode.trim().is_empty() {
        p.push_str(&format!(
            "- **User Dispatch Choice:** `{}`\n",
            doc.dispatch_mode.trim()
        ));
    }
    if !doc.current_phase.trim().is_empty() {
        p.push_str(&format!(
            "- **Current Phase:** {}\n",
            doc.current_phase.trim()
        ));
    }
    if !doc.architecture_overview.trim().is_empty() {
        p.push_str("\n### Architecture Overview\n");
        p.push_str(doc.architecture_overview.trim());
        p.push('\n');
    }
    if !doc.decisions.is_empty() {
        p.push_str("\n### Key Decisions (Already Settled)\n");
        for d in &doc.decisions {
            p.push_str(&format!("- {d}\n"));
        }
    }
    if !doc.conventions.is_empty() {
        p.push_str("\n### Conventions & Invariants\n");
        for c in &doc.conventions {
            p.push_str(&format!("- {c}\n"));
        }
    }
    if !doc.completed_summary.trim().is_empty() {
        p.push_str("\n### Completed Summary\n");
        p.push_str(doc.completed_summary.trim());
        p.push('\n');
    }
    if !doc.open_questions.is_empty() {
        p.push_str("\n### Open Questions\n");
        for q in &doc.open_questions {
            p.push_str(&format!("- {q}\n"));
        }
    }
    if !doc.next_steps.is_empty() {
        p.push_str("\n### Exact Next Steps\n");
        for (idx, step) in doc.next_steps.iter().enumerate() {
            p.push_str(&format!("{}. {step}\n", idx + 1));
        }
    }
    if !doc.risks_and_constraints.is_empty() {
        p.push_str("\n### Risks & Constraints\n");
        for r in &doc.risks_and_constraints {
            p.push_str(&format!("- {r}\n"));
        }
    }
    if !doc.takeover_notes.trim().is_empty() {
        p.push_str("\n### Direct Handoff Notes from Previous Mastermind\n");
        p.push_str(doc.takeover_notes.trim());
        p.push('\n');
    }
    if doc.is_empty() {
        p.push_str("- _(No structured `mastermind_doc` saved yet; reconstruct context from Waves, Tasks, and Handoff Log below.)_\n");
    }

    p.push_str("\n## Step 3 — Workflow & Current DAG State\n");
    p.push_str(&format!(
        "- **Workflow Config:** review=`{}`, merge=`{}`, max_parallel={}, test_cmd=`{}`\n",
        workflow_config.review_mode,
        workflow_config.merge_policy,
        workflow_config.max_parallel_workers,
        if workflow_config.test_command.is_empty() {
            "<none>"
        } else {
            &workflow_config.test_command
        }
    ));
    if !workflow_config.preferred_llms.is_empty() {
        p.push_str(&format!(
            "- **Preferred Worker Agents:** {}\n",
            workflow_config.preferred_llms.join(", ")
        ));
    }

    if !waves.is_empty() {
        p.push_str("\n### Execution Waves\n");
        for w in &waves {
            p.push_str(&format!(
                "- Wave {} (`{}`): {}\n",
                w.wave_number,
                w.mode,
                w.task_ids.join(", ")
            ));
        }
    }

    p.push_str("\n### Task Status Breakdown\n");
    if tasks.is_empty() {
        p.push_str("- _(No tasks planned yet.)_\n");
    } else {
        for t in &tasks {
            let deps = if t.depends_on.is_empty() {
                String::new()
            } else {
                format!(" deps=[{}]", t.depends_on.join(","))
            };
            p.push_str(&format!(
                "- `{}` [{}]{}: {}\n",
                t.task_id, t.status, deps, t.title
            ));
        }
    }

    if !active_locks.is_empty() {
        p.push_str("\n### Active Locks\n");
        for l in &active_locks {
            p.push_str(&format!(
                "- `{}` (by `{}`{}): {}\n",
                l.module_path,
                l.locked_by,
                l.task_id
                    .as_deref()
                    .map(|tid| format!(", task {tid}"))
                    .unwrap_or_default(),
                l.reason
            ));
        }
    }

    if !recent_failures.is_empty() {
        p.push_str("\n### Recent Worker Failures / Rejections\n");
        for f in &recent_failures {
            p.push_str(&format!(
                "- `#{} {}` (`{}`): {}\n",
                f.attempt_id, f.task_id, f.outcome, f.summary
            ));
        }
    }

    if !recent_log.is_empty() {
        p.push_str("\n## Step 4 — Mastermind Handoff Audit Trail (Latest Events)\n");
        for e in &recent_log {
            let actor = e.model.as_deref().unwrap_or("unknown");
            let from_str = match (&e.from_model, &e.from_session_id) {
                (Some(fm), Some(fs)) => format!(" from {fm} ({})", brief_sid(fs)),
                (None, Some(fs)) => format!(" from {}", brief_sid(fs)),
                _ => String::new(),
            };
            p.push_str(&format!(
                "- `#{}` [{}] (rev #{}, actor={}{from_str}): {}\n",
                e.entry_id, e.event_kind, e.doc_revision, actor, e.summary
            ));
        }
    }

    p.push_str("\n## Continuity Requirement\n");
    p.push_str(
        "Keep `mastermind_doc` updated via `plan_tasks(mastermind_doc=...)` or `sync_state(checkpoint=..., handoff=true)` as you make decisions or approach token limits.\n",
    );

    Ok(MastermindTakeoverBrief {
        repo_root,
        active_mastermind,
        doc,
        recent_log,
        workflow_config,
        waves,
        tasks,
        active_locks,
        recent_failures,
        prompt_text: p,
    })
}

pub fn brief_sid(sid: &str) -> &str {
    if sid.len() > 8 { &sid[..8] } else { sid }
}
