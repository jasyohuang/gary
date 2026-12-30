use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::cli::ui::{self, Asker, Choice, Look, Question, Select};
use crate::cli::views;
use crate::core::tasks;
use crate::store::Store;

#[derive(Debug, Args)]
pub struct RethinkArgs {
    /// Task ID to rethink (defaults to oldest stalled active task)
    #[arg(long, value_name = "ID")]
    pub task: Option<String>,

    /// Reason or note describing why this approach is being abandoned
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,

    /// Skip confirmation prompt
    #[arg(long, short = 'y')]
    pub yes: bool,
}

pub fn run(repo: &Path, args: RethinkArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: RethinkArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;

    let target_id = if let Some(id) = args.task {
        id
    } else {
        tasks::select_rethink_candidate(&store.conn)?.task_id
    };

    if !args.yes && ui::input_is_rich() {
        if !confirm_in_menu(&target_id)? {
            eprintln!("aborted.");
            return Ok(());
        }
    } else if !args.yes {
        eprint!(
            "Rethink task {target_id}? This will capture the worktree diff into the forensic ledger, stash dirty edits, and reset the task to 'ready' [y/N]: "
        );
        io::stderr().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        let ans = line.trim().to_ascii_lowercase();
        if ans != "y" && ans != "yes" {
            eprintln!("aborted.");
            return Ok(());
        }
    }

    let note = args.note.as_deref().unwrap_or("stalled approach reset via gary rethink");
    let res = tasks::rethink(&mut store, Some(&target_id), note)?;
    if ui::output_is_rich() {
        let look = Look::from_env();
        let kept = if res.stashed { ", unsaved edits are in git stash" } else { "" };
        let text = format!("{} is ready again, attempt #{} is on record{kept}", res.task_id, res.attempt_id);
        ui::fact(look, "Task reset", vec![text.into()]);
        if let Some(stat) = res.diff_summary {
            ui::show(look, &views::painted(stat.trim_end()));
        }
        return Ok(());
    }
    println!(
        "Rethought task {} -> ready (attempt #{}, stashed={})",
        res.task_id, res.attempt_id, res.stashed
    );
    if let Some(stat) = res.diff_summary {
        println!("  diff: {}", stat.trim());
    }
    Ok(())
}

fn confirm_in_menu(task_id: &str) -> anyhow::Result<bool> {
    let look = Look::from_env();
    println!();
    ui::fact(look, "Task", vec![ui::clean(task_id).into()]);
    let question = Question {
        label: "Rethink",
        text: "Set this attempt aside and start the task over?",
        ..Default::default()
    };
    let mut prompt = Select {
        options: vec![
            Choice { label: "No, keep going", note: "Nothing changes." },
            Choice {
                label: "Yes, start over",
                note: "The changes are recorded, unsaved edits go to git stash, and the task is \
                       ready for a new attempt.",
            },
        ],
        selected: 0,
    };
    Asker::start(look)?.ask(&question, &mut prompt)?;
    Ok(prompt.selected == 1)
}
