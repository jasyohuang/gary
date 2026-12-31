//! How reports look in a terminal that can show colors.
//!
//! Every view shows what the plain text of the same command shows. Pipes, `--copy` and
//! `--json` never use these.

use std::collections::HashSet;

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::cli::ui::{self, Look, clean, fact_lines, wrapped};
use crate::core::brief::{ExecutionWave, TaskRecord, model_tier_hint, unmet_dependencies};
use crate::core::config::WorkflowConfig;
use crate::core::plan::{DevelopmentPlan, PlanTaskItem};
use crate::graph::overview::RepoOverview;
use crate::graph::query::ActiveLockInfo;
use crate::provision::doctor::{CheckStatus, DoctorReport};
use crate::provision::{CliTarget, SetupReport};
use crate::security::Finding;
use crate::security::overview::SecurityOverview;
use crate::security::rules::Severity;

type Lines = Vec<Line<'static>>;

fn title(text: &str) -> Line<'static> {
    Line::from(vec!["  ".into(), Span::styled(clean(text), ui::accent().bold())])
}

fn note(text: &str, max: usize) -> Lines {
    let indent = || vec![Span::raw("  ")];
    wrapped(indent(), indent(), &clean(text), ui::dim(), max)
}

/// Symbol and color for a task, plan or worker status.
fn status_mark(look: Look, status: &str) -> Span<'static> {
    let (unicode, ascii, style) = match status {
        "done" | "completed" => ("✓", "+", ui::good()),
        "in_progress" | "active" | "working" => ("●", "*", ui::good()),
        "review" => ("◆", "?", ui::warn()),
        "ready" | "idle" => ("○", "o", ui::accent()),
        "blocked" | "orphaned" | "failed" | "abandoned" | "rejected" => ("✗", "x", ui::bad()),
        _ => ("·", "-", ui::dim()),
    };
    Span::styled(look.pick(unicode, ascii), style.bold())
}

fn status_style(status: &str) -> Style {
    match status {
        "in_progress" | "active" => ui::good(),
        "review" => ui::warn(),
        "ready" => ui::accent(),
        "blocked" | "orphaned" | "failed" | "abandoned" | "rejected" => ui::bad(),
        _ => ui::dim(),
    }
}

fn words(status: &str) -> String {
    clean(&status.to_ascii_lowercase().replace('_', " "))
}

/// "━━━━────" with `done` of `total` filled in.
fn progress(look: Look, done: usize, total: usize, cells: usize) -> Vec<Span<'static>> {
    let filled = (done * cells).checked_div(total).unwrap_or(0).min(cells);
    vec![
        Span::styled(look.pick("━", "#").repeat(filled), ui::good().bold()),
        Span::styled(look.pick("─", ".").repeat(cells - filled), ui::dim()),
    ]
}

/// One task: symbol, ID, status and title, the title wrapping below itself.
fn task_line(look: Look, id: &str, status: &str, text: &str, max: usize) -> Lines {
    let first = vec![
        "  ".into(),
        status_mark(look, status),
        " ".into(),
        Span::styled(format!("{:<6}", clean(id)), ui::bold()),
        Span::styled(format!("{:<13}", words(status)), status_style(status)),
    ];
    let indent = " ".repeat(Line::from(first.clone()).width());
    let style = if status == "done" { ui::dim() } else { ui::plain() };
    wrapped(first, vec![indent.into()], &clean(text), style, max)
}

/// Something `gary watch` was waiting for.
pub fn event(look: Look, kind: &str, id: &str, name: &str, what: &str, max: usize) -> Lines {
    let mut lines = task_line(look, id, kind, name, max);
    lines.extend(detail("", what, max));
    lines
}

fn detail(label: &str, text: &str, max: usize) -> Lines {
    let first = vec![Span::raw(" ".repeat(10)), Span::styled(format!("{label:<8}"), ui::dim())];
    wrapped(first, vec![" ".repeat(18).into()], &clean(text), ui::dim(), max)
}

fn lock_lines(look: Look, locks: &[ActiveLockInfo], max: usize) -> Lines {
    let mut lines = Vec::new();
    for lock in locks {
        let path = Span::styled(clean(&lock.module_path), ui::bold());
        let mut first = vec!["  ".into(), Span::styled(look.pick("■ ", "# "), ui::warn()), path];
        let task = lock.task_id.as_deref().map(|t| format!(", task {t}")).unwrap_or_default();
        let by = format!("  #{} locked by {}{task}", lock.lock_id, lock.locked_by);
        first.push(Span::styled(clean(&by), ui::warn()));
        lines.push(Line::from(first));
        lines.extend(wrapped(
            vec!["    ".into()],
            vec!["    ".into()],
            &clean(&lock.reason),
            ui::dim(),
            max,
        ));
    }
    lines
}

