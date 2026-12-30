use std::path::Path;
use std::process::ExitCode;

use anyhow::Context;
use clap::Args;

use crate::cli::confirm::{self, Request, quoted};
use crate::cli::ui::{self, Look};
use crate::core::locks::{self, LockRecord, ReleasedLock};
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
            crate::cli::ui::error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_inner(repo: &Path, args: UnlockArgs) -> anyhow::Result<()> {
    let mut store = Store::open(repo)?;
    for lock in unlock(&mut store, &args.path, confirm::confirm)? {
        if ui::output_is_rich() {
            let text = format!(
                "{} ({}): {}",
                quoted(&lock.module_path),
                scope(lock.task_id.as_deref()),
                quoted(&lock.reason)
            );
            ui::fact(Look::from_env(), "Lock released", vec![text.into()]);
            continue;
        }
        println!(
            "Released mastermind lock on {} ({}): {}",
            quoted(&lock.module_path),
            scope(lock.task_id.as_deref()),
            quoted(&lock.reason)
        );
    }
    Ok(())
}

/// Check, ask, then release exactly what was shown. No transaction is open while asking.
fn unlock(
    store: &mut Store,
    path: &str,
    confirm: impl FnOnce(&Request) -> anyhow::Result<()>,
) -> anyhow::Result<Vec<ReleasedLock>> {
    let shown = locks::releasable_mastermind_locks(&store.conn, path)?;
    confirm(&request(path, &shown)).context("nothing was released")?;
    locks::release_confirmed_mastermind_locks(store, path, &shown)
}

fn request(path: &str, locks: &[LockRecord]) -> Request {
    let path = quoted(&locks::normalize_module_path(path));
    let mut details = format!(
        "This releases {} mastermind lock(s) on {path}, so commits that change it are no longer \
         blocked by them:",
        locks.len()
    );
    for lock in locks {
        details.push_str(&format!(
            "\n  - {}, reason: {}",
            scope(lock.task_id.as_deref()),
            quoted(&lock.reason)
        ));
    }
    Request { action: format!("releasing the locks on {path}"), details, elsewhere: None }
}

fn scope(task_id: Option<&str>) -> String {
    match task_id {
        Some(id) => format!("task {}", quoted(id)),
        None => "shared".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ProjectPaths, StoreMode, schema};

    /// A database file, so a second connection can change it while the question is open.
    fn store_with_locks(dir: &Path) -> Store {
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
        let mut store = Store { paths, conn };
        add_lock(&mut store, "src/api", None, "mastermind", "shared api");
        add_lock(&mut store, "src/api", Some("T001"), "mastermind", "evil\x1b[2J\nreason");
        add_lock(&mut store, "src/api/child.rs", None, "mastermind", "child reason");
        store
    }

    fn add_lock(store: &mut Store, path: &str, task: Option<&str>, by: &str, reason: &str) {
        store
            .tx(|tx| locks::insert_lock_tx(tx, path, None, task, by, reason, None))
            .unwrap();
    }

    fn active(store: &Store) -> Vec<LockRecord> {
        locks::list_all_active_locks(&store.conn).unwrap()
    }

    #[test]
    fn confirmation_lists_each_lock_and_yes_releases_only_those() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_with_locks(dir.path());
        let mut details = String::new();
        let released = unlock(&mut store, "./src/api/", |r| {
            details = r.details.clone();
            Ok(())
        })
        .unwrap();

        assert_eq!(released.len(), 2);
        assert!(details.contains("2 mastermind lock(s) on \"src/api\""), "{details}");
        assert!(details.contains("- shared, reason: \"shared api\""), "{details}");
        assert!(
            details.contains(r#"- task "T001", reason: "evil\u{1b}[2J\nreason""#),
            "{details}"
        );
        assert!(!details.contains("child"), "{details}");
        let left = active(&store);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].module_path, "src/api/child.rs");
    }

    #[test]
    fn refusal_releases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_with_locks(dir.path());
        let err = unlock(&mut store, "src/api", |_| anyhow::bail!("no")).unwrap_err();
        assert_eq!(format!("{err:#}"), "nothing was released: no");
        assert_eq!(active(&store).len(), 3);
    }

    #[test]
    fn invalid_paths_fail_before_the_question() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_with_locks(dir.path());
        add_lock(&mut store, "src/human", None, "human", "mine");
        for (path, expected) in [
            ("src/human", "has a human lock"),
            ("src/missing", "no active mastermind lock on src/missing"),
            (" ", "module path to unlock is empty"),
        ] {
            let err = unlock(&mut store, path, |_| panic!("asked about {path:?}")).unwrap_err();
            assert!(format!("{err:#}").contains(expected), "{path:?}: {err:#}");
        }
    }

    /// The change is made on a second connection while the question is open, which would
    /// also fail with "database is locked" if a transaction were held.
    #[test]
    fn locks_changed_while_asking_release_nothing() {
        type Change = fn(&mut Store);
        let changes: [(&str, Change); 5] = [
            ("new mastermind lock", |s| add_lock(s, "src/api", None, "mastermind", "new")),
            ("new human lock", |s| add_lock(s, "src/api", None, "human", "new")),
            ("one lock gone", |s| {
                s.conn.execute("DELETE FROM locks WHERE task_id = 'T001'", []).unwrap();
            }),
            ("all locks gone", |s| {
                s.conn.execute("DELETE FROM locks WHERE module_path = 'src/api'", []).unwrap();
            }),
            ("reason edited", |s| {
                s.conn.execute("UPDATE locks SET reason = 'x' WHERE task_id = 'T001'", []).unwrap();
            }),
        ];
        for (name, change) in changes {
            let dir = tempfile::tempdir().unwrap();
            let mut store = store_with_locks(dir.path());
            let mut other = Store {
                paths: store.paths.clone(),
                conn: Store::open_secondary_conn(&store.paths).unwrap(),
            };
            let mut before = Vec::new();
            let err = unlock(&mut store, "src/api", |_| {
                change(&mut other);
                before = active(&other);
                Ok(())
            })
            .expect_err(name);
            let err = format!("{err:#}");
            assert!(err.contains("the locks on src/api changed"), "{name}: {err}");
            assert!(err.contains("nothing was released"), "{name}: {err}");
            assert_eq!(active(&store), before, "{name}");
        }
    }
}
