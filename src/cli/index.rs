use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::cli::init::index_with_progress;
use crate::cli::ui::{self, Look};
use crate::graph::indexer::index_repo;
use crate::store::Store;

#[derive(Debug, Args)]
pub struct IndexArgs {
    /// Rebuild the entire CodeGraph from scratch
    #[arg(long)]
    pub full: bool,
}

pub fn run(repo: &Path, args: IndexArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: IndexArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;
    if ui::output_is_rich() {
        return index_with_progress(Look::from_env(), &mut store, args.full);
    }
    let stats = index_repo(&mut store, args.full)?;
    println!(
        "Indexed {} files ({} changed) -> {} nodes, {} edges in {} ms",
        stats.files_scanned, stats.files_changed, stats.nodes, stats.edges, stats.ms
    );
    Ok(())
}