/// A `ready` task whose dependencies are not merged yet cannot start, so it is shown as waiting.
fn shown_status<'a>(task: &'a TaskRecord, all: &[TaskRecord]) -> &'a str {
    if task.status == "ready" && !unmet_dependencies(task, all).is_empty() {
        "waiting"
    } else {
        &task.status
    }
}

pub fn locks(look: Look, locks: &[ActiveLockInfo], max: usize) -> Lines {
    if locks.is_empty() {
        return note("No active locks.", max);
    }
    let mut lines = vec![title("Active locks"), Line::default()];
    lines.extend(lock_lines(look, locks, max));
    lines
}

pub fn tasks(look: Look, tasks: &[TaskRecord], max: usize) -> Lines {
    if tasks.is_empty() {
        return note("No tasks recorded.", max);
    }
    let mut lines = vec![title("Tasks"), Line::default()];
    for t in tasks {
        let text = format!("{} (priority {})", t.title, t.priority);
        lines.extend(task_line(look, &t.task_id, shown_status(t, tasks), &text, max));
    }
    lines
}

fn wave_heading(number: usize, mode: &str, after: &[usize]) -> Vec<Span<'static>> {
    let mut hint = format!("  {}", words(mode));
    if !after.is_empty() {
        let list: Vec<String> = after.iter().map(ToString::to_string).collect();
        hint.push_str(&format!(", after wave {}", list.join(", ")));
    }
    vec![
        "  ".into(),
        Span::styled(format!("Wave {number}"), ui::accent().bold()),
        Span::styled(hint, ui::dim()),
    ]
}

pub fn waves(look: Look, waves: &[ExecutionWave], tasks: &[TaskRecord], max: usize) -> Lines {
    if waves.is_empty() {
        return note("No tasks planned.", max);
    }
    let mut lines = Vec::new();
    for w in waves {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(wave_heading(w.wave_number, &w.mode, &w.blocked_by_waves)));
        for t in w.task_ids.iter().filter_map(|id| tasks.iter().find(|t| t.task_id == *id)) {
            lines.extend(task_line(look, &t.task_id, shown_status(t, tasks), &t.title, max));
        }
        for o in &w.overlaps {
            let text = format!(
                "{} and {} share {}; run one after the other",
                o.task_a,
                o.task_b,
                o.modules.join(", ")
            );
            lines.extend(ui::attention_lines(&text, max));
        }
    }
    lines
}

