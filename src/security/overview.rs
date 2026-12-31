//! What the Security view, `gary security` and `gary tui` show.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

use super::{Finding, guidance, store as db, tools};
use crate::core::config;
use crate::store::Store;
use crate::util::now_ms;

const DAY_MS: i64 = 86_400_000;
/// After this many days without an update, the list of known flaws counts as old.
const OLD_LIST_DAYS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityOverview {
    /// "block" or "warn".
    pub policy: String,
    /// `None` until the first check.
    pub scanned_at: Option<i64>,
    pub files: usize,
    /// Open problems, the ignored ones included.
    pub findings: Vec<Finding>,
    pub fixed_count: usize,
    /// What the blueprint says the app must protect.
    pub needs: Vec<String>,
    pub checks: Vec<CheckRow>,
    /// OSV-Scanner is installed, so the list of known flaws can be updated.
    pub can_update_list: bool,
}

/// One line of "What was checked".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckRow {
    pub id: String,
    pub title: String,
    /// "ok", "partial" or "none".
    pub state: String,
    pub detail: String,
}

impl SecurityOverview {
    pub fn blocking(&self) -> usize {
        self.findings.iter().filter(|f| f.is_blocking()).count()
    }

    pub fn open(&self) -> usize {
        self.findings.iter().filter(|f| f.ignored_reason.is_none()).count()
    }

    pub fn ignored(&self) -> usize {
        self.findings.len() - self.open()
    }
}

/// Check the whole project now and save the result.
pub fn run_check(store: &mut Store) -> anyhow::Result<()> {
    let root = store.paths.root.clone();
    let mut check = super::check_project(&root)?;
    let (found, runs) = tools::run_all(&root);
    let known: std::collections::HashSet<(String, Option<i64>)> = check
        .findings
        .iter()
        .filter(|f| f.rule_id.starts_with("secret"))
        .map(|f| (f.file_path.clone(), f.line))
        .collect();
    check.findings.extend(
        found
            .into_iter()
            // The same key found by both is one problem.
            .filter(|f| f.source != super::BETTERLEAKS || !known.contains(&(f.file_path.clone(), f.line))),
    );
    db::save_project_check(store, &check, Some(runs))
}

/// Only the built-in check, which takes seconds at most. Used after a merge.
pub fn run_quick_check(store: &mut Store) -> anyhow::Result<()> {
    let check = super::check_project(&store.paths.root)?;
    db::save_project_check(store, &check, None)
}

/// Read what is known. An older database, without the tables for it, counts as never checked.
pub fn load(conn: &Connection, root: &Path) -> SecurityOverview {
    let scan = db::last_scan(conn).ok().flatten();
    SecurityOverview {
        policy: config::load_workflow_config(conn).security_policy,
        scanned_at: scan.as_ref().map(|s| s.scanned_at),
        files: scan.as_ref().map_or(0, |s| s.files),
        findings: db::project_findings(conn).unwrap_or_default(),
        fixed_count: db::fixed_count(conn).unwrap_or(0),
        needs: guidance::needs(root),
        checks: checks(scan.as_ref(), db::reviewed_tasks(conn).unwrap_or((0, 0))),
        can_update_list: tools::has_osv(),
    }
}

fn row(id: &str, title: &str, state: &str, detail: String) -> CheckRow {
    CheckRow { id: id.into(), title: title.into(), state: state.into(), detail }
}

fn checks(scan: Option<&db::ScanRecord>, (reviewed, merged): (usize, usize)) -> Vec<CheckRow> {
    let mut rows = Vec::new();
    match scan {
        None => {
            for (id, title) in
                [("secrets", "Passwords and keys"), ("code", "Dangerous code"), ("settings", "Risky settings")]
            {
                rows.push(row(id, title, "none", "Not checked yet".into()));
            }
        }
        Some(s) => {
            let files = if s.files == 1 { "1 file".to_string() } else { format!("{} files", s.files) };
            let extra = match &s.tools.betterleaks {
                Some(run) if run.error.is_none() => ", also with Betterleaks".to_string(),
                Some(run) => format!(". Betterleaks failed: {}", run.error.as_deref().unwrap_or_default()),
                None => String::new(),
            };
            rows.push(row("secrets", "Passwords and keys", "ok", format!("{files}{extra}")));

            let read = s.languages.iter().map(|l| language_name(l)).collect::<Vec<_>>().join(", ");
            let (state, detail) = match (read.is_empty(), s.unread.is_empty()) {
                (false, true) => ("ok", format!("Common mistakes in {read}")),
                (false, false) => {
                    ("partial", format!("Common mistakes in {read}. Not checked: {}", s.unread.join(", ")))
                }
                (true, false) => ("none", format!("Gary can't check {} yet", s.unread.join(", "))),
                (true, true) => ("none", "No program code found".into()),
            };
            rows.push(row("code", "Dangerous code", state, detail));
            rows.push(row("settings", "Risky settings", "ok", "Open databases, sharing with every website, debug mode".into()));
        }
    }
    rows.push(packages(scan));
    rows.push(match (reviewed, merged) {
        (_, 0) => row("review", "Review by AI", "none", "Starts when tasks are reviewed".into()),
        (0, _) => row("review", "Review by AI", "none", format!("None of {merged} merged tasks")),
        (r, m) if r >= m => row("review", "Review by AI", "ok", format!("All {m} merged tasks")),
        (r, m) => row("review", "Review by AI", "partial", format!("{r} of {m} merged tasks")),
    });
    rows.push(row(
        "running",
        "The running app",
        "none",
        "Not checked by Gary. Have an expert test it before you store sensitive data or take payments".into(),
    ));
    rows
}

fn packages(scan: Option<&db::ScanRecord>) -> CheckRow {
    let title = "Known flaws in packages";
    if !tools::has_osv() {
        return row("packages", title, "none", "Install OSV-Scanner to check this offline".into());
    }
    let Some(saved) = tools::list_saved_at() else {
        return row("packages", title, "none", "Download the list of known flaws first".into());
    };
    let days = (now_ms() - saved).max(0) / DAY_MS;
    let age = match days {
        0 => "list from today".to_string(),
        1 => "list from yesterday".to_string(),
        n => format!("list is {n} days old"),
    };
    match scan.and_then(|s| s.tools.osv.as_ref()) {
        None => row("packages", title, "none", format!("Not checked yet, {age}")),
        Some(run) => match &run.error {
            Some(e) => row("packages", title, "none", format!("OSV-Scanner failed: {e}")),
            None if days > OLD_LIST_DAYS => row("packages", title, "partial", format!("With OSV-Scanner, but the {age}")),
            None => row("packages", title, "ok", format!("With OSV-Scanner, {age}")),
        },
    }
}

fn language_name(id: &str) -> &str {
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
}
