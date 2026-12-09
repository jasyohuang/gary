use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct RethinkArgs {
    /// Task ID to rethink (defaults to oldest stalled active task)
    #[arg(long, value_name = "ID")]
    pub task: Option<String>,

    /// Reason or note describing why this approach is being abandoned
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,

    /// Skip confirmation prompt
    #[arg(long, short = 'y')]
    pub yes: bool,
}

pub fn run(_repo: &Path, _args: RethinkArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
