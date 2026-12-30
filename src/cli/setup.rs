use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::provision::{self, CliTarget, SetupOptions};
use crate::store::StoreMode;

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

    /// Restrict to comma-separated CLIs (claude,claude-desktop,antigravity,opencode,codex)
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,

    /// Show planned changes without writing files
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(repo: &Path, args: SetupArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: SetupArgs) -> anyhow::Result<()> {
    let mode = if args.local {
        StoreMode::Local
    } else {
        StoreMode::Global
    };
    let mut only = Vec::new();
    for s in args.only {
        only.push(s.parse::<CliTarget>()?);
    }
    let report = provision::run_setup(
        repo,
        SetupOptions {
            mode,
            remove: args.remove,
            only,
            dry_run: args.dry_run,
        },
    )?;

    if ui::output_is_rich() {
        let look = Look::from_env();
        ui::show_report(look, &views::setup(look, &report, args.remove, ui::columns()));
        return Ok(());
    }

    if report.dry_run {
        println!("Dry run (no files modified):");
    }
    for act in &report.actions {
        println!(
            "  [{:14}] {} -> {}",
            act.target,
            act.status,
            act.path.display()
        );
    }
    if let Some(hook) = report.hook_installed {
        println!("  [git-hook      ] installed -> {}", hook.display());
    }
    Ok(())
}
