//! Findings, ignored findings and reviews in the project database.
//!
//! Findings of a task are kept apart from those of the project, because a task is checked
//! before its code is part of the project.

use anyhow::{Context, bail};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{AI_REVIEW, Finding, ProjectCheck, finding_id, tools};
use super::rules::Severity;
use crate::store::Store;
use crate::util::now_ms;

/// The scope of findings in the project itself. Every other scope is a task ID.
const PROJECT: &str = "";

const COLUMNS: &str = "f.finding_id, f.rule_id, f.source, f.severity, f.title, f.why, f.fix, f.owasp, \
     f.file_path, f.line, f.snippet, f.task_id, f.from_before, i.reason, f.first_seen";

fn read(r: &Row) -> rusqlite::Result<Finding> {
    Ok(Finding {
        finding_id: r.get(0)?,
        rule_id: r.get(1)?,
        source: r.get(2)?,
        severity: Severity::parse(&r.get::<_, String>(3)?),
        title: r.get(4)?,
        why: r.get(5)?,
        fix: r.get(6)?,
        owasp: r.get(7)?,
        file_path: r.get(8)?,
        line: r.get(9)?,
        snippet: r.get(10)?,
        task_id: r.get(11)?,
        from_before: r.get(12)?,
        ignored_reason: r.get(13)?,
        first_seen: r.get(14)?,
    })
}