pub fn plan(
    look: Look,
    plan: &DevelopmentPlan,
    wave: Option<usize>,
    status: Option<&str>,
    max: usize,
) -> Lines {
    let mut lines = vec![Line::from(vec![
        "  ".into(),
        Span::styled(clean(&plan.project_name), ui::accent().bold()),
        Span::styled(format!("  development plan, {} storage", clean(&plan.store_mode)), ui::dim()),
    ])];
    lines.extend(note(&plan.repo_root, max));

    if !plan.plans.is_empty() {
        lines.push(Line::default());
        for p in &plan.plans {
            let selected = plan.selected_plan_id.as_deref() == Some(p.plan_id.as_str());
            let mut first = vec![
                Span::styled(if selected { look.pick("› ", "> ") } else { "  " }, ui::accent().bold()),
                status_mark(look, &p.status.to_ascii_lowercase()),
                " ".into(),
                Span::styled(format!("{:<6}", clean(&p.plan_id)), ui::bold()),
            ];
            first.extend(progress(look, p.done_tasks, p.total_tasks, 10));
            first.push(Span::styled(format!(" {:>3}%  ", p.percent_done), ui::dim()));
            let indent = " ".repeat(Line::from(first.clone()).width());
            let text =
                format!("{} ({}, {} of {})", p.title, words(&p.status), p.done_tasks, p.total_tasks);
            let style = if selected { ui::bold() } else { ui::plain() };
            lines.extend(wrapped(first, vec![indent.into()], &clean(&text), style, max));
        }
    }

    let doc = &plan.mastermind_doc;
    let goal = match &plan.selected_plan {
        Some(selected) => selected.goal.trim(),
        None => doc.project_goal.trim(),
    };
    let facts = [
        ("Goal", goal.to_string()),
        ("Phase", doc.current_phase.trim().to_string()),
        ("Architecture", doc.architecture_overview.trim().to_string()),
        ("Decisions", doc.decisions.join(" | ")),
        ("Next", doc.next_steps.join(look.pick(" → ", " -> "))),
    ];
    if facts.iter().any(|(_, text)| !text.is_empty()) {
        lines.push(Line::default());
    }
    for (label, text) in facts.iter().filter(|(_, text)| !text.is_empty()) {
        lines.extend(fact_lines(" ".into(), label, text, ui::plain(), max));
    }

    let s = &plan.summary;
    lines.push(Line::default());
    let mut bar = vec![Span::raw("  ")];
    bar.extend(progress(look, s.done, s.total, max.saturating_sub(34).clamp(8, 40)));
    bar.push(Span::styled(format!("  {} of {} done", s.done, s.total), ui::bold()));
    bar.push(Span::styled(format!(" ({}%)", s.percent_done), ui::dim()));
    lines.push(Line::from(bar));
    let mut counts = Vec::new();
    for (status, n, label) in [
        ("in_progress", s.in_progress, "in progress"),
        ("review", s.review, "to review"),
        ("ready", s.ready, "ready"),
        ("blocked", s.blocked + s.orphaned, "waiting or stuck"),
    ] {
        counts.push(Span::raw("  "));
        counts.push(if n == 0 {
            Span::styled(look.pick("·", "-"), ui::dim())
        } else {
            status_mark(look, status)
        });
        let style = if n == 0 { ui::dim() } else { ui::plain() };
        counts.push(Span::styled(format!(" {n} {label}"), style));
    }
    lines.push(Line::from(counts));

    lines.push(Line::default());
    lines.push(title("Workers"));
    if plan.active_workers.is_empty() {
        lines.extend(note("No active workers right now.", max));
    }
    for w in &plan.active_workers {
        let (status, task) = if w.is_completed_worker() {
            let task = match w.last_completed_task_id.as_deref() {
                Some(t) => format!("completed {t}, no need to wait"),
                None => "completed".to_string(),
            };
            ("completed".to_string(), task)
        } else {
            let status = w.status.to_ascii_lowercase();
            let task = w.current_task_id.as_deref().unwrap_or("no task");
            let text = format!("{}, {task}", words(&status));
            (status, text)
        };
        let name = format!("{} {}", w.client_name, w.model.as_deref().unwrap_or("(model unknown)"));
        let first = vec!["  ".into(), status_mark(look, &status), " ".into()];
        lines.extend(wrapped(
            first,
            vec!["    ".into()],
            &clean(&format!("{name}: {task}")),
            ui::plain(),
            max,
        ));
    }

    if plan.waves.is_empty() {
        lines.push(Line::default());
        lines.extend(note(
            "No tasks planned yet. Tell one of your AI tools to follow the gary-mastermind skill.",
            max,
        ));
        return lines;
    }
    let status = status.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    // Dependencies in other plans are not listed here, so only these can be told apart.
    let open: HashSet<&String> = plan
        .waves
        .iter()
        .flat_map(|w| &w.tasks)
        .filter(|t| t.status != "done")
        .map(|t| &t.task_id)
        .collect();
    let mut any = false;
    for w in plan.waves.iter().filter(|w| wave.is_none_or(|n| n == w.wave_number)) {
        let tasks: Vec<&PlanTaskItem> = w
            .tasks
            .iter()
            .filter(|t| status.as_ref().is_none_or(|s| t.status.eq_ignore_ascii_case(s)))
            .collect();
        if tasks.is_empty() && status.is_some() {
            continue;
        }
        any = true;
        lines.push(Line::default());
        let mut heading = wave_heading(w.wave_number, &w.mode, &w.blocked_by_waves);
        let done = format!(", {} of {} done", w.done, w.total);
        heading.push(Span::styled(done, if w.done == w.total { ui::good() } else { ui::dim() }));
        lines.push(Line::from(heading));
        for t in tasks {
            let waits = t.status == "ready" && t.depends_on.iter().any(|d| open.contains(d));
            let status = if waits { "waiting" } else { &t.status };
            lines.extend(plan_task(look, t, status, max));
        }
    }
    if !any {
        lines.push(Line::default());
        lines.extend(note("No tasks match this filter.", max));
    }

    if !plan.active_locks.is_empty() {
        lines.push(Line::default());
        lines.push(title("Active locks"));
        lines.extend(lock_lines(look, &plan.active_locks, max));
    }
    lines
}

