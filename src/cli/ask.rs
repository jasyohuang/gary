use std::path::Path;
use std::process::ExitCode;

use anyhow::bail;
use clap::Args;
use ratatui::text::Line;

use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::core::brief::{self, HandoffBrief, TaskRecord};
use crate::core::mastermind::{self, MastermindDoc, MastermindLogEntry};
use crate::core::plan;
use crate::graph::ensure_fresh;
use crate::graph::overview;
use crate::graph::query::{ActiveLockInfo, GraphSlice, SymbolMatch, fts_search, query_graph};
use crate::store::Store;
use crate::util::clipboard;

#[derive(Debug, Args)]
pub struct AskArgs {
    /// Query text (e.g. "overview", "callers of foo", "impact bar", "brief T001", "plan", "takeover", "mastermind log")
    #[arg(required = true)]
    pub query: Vec<String>,

    /// Copy output to clipboard (OSC 52 / OS clipboard)
    #[arg(long)]
    pub copy: bool,

    /// Output compact/pretty JSON
    #[arg(long)]
    pub json: bool,
}

enum AskRoute {
    Overview,
    Callers(String),
    Callees(String),
    Impact(String),
    Deps(String),
    Locks(Option<String>),
    Tasks,
    Waves,
    Plan,
    Prompts,
    Prompt(String),
    MastermindTakeover,
    MastermindLog,
    Task(String),
    Brief(String),
    Fts(String),
}

pub fn run(repo: &Path, args: AskArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: AskArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;
    let _ = ensure_fresh(&mut store, 30_000)?;
    let raw = args.query.join(" ").trim().to_string();

    let look = Look::from_env();
    let max = ui::columns();
    // Prompts and briefs are made to be pasted elsewhere, so they stay plain.
    let mut copyable = false;
    let mut view = None;
    let (text_out, json_out) = match route_query(&raw) {
        AskRoute::Overview => {
            let ov = overview::build_repo_overview(&store)?;
            view = Some(views::overview(look, &ov, max));
            (
                overview::format_repo_overview_text(&ov),
                serde_json::to_string_pretty(&ov)?,
            )
        }
        AskRoute::Callers(target) => {
            let slice = query_graph(&store.conn, &target, 1)?;
            (
                format_slice(&slice, Some("callers")),
                serde_json::to_string_pretty(&slice)?,
            )
        }
        AskRoute::Callees(target) => {
            let slice = query_graph(&store.conn, &target, 1)?;
            (
                format_slice(&slice, Some("callees")),
                serde_json::to_string_pretty(&slice)?,
            )
        }
        AskRoute::Impact(target) => {
            let slice = query_graph(&store.conn, &target, 2)?;
            (
                format_slice(&slice, None),
                serde_json::to_string_pretty(&slice)?,
            )
        }
        AskRoute::Deps(target) => {
            let slice = query_graph(&store.conn, &target, 1)?;
            (
                format_slice(&slice, Some("deps")),
                serde_json::to_string_pretty(&slice)?,
            )
        }
        AskRoute::Locks(filter) => {
            let locks = brief::list_active_locks(&store.conn, filter.as_deref())?;
            view = Some(views::locks(look, &locks, max));
            (
                format_locks(&locks),
                serde_json::to_string_pretty(&locks)?,
            )
        }
        AskRoute::Tasks => {
            let tasks = brief::list_tasks(&store.conn)?;
            view = Some(views::tasks(look, &tasks, max));
            (
                format_tasks(&tasks),
                serde_json::to_string_pretty(&tasks)?,
            )
        }
        AskRoute::Waves => {
            let tasks = brief::list_tasks(&store.conn)?;
            let cfg = crate::core::config::load_workflow_config(&store.conn);
            let waves = brief::compute_execution_waves(&tasks, cfg.max_parallel_workers);
            view = Some(views::waves(look, &waves, &tasks, max));
            (
                format_waves(&waves, &tasks),
                serde_json::to_string_pretty(&waves)?,
            )
        }
        AskRoute::Plan => {
            let dp = plan::build_development_plan(&store)?;
            view = Some(views::plan(look, &dp, None, None, max));
            (
                plan::format_development_plan_text(&dp, None, None),
                serde_json::to_string_pretty(&dp)?,
            )
        }
        AskRoute::Prompts => {
            let prompts = brief::build_all_starter_prompts(&store)?;
            copyable = true;
            (
                format_prompts(&prompts),
                serde_json::to_string_pretty(&prompts)?,
            )
        }
        AskRoute::Prompt(id) => {
            let sp = brief::build_starter_prompt(&store, &id)?;
            copyable = true;
            (sp.prompt_text.clone(), serde_json::to_string_pretty(&sp)?)
        }
        AskRoute::MastermindTakeover => {
            let tb = mastermind::build_takeover_brief(&store)?;
            copyable = true;
            (tb.prompt_text.clone(), serde_json::to_string_pretty(&tb)?)
        }
        AskRoute::MastermindLog => {
            let doc = mastermind::load_doc(&store.conn);
            let entries = mastermind::list_log(&store.conn, 50)?;
            let val = serde_json::json!({
                "mastermind_doc": doc,
                "mastermind_log": entries,
            });
            (
                format_mastermind_log(&doc, &entries),
                serde_json::to_string_pretty(&val)?,
            )
        }
        AskRoute::Task(id) => {
            let task = brief::get_task(&store.conn, &id)?
                .ok_or_else(|| anyhow::anyhow!("task '{id}' not found"))?;
            let attempts = brief::list_attempts(&store.conn, &id)?;
            let val = serde_json::json!({ "task": task, "attempts": attempts });
            (
                format_single_task(&task, attempts.len()),
                serde_json::to_string_pretty(&val)?,
            )
        }
        AskRoute::Brief(id) => {
            let hb: HandoffBrief = brief::handoff_brief(&store, &id)?;
            copyable = true;
            (hb.to_markdown(), serde_json::to_string_pretty(&hb)?)
        }
        AskRoute::Fts(q) => {
            // A bare task ID such as `T004` means the task, not a code symbol.
            let known = brief::list_tasks(&store.conn)?
                .into_iter()
                .find(|t| t.task_id.eq_ignore_ascii_case(&q));
            if let Some(task) = known {
                let attempts = brief::list_attempts(&store.conn, &task.task_id)?;
                let val = serde_json::json!({ "task": task, "attempts": attempts });
                let text = format_single_task(&task, attempts.len());
                let view = views::painted(&text);
                return finish(&args, text, serde_json::to_string_pretty(&val)?, Some(view));
            }
            if looks_like_task_id(&q) {
                bail!("task '{q}' not found (run `gary ask tasks` to list them)");
            }
            let hits = fts_search(&store.conn, &q, 50)?;
            (
                format_fts(&q, &hits),
                serde_json::to_string_pretty(&hits)?,
            )
        }
    };

    if view.is_none() && !copyable {
        view = Some(views::painted(&text_out));
    }
    finish(&args, text_out, json_out, view)
}

