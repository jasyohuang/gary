use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};

use crate::core::locks;
use crate::security::{self, gate, store as findings};
use crate::store::Store;
use crate::util::git;
use crate::worktree;

#[derive(Debug, Args)]
pub struct HookArgs {
    #[command(subcommand)]
    pub kind: HookKind,
}

#[derive(Debug, Subcommand)]
pub enum HookKind {
    /// Enforce module locks and refuse leaked keys in staged files inside gary/* worktree branches
    PreCommit,
}

pub fn run(repo: &Path, args: HookArgs) -> ExitCode {
    match args.kind {
        HookKind::PreCommit => match run_pre_commit(repo) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(1),
            Err(e) => {
                eprintln!("GARY pre-commit hook error: {e:#}");
                ExitCode::from(1)
            }
        },
    }
}

fn run_pre_commit(repo: &Path) -> anyhow::Result<bool> {
    let branch = git::git(repo, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let Some(task_id) = branch.strip_prefix("gary/") else {
        return Ok(true);
    };

    let mut store = match Store::open(repo) {
        Ok(s) => s,
        // Locks cannot be checked without the database, but keys can.
        Err(_) => return Ok(!stops_for_keys(repo, None, task_id, &worktree::staged_files(repo)?)?),
    };

    let staged = worktree::staged_own_files(repo, &store.conn, task_id)?;
    if staged.is_empty() {
        return Ok(true);
    }

    let violations = locks::check_staged_violations(&store.conn, Some(task_id), &staged)?;
    let keys = stops_for_keys(repo, Some(&mut store), task_id, &staged)?;
    if violations.is_empty() {
        return Ok(!keys);
    }

    for v in &violations {
        eprintln!(
            "GARY: {} is locked by {} ({})",
            v.file_path, v.locked_by, v.reason
        );
    }
    Ok(false)
}

/// Report passwords and keys that this commit adds. `true` if the commit must stop.
fn stops_for_keys(
    repo: &Path,
    mut store: Option<&mut Store>,
    task_id: &str,
    staged: &[String],
) -> anyhow::Result<bool> {
    let mut found = security::check_staged(repo, staged)?;
    let mut strict = true;
    if let Some(store) = store.as_deref_mut() {
        findings::mark_ignored(&store.conn, &mut found)?;
        strict = gate::is_strict(store);
    }
    found.retain(|f| f.is_blocking());
    if found.is_empty() {
        return Ok(false);
    }
    if let Some(store) = store {
        // Only so that a person can see it; the commit stops either way.
        let _ = findings::save_stopped_commit(store, task_id, &found);
    }
    let list = gate::describe(&found.iter().collect::<Vec<_>>());
    if strict {
        eprintln!("GARY: this commit was stopped because it contains passwords or keys:{list}\n{}", gate::FALSE_ALARM);
    } else {
        eprintln!("GARY: warning, this commit contains passwords or keys:{list}");
    }
    Ok(strict)
}