fn plan_task(look: Look, t: &PlanTaskItem, status: &str, max: usize) -> Lines {
    let tier = model_tier_hint(t.complexity.as_deref(), t.recommended_model.as_deref())
        .map(|hint| format!(", {hint}"))
        .unwrap_or_default();
    let text = format!("{} (priority {}{tier})", t.title, t.priority);
    let mut lines = task_line(look, &t.task_id, status, &text, max);
    if let Some(w) = &t.worker {
        let client = w.client_name.as_deref().filter(|c| *c != "unknown").unwrap_or("");
        let model = w.model.as_deref().unwrap_or("unknown");
        let last = if w.is_active { "" } else { "last: " };
        let text = format!("{last}{client} {model}, {}", words(&w.status));
        lines.extend(detail("worker", &text, max));
    }
    if !t.depends_on.is_empty() {
        lines.extend(detail("after", &t.depends_on.join(", "), max));
    }
    if !t.modules.is_empty() {
        lines.extend(detail("files", &t.modules.join(", "), max));
    }
    let goal = crate::core::plan::single_line_preview(&t.spec, 110);
    if !goal.is_empty() {
        lines.extend(detail("goal", &goal, max));
    }
    lines
}

pub fn overview(look: Look, ov: &RepoOverview, max: usize) -> Lines {
    let mut lines = vec![
        Line::from(vec![
            "  ".into(),
            Span::styled(clean(&ov.repo_name), ui::accent().bold()),
            Span::styled(
                format!(
                    "  {} files, {} symbols, {} links",
                    ui::number(ov.total_indexed_files),
                    ui::number(ov.total_symbols),
                    ui::number(ov.total_edges)
                ),
                ui::dim(),
            ),
        ]),
        Line::default(),
    ];
    let languages: Vec<(String, usize)> =
        ov.languages.iter().map(|l| (language_name(&l.language), l.files)).collect();
    lines.extend(ui::language_lines(look, &languages, 2, max));
    lines.push(Line::default());
    for (label, values) in [
        ("Test commands", ov.detected_test_commands.join(" | ")),
        ("Docs", ov.existing_docs.join(", ")),
        ("Manifests", ov.manifests.join(", ")),
        ("Entry points", ov.entrypoints.join(", ")),
    ] {
        if !values.is_empty() {
            lines.extend(fact_lines(" ".into(), label, &values, ui::plain(), max));
        }
    }

    if !ov.top_directories.is_empty() {
        lines.push(Line::default());
        lines.push(title("Biggest folders"));
        let most = ov.top_directories.iter().map(|d| d.files).max().unwrap_or(1).max(1);
        for d in &ov.top_directories {
            let mut spans = vec!["  ".into()];
            let cells = (d.files * 12).div_ceil(most);
            spans.push(Span::styled(look.pick("━", "#").repeat(cells), ui::accent()));
            spans.push(" ".repeat(12 - cells).into());
            spans.push(Span::raw(format!(" {:>5}  ", ui::number(d.files))));
            let indent = " ".repeat(Line::from(spans.clone()).width());
            let languages: Vec<String> = d.languages.iter().map(|l| language_name(l)).collect();
            let text = format!("{} ({})", d.path, languages.join(", "));
            lines.extend(wrapped(spans, vec![indent.into()], &clean(&text), ui::plain(), max));
        }
    }
    if !ov.coupling_hubs.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            "  ".into(),
            Span::styled("Most connected files", ui::accent().bold()),
            Span::styled("  worth locking before parallel work", ui::dim()),
        ]));
        for h in &ov.coupling_hubs {
            let indent = || vec![Span::raw("  ")];
            lines.extend(wrapped(indent(), indent(), &clean(&h.file_path), ui::bold(), max));
            let text = format!(
                "used by {}, uses {}, {} symbols",
                ui::number(h.fan_in),
                ui::number(h.fan_out),
                ui::number(h.symbol_count)
            );
            let indent = || vec![Span::raw("    ")];
            lines.extend(wrapped(indent(), indent(), &text, ui::dim(), max));
            let symbols = clean(&h.key_symbols.join(look.pick(" · ", " | ")));
            if !symbols.is_empty() {
                lines.extend(wrapped(indent(), indent(), &symbols, ui::dim(), max));
            }
        }
    }
    if !ov.active_locks.is_empty() {
        lines.push(Line::default());
        lines.push(title("Active locks"));
        lines.extend(lock_lines(look, &ov.active_locks, max));
    }
    lines
}

