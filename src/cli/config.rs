use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::core::config::{self, WorkflowConfig};
use crate::store::Store;

#[derive(Debug, Args)]
pub struct ConfigArgs {
    /// Output current workflow configuration as JSON
    #[arg(long)]
    pub json: bool,

    /// Run interactive questionnaire to edit workflow preferences
    #[arg(long)]
    pub edit: bool,

    /// Validation cadence: "human_triggered" (default) or "auto_watch"
    #[arg(long)]
    pub review_mode: Option<String>,

    /// Merge policy: "tui_gate" (default) or "mastermind_approve"
    #[arg(long)]
    pub merge_policy: Option<String>,

    /// Max parallel worker sessions (1 = strictly serial)
    #[arg(long)]
    pub max_workers: Option<usize>,

    /// Comma-separated preferred LLM coder CLIs/models
    #[arg(long, value_delimiter = ',')]
    pub llms: Option<Vec<String>>,

    /// Default project test command for workers
    #[arg(long)]
    pub test_cmd: Option<String>,

    /// Extra project notes for Mastermind & Workers
    #[arg(long)]
    pub notes: Option<String>,
}

pub fn run(repo: &Path, args: ConfigArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: ConfigArgs) -> anyhow::Result<()> {
    let store = Store::open(repo)?;
    let mut cfg = config::load_workflow_config(&store.conn);
    let mut mutated = false;

    if let Some(rm) = args.review_mode {
        anyhow::ensure!(
            matches!(rm.as_str(), "human_triggered" | "auto_watch"),
            "invalid --review-mode '{rm}': expected 'human_triggered' or 'auto_watch'"
        );
        cfg.review_mode = rm;
        mutated = true;
    }
    if let Some(mp) = args.merge_policy {
        anyhow::ensure!(
            matches!(mp.as_str(), "tui_gate" | "mastermind_approve"),
            "invalid --merge-policy '{mp}': expected 'tui_gate' or 'mastermind_approve'"
        );
        cfg.merge_policy = mp;
        mutated = true;
    }
    if let Some(mw) = args.max_workers {
        cfg.max_parallel_workers = mw.max(1);
        mutated = true;
    }
    if let Some(llms) = args.llms {
        cfg.preferred_llms = llms
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        mutated = true;
    }
    if let Some(tc) = args.test_cmd {
        cfg.test_command = tc;
        mutated = true;
    }
    if let Some(notes) = args.notes {
        cfg.project_notes = notes;
        mutated = true;
    }

    if args.edit {
        cfg = run_interactive_wizard(cfg)?;
        mutated = true;
    }

    if mutated {
        config::save_workflow_config(&store, &cfg)?;
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&cfg)?);
    } else {
        println!("Workflow Configuration ({}):", store.paths.root.display());
        println!("  review_mode:          {}", cfg.review_mode);
        println!("  merge_policy:         {}", cfg.merge_policy);
        println!("  max_parallel_workers: {}", cfg.max_parallel_workers);
        println!(
            "  preferred_llms:       {}",
            if cfg.preferred_llms.is_empty() {
                "(any)".to_string()
            } else {
                cfg.preferred_llms.join(", ")
            }
        );
        println!(
            "  test_command:         {}",
            if cfg.test_command.is_empty() {
                "(none)".to_string()
            } else {
                cfg.test_command.clone()
            }
        );
        if !cfg.project_notes.is_empty() {
            println!("  project_notes:        {}", cfg.project_notes);
        }
    }

    Ok(())
}

/// Interactive workflow onboarding questionnaire shared by `gary init` and `gary config --edit`.
pub fn run_interactive_wizard(mut cfg: WorkflowConfig) -> anyhow::Result<WorkflowConfig> {
    println!();
    println!("  _@_o  Let's configure how G.A.R.Y. coordinates your AI coders!");
    println!();

    let default_llms = if cfg.preferred_llms.is_empty() {
        "Claude Code, Codex, OpenCode".to_string()
    } else {
        cfg.preferred_llms.join(", ")
    };
    let llms_ans = prompt_line(
        &format!("1. Which LLM coders will you use? (comma-separated) [{default_llms}]: "),
    )?;
    if !llms_ans.is_empty() {
        cfg.preferred_llms = llms_ans
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }

    let workers_ans = prompt_line(&format!(
        "2. Max parallel worker sessions (1 = strictly serial) [{}]: ",
        cfg.max_parallel_workers
    ))?;
    if let Ok(n) = workers_ans.parse::<usize>()
        && n >= 1
    {
        cfg.max_parallel_workers = n;
    }

    let rev_default = if cfg.review_mode == "auto_watch" {
        "2"
    } else {
        "1"
    };
    println!("3. When should Mastermind validate finished worker tasks?");
    println!("   [1] Human-triggered (default — checks when you ask)");
    println!("   [2] Auto-watch listener (Mastermind runs `gary watch` in background)");
    let rev_ans = prompt_line(&format!("   Choice [{rev_default}]: "))?;
    match rev_ans.as_str() {
        "2" | "auto" | "auto_watch" => cfg.review_mode = "auto_watch".to_string(),
        "1" | "human" | "human_triggered" => cfg.review_mode = "human_triggered".to_string(),
        _ => {}
    }

    let merge_default = if cfg.merge_policy == "mastermind_approve" {
        "2"
    } else {
        "1"
    };
    println!("4. Who should merge approved branches into main?");
    println!("   [1] Human merges via `gary tui` Gate (`M`) (default)");
    println!("   [2] Mastermind approves & merges via MCP");
    let merge_ans = prompt_line(&format!("   Choice [{merge_default}]: "))?;
    match merge_ans.as_str() {
        "2" | "mastermind" | "mastermind_approve" => {
            cfg.merge_policy = "mastermind_approve".to_string()
        }
        "1" | "tui" | "tui_gate" => cfg.merge_policy = "tui_gate".to_string(),
        _ => {}
    }

    let test_ans = prompt_line(&format!(
        "5. Default test command workers should run (optional) [{}]: ",
        if cfg.test_command.is_empty() {
            "none"
        } else {
            &cfg.test_command
        }
    ))?;
    if !test_ans.is_empty() {
        cfg.test_command = test_ans;
    }

    let notes_ans = prompt_line("6. Any project rules/notes for all agents (optional): ")?;
    if !notes_ans.is_empty() {
        cfg.project_notes = notes_ans;
    }

    Ok(cfg)
}

pub fn prompt_line(label: &str) -> anyhow::Result<String> {
    print!("{label}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}
