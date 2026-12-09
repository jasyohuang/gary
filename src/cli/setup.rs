use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct SetupArgs {
    /// Provision project-local configs and skills inside the repo
    #[arg(long, conflicts_with = "global")]
    pub local: bool,

    /// Provision user-global configs and skills (default)
    #[arg(long, conflicts_with = "local")]
    pub global: bool,

    /// Remove G.A.R.Y. MCP entries and gary-* skills
    #[arg(long)]
    pub remove: bool,

    /// Restrict to comma-separated CLIs (claude,antigravity,opencode,codex)
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,

    /// Show planned changes without writing files
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(_repo: &Path, _args: SetupArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
