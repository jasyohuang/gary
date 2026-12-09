use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct McpArgs {}

pub fn run(_repo: &Path, _args: McpArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
