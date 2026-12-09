use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};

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

pub fn run(_repo: &Path, _args: HookArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
