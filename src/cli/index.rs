use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct IndexArgs {
    /// Rebuild the entire CodeGraph from scratch
    #[arg(long)]
    pub full: bool,
}

pub fn run(_repo: &Path, _args: IndexArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
