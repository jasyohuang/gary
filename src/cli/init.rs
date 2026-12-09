use std::path::Path;

use clap::Args;

use crate::graph::indexer::index_repo;
use crate::store::{Store, StoreMode};
use crate::worktree;

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Store state locally in ./.gary/ (adds /.gary/ to .gitignore)
    #[arg(long, conflicts_with = "global")]
    pub local: bool,

    /// Store state centrally under OS app data (zero repo footprint; default)
    #[arg(long, conflicts_with = "local")]
    pub global: bool,

    /// Skip running the initial CodeGraph index
    #[arg(long)]
    pub no_index: bool,
}

pub fn run(repo: &Path, args: InitArgs) -> anyhow::Result<()> {
    let mode = if args.local {
        StoreMode::Local
    } else {
        StoreMode::Global
    };

    let mut store = Store::init(repo, mode)?;
    if let Err(e) = worktree::install_hook(&store.paths) {
        eprintln!("warning: failed to install pre-commit hook: {e:#}");
    }
    println!(
        "Initialized G.A.R.Y. ({}) for {}",
        store.paths.mode,
        store.paths.root.display()
    );
    println!("  state: {}", store.paths.state_dir.display());
    if !args.no_index {
        let stats = index_repo(&mut store, true)?;
        println!(
            "  graph: {} files -> {} nodes, {} edges in {} ms",
            stats.files_scanned, stats.nodes, stats.edges, stats.ms
        );
    }
    Ok(())
}
