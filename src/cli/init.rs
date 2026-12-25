use std::io::IsTerminal;
use std::path::Path;

use anyhow::Context;
use clap::Args;

use crate::cli::config::{prompt_line, run_interactive_wizard, save_confirmed};
use crate::cli::confirm;
use crate::core::config::load_workflow_config;
use crate::graph::indexer::index_repo;
use crate::graph::overview;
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

    /// Skip interactive workflow onboarding prompts
    #[arg(long, short = 'y', conflicts_with = "interactive")]
    pub yes: bool,

    /// Force interactive workflow onboarding prompts
    #[arg(long, conflicts_with = "yes")]
    pub interactive: bool,
}

pub fn run(repo: &Path, args: InitArgs) -> anyhow::Result<()> {
    let interactive = args.interactive || (std::io::stdin().is_terminal() && !args.yes);

    let mode = if args.local {
        StoreMode::Local
    } else if args.global || !interactive {
        StoreMode::Global
    } else {
        println!("Where should G.A.R.Y. store state for this repository?");
        println!("  [1] Global app data (default — zero untracked files in repo)");
        println!("  [2] Local ./.gary/ (team-shared, adds /.gary/ to .gitignore)");
        let ans = prompt_line("  Choice [1]: ")?;
        if ans == "2" || ans.eq_ignore_ascii_case("local") {
            StoreMode::Local
        } else {
            StoreMode::Global
        }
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
        println!("  graph: indexing code (large repositories can take a minute)...");
        let stats = index_repo(&mut store, true)?;
        println!(
            "  graph: {} files -> {} nodes, {} edges in {} ms",
            stats.files_scanned, stats.nodes, stats.edges, stats.ms
        );
    }

    let detected_test = overview::detect_default_test_command(&store.paths.root);
    let stored = load_workflow_config(&store.conn);
    let mut cfg = stored.clone();
    if cfg.test_command.trim().is_empty()
        && let Some(cmd) = &detected_test
    {
        cfg.test_command = cmd.clone();
        println!("  test_cmd: {cmd} (auto-detected)");
    }

    if interactive {
        cfg = run_interactive_wizard(cfg)?;
    }
    // One save for everything, so a refused policy change leaves no setting behind.
    if interactive || cfg != stored {
        save_confirmed(&store, &stored, &cfg, confirm::confirm).context(
            "G.A.R.Y. is initialized, but the workflow preferences were not saved \
             (set them with `gary config --edit`)",
        )?;
    }
    if interactive {
        println!("  workflow preferences saved (change anytime with `gary config --edit`).");
    }

    println!();
    println!("Next steps:");
    println!("  1. Run `gary setup` once to connect your AI coding tools.");
    println!("  2. Ask one of them to \"follow the gary-mastermind skill\" and describe your goal.");
    println!("  3. Run `gary tui` to watch progress and review finished work.");

    Ok(())
}