fn list(conn: &Connection, scope: &str) -> anyhow::Result<Vec<Finding>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM security_findings f
         LEFT JOIN security_ignores i ON i.finding_id = f.finding_id
         WHERE f.scope = ?1 AND f.fixed_at IS NULL
         ORDER BY f.severity ASC, f.from_before ASC, f.file_path, f.line, f.finding_id"
    ))?;
    let rows = stmt.query_map([scope], read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn project_findings(conn: &Connection) -> anyhow::Result<Vec<Finding>> {
    list(conn, PROJECT)
}

pub fn task_findings(conn: &Connection, task_id: &str) -> anyhow::Result<Vec<Finding>> {
    list(conn, task_id)
}

pub fn fixed_count(conn: &Connection) -> anyhow::Result<usize> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM security_findings WHERE scope = ?1 AND fixed_at IS NOT NULL",
        [PROJECT],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanRecord {
    pub scanned_at: i64,
    pub files: usize,
    pub languages: Vec<String>,
    #[serde(default)]
    pub unread: Vec<String>,
    pub tools: tools::ToolRuns,
}

pub fn last_scan(conn: &Connection) -> anyhow::Result<Option<ScanRecord>> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'security_scan'", [], |r| r.get(0))
        .optional()?;
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

fn insert(tx: &Transaction, scope: &str, f: &Finding, now: i64) -> anyhow::Result<()> {
    tx.execute(
        "INSERT INTO security_findings
           (scope, finding_id, rule_id, source, severity, title, why, fix, owasp, file_path, line,
            snippet, task_id, from_before, first_seen, fixed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, NULL)
         ON CONFLICT(scope, finding_id) DO UPDATE SET
           severity = excluded.severity, title = excluded.title, why = excluded.why,
           fix = excluded.fix, line = excluded.line, snippet = excluded.snippet,
           task_id = COALESCE(security_findings.task_id, excluded.task_id), fixed_at = NULL",
        params![
            scope, f.finding_id, f.rule_id, f.source, f.severity.as_str(), f.title, f.why, f.fix,
            f.owasp, f.file_path, f.line, f.snippet, f.task_id, f.from_before, now
        ],
    )?;
    Ok(())
}

/// Replace what the built-in check found in `task_id`. AI findings stay.
pub fn save_task_check(store: &mut Store, task_id: &str, findings: &[Finding]) -> anyhow::Result<()> {
    let now = now_ms();
    store.tx(|tx| {
        tx.execute("DELETE FROM security_findings WHERE scope = ?1 AND source != ?2", [task_id, AI_REVIEW])?;
        findings.iter().try_for_each(|f| insert(tx, task_id, f, now))
    })
}

/// Save a check of the whole project. Findings that are gone count as fixed, but only those of
/// scanners that ran. `runs` is `None` if the other scanners were not asked.
pub fn save_project_check(
    store: &mut Store,
    check: &ProjectCheck,
    runs: Option<tools::ToolRuns>,
) -> anyhow::Result<()> {
    let last = last_scan(&store.conn)?;
    let first = last.is_none();
    let now = now_ms();
    let mut ran = vec![super::BUILT_IN];
    if let Some(runs) = &runs {
        ran.extend(runs.osv.as_ref().filter(|r| r.error.is_none()).map(|_| super::OSV));
        ran.extend(runs.betterleaks.as_ref().filter(|r| r.error.is_none()).map(|_| super::BETTERLEAKS));
    }
    let record = ScanRecord {
        scanned_at: now,
        files: check.files,
        languages: check.languages.clone(),
        unread: check.unread.clone(),
        tools: runs.or(last.map(|l| l.tools)).unwrap_or_default(),
    };
    store.tx(|tx| {
        for source in ran {
            tx.execute(
                "UPDATE security_findings SET fixed_at = ?1
                 WHERE scope = ?2 AND source = ?3 AND fixed_at IS NULL",
                params![now, PROJECT, source],
            )?;
        }
        for f in &check.findings {
            let mut f = f.clone();
            f.task_id = tx
                .query_row(
                    "SELECT scope FROM security_findings WHERE scope != ?1 AND finding_id = ?2 LIMIT 1",
                    [PROJECT, &f.finding_id],
                    |r| r.get(0),
                )
                .optional()?;
            f.from_before = first && f.task_id.is_none();
            insert(tx, PROJECT, &f, now)?;
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('security_scan', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [serde_json::to_string(&record)?],
        )?;
        Ok(())
    })
}

/// What the mastermind's review of a task found.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AiFinding {
    pub title: String,
    pub severity: String,
    pub file_path: String,
    pub line: Option<i64>,
    pub detail: String,
}

const MAX_AI_FINDINGS: usize = 30;

pub fn save_ai_review(
    store: &mut Store,
    task_id: &str,
    model: Option<&str>,
    summary: &str,
    findings: &[AiFinding],
) -> anyhow::Result<Vec<Finding>> {
    if findings.len() > MAX_AI_FINDINGS {
        bail!("{} findings are too many to read; send the {MAX_AI_FINDINGS} most serious", findings.len());
    }
    let mut out = Vec::new();
    for f in findings {
        let severity = match f.severity.trim() {
            "must_fix" => Severity::MustFix,
            "should_fix" => Severity::ShouldFix,
            other => bail!("invalid severity '{other}': expected 'must_fix' or 'should_fix'"),
        };
        if f.title.trim().is_empty() {
            bail!("every finding needs a title");
        }
        let title = super::scan::shown(&f.title);
        out.push(Finding {
            finding_id: finding_id(&[AI_REVIEW, task_id, &f.file_path, &title]),
            rule_id: "ai-review".to_string(),
            source: AI_REVIEW.to_string(),
            severity,
            title,
            why: super::scan::shown(&f.detail.replace('\n', " ")),
            fix: String::new(),
            owasp: String::new(),
            file_path: f.file_path.trim().replace('\\', "/"),
            line: f.line,
            snippet: String::new(),
            task_id: Some(task_id.to_string()),
            from_before: false,
            ignored_reason: None,
            first_seen: 0,
        });
    }
    let now = now_ms();
    store.tx(|tx| {
        clear_ai_review_tx(tx, task_id)?;
        tx.execute(
            "INSERT INTO security_reviews (task_id, model, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![task_id, model, super::scan::shown(summary), now],
        )?;
        out.iter().try_for_each(|f| insert(tx, task_id, f, now))
    })?;
    task_findings(&store.conn, task_id)
}

/// Forget the review of an earlier version of the task.
pub fn clear_ai_review_tx(tx: &Transaction, task_id: &str) -> anyhow::Result<()> {
    tx.execute("DELETE FROM security_findings WHERE scope = ?1 AND source = ?2", [task_id, AI_REVIEW])?;
    tx.execute("DELETE FROM security_reviews WHERE task_id = ?1", [task_id])?;
    Ok(())
}

/// `(reviewed, merged)`: how many merged tasks an AI looked at for security problems.
pub fn reviewed_tasks(conn: &Connection) -> anyhow::Result<(usize, usize)> {
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    Ok((
        count("SELECT COUNT(*) FROM security_reviews r JOIN tasks t USING (task_id) WHERE t.status = 'done'")? as usize,
        count("SELECT COUNT(*) FROM tasks WHERE status = 'done'")? as usize,
    ))
}

pub fn is_reviewed(conn: &Connection, task_id: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM security_reviews WHERE task_id = ?1)", [task_id], |r| r.get(0))?)
}

