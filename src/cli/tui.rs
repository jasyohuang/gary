use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct TuiArgs {}

pub fn run(_repo: &Path, _args: TuiArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
