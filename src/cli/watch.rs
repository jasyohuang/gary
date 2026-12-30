use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::bail;
use clap::Args;
use serde::Serialize;

use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::core::brief;
use crate::core::liveness;
use crate::store::Store;

const WATCH_EVENTS: [&str; 4] = ["review", "failed", "orphaned", "done"];

#[derive(Debug, Args)]
pub struct WatchArgs {
    /// Comma-separated task events to wait for (review,failed,orphaned,done)
    #[arg(long, value_delimiter = ',', default_value = "review,failed,orphaned")]
    pub events: Vec<String>,

    /// Optional timeout in seconds (exits with code 2 on timeout)
    #[arg(long, value_name = "SECS")]
    pub timeout: Option<u64>,

    /// Polling interval in milliseconds (default: 500)
    #[arg(long, default_value = "500", value_name = "MS")]
    pub interval_ms: u64,

    /// Output structured JSON payload for Mastermind consumption
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WatchEvent {
    pub kind: String,
    pub task_id: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct WatchReport {
    pub events: Vec<WatchEvent>,
    pub review_queue: Vec<brief::TaskRecord>,
    pub orphaned: Vec<brief::TaskRecord>,
    pub recent_failures: Vec<brief::AttemptRecord>,
}

pub fn run(repo: &Path, args: WatchArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(Some(code)) => code,
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: WatchArgs) -> anyhow::Result<Option<ExitCode>> {
    let watched: BTreeSet<String> = args
        .events
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(unknown) = watched.iter().find(|e| !WATCH_EVENTS.contains(&e.as_str())) {
        bail!(
            "unknown event '{unknown}' (choose from {})",
            WATCH_EVENTS.join(", ")
        );
    }
    if watched.is_empty() {
        bail!("no events to watch (choose from {})", WATCH_EVENTS.join(", "));
    }

    let mut store = Store::open(repo)?;
    let mut prev_statuses: HashMap<String, String> = brief::list_tasks(&store.conn)?
        .into_iter()
        .map(|t| (t.task_id, t.status))
        .collect();

    let mut last_attempt_id: i64 = store
        .conn
        .query_row("SELECT COALESCE(MAX(attempt_id), 0) FROM attempts", [], |r| {
            r.get(0)
        })
        .unwrap_or(0);

    let interval = Duration::from_millis(args.interval_ms.max(100));
    let start = Instant::now();
    let mut last_sweep = Instant::now();

    let look = (!args.json && ui::output_is_rich()).then(Look::from_env);
    let mut working = look.map(|look| {
        let events: Vec<&str> = watched.iter().map(String::as_str).collect();
        let text = format!("{} (Ctrl-C to stop)", events.join(", "));
        ui::Working::start(look, "Waiting for", move || text.clone())
    });

    loop {
        if last_sweep.elapsed() >= Duration::from_secs(2) {
            let _ = liveness::sweep(&mut store);
            last_sweep = Instant::now();
        }

        let conn = Store::open_secondary_conn(&store.paths)?;
        let tasks = brief::list_tasks(&conn)?;
        let mut triggered = Vec::new();

        for t in &tasks {
            let old = prev_statuses.get(&t.task_id).map(String::as_str);
            if old != Some(t.status.as_str()) {
                if t.status == "review" && watched.contains("review") {
                    triggered.push(WatchEvent {
                        kind: "review".into(),
                        task_id: t.task_id.clone(),
                        title: t.title.clone(),
                        detail: "submitted for review".into(),
                    });
                } else if t.status == "orphaned" && watched.contains("orphaned") {
                    triggered.push(WatchEvent {
                        kind: "orphaned".into(),
                        task_id: t.task_id.clone(),
                        title: t.title.clone(),
                        detail: "worker session disconnected; task orphaned".into(),
                    });
                } else if t.status == "done" && watched.contains("done") {
                    triggered.push(WatchEvent {
                        kind: "done".into(),
                        task_id: t.task_id.clone(),
                        title: t.title.clone(),
                        detail: "merged and marked done".into(),
                    });
                }
            }
            prev_statuses.insert(t.task_id.clone(), t.status.clone());
        }

        let mut recent_failures = Vec::new();
        if watched.contains("failed") {
            let mut stmt = conn.prepare(
                "SELECT attempt_id, task_id, session_id, model, outcome,
                        summary, error_log, rejected_approach, diff_summary, created_at
                 FROM attempts
                 WHERE attempt_id > ?1 AND outcome IN ('failed', 'abandoned', 'rejected')
                 ORDER BY attempt_id ASC",
            )?;
            let rows = stmt.query_map([last_attempt_id], |r| {
                Ok(brief::AttemptRecord {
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
            for r in rows {
                let att = r?;
                last_attempt_id = last_attempt_id.max(att.attempt_id);
                let title = tasks
                    .iter()
                    .find(|t| t.task_id == att.task_id)
                    .map(|t| t.title.clone())
                    .unwrap_or_default();
                triggered.push(WatchEvent {
                    kind: "failed".into(),
                    task_id: att.task_id.clone(),
                    title,
                    detail: format!("{}: {}", att.outcome, att.summary),
                });
                recent_failures.push(att);
            }
        }

        if !triggered.is_empty() {
            let review_queue: Vec<_> = tasks
                .iter()
                .filter(|t| t.status == "review")
                .cloned()
                .collect();
            let orphaned: Vec<_> = tasks
                .iter()
                .filter(|t| t.status == "orphaned")
                .cloned()
                .collect();

            if args.json {
                let report = WatchReport {
                    events: triggered,
                    review_queue,
                    orphaned,
                    recent_failures,
                };
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if let Some(look) = look {
                working.take();
                let max = ui::columns();
                for ev in &triggered {
                    ui::show(look, &views::event(look, &ev.kind, &ev.task_id, &ev.title, &ev.detail, max));
                }
            } else {
                for ev in &triggered {
                    println!(
                        "[{}] {} ({}) - {}",
                        ev.kind.to_uppercase(),
                        ev.task_id,
                        ev.title,
                        ev.detail
                    );
                }
            }
            return Ok(Some(ExitCode::SUCCESS));
        }

        if let Some(secs) = args.timeout
            && start.elapsed() >= Duration::from_secs(secs)
        {
            working.take();
            if args.json {
                let report = WatchReport {
                    events: Vec::new(),
                    review_queue: Vec::new(),
                    orphaned: Vec::new(),
                    recent_failures: Vec::new(),
                };
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                eprintln!("gary watch timed out after {secs}s with no matching events");
            }
            return Ok(Some(ExitCode::from(2)));
        }

        std::thread::sleep(interval);
    }
}
