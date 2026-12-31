use std::path::Path;
use std::process::ExitCode;

use anyhow::Context;
use clap::{Args, Subcommand};

use crate::cli::confirm::{self, Request, quoted};
use crate::cli::ui::{self, Look};
use crate::cli::views;
use crate::core::brief;
use crate::security::overview::{self, SecurityOverview};
use crate::security::{self, Finding, store as findings, tools};
use crate::store::Store;
use crate::worktree;

#[derive(Debug, Args)]
pub struct SecurityArgs {
    #[command(subcommand)]
    pub action: Option<SecurityAction>,

    /// Check only what one unmerged task has committed so far
    #[arg(long, value_name = "TASK_ID")]
    pub task: Option<String>,

    /// Output JSON
    #[arg(long)]
    pub json: bool,

    /// Exit with status 1 if a serious problem is open
    #[arg(long)]
    pub check: bool,
}

#[derive(Debug, Subcommand)]
pub enum SecurityAction {
    /// Ignore one finding, after a person confirms in a terminal
    Ignore {
        /// ID in brackets, as `gary security` lists it
        id: String,
        /// Why it is safe to ignore; stays visible next to the finding
        #[arg(long)]
        reason: String,
    },
    /// Stop ignoring a finding
    Unignore {
        /// ID in brackets, as `gary security` lists it
        id: String,
    },
    /// Download the list of known flaws in packages (needs OSV-Scanner)
    UpdateList,
}

pub fn run(repo: &Path, args: SecurityArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: SecurityArgs) -> anyhow::Result<bool> {
    let mut store = Store::open(repo)?;
    match args.action {
        Some(SecurityAction::Ignore { id, reason }) => {
            let finding = ignore(&mut store, &id, &reason, confirm::confirm)?;
            report("Ignored", &finding);
            return Ok(true);
        }
        Some(SecurityAction::Unignore { id }) => {
            report("No longer ignored", &findings::stop_ignoring(&mut store, &id)?);
            return Ok(true);
        }
        Some(SecurityAction::UpdateList) => {
            working("Downloading", || tools::update_list(&store.paths.root))?;
            working("Checking", || overview::run_check(&mut store))?;
        }
        None => {}
    }

    if let Some(id) = &args.task {
        let found = check_task(&store, id)?;
        if args.json {
            println!("{}", serde_json::to_string_pretty(&found)?);
        } else if ui::output_is_rich() {
            ui::show_report(Look::from_env(), &views::task_security(Look::from_env(), id, &found, ui::columns()));
        } else if found.is_empty() {
            println!("The security check found nothing in what {id} committed.");
        } else {
            found.iter().for_each(print_plain);
        }
        return Ok(!args.check || !found.iter().any(Finding::is_blocking));
    }

    if args.json || !ui::output_is_rich() {
        overview::run_check(&mut store)?;
    } else {
        working("Checking", || overview::run_check(&mut store))?;
    }
    let seen = overview::load(&store.conn, &store.paths.root);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&seen)?);
    } else if ui::output_is_rich() {
        let look = Look::from_env();
        ui::show_report(look, &views::security(look, &seen, ui::columns()));
    } else {
        print_overview(&seen);
    }
    Ok(!args.check || seen.blocking() == 0)
}

/// Check what `id` has committed, and add what an AI review found before.
fn check_task(store: &Store, id: &str) -> anyhow::Result<Vec<Finding>> {
    let task = brief::get_task(&store.conn, id)?.with_context(|| format!("task '{id}' not found"))?;
    anyhow::ensure!(
        task.status != "done",
        "task '{id}' is already merged; run `gary security` without --task to check the project"
    );
    let branch = task.branch_name.with_context(|| format!("task '{id}' has not been started"))?;
    let root = &store.paths.root;
    let wt = task.worktree_path.map(std::path::PathBuf::from);
    if wt.is_some_and(|wt| wt.is_dir() && worktree::is_dirty(&wt).unwrap_or(false)) {
        eprintln!("note: changes that are not committed yet are not checked");
    }
    let mut found = security::check_task(store, id, &branch)
        .with_context(|| format!("{id} could not be checked in {}", root.display()))?;
    findings::mark_ignored(&store.conn, &mut found)?;
    found.extend(findings::task_findings(&store.conn, id)?.into_iter().filter(|f| f.source == security::AI_REVIEW));
    Ok(found)
}

fn ignore(
    store: &mut Store,
    id: &str,
    reason: &str,
    confirm: impl FnOnce(&Request) -> anyhow::Result<()>,
) -> anyhow::Result<Finding> {
    let shown = findings::find(&store.conn, id)?;
    let effect = if shown.severity == security::rules::Severity::MustFix {
        "It will no longer stop submitting or merging."
    } else {
        "It stays in the list as ignored."
    };
    confirm(&Request {
        action: format!("ignoring finding {}", shown.finding_id),
        details: format!(
            "This ignores a security finding. {effect}\n  {}: {}\n  in {}\n  code: {}\n  reason: {}",
            shown.severity.label(),
            quoted(&shown.title),
            quoted(&shown.place()),
            quoted(&shown.snippet),
            quoted(reason)
        ),
        elsewhere: Some("in the Security view of the G.A.R.Y. Desktop App"),
    })
    .context("nothing was ignored")?;
    findings::ignore_by_person(store, &shown.finding_id, reason)
}

fn working<T>(label: &'static str, work: impl FnOnce() -> T) -> T {
    let _shown = ui::output_is_rich().then(|| ui::Working::start(Look::from_env(), label, String::new));
    work()
}

fn report(label: &str, finding: &Finding) {
    let text = format!("{} in {}", finding.title, finding.place());
    if ui::output_is_rich() {
        ui::fact(Look::from_env(), label, vec![text.into()]);
    } else {
        println!("{label}: [{}] {}", finding.finding_id, ui::clean(&text));
    }
}

fn print_plain(f: &Finding) {
    println!("[{}] {}: {}", f.finding_id, f.severity.label(), ui::clean(&f.title));
    println!("    in {}", ui::clean(&f.place()));
    if !f.snippet.is_empty() {
        println!("    code: {}", ui::clean(&f.snippet));
    }
    println!("    why: {}", ui::clean(&f.why));
    if !f.fix.is_empty() {
        println!("    fix: {}", ui::clean(&f.fix));
    }
    if let Some(reason) = &f.ignored_reason {
        println!("    ignored: {}", ui::clean(reason));
    }
}

fn print_overview(seen: &SecurityOverview) {
    println!(
        "Security: {} must fix, {} open, {} ignored, {} fixed",
        seen.blocking(),
        seen.open(),
        seen.ignored(),
        seen.fixed_count
    );
    println!();
    for f in &seen.findings {
        print_plain(f);
    }
    println!("What was checked:");
    for c in &seen.checks {
        println!("  {:8} {}: {}", c.state, c.title, ui::clean(&c.detail));
    }
    if !seen.needs.is_empty() {
        println!("What this app must protect:");
        seen.needs.iter().for_each(|n| println!("  - {}", ui::clean(n)));
    }
}