pub fn language_name(id: &str) -> String {
    match id {
        "rust" => "Rust",
        "typescript" => "TypeScript",
        "tsx" => "TSX",
        "javascript" => "JavaScript",
        "python" => "Python",
        "go" => "Go",
        "java" => "Java",
        "c" => "C",
        "cpp" => "C++",
        "bash" => "Shell",
        other => other,
    }
    .to_string()
}

/// Colors for the plain text of an answer: headings, `[kinds]`, `(places)` and signatures.
/// The text itself stays as it is, and lines are left for the terminal to wrap.
pub fn painted(text: &str) -> Lines {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let line = clean(raw);
        let body = line.trim_start();
        let indent = &line[..line.len() - body.len()];
        if indent.is_empty() && body.ends_with(':') {
            lines.push(Line::styled(line.clone(), ui::plain()));
            lines.last_mut().unwrap().spans =
                vec![Span::styled(line.clone(), ui::accent().bold())];
            continue;
        }
        let mut spans = vec![Span::raw(indent.to_string())];
        let (mut body, signature) = match body.split_once("  |  ") {
            Some((body, signature)) => (body, Some(signature)),
            None => (body, None),
        };
        // "Target: ..." or "  spec: ...", but not "src/a.rs:12".
        if let Some((label, rest)) = body.split_once(": ")
            && label.len() <= 12
            && label.chars().all(|c| c.is_ascii_alphabetic())
        {
            spans.push(Span::styled(format!("{label}: "), ui::accent()));
            body = rest;
        } else if let Some(end) = body.find(']').filter(|_| body.starts_with('[')) {
            let kind = body[1..end].to_string();
            spans.push(Span::styled(format!("[{kind}]"), Style::default().magenta()));
            body = &body[end + 1..];
        }
        match body.rfind(" (").filter(|_| body.ends_with(')')) {
            Some(at) => {
                spans.push(Span::styled(body[..at].to_string(), ui::bold()));
                spans.push(Span::styled(body[at..].to_string(), ui::dim()));
            }
            None => spans.push(Span::raw(body.to_string())),
        }
        if let Some(signature) = signature {
            spans.push(Span::styled(format!("  {signature}"), ui::dim()));
        }
        lines.push(Line::from(spans));
    }
    lines
}

pub fn config(look: Look, root: &str, cfg: &WorkflowConfig, max: usize) -> Lines {
    let mut lines = vec![title("How your AI tools work together")];
    lines.extend(note(root, max));
    lines.push(Line::default());
    let or = |text: String, empty: &str| if text.is_empty() { empty.to_string() } else { text };
    let review = match cfg.review_mode.as_str() {
        "auto_watch" => "As soon as a task is finished".to_string(),
        "human_triggered" => "When I ask".to_string(),
        other => other.to_string(),
    };
    let merging = match cfg.merge_policy.as_str() {
        "mastermind_approve" => "The mastermind, without asking you".to_string(),
        "tui_gate" => "Only me".to_string(),
        other => other.to_string(),
    };
    let security = match cfg.security_policy.as_str() {
        "block" => "Stop leaked keys and serious problems".to_string(),
        "warn" => "Only warn".to_string(),
        other => other.to_string(),
    };
    for (label, text) in [
        ("AI tools", or(cfg.preferred_llms.join(", "), "Any")),
        ("Workers", cfg.max_parallel_workers.to_string()),
        ("Review", review),
        ("Merging", merging),
        ("Security", security),
        ("Test command", or(cfg.test_command.clone(), "none")),
        ("Project rules", or(cfg.project_notes.clone(), "none")),
    ] {
        let mark = Span::styled(look.pick("›", ">"), ui::accent());
        lines.extend(fact_lines(mark, label, &text, ui::plain(), max));
    }
    lines.push(Line::default());
    lines.extend(note("Change them with `gary config --edit`.", max));
    lines
}