/// After a merge: AI findings now belong to the project, and an override is remembered.
pub fn after_merge_tx(tx: &Transaction, task_id: &str, override_reason: Option<&str>) -> anyhow::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO security_findings
           (scope, finding_id, rule_id, source, severity, title, why, fix, owasp, file_path, line,
            snippet, task_id, from_before, first_seen, fixed_at)
         SELECT ?1, finding_id, rule_id, source, severity, title, why, fix, owasp, file_path, line,
            snippet, task_id, from_before, first_seen, NULL
         FROM security_findings WHERE scope = ?2 AND source = ?3",
        [PROJECT, task_id, AI_REVIEW],
    )?;
    if let Some(reason) = override_reason {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [&format!("security_override:{task_id}"), reason],
        )?;
    }
    Ok(())
}

/// Find an open finding by its ID or the start of it.
pub fn find(conn: &Connection, id: &str) -> anyhow::Result<Finding> {
    let id = id.trim();
    if id.len() < 4 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("'{id}' is not a finding ID. `gary security` lists them");
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM security_findings f
         LEFT JOIN security_ignores i ON i.finding_id = f.finding_id
         WHERE f.fixed_at IS NULL AND f.finding_id LIKE ?1 || '%' GROUP BY f.finding_id"
    ))?;
    let mut all: Vec<Finding> = stmt.query_map([id.to_ascii_lowercase()], read)?.collect::<Result<_, _>>()?;
    match all.len() {
        0 => bail!("there is no open finding '{id}'. `gary security` lists them"),
        1 => Ok(all.remove(0)),
        n => bail!("'{id}' fits {n} findings; use more of the ID"),
    }
}

/// Only for a person: agents must never reach this.
pub fn ignore_by_person(store: &mut Store, id: &str, reason: &str) -> anyhow::Result<Finding> {
    let reason = reason.trim();
    if reason.is_empty() {
        bail!("say why this can be ignored");
    }
    let finding = find(&store.conn, id)?;
    store
        .conn
        .execute(
            "INSERT INTO security_ignores (finding_id, reason, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(finding_id) DO UPDATE SET reason = excluded.reason, created_at = excluded.created_at",
            params![finding.finding_id, reason, now_ms()],
        )
        .context("the finding could not be ignored")?;
    Ok(finding)
}

pub fn stop_ignoring(store: &mut Store, id: &str) -> anyhow::Result<Finding> {
    let finding = find(&store.conn, id)?;
    store.conn.execute("DELETE FROM security_ignores WHERE finding_id = ?1", [&finding.finding_id])?;
    Ok(finding)
}

/// Fill in which findings a person ignored.
pub fn mark_ignored(conn: &Connection, findings: &mut [Finding]) -> anyhow::Result<()> {
    for f in findings {
        f.ignored_reason = conn
            .query_row("SELECT reason FROM security_ignores WHERE finding_id = ?1", [&f.finding_id], |r| r.get(0))
            .optional()?;
    }
    Ok(())
}

/// Keep what stopped a commit, so that a person can see it and mark a false alarm.
pub fn save_stopped_commit(store: &mut Store, task_id: &str, findings: &[Finding]) -> anyhow::Result<()> {
    let now = now_ms();
    store.tx(|tx| {
        findings.iter().try_for_each(|f| {
            insert(tx, task_id, &Finding { task_id: Some(task_id.to_string()), ..f.clone() }, now)
        })
    })
}
