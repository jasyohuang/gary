use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use anyhow::Context;
use clap::Args;

use crate::core::map::{self, MAP_PATH};
use crate::graph::ensure_fresh;
use crate::store::Store;
use crate::util::{clipboard, git};

#[derive(Debug, Args)]
pub struct MapArgs {
    /// Save the map page here instead of G.A.R.Y.'s own data folder
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,

    /// Save the page without opening it in the browser
    #[arg(long)]
    pub no_open: bool,

    /// Print the prompt that asks an AI assistant to write or refresh the map
    #[arg(long, conflicts_with_all = ["out", "json"])]
    pub prompt: bool,

    /// Print the map as pretty-printed JSON
    #[arg(long, conflicts_with = "out")]
    pub json: bool,

    /// Copy the `--prompt` or `--json` output to the clipboard
    #[arg(long)]
    pub copy: bool,
}

pub fn run(repo: &Path, args: MapArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: MapArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;
    let _ = ensure_fresh(&mut store, 30_000)?;
    // Inside a worker's worktree, draw that worktree's copy of the map.
    let source_root = PathBuf::from(git::git(repo, &["rev-parse", "--show-toplevel"])?);
    let map = map::build_project_map(&store, &source_root)?;

    if args.prompt || args.json {
        let output = if args.prompt {
            map.prompt
        } else {
            serde_json::to_string_pretty(&map)?
        };
        println!("{output}");
        if args.copy {
            match clipboard::copy(&output) {
                Ok(method) => eprintln!("copied to clipboard via {method}"),
                Err(e) => eprintln!("warning: clipboard copy failed: {e:#}"),
            }
        }
        return Ok(());
    }

    let out = args.out.unwrap_or_else(|| store.paths.state_dir.join("grand-map.html"));
    std::fs::write(&out, map::render_html(&map)?)
        .with_context(|| format!("failed to save {}", out.display()))?;

    println!(
        "Grand map of {}: {} parts, {} features, {} design choices",
        map.project_name,
        map.parts.len(),
        map.features.len(),
        map.decisions.len()
    );
    println!("Saved to {}", out.display());
    if !map.written {
        println!(
            "\nThis is a rough draft made from the code. For a map in plain words, give your AI\n\
             assistant the prompt from `gary map --prompt --copy`. It writes {MAP_PATH}."
        );
    }
    if !map.notes.is_empty() {
        println!("\nWorth checking:");
        for note in &map.notes {
            println!("  - {note}");
        }
    }

    // Agents and scripts run this too, and they have no use for a browser window.
    if !args.no_open && std::io::stdout().is_terminal() && open_in_browser(&out).is_err() {
        println!("\nCould not open a browser. Open the saved file yourself.");
    }
    Ok(())
}

fn open_in_browser(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