/// `T` followed by digits, the IDs that `plan_tasks` generates.
fn looks_like_task_id(q: &str) -> bool {
    q.strip_prefix(['T', 't'])
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Print the answer. `view` is how it looks in a terminal with colors, if it has such a form.
fn finish(
    args: &AskArgs,
    text_out: String,
    json_out: String,
    view: Option<Vec<Line<'static>>>,
) -> anyhow::Result<()> {
    let output = if args.json { json_out } else { text_out };
    match view.filter(|_| !args.json && ui::output_is_rich()) {
        Some(lines) => ui::show_report(Look::from_env(), &lines),
        None => println!("{output}"),
    }

    if args.copy {
        match clipboard::copy(&output) {
            Ok(method) => eprintln!("copied to clipboard via {method}"),
            Err(e) => eprintln!("warning: clipboard copy failed: {e:#}"),
        }
    }

    Ok(())
}

fn route_query(raw: &str) -> AskRoute {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    if matches!(
        lower.as_str(),
        "overview" | "repo" | "architecture" | "hubs" | "summary" | "repo overview"
    ) {
        return AskRoute::Overview;
    }
    for prefix in ["callers of ", "who calls "] {
        if let Some(rest) = strip_prefix_ci(trimmed, &lower, prefix) {
            return AskRoute::Callers(rest);
        }
    }
    for prefix in ["callees of ", "what does "] {
        if let Some(mut rest) = strip_prefix_ci(trimmed, &lower, prefix) {
            if prefix == "what does "
                && let Some(stripped) = rest.strip_suffix(" call").or_else(|| rest.strip_suffix(" call?"))
            {
                rest = stripped.trim().to_string();
            }
            return AskRoute::Callees(rest);
        }
    }
    for prefix in ["impact ", "blast "] {
        if let Some(rest) = strip_prefix_ci(trimmed, &lower, prefix) {
            return AskRoute::Impact(rest);
        }
    }
    for prefix in ["deps ", "imports "] {
        if let Some(rest) = strip_prefix_ci(trimmed, &lower, prefix) {
            return AskRoute::Deps(rest);
        }
    }
    if lower == "locks" {
        return AskRoute::Locks(None);
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, "locks on ") {
        return AskRoute::Locks(Some(rest));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, "locks ") {
        return AskRoute::Locks(Some(rest));
    }
    if lower == "tasks" || lower == "status" {
        return AskRoute::Tasks;
    }
    if lower == "waves" {
        return AskRoute::Waves;
    }
    if matches!(
        lower.as_str(),
        "plan" | "roadmap" | "progress" | "dev plan" | "development plan"
    ) {
        return AskRoute::Plan;
    }
    if lower == "prompts" {
        return AskRoute::Prompts;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, "prompt ") {
        return AskRoute::Prompt(rest);
    }
    if matches!(
        lower.as_str(),
        "mastermind log" | "mastermind history" | "handoff log" | "takeover log"
    ) {
        return AskRoute::MastermindLog;
    }
    if matches!(
        lower.as_str(),
        "mastermind"
            | "takeover"
            | "mastermind brief"
            | "mastermind prompt"
            | "mastermind takeover"
            | "handoff mastermind"
    ) {
        return AskRoute::MastermindTakeover;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, "task ") {
        return AskRoute::Task(rest);
    }
    for prefix in ["brief ", "handoff "] {
        if let Some(rest) = strip_prefix_ci(trimmed, &lower, prefix) {
            return AskRoute::Brief(rest);
        }
    }
    AskRoute::Fts(trimmed.to_string())
}

fn strip_prefix_ci(orig: &str, lower: &str, prefix: &str) -> Option<String> {
    if lower.starts_with(prefix) {
        let rest = orig[prefix.len()..].trim();
        if !rest.is_empty() {
            return Some(rest.to_string());
        }
    }
    None
}

fn format_slice(slice: &GraphSlice, focus: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Target: {} ({} match(es), fan_in={}, fan_out={})\n",
        slice.target,
        slice.matches.len(),
        slice.coupling.fan_in,
        slice.coupling.fan_out
    ));
    for m in &slice.matches {
        if m.signature.is_empty() {
            out.push_str(&format!(
                "  [{}] {} ({}:{}-{})\n",
                m.kind, m.symbol, m.file, m.start_line, m.end_line
            ));
        } else {
            out.push_str(&format!(
                "  [{}] {} ({}:{}-{})  |  {}\n",
                m.kind, m.symbol, m.file, m.start_line, m.end_line, m.signature
            ));
        }
    }

    if matches!(focus, None | Some("callers")) && !slice.callers.is_empty() {
        out.push_str("\nCallers (hop 1):\n");
        for c in &slice.callers {
            out.push_str(&format!("  {} ({}:{})\n", c.symbol, c.file, c.line));
        }
    }
    if matches!(focus, None | Some("callees")) && !slice.callees.is_empty() {
        out.push_str("\nCallees (hop 1):\n");
        for c in &slice.callees {
            if c.file.is_empty() {
                out.push_str(&format!("  {}\n", c.symbol));
            } else {
                out.push_str(&format!("  {} ({}:{})\n", c.symbol, c.file, c.line));
            }
        }
    }
    if matches!(focus, None | Some("deps")) {
        if !slice.imports.is_empty() {
            out.push_str("\nImports:\n");
            for i in &slice.imports {
                out.push_str(&format!("  {}\n", i.symbol));
            }
        }
        if !slice.imported_by.is_empty() {
            out.push_str("\nImported by:\n");
            for i in &slice.imported_by {
                out.push_str(&format!("  {}\n", i.file));
            }
        }
    }
    if let Some(h2) = &slice.hop2 {
        if !h2.callers.is_empty() {
            out.push_str("\nCallers (hop 2):\n");
            for c in &h2.callers {
                out.push_str(&format!("  {} ({}:{})\n", c.symbol, c.file, c.line));
            }
        }
        if !h2.callees.is_empty() {
            out.push_str("\nCallees (hop 2):\n");
            for c in &h2.callees {
                if c.file.is_empty() {
                    out.push_str(&format!("  {}\n", c.symbol));
                } else {
                    out.push_str(&format!("  {} ({}:{})\n", c.symbol, c.file, c.line));
                }
            }
        }
        if !h2.imported_by.is_empty() {
            out.push_str("\nImported by (hop 2):\n");
            for i in &h2.imported_by {
                out.push_str(&format!("  {}\n", i.file));
            }
        }
    }
    if !slice.locks.is_empty() {
        out.push_str("\nActive Locks:\n");
        for l in &slice.locks {
            out.push_str(&format!(
                "  {} [{}] {}\n",
                l.module_path, l.locked_by, l.reason
            ));
        }
    }
    out
}

