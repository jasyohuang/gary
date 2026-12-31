use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use anyhow::Context;
use clap::Args;
use rusqlite::{Transaction, TransactionBehavior};
use serde_json::Value;

use crate::cli::confirm::{self, Request, quoted};
use crate::cli::ui::{self, Look};
use crate::cli::{views, wizard};
use crate::core::config::{self, WorkflowConfig};
use crate::security::gate;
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

    /// Merge policy: "tui_gate" (default) or "mastermind_approve" (a person must confirm in a terminal)
    #[arg(long)]
    pub merge_policy: Option<String>,

    /// Leaked keys and serious flaws: "block" (default) stops submitting and merging them,
    /// "warn" only shows them (a person must confirm in a terminal)
    #[arg(long)]
    pub security_policy: Option<String>,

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
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: ConfigArgs) -> anyhow::Result<()> {
    let store = Store::open(repo)?;
    let stored = config::load_workflow_config(&store.conn);
    let mut cfg = stored.clone();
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
    if let Some(sp) = args.security_policy {
        anyhow::ensure!(
            matches!(sp.as_str(), gate::BLOCK | gate::WARN),
            "invalid --security-policy '{sp}': expected 'block' or 'warn'"
        );
        cfg.security_policy = sp;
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
        save_confirmed(&store, &stored, &cfg, confirm::confirm)?;
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&cfg)?);
    } else if ui::output_is_rich() {
        let look = Look::from_env();
        let root = ui::path(&store.paths.root);
        ui::show_report(look, &views::config(look, &root, &cfg, ui::columns()));
    } else {
        println!("Workflow Configuration ({}):", store.paths.root.display());
        println!("  review_mode:          {}", cfg.review_mode);
        println!("  merge_policy:         {}", cfg.merge_policy);
        println!("  security_policy:      {}", cfg.security_policy);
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

/// Save `new` over `stored`, the settings this command started from. A change of `merge_policy`
/// to `mastermind_approve`, or of `security_policy` to `warn`, is confirmed first. Nothing is saved if that is refused, or if the
/// settings in the database are no longer `stored`, so an answer never applies to other values.
pub fn save_confirmed(
    store: &Store,
    stored: &WorkflowConfig,
    new: &WorkflowConfig,
    confirm: impl FnOnce(&Request) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let agent_merges =
        new.merge_policy == "mastermind_approve" && stored.merge_policy != new.merge_policy;
    let only_warns =
        new.security_policy == gate::WARN && stored.security_policy != new.security_policy;
    if agent_merges || only_warns {
        confirm(&policy_request(stored, new, agent_merges, only_warns)?).context("no workflow settings were saved")?;
    }

    let tx = Transaction::new_unchecked(&store.conn, TransactionBehavior::Immediate)?;
    anyhow::ensure!(
        config::load_workflow_config(&tx) == *stored,
        "the workflow settings were changed elsewhere while this command was running, so no \
         workflow settings were saved. Run the command again"
    );
    config::save_workflow_config(store, new)?;
    tx.commit()?;
    Ok(())
}

fn policy_request(
    stored: &WorkflowConfig,
    new: &WorkflowConfig,
    agent_merges: bool,
    only_warns: bool,
) -> anyhow::Result<Request> {
    let (mut details, mut actions) = (String::new(), Vec::new());
    if agent_merges {
        actions.push("merge_policy to mastermind_approve");
        details.push_str(
            "This lets a mastermind agent merge approved branches without a person approving \
             each merge.\n",
        );
    }
    if only_warns {
        actions.push("security_policy to warn");
        details.push_str(
            "This lets leaked keys and serious security problems be committed, submitted and \
             merged. They are only shown.\n",
        );
    }
    details.push_str("Workflow settings that will change:");
    let (old, new) = (serde_json::to_value(stored)?, serde_json::to_value(new)?);
    for (key, value) in new.as_object().into_iter().flatten() {
        if old[key] != *value {
            details.push_str(&format!("\n  {key}: {} -> {}", shown(&old[key]), shown(value)));
        }
    }
    Ok(Request {
        action: format!("changing {}", actions.join(" and ")),
        details,
        elsewhere: Some("in the G.A.R.Y. Desktop App settings"),
    })
}

fn shown(value: &Value) -> String {
    match value {
        Value::String(s) => quoted(s),
        Value::Array(items) => {
            let items: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            quoted(&items.join(", "))
        }
        other => other.to_string(),
    }
}

/// Interactive workflow onboarding questionnaire shared by `gary init` and `gary config --edit`.
///
/// In a terminal the questions are answered with the arrow keys. Otherwise, such as with piped
/// answers, they are plain numbered questions with one line of input each.
pub fn run_interactive_wizard(cfg: WorkflowConfig) -> anyhow::Result<WorkflowConfig> {
    if ui::input_is_rich() {
        wizard::run(cfg)
    } else {
        run_plain_wizard(cfg)
    }
}

fn run_plain_wizard(mut cfg: WorkflowConfig) -> anyhow::Result<WorkflowConfig> {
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
    println!("4. Who should merge approved work into the branch each task started from?");
    println!("   [1] Human merges via `gary tui` Review (`M`) (default)");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ProjectPaths, StoreMode, schema};

    fn open(dir: &Path) -> Store {
        let paths = ProjectPaths {
            mode: StoreMode::Local,
            root: dir.to_path_buf(),
            repo_hash: String::new(),
            state_dir: dir.to_path_buf(),
            db_path: dir.join("state.db"),
            worktrees_dir: dir.join("worktrees"),
            logs_dir: dir.join("logs"),
        };
        let mut conn = Store::open_secondary_conn(&paths).unwrap();
        schema::migrate(&mut conn).unwrap();
        Store { paths, conn }
    }

    fn with_policy(policy: &str) -> WorkflowConfig {
        WorkflowConfig { merge_policy: policy.into(), ..Default::default() }
    }

    fn loaded(store: &Store) -> WorkflowConfig {
        config::load_workflow_config(&store.conn)
    }

    #[test]
    fn loosening_asks_with_every_change_listed_and_saves_only_on_yes() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let stored = loaded(&store);
        let new = WorkflowConfig {
            max_parallel_workers: 5,
            project_notes: "a\x1b[2J\nb".into(),
            ..with_policy("mastermind_approve")
        };

        let err = save_confirmed(&store, &stored, &new, |_| anyhow::bail!("no")).unwrap_err();
        assert_eq!(format!("{err:#}"), "no workflow settings were saved: no");
        assert_eq!(store.get_meta(config::WORKFLOW_CONFIG_META_KEY).unwrap(), None);

        let mut details = String::new();
        save_confirmed(&store, &stored, &new, |r| {
            details = r.details.clone();
            Ok(())
        })
        .unwrap();
        assert_eq!(loaded(&store), new);
        for line in [
            r#"merge_policy: "tui_gate" -> "mastermind_approve""#,
            "max_parallel_workers: 2 -> 5",
            r#"project_notes: "" -> "a\u{1b}[2J\nb""#,
        ] {
            assert!(details.contains(line), "missing {line} in {details}");
        }
        assert!(!details.contains("review_mode"), "unchanged setting listed: {details}");
    }

    #[test]
    fn only_a_change_to_mastermind_approve_asks() {
        for (from, to, asks) in [
            ("tui_gate", "mastermind_approve", true),
            ("something else", "mastermind_approve", true),
            ("mastermind_approve", "mastermind_approve", false),
            ("mastermind_approve", "tui_gate", false),
            ("tui_gate", "tui_gate", false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = open(dir.path());
            let (from, to) = (with_policy(from), with_policy(to));
            config::save_workflow_config(&store, &from).unwrap();
            let mut asked = false;
            save_confirmed(&store, &from, &to, |_| {
                asked = true;
                Ok(())
            })
            .unwrap();
            assert_eq!(asked, asks, "{} -> {}", from.merge_policy, to.merge_policy);
            assert_eq!(loaded(&store), to);
        }
    }

    #[test]
    fn only_a_change_to_security_warnings_asks() {
        for (from, to, asks) in [("block", "warn", true), ("warn", "warn", false), ("warn", "block", false)] {
            let dir = tempfile::tempdir().unwrap();
            let store = open(dir.path());
            let with = |p: &str| WorkflowConfig { security_policy: p.into(), ..Default::default() };
            config::save_workflow_config(&store, &with(from)).unwrap();
            let mut action = None;
            save_confirmed(&store, &with(from), &with(to), |r| {
                action = Some(r.action.clone());
                Ok(())
            })
            .unwrap();
            assert_eq!(action.as_deref(), asks.then_some("changing security_policy to warn"));
        }
    }

    /// Settings saved by an older version keep their values.
    #[test]
    fn older_settings_are_kept_and_become_strict() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let mut old = serde_json::to_value(with_policy("mastermind_approve")).unwrap();
        old.as_object_mut().unwrap().remove("security_policy");
        store.set_meta(config::WORKFLOW_CONFIG_META_KEY, &old.to_string()).unwrap();
        assert_eq!(loaded(&store), with_policy("mastermind_approve"));
        assert_eq!(loaded(&store).security_policy, "block");
    }

    #[test]
    fn settings_changed_while_asking_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (store, other) = (open(dir.path()), open(dir.path()));
        let stored = loaded(&store);
        let theirs = WorkflowConfig { test_command: "theirs".into(), ..Default::default() };
        let err = save_confirmed(&store, &stored, &with_policy("mastermind_approve"), |_| {
            config::save_workflow_config(&other, &theirs)
        })
        .unwrap_err();
        assert!(err.to_string().contains("changed elsewhere"), "{err}");
        assert_eq!(loaded(&store), theirs);
    }

    /// Keeping `mastermind_approve` asks nothing, so it must not undo a switch to `tui_gate`.
    #[test]
    fn unasked_save_does_not_restore_a_policy_that_was_tightened_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        config::save_workflow_config(&store, &with_policy("tui_gate")).unwrap();
        let seen = with_policy("mastermind_approve");
        save_confirmed(&store, &seen, &seen, |_| panic!("asked")).unwrap_err();
        assert_eq!(loaded(&store).merge_policy, "tui_gate");
    }
}
