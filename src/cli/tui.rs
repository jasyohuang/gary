use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct TuiArgs {}

pub fn run(repo: &Path, _args: TuiArgs) -> ExitCode {
    match crate::tui::run_tui(repo) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}