/// Short tool name that fits the name column.
fn tool_name(id: &str) -> String {
    match id.parse::<CliTarget>() {
        Ok(CliTarget::Antigravity) => "Antigravity".to_string(),
        Ok(CliTarget::Codex) => "Codex".to_string(),
        Ok(target) => target.display_name().to_string(),
        Err(_) => id.to_string(),
    }
}

/// One finding: what it is, where, and how to fix it.
fn finding(look: Look, f: &Finding, max: usize) -> Lines {
    let (mark, style) = match (f.ignored_reason.is_some(), f.severity) {
        (true, _) => (look.pick("·", "-"), ui::dim()),
        (_, Severity::MustFix) => (look.pick("✗", "x"), ui::bad()),
        (_, Severity::ShouldFix) => ("!", ui::warn()),
    };
    let first = vec!["  ".into(), Span::styled(mark, style.bold()), " ".into()];
    let indent = || vec![Span::raw("    ")];
    let mut lines = wrapped(first, indent(), &clean(&f.title), ui::bold(), max);
    let mut detail = |text: &str, style| lines.extend(wrapped(indent(), indent(), &clean(text), style, max));
    detail(&f.place(), ui::accent());
    if !f.snippet.is_empty() {
        detail(&f.snippet, ui::plain());
    }
    match &f.ignored_reason {
        Some(reason) => detail(&format!("Ignored: {reason}"), ui::dim()),
        None => {
            detail(&f.why, ui::dim());
            if !f.fix.is_empty() {
                detail(&format!("Fix: {}", f.fix), ui::plain());
            }
        }
    }
    let task = f.task_id.as_ref().map(|t| format!(", from task {t}")).unwrap_or_default();
    detail(&format!("ID {}{task}", f.finding_id), ui::dim());
    lines.push(Line::default());
    lines
}

