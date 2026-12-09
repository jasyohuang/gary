use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};

use crate::core::locks;
use crate::store::Store;
use crate::util::git;

#[derive(Debug, Args)]
pub struct HookArgs {
    #[command(subcommand)]
    pub kind: HookKind,
}

#[derive(Debug, Subcommand)]
pub enum HookKind {
    /// Enforce module locks on staged files inside gary/* worktree branches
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

    let store = match Store::open(repo) {
        Ok(s) => s,
        Err(_) => return Ok(true),
    };

    let staged_raw = git::git(repo, &["diff", "--cached", "--name-only"])?;
    let staged: Vec<String> = staged_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();

    if staged.is_empty() {
        return Ok(true);
    }

    let violations = locks::check_staged_violations(&store.conn, Some(task_id), &staged)?;
    if violations.is_empty() {
        return Ok(true);
    }

    for v in &violations {
        eprintln!(
            "GARY: {} is locked by {} ({})",
            v.file_path, v.locked_by, v.reason
        );
    }
    Ok(false)
}