fn format_locks(locks: &[ActiveLockInfo]) -> String {
    if locks.is_empty() {
        return "No active locks.\n".to_string();
    }
    let mut out = String::from("Active Locks:\n");
    for l in locks {
        out.push_str(&format!(
            "  #{} {} [{}]{}: {}\n",
            l.lock_id,
            l.module_path,
            l.locked_by,
            l.task_id
                .as_deref()
                .map(|t| format!(" (task {t})"))
                .unwrap_or_default(),
            l.reason
        ));
    }
    out
}

fn format_tasks(tasks: &[TaskRecord]) -> String {
    if tasks.is_empty() {
        return "No tasks recorded.\n".to_string();
    }
    let mut out = String::from("Tasks:\n");
    for t in tasks {
        out.push_str(&format!(
            "  {} [{}] (p={}) {}\n",
            t.task_id, t.status, t.priority, t.title
        ));
    }
    out
}

fn format_waves(waves: &[brief::ExecutionWave], tasks: &[TaskRecord]) -> String {
    if waves.is_empty() {
        return "No tasks planned.\n".to_string();
    }
    let mut out = String::from("Execution Waves:\n");
    for w in waves {
        let blocked = if w.blocked_by_waves.is_empty() {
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
            "\nWave {} [{}]{}:\n",
            w.wave_number,
            w.mode.to_ascii_uppercase(),
            blocked
        ));
        for tid in &w.task_ids {
            if let Some(t) = tasks.iter().find(|t| &t.task_id == tid) {
                out.push_str(&format!("  - {} [{}] {}\n", t.task_id, t.status, t.title));
            }
        }
        for o in &w.overlaps {
            out.push_str(&format!(
                "  ! {} and {} share {}; run one after the other\n",
                o.task_a,
                o.task_b,
                o.modules.join(", ")
            ));
        }
    }
    out
}