fn findings(look: Look, all: &[Finding], max: usize) -> Lines {
    let mut lines = Vec::new();
    type Group = (&'static str, fn(&Finding) -> bool);
    let groups: [Group; 4] = [
        ("Must fix", |f| f.is_blocking()),
        ("Should fix", |f| f.severity == Severity::ShouldFix && f.ignored_reason.is_none() && !f.from_before),
        ("There before Gary's first check", |f| {
            f.severity == Severity::ShouldFix && f.ignored_reason.is_none() && f.from_before
        }),
        ("Ignored", |f| f.ignored_reason.is_some()),
    ];
    for (name, belongs) in groups {
        let some: Vec<&Finding> = all.iter().filter(|f| belongs(f)).collect();
        if some.is_empty() {
            continue;
        }
        lines.extend([title(&format!("{name} ({})", some.len())), Line::default()]);
        some.iter().for_each(|f| lines.extend(finding(look, f, max)));
    }
    lines
}

pub fn task_security(look: Look, id: &str, all: &[Finding], max: usize) -> Lines {
    if all.is_empty() {
        let text = format!("The security check found nothing in what {id} committed.");
        return note(&text, max);
    }
    let mut lines = findings(look, all, max);
    lines.pop();
    lines
}

pub fn security(look: Look, seen: &SecurityOverview, max: usize) -> Lines {
    let mut lines = findings(look, &seen.findings, max);
    if seen.open() == 0 {
        let text = "No open problems in what Gary can check.";
        lines.splice(0..0, [Line::from(vec!["  ".into(), Span::styled(text, ui::good().bold())]), Line::default()]);
    }
    lines.extend([title("What was checked"), Line::default()]);
    for c in &seen.checks {
        let (mark, style) = match c.state.as_str() {
            "ok" => (ui::done_mark(look), ui::dim()),
            "partial" => (Span::styled("!", ui::warn().bold()), ui::plain()),
            _ => (Span::styled(look.pick("○", "o"), ui::dim()), ui::dim()),
        };
        let first = vec!["  ".into(), mark, " ".into(), Span::styled(format!("{:<25}", c.title), ui::bold())];
        lines.extend(wrapped(first, vec![" ".repeat(29).into()], &clean(&c.detail), style, max));
    }
    if !seen.needs.is_empty() {
        lines.extend([Line::default(), title("What this app must protect"), Line::default()]);
        for need in &seen.needs {
            let first = vec!["  ".into(), Span::styled(look.pick("›", ">"), ui::accent()), " ".into()];
            lines.extend(wrapped(first, vec!["    ".into()], &clean(need), ui::plain(), max));
        }
    }
    if seen.fixed_count > 0 {
        lines.push(Line::default());
        lines.extend(note(&format!("{} fixed so far.", seen.fixed_count), max));
    }
    if seen.open() > 0 {
        lines.push(Line::default());
        lines.extend(note("False alarm? `gary security ignore <ID> --reason \"...\"`", max));
    }
    lines
}

pub fn doctor(look: Look, report: &DoctorReport, max: usize) -> Lines {
    let mut lines = vec![title("Health check"), Line::default()];
    let mut provider = false;
    for c in &report.checks {
        let tool = c.name.strip_prefix("provider:");
        if tool.is_some() && !provider {
            provider = true;
            lines.push(Line::default());
        }
        let label = match c.name.as_str() {
            "git" => "Git".to_string(),
            "store" => "Gary's data".to_string(),
            "sqlite_wal" => "Database mode".to_string(),
            "sqlite_quick_check" => "Database check".to_string(),
            "liveness_sweep" => "Sessions".to_string(),
            "worktrees" => "Worktrees".to_string(),
            "pre_commit_hook" => "Commit check".to_string(),
            other => tool.map_or(other.to_string(), tool_name),
        };
        let (mark, style) = match c.status {
            CheckStatus::Pass => (ui::done_mark(look), ui::dim()),
            CheckStatus::Warn => (Span::styled("!", ui::warn().bold()), ui::warn()),
            CheckStatus::Fail => (Span::styled(look.pick("✗", "x"), ui::bad().bold()), ui::bad()),
        };
        let mut parts = c.detail.split("; ");
        let first = parts.next().unwrap_or_default();
        lines.extend(fact_lines(mark, &label, &ui::tilde(first), style, max));
        for part in parts {
            lines.extend(fact_lines(" ".into(), "", &ui::tilde(part), style, max));
        }
    }

    let count = |status| report.checks.iter().filter(|c| c.status == status).count();
    let (failed, warned) = (count(CheckStatus::Fail), count(CheckStatus::Warn));
    lines.push(Line::default());
    let (text, style) = match (failed, warned) {
        (0, 0) => ("Everything looks good.".to_string(), ui::good().bold()),
        (0, 1) => ("Working, with 1 thing to look at.".to_string(), ui::warn().bold()),
        (0, n) => (format!("Working, with {n} things to look at."), ui::warn().bold()),
        (1, _) => ("1 problem needs fixing.".to_string(), ui::bad().bold()),
        (n, _) => (format!("{n} problems need fixing."), ui::bad().bold()),
    };
    lines.push(Line::from(vec!["  ".into(), Span::styled(text, style)]));
    let tool_trouble =
        |c: &&_| matches!(c, crate::provision::doctor::DoctorCheck { name, status, .. }
            if name.starts_with("provider:") && *status != CheckStatus::Pass);
    if report.checks.iter().any(|c| tool_trouble(&c)) {
        lines.extend(note("`gary setup` reconnects your AI tools and updates their skills.", max));
    }
    lines
}

pub fn setup(look: Look, report: &SetupReport, removing: bool, max: usize) -> Lines {
    let heading = match (report.dry_run, removing) {
        (true, _) => "Preview, nothing was changed",
        (false, true) => "Disconnecting your AI tools",
        (false, false) => "Connecting your AI tools",
    };
    let mut lines = vec![title(heading), Line::default()];
    let mut rest = report.actions.as_slice();
    let mut connected = false;
    while let Some(first) = rest.first() {
        let count = rest.iter().take_while(|a| a.target == first.target).count();
        let (group, others) = rest.split_at(count);
        rest = others;
        // Each different status once, with how often it occurs.
        let mut statuses: Vec<(&str, usize)> = Vec::new();
        for action in group {
            match statuses.iter_mut().find(|(s, _)| *s == action.status) {
                Some((_, n)) => *n += 1,
                None => statuses.push((&action.status, 1)),
            }
        }
        let text: Vec<String> = statuses
            .into_iter()
            .map(|(status, n)| match (status, n) {
                ("unchanged", _) => "already connected".to_string(),
                ("skill unchanged", 1) => "1 skill up to date".to_string(),
                ("skill unchanged", n) => format!("{n} skills up to date"),
                ("skipped (CLI not detected)", _) => "not found on this computer".to_string(),
                (status, 1) => status.to_string(),
                (status, n) => format!("{status}s ({n})"),
            })
            .collect();
        let skipped = first.status.starts_with("skipped");
        connected |= !skipped;
        let (mark, style) = if skipped {
            (Span::styled(look.pick("·", "-"), ui::dim()), ui::dim())
        } else {
            (ui::done_mark(look), ui::plain())
        };
        lines.extend(fact_lines(mark, &tool_name(&first.target), &text.join(", "), style, max));
        if !skipped {
            lines.extend(fact_lines(" ".into(), "", &ui::path(&first.path), ui::dim(), max));
        }
    }
    if report.hook_installed.is_some() {
        lines.extend(fact_lines(
            ui::done_mark(look),
            "Commit check",
            "on, protects locked files",
            ui::plain(),
            max,
        ));
    }
    lines.push(Line::default());
    if !connected {
        lines.extend(note(
            "None of the AI tools Gary knows were found. To set one up anyway, name it, for \
             example `gary setup --only claude`.",
            max,
        ));
    } else if !report.dry_run {
        lines.extend(note("Restart your AI tools so they notice the change.", max));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provision::doctor::DoctorCheck;
    use crate::provision::SetupAction;

    const LOOK: Look = Look { color: true, ascii: false, motion: true };

    fn text(lines: &Lines) -> String {
        lines.iter().map(|l| l.to_string() + "\n").collect()
    }

    fn check(name: &str, status: CheckStatus, detail: &str) -> DoctorCheck {
        DoctorCheck { name: name.into(), status, detail: detail.into() }
    }

    #[test]
    fn painting_keeps_the_words() {
        let plain = "Target: run (1 match(es), fan_in=2)\n  [fn] run (src/a.rs:1-2)  |  fn run()\n\
                     \nCallers (hop 1):\n  main (src/main.rs:3)\n  src/a.rs: [x] (y) z\n  [open\n";
        let shown = text(&painted(plain));
        assert_eq!(shown.replace("  fn run()", "  |  fn run()"), plain);
        assert!(!text(&painted("a\x1b[2Jb")).contains('\x1b'));
    }

    #[test]
    fn setup_groups_what_happened_per_tool() {
        let action = |target: &str, status: &str| SetupAction {
            target: target.into(),
            path: "/x/config".into(),
            status: status.into(),
        };
        let report = SetupReport {
            dry_run: false,
            actions: vec![
                action("claude", "updated MCP config"),
                action("claude", "installed skill"),
                action("claude", "installed skill"),
                action("claude", "skill unchanged"),
                action("codex", "skipped (CLI not detected)"),
            ],
            hook_installed: None,
        };
        let shown = text(&setup(LOOK, &report, false, 120));
        assert!(shown.contains("updated MCP config, installed skills (2), 1 skill up to date"));
        assert!(shown.contains("· Codex           not found on this computer"), "{shown}");
        assert!(shown.contains("Restart your AI tools"), "{shown}");
    }

    #[test]
    fn doctor_sums_up_and_says_what_helps() {
        let good = vec![check("git", CheckStatus::Pass, "git version 2")];
        let report = DoctorReport { healthy: true, checks: good.clone() };
        assert!(text(&doctor(LOOK, &report, 79)).contains("Everything looks good."));

        let mut checks = good;
        checks.push(check("provider:codex", CheckStatus::Warn, "old skill; other thing"));
        let shown = text(&doctor(LOOK, &DoctorReport { healthy: true, checks }, 79));
        assert!(shown.contains("Working, with 1 thing to look at."), "{shown}");
        assert!(shown.contains("`gary setup`"), "{shown}");
        assert!(shown.contains("\n                    other thing\n"), "{shown}");
    }

    #[test]
    fn progress_fills_exactly_its_cells() {
        for (done, total, filled) in [(0, 0, 0), (0, 5, 0), (5, 5, 10), (1, 3, 3), (9, 5, 10)] {
            let spans = progress(LOOK, done, total, 10);
            assert_eq!(spans[0].content.chars().count(), filled, "{done}/{total}");
            assert_eq!(Line::from(spans).width(), 10);
        }
    }

    #[test]
    fn long_titles_wrap_instead_of_being_cut() {
        let title = "a title with quite a few words in it that does not fit on one line at all";
        for max in [40, 60, 79] {
            let lines = task_line(LOOK, "T001", "in_progress", title, max);
            assert!(lines.iter().all(|l| l.width() <= max));
            let words: Vec<String> =
                text(&lines).split_whitespace().skip(4).map(str::to_string).collect();
            assert_eq!(words.join(" "), title);
        }
    }
}
