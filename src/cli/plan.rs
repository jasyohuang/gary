use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::core::plan;
use crate::store::Store;
use crate::util::clipboard;

#[derive(Debug, Args)]
pub struct PlanArgs {
    /// Output full DevelopmentPlan as pretty-printed JSON
    #[arg(long)]
    pub json: bool,

    /// Filter output to a specific development plan ID (e.g. P001, P002, or 'all')
    #[arg(long, value_name = "ID")]
    pub plan: Option<String>,

    /// Filter output to a specific execution wave number
    #[arg(long, value_name = "N")]
    pub wave: Option<usize>,

    /// Filter tasks by status (ready, in_progress, review, done, blocked, orphaned)
    #[arg(long, value_name = "STATUS")]
    pub status: Option<String>,

    /// Copy formatted output to clipboard (OSC 52 / OS clipboard)
    #[arg(long)]
    pub copy: bool,
}

pub fn run(repo: &Path, args: PlanArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: PlanArgs) -> anyhow::Result<()> {
    let store = Store::open(repo)?;
    let full = plan::build_development_plan_for(&store, args.plan.as_deref())?;

    let output = if args.json {
        let filtered = plan::filter_plan(full.clone(), args.wave, args.status.as_deref());
        serde_json::to_string_pretty(&filtered)?
    } else {
        plan::format_development_plan_text(&full, args.wave, args.status.as_deref())
    };

    if !args.json && ui::output_is_rich() {
        let look = Look::from_env();
        let lines =
            views::plan(look, &full, args.wave, args.status.as_deref(), ui::columns());
        ui::show_report(look, &lines);
    } else {
        println!("{output}");
    }

    if args.copy {
        match clipboard::copy(&output) {
            Ok(method) => eprintln!("copied to clipboard via {method}"),
            Err(e) => eprintln!("warning: clipboard copy failed: {e:#}"),
        }
    }

    Ok(())
}
