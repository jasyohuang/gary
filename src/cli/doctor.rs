use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Output machine-readable JSON diagnostics
    #[arg(long)]
    pub json: bool,
}

pub fn run(_repo: &Path, _args: DoctorArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
