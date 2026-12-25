//! `gary unlock <path>`: releasing mastermind locks without touching human locks or other paths.
//!
//! The command needs a person at a terminal, so successful releases go through the core
//! functions it uses. `m18_confirmation.rs` covers the confirmation itself.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, PoisonError};

use gary::core::locks::{self, LockRecord, ReleasedLock};
use gary::store::Store;
use gary::util::now_ms;
use gary::worktree;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// A temporary repo initialized by the real `gary` binary (so the real pre-commit
/// hook is installed), with isolated `GARY_HOME_DIR` and `GARY_DATA_DIR`.
struct Fixture {
    repo: TempDir,
    home: TempDir,
    data: TempDir,
    prev_env: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _guard: MutexGuard<'static, ()>,
}

impl Fixture {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let repo = tempfile::tempdir().expect("repo tempdir");
        let home = tempfile::tempdir().expect("home tempdir");
        let data = tempfile::tempdir().expect("data tempdir");

        let vars = [("GARY_HOME_DIR", home.path()), ("GARY_DATA_DIR", data.path())];
        let mut prev_env = Vec::new();
        for (key, value) in vars {
            prev_env.push((key, std::env::var_os(key)));
            // SAFETY: serialized by ENV_LOCK, which the fixture holds until it is dropped.
            unsafe { std::env::set_var(key, value) };
        }
        let fx = Self { repo, home, data, prev_env, _guard: guard };

        fx.git_ok(fx.repo.path(), &["init"]);
        fx.git_ok(fx.repo.path(), &["config", "user.name", "Gary Test"]);
        fx.git_ok(fx.repo.path(), &["config", "user.email", "gary@example.com"]);
        fx.git_ok(fx.repo.path(), &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(fx.repo.path().join("src/api")).unwrap();
        std::fs::write(fx.repo.path().join("src/api/mod.rs"), "pub fn api() {}\n").unwrap();
        fx.git_ok(fx.repo.path(), &["add", "-A"]);
        fx.git_ok(fx.repo.path(), &["commit", "-m", "init"]);

        let out = fx.gary(&["init", "--global", "--yes", "--no-index"]);
        assert!(out.status.success(), "gary init failed: {}", stderr(&out));
        fx
    }

    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("GARY_HOME_DIR", self.home.path())
            .env("GARY_DATA_DIR", self.data.path());
        cmd
    }

    fn gary(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_gary"))
            .arg("--repo")
            .arg(self.repo.path())
            .args(args)
            .output()
            .expect("run gary")
    }

    fn git(&self, dir: &Path, args: &[&str]) -> Output {
        self.command("git")
            .current_dir(dir)
            .args(args)
            .output()
            .expect("run git")
    }

    fn git_ok(&self, dir: &Path, args: &[&str]) {
        let out = self.git(dir, args);
        assert!(out.status.success(), "git {args:?} failed: {}", stderr(&out));
    }

    fn store(&self) -> Store {
        Store::open(self.repo.path()).expect("open store")
    }

    fn lock(&self, path: &str, task_id: Option<&str>, locked_by: &str, expires_at: Option<i64>) {
        self.store()
            .tx(|tx| {
                locks::insert_lock_tx(tx, path, None, task_id, locked_by, "test reason", expires_at)
            })
            .expect("insert lock");
    }

    /// What `gary unlock` does once a person has confirmed.
    fn unlock(&self, path: &str) -> anyhow::Result<Vec<ReleasedLock>> {
        let mut store = self.store();
        let locks = locks::releasable_mastermind_locks(&store.conn, path)?;
        locks::release_confirmed_mastermind_locks(&mut store, path, &locks)
    }

    fn active(&self) -> Vec<LockRecord> {
        locks::list_all_active_locks(&self.store().conn).expect("list locks")
    }

    fn active_paths(&self) -> Vec<String> {
        self.active().into_iter().map(|l| l.module_path).collect()
    }

    fn worktree(&self, task_id: &str) -> PathBuf {
        worktree::ensure_worktree(&self.store().paths, task_id)
            .expect("ensure worktree")
            .0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for (key, value) in &self.prev_env {
            // SAFETY: `_guard` is still held here; fields drop after this body.
            unsafe {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn commit_blocked_by_shared_mastermind_lock_succeeds_after_unlock() {
    let fx = Fixture::new();
    fx.lock("src/api/mod.rs", None, "mastermind", None);
    let wt = fx.worktree("T001");
    std::fs::write(wt.join("src/api/mod.rs"), "pub fn api() -> u8 { 1 }\n").unwrap();
    fx.git_ok(&wt, &["add", "-A"]);

    let blocked = fx.git(&wt, &["commit", "-m", "change api"]);
    assert!(!blocked.status.success(), "the hook must block the commit first");
    assert!(
        stderr(&blocked).contains("GARY: src/api/mod.rs is locked by mastermind"),
        "stderr={}",
        stderr(&blocked)
    );

    let released = fx.unlock("src/api/mod.rs").expect("unlock");
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].module_path, "src/api/mod.rs");
    assert_eq!(released[0].reason, "test reason");

    let commit = fx.git(&wt, &["commit", "-m", "change api"]);
    assert!(commit.status.success(), "commit still blocked: {}", stderr(&commit));
}

#[test]
fn human_lock_is_refused_and_message_says_where_to_remove_it() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "human", None);

    let out = fx.gary(&["unlock", "src/api"]);
    assert_eq!(out.status.code(), Some(1), "stderr={}", stderr(&out));
    let err = stderr(&out);
    assert!(err.starts_with("error: "), "stderr={err}");
    for needle in ["src/api", "human lock", "gary tui", "Files", "`l`", "Desktop"] {
        assert!(err.contains(needle), "missing {needle:?} in stderr={err}");
    }
    assert_eq!(fx.active_paths(), ["src/api"]);
}

