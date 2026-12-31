pub mod ask;
pub mod config;
pub mod confirm;
pub mod doctor;
pub mod hook;
pub mod index;
pub mod init;
pub mod install;
pub mod map;
pub mod mcp;
pub mod plan;
pub mod rethink;
pub mod security;
pub mod setup;
pub mod tui;
pub mod ui;
pub mod unlock;
pub mod update;
pub mod views;
pub mod watch;
pub mod wizard;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::builder::styling::{AnsiColor, Styles};
use clap::{CommandFactory, Parser, Subcommand};

use crate::logging::{self, LogMode};
use crate::store::paths::gary_data_dir;

pub const SNAIL_BANNER: &str = r#"    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'"#;

/// [`SNAIL_BANNER`] with colors, which clap removes when the output cannot show them.
const COLOR_BANNER: &str = "\x1b[32m    .----.   @   @
   / .-\"-.`.  \\v/
   | | '\\ \\ \\_/ )\x1b[0m   \x1b[1;36mG.A.R.Y.\x1b[0m - Get Agents Ready for You\x1b[32m
 ,-\\ `-.' /.'  /\x1b[0m    (\"Gary the Helper\")\x1b[32m
'---`----'----'\x1b[0m";

const HELP_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Cyan.on_default().bold())
    .usage(AnsiColor::Cyan.on_default().bold())
    .literal(AnsiColor::Green.on_default().bold())
    .placeholder(AnsiColor::Yellow.on_default());

pub const ENV_HELP: &str = "\
Environment overrides (primarily for testing and custom installations):
  GARY_DATA_DIR    Override the central G.A.R.Y. data directory (registry, global stores, logs)
  GARY_HOME_DIR    Override the user home directory used by `gary setup` and `gary doctor`
  GARY_UPDATE_REPO Override GitHub repo slug checked by `gary update` (default: jasyohuang/gary)
  GITHUB_TOKEN     Optional GitHub token to raise API rate limits for `gary update`
  GARY_LOG         Tracing filter (default: warn; enables stderr logging in `gary mcp`)";

#[derive(Debug, Parser)]
#[command(
    name = "gary",
    version,
    about = "G.A.R.Y. (Get Agents Ready for You) - passive agent cockpit, CodeGraph, and MCP coordinator",
    before_help = COLOR_BANNER,
    styles = HELP_STYLES,
    after_long_help = ENV_HELP
)]
pub struct Cli {
    /// Path to target git repository (defaults to current working directory)
    #[arg(long, global = true, default_value = ".", value_name = "PATH")]
    pub repo: PathBuf,

    /// Print third-party attributions and license notices, then exit
    #[arg(long)]
    pub credits: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Initialize G.A.R.Y. state and build the initial CodeGraph index
    Init(init::InitArgs),
    /// Build or refresh the tree-sitter CodeGraph index
    Index(index::IndexArgs),
    /// Deterministic, zero-token lookup against CodeGraph and the task ledger
    Ask(ask::AskArgs),
    /// Show the full development plan, wave progress, and assigned workers
    Plan(plan::PlanArgs),
    /// Draw the project's grand map: its blueprint, features and design in plain language
    Map(map::MapArgs),
    /// Check the project for leaked keys and security problems, offline
    Security(security::SecurityArgs),
    /// Freeze a stalled attempt, capture diff/error into ledger, and reset task to ready
    Rethink(rethink::RethinkArgs),
    /// Release the mastermind locks on one exact path, after a person confirms in a terminal
    /// (human locks are refused)
    Unlock(unlock::UnlockArgs),
    /// Provision MCP configs and embedded skills across AI coding CLIs
    Setup(setup::SetupArgs),
    /// Install the `gary` binary onto your machine so it can be run from anywhere
    Install(install::InstallArgs),
    /// Check for and install G.A.R.Y. updates from GitHub Releases
    Update(update::UpdateArgs),
    /// Verify git, SQLite WAL health, worktrees, hooks, and provisioned configs
    Doctor(doctor::DoctorArgs),
    /// View or edit project workflow preferences (parallelism, LLMs, review cadence)
    Config(config::ConfigArgs),
    /// Zero-token listener waiting for worker submissions, failures, or orphans
    Watch(watch::WatchArgs),
    /// Launch the passive side-pane TUI cockpit
    Tui(tui::TuiArgs),
    /// Run the stdio JSON-RPC MCP server
    Mcp(mcp::McpArgs),
    /// Internal git hook entrypoints
    #[command(hide = true)]
    Hook(hook::HookArgs),
}

/// Rewrite legacy single-dash aliases (`-init`, `-ask`, `-rethink`) at `argv[1]`
/// to their subcommand equivalents before `clap` parses arguments.
pub fn rewrite_retro_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut out: Vec<String> = args.into_iter().map(Into::into).collect();
    if let Some(first) = out.get_mut(1) {
        match first.as_str() {
            "-init" => *first = "init".to_string(),
            "-ask" => *first = "ask".to_string(),
            "-rethink" => *first = "rethink".to_string(),
            _ => {}
        }
    }
    out
}

pub fn run() -> ExitCode {
    let args = rewrite_retro_args(std::env::args());
    let cli = Cli::parse_from(args);

    if cli.credits {
        print!("{}", crate::THIRD_PARTY_NOTICES);
        return ExitCode::SUCCESS;
    }

    let Some(cmd) = cli.command else {
        let mut cmd_def = Cli::command();
        let _ = cmd_def.print_help();
        println!();
        return ExitCode::SUCCESS;
    };

    let logs_dir = gary_data_dir().ok().map(|d| d.join("logs"));
    let log_mode = match &cmd {
        Command::Mcp(_) => LogMode::Mcp,
        Command::Tui(_) => LogMode::Tui,
        _ => LogMode::Cli,
    };
    if let Err(err) = logging::init_logging(log_mode, logs_dir.as_deref()) {
        eprintln!("warning: failed to initialize logging: {err:#}");
    }

    match cmd {
        Command::Init(a) => match init::run(&cli.repo, a) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                ui::error(&e);
                ExitCode::from(1)
            }
        },
        Command::Index(a) => index::run(&cli.repo, a),
        Command::Ask(a) => ask::run(&cli.repo, a),
        Command::Plan(a) => plan::run(&cli.repo, a),
        Command::Map(a) => map::run(&cli.repo, a),
        Command::Security(a) => security::run(&cli.repo, a),
        Command::Rethink(a) => rethink::run(&cli.repo, a),
        Command::Unlock(a) => unlock::run(&cli.repo, a),
        Command::Setup(a) => setup::run(&cli.repo, a),
        Command::Install(a) => install::run(a),
        Command::Update(a) => update::run(a),
        Command::Doctor(a) => doctor::run(&cli.repo, a),
        Command::Config(a) => config::run(&cli.repo, a),
        Command::Watch(a) => watch::run(&cli.repo, a),
        Command::Tui(a) => tui::run(&cli.repo, a),
        Command::Mcp(a) => mcp::run(&cli.repo, a),
        Command::Hook(a) => hook::run(&cli.repo, a),
    }
}