fn format_prompts(prompts: &[brief::StarterPrompt]) -> String {
    if prompts.is_empty() {
        return "No open tasks for starter prompts.\n".to_string();
    }
    let mut out = String::new();
    for sp in prompts {
        out.push_str(&format!(
            "=== Wave {} [{}] · {} ({}) ===\n{}\n",
            sp.wave,
            sp.execution_mode.to_ascii_uppercase(),
            sp.task_id,
            if sp.can_start_now { "READY NOW" } else { "WAIT" },
            sp.prompt_text
        ));
    }
    out
}

fn format_single_task(t: &TaskRecord, attempt_count: usize) -> String {
    format!(
        "{}: {} [{}] (priority={}, attempts={})\n  modules: {}\n  deps: {}\n  spec: {}\n",
        t.task_id,
        t.title,
        t.status,
        t.priority,
        attempt_count,
        if t.modules.is_empty() {
            "-".to_string()
        } else {
            t.modules.join(", ")
        },
        if t.depends_on.is_empty() {
            "-".to_string()
        } else {
            t.depends_on.join(", ")
        },
        t.spec
    )
}

fn format_fts(query: &str, hits: &[SymbolMatch]) -> String {
    if hits.is_empty() {
        return format!(
            "No symbols matching '{query}'. Other questions gary can answer: overview, tasks, plan, locks, task <ID>, callers of <symbol>.\n"
        );
    }
    let mut out = format!("Matches for '{query}':\n");
    for h in hits {
        if h.signature.is_empty() {
            out.push_str(&format!(
                "  [{}] {} ({}:{}-{})\n",
                h.kind, h.symbol, h.file, h.start_line, h.end_line
            ));
        } else {
            out.push_str(&format!(
                "  [{}] {} ({}:{}-{})  |  {}\n",
                h.kind, h.symbol, h.file, h.start_line, h.end_line, h.signature
            ));
        }
    }
    out
}

fn format_mastermind_log(doc: &MastermindDoc, entries: &[MastermindLogEntry]) -> String {
    let mut out = format!(
        "Mastermind Continuity (rev #{}, updated_by={})\n",
        doc.revision,
        doc.updated_by_model.as_deref().unwrap_or("none")
    );
    if !doc.current_phase.trim().is_empty() {
        out.push_str(&format!("  Phase: {}\n", doc.current_phase.trim()));
    }
    if !doc.dispatch_mode.trim().is_empty() {
        out.push_str(&format!("  Dispatch: {}\n", doc.dispatch_mode.trim()));
    }
    if !doc.next_steps.is_empty() {
        out.push_str(&format!("  Next: {}\n", doc.next_steps.join(" | ")));
    }
    if entries.is_empty() {
        out.push_str("\nNo Mastermind handoff or checkpoint events logged yet.\n");
        return out;
    }
    out.push_str("\nMastermind Handoff Log (newest first):\n");
    for e in entries {
        let actor = e.model.as_deref().unwrap_or("unknown");
        let from_str = match (&e.from_model, &e.from_session_id) {
            (Some(fm), Some(fs)) => format!(" from {fm} ({})", mastermind::brief_sid(fs)),
            (None, Some(fs)) => format!(" from {}", mastermind::brief_sid(fs)),
            _ => String::new(),
        };
        out.push_str(&format!(
            "  #{} [{}] rev#{} ({}{from_str}): {}\n",
            e.entry_id, e.event_kind, e.doc_revision, actor, e.summary
        ));
    }
    out
}
