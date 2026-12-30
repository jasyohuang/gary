use std::io::IsTerminal;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use anyhow::Context;
use clap::Args;
use ratatui::text::Span;

use crate::cli::config::{prompt_line, run_interactive_wizard, save_confirmed};
use crate::cli::confirm;
use crate::cli::ui::{self, Asker, Choice, Look, Question, Select, Working};
use crate::core::config::{WorkflowConfig, load_workflow_config};
use crate::graph::indexer::{index_repo, index_repo_counting};
use crate::graph::overview;
use crate::store::paths::resolve_repo_root;
use crate::store::{ProjectPaths, Store, StoreMode};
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
    // Piped answers get the plain questions, so everything around them is plain as well.
    let rich = if interactive { ui::input_is_rich() } else { ui::output_is_rich() };
    if rich { run_rich(repo, &args, interactive) } else { run_plain(repo, &args, interactive) }
}

/// Output for a person: colors, a progress line, and questions answered with the arrow keys.
fn run_rich(repo: &Path, args: &InitArgs, interactive: bool) -> anyhow::Result<()> {
    let look = Look::from_env();
    ui::banner(look);

    // Fail before asking anything if this is not a git repository.
    let root = resolve_repo_root(repo)?;
    let existing = ProjectPaths::resolve(repo).ok().map(|paths| paths.mode);
    let mode = match (args.local, args.global, existing) {
        (true, _, _) => StoreMode::Local,
        (_, true, _) => StoreMode::Global,
        // Asking again could switch a project to a second, empty state.
        (_, _, Some(mode)) if interactive => mode,
        _ if interactive => ask_storage(look)?,
        _ => StoreMode::Global,
    };

    let mut store = Store::init(repo, mode)?;
    let path = |p: &Path| ui::clean(&p.display().to_string());
    ui::fact(look, "Project", vec![Span::raw(path(&root))]);
    if existing == Some(mode) {
        ui::fact(look, "Already set up", vec!["your tasks and settings are kept".into()]);
    }
    ui::fact(look, "Gary's data", vec![Span::raw(path(&store.paths.state_dir))]);
    match worktree::install_hook(&store.paths) {
        Ok(_) => ui::fact(look, "Commit check", vec!["on, protects locked files".into()]),
        Err(e) => ui::attention(look, &format!("The commit check could not be installed: {e:#}")),
    }

    if !args.no_index {
        let count = Arc::new(AtomicUsize::new(0));
        let working = Working::start(look, "Reading code", count.clone());
        let stats = index_repo_counting(&mut store, true, &count);
        drop(working);
        let stats = stats?;
        let value = if stats.files_scanned == 0 {
            vec!["no code Gary can read yet; it looks again as you work".into()]
        } else {
            let details = format!(
                ", {} symbols, {} links in {:.1} s",
                ui::number(stats.nodes),
                ui::number(stats.edges),
                stats.ms as f64 / 1000.0
            );
            vec![
                Span::styled(format!("{} files", ui::number(stats.files_scanned)), ui::accent()),
                Span::styled(details, ui::dim()),
            ]
        };
        ui::fact(look, "Code index", value);
        ui::language_bar(look, &languages(&store)?);
    }

    let (stored, mut cfg, detected) = settings(&store);
    if let Some(cmd) = detected {
        let value = vec![Span::raw(ui::clean(&cmd)), Span::styled("  (auto-detected)", ui::dim())];
        ui::fact(look, "Test command", value);
    }
    if interactive {
        cfg = run_interactive_wizard(cfg).context(NOT_SAVED)?;
    }
    save(&store, &stored, &cfg, interactive)?;
    if interactive {
        println!();
        let how = Span::styled("change them anytime with `gary config --edit`", ui::dim());
        ui::fact(look, "Settings saved", vec![how]);
    }

    println!();
    ui::steps(look, "Next steps", &[
        ("gary setup", "Run this once to connect your AI coding tools."),
        (
            "Follow the gary-mastermind skill",
            "Say this to one of your AI tools and describe your goal.",
        ),
        ("gary tui", "Watch progress and review finished work."),
    ]);
    println!();
    Ok(())
}

/// Plain lines for pipes, scripts, agents and terminals without cursor control.
fn run_plain(repo: &Path, args: &InitArgs, interactive: bool) -> anyhow::Result<()> {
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

    let (stored, mut cfg, detected) = settings(&store);
    if let Some(cmd) = detected {
        println!("  test_cmd: {cmd} (auto-detected)");
    }

    if interactive {
        cfg = run_interactive_wizard(cfg)?;
    }
    save(&store, &stored, &cfg, interactive)?;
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

const NOT_SAVED: &str = "G.A.R.Y. is initialized, but the workflow preferences were not saved \
                         (set them with `gary config --edit`)";

/// The stored settings, the settings to start from, and the test command if it was detected now.
fn settings(store: &Store) -> (WorkflowConfig, WorkflowConfig, Option<String>) {
    let stored = load_workflow_config(&store.conn);
    let mut cfg = stored.clone();
    let mut detected = None;
    if cfg.test_command.trim().is_empty() {
        detected = overview::detect_default_test_command(&store.paths.root);
        if let Some(cmd) = &detected {
            cfg.test_command = cmd.clone();
        }
    }
    (stored, cfg, detected)
}

/// One save for everything, so a refused policy change leaves no setting behind.
fn save(
    store: &Store,
    stored: &WorkflowConfig,
    cfg: &WorkflowConfig,
    interactive: bool,
) -> anyhow::Result<()> {
    if interactive || cfg != stored {
        save_confirmed(store, stored, cfg, confirm::confirm).context(NOT_SAVED)?;
    }
    Ok(())
}

fn ask_storage(look: Look) -> anyhow::Result<StoreMode> {
    let question = Question {
        label: "Storage",
        text: "Where should Gary keep its data for this project?",
        ..Default::default()
    };
    let mut prompt = Select {
        options: vec![
            Choice {
                label: "Outside the project (recommended)",
                note: "In your app data folder. Nothing is added to your project.",
            },
            Choice {
                label: "Inside the project",
                note: "In a .gary folder, which is added to .gitignore.",
            },
        ],
        selected: 0,
    };
    let mut asker = Asker::start(look)?;
    asker.ask(&question, &mut prompt).context("nothing was set up")?;
    Ok(if prompt.selected == 1 { StoreMode::Local } else { StoreMode::Global })
}

/// Indexed files per language, most used first.
fn languages(store: &Store) -> anyhow::Result<Vec<(String, usize)>> {
    let mut stmt = store.conn.prepare(
        "SELECT language, COUNT(*) FROM graph_files GROUP BY language ORDER BY 2 DESC, 1",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut languages = Vec::new();
    for row in rows {
        let (id, files) = row?;
        let name = match id.as_str() {
            "rust" => "Rust",
            "typescript" => "TypeScript",
            "tsx" => "TSX",
            "javascript" => "JavaScript",
            "python" => "Python",
            "go" => "Go",
            "java" => "Java",
            "c" => "C",
            "cpp" => "C++",
            "bash" => "Shell",
            other => other,
        };
        languages.push((name.to_string(), files as usize));
    }
    Ok(languages)
}
