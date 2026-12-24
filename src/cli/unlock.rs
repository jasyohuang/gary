use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::core::locks;
use crate::store::Store;

#[derive(Debug, Args)]
pub struct UnlockArgs {
    /// Locked file or folder, relative to the repository root, exactly as `gary ask locks` lists it
    #[arg(value_name = "PATH")]
    pub path: String,
}

pub fn run(repo: &Path, args: UnlockArgs) -> ExitCode {
    match run_inner(repo, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: UnlockArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;
    for lock in locks::release_mastermind_locks(&mut store, &[args.path])? {
        let scope = match &lock.task_id {
            Some(id) => format!("task {id}"),
            None => "shared".to_string(),
        };
        println!(
            "Released mastermind lock on {} ({scope}): {}",
            lock.module_path, lock.reason
        );
    }
    Ok(())
}