#[test]
fn human_lock_sharing_the_path_blocks_releasing_the_mastermind_lock() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", None);
    fx.lock("src/api", Some("T001"), "mastermind", None);
    fx.lock("src/api", None, "human", None);

    let out = fx.gary(&["unlock", "src/api"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("human lock"), "stderr={}", stderr(&out));
    assert_eq!(fx.active().len(), 3, "nothing may be released");
}

#[test]
fn unknown_path_is_a_clear_error() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", None);

    let out = fx.gary(&["unlock", "src/nope.rs"]);
    assert_eq!(out.status.code(), Some(1), "stderr={}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("error: no active mastermind lock on src/nope.rs"), "stderr={err}");
    assert_eq!(fx.active_paths(), ["src/api"]);
}

#[test]
fn only_the_exact_path_is_released_including_task_locks() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", None);
    fx.lock("src/api", Some("T001"), "mastermind", None);
    // Parent, child, sibling prefix, SQL wildcard look-alike, and a human lock on a child.
    for other in ["src", "src/api/mod.rs", "src/api2", "src/ap_"] {
        fx.lock(other, None, "mastermind", None);
    }
    fx.lock("src/api/human.rs", None, "human", None);

    let released = fx.unlock("src/api").expect("unlock");
    let tasks: Vec<_> = released.iter().map(|l| l.task_id.as_deref()).collect();
    assert_eq!(tasks, [None, Some("T001")]);

    let mut left = fx.active_paths();
    left.sort();
    assert_eq!(left, ["src", "src/ap_", "src/api/human.rs", "src/api/mod.rs", "src/api2"]);
}

#[test]
fn path_spellings_normalize_to_the_same_lock() {
    let fx = Fixture::new();
    for spelling in ["./src/api", "src/api/", r"src\api", r".\src\api\"] {
        fx.lock("src/api", None, "mastermind", None);
        fx.unlock(spelling).unwrap_or_else(|e| panic!("{spelling:?} failed: {e:#}"));
        assert!(fx.active().is_empty(), "{spelling:?} left the lock in place");
    }
}

#[test]
fn expired_locks_are_not_active() {
    let fx = Fixture::new();
    let past = Some(now_ms() - 60_000);

    // Only an expired lock: same error as an unknown path.
    fx.lock("src/old.rs", None, "mastermind", past);
    let out = fx.gary(&["unlock", "src/old.rs"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("no active mastermind lock on src/old.rs"),
        "stderr={}",
        stderr(&out)
    );

    // An expired human lock does not protect an active mastermind lock.
    fx.lock("src/api", None, "human", past);
    fx.lock("src/api", None, "mastermind", Some(now_ms() + 600_000));
    fx.unlock("src/api").expect("unlock");
    assert!(fx.active().is_empty());
}
