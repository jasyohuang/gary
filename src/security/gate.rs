//! What stops a commit, a submission or a merge.

use anyhow::bail;

use super::{Finding, check_task, store as db};
use crate::core::config;
use crate::store::Store;

pub const BLOCK: &str = "block";
pub const WARN: &str = "warn";

/// A person's decision to merge although serious problems are open.
#[derive(Debug, Clone)]
pub struct Override<'a> {
    pub reason: &'a str,
    /// The findings the person was shown. Others are not covered.
    pub finding_ids: &'a [String],
}

/// Serious problems stop the work, unless a person chose warnings only.
pub fn is_strict(store: &Store) -> bool {
    config::load_workflow_config(&store.conn).security_policy != WARN
}

/// Check the committed work of a task and save the result. Returns every open finding,
/// including those of the AI review.
pub fn refresh_task(store: &mut Store, task_id: &str, branch: &str) -> anyhow::Result<Vec<Finding>> {
    let findings = check_task(store, task_id, branch)?;
    db::save_task_check(store, task_id, &findings)?;
    db::task_findings(&store.conn, task_id)
}

fn blocking(findings: &[Finding]) -> Vec<&Finding> {
    findings.iter().filter(|f| f.is_blocking()).collect()
}

/// One line per finding, for an agent or a terminal. Never contains the secret itself.
pub fn describe(findings: &[&Finding]) -> String {
    findings.iter().map(|f| format!("\n- {}", f.for_agent())).collect()
}

pub const FALSE_ALARM: &str = "Fix them and try again. Never hide or reword code only to get past the check. If one is a \
     false alarm, stop and ask the user to look at it in the Security view of the G.A.R.Y. Desktop App, or to run \
     `gary security ignore <id>` in a terminal. Only a person can do that.";

/// Refuse a submission that adds serious problems.
pub fn before_submit(store: &mut Store, task_id: &str, branch: &str) -> anyhow::Result<()> {
    store.tx(|tx| db::clear_ai_review_tx(tx, task_id))?;
    let findings = refresh_task(store, task_id, branch)?;
    let open = blocking(&findings);
    if open.is_empty() || !is_strict(store) {
        return Ok(());
    }
    bail!(
        "the security check found {} in task '{task_id}', so it was not submitted:{}\n{FALSE_ALARM}",
        count(open.len()),
        describe(&open)
    );
}

/// Refuse a merge with serious problems, unless a person accepts exactly these.
/// Returns the reason to remember if they did.
pub fn before_merge(
    store: &mut Store,
    task_id: &str,
    branch: &str,
    by_person: bool,
    accepted: Option<&Override>,
) -> anyhow::Result<Option<String>> {
    let findings = refresh_task(store, task_id, branch)?;
    let open = blocking(&findings);
    if open.is_empty() || !is_strict(store) {
        return Ok(None);
    }
    let what = format!("task '{task_id}' has {} open:{}", count(open.len()), describe(&open));
    if !by_person {
        bail!(
            "{what}\nReject the task so that a worker fixes this. Only a person can merge it anyway, \
             in the Review view of `gary tui` or the G.A.R.Y. Desktop App"
        );
    }
    let Some(accepted) = accepted else {
        bail!("{what}\nSend the task back, or merge it anyway from Review by giving a reason");
    };
    if accepted.reason.trim().is_empty() {
        bail!("say why this can be merged with {} open", count(open.len()));
    }
    let unseen: Vec<&Finding> =
        open.iter().copied().filter(|f| !accepted.finding_ids.contains(&f.finding_id)).collect();
    if !unseen.is_empty() {
        bail!(
            "the check now shows other problems than the ones you accepted, so nothing was merged:{}",
            describe(&unseen)
        );
    }
    Ok(Some(accepted.reason.trim().to_string()))
}

pub fn count(n: usize) -> String {
    if n == 1 { "1 serious security problem".into() } else { format!("{n} serious security problems") }
}
