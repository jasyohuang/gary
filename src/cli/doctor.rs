use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::provision::doctor::{self, CheckStatus};

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Output machine-readable JSON diagnostics
    #[arg(long)]
    pub json: bool,
}

pub fn run(repo: &Path, args: DoctorArgs) -> ExitCode {
    let report = doctor::run_doctor(repo);

    if args.json {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        }
    } else if ui::output_is_rich() {
        let look = Look::from_env();
        ui::show_report(look, &views::doctor(look, &report, ui::columns()));
    } else {
        for c in &report.checks {
            let icon = match c.status {
                CheckStatus::Pass => "✓",
                CheckStatus::Warn => "⚠",
                CheckStatus::Fail => "✗",
            };
            println!("{icon} {:20} {}", c.name, c.detail);
        }
    }

    if report.healthy {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
