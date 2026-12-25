//! `merge_policy` must be enforced when a mastermind session (not a human) approves a task.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Points `GARY_DATA_DIR` and `GARY_HOME_DIR` at temp dirs; restores them on drop.
struct TempEnv {
    prev: Vec<(&'static str, Option<OsString>)>,
    _dirs: Vec<TempDir>,
    _guard: MutexGuard<'static, ()>,
}

impl TempEnv {
    fn new() -> Self {
        // A failed test must not hide the results of the others behind a poisoned lock.
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut prev = Vec::new();
        let mut dirs = Vec::new();
        for key in ["GARY_DATA_DIR", "GARY_HOME_DIR"] {
            let dir = tempfile::tempdir().expect("env tempdir");
            prev.push((key, std::env::var_os(key)));
            // SAFETY: serialized by ENV_LOCK across tests in this binary.
            unsafe { std::env::set_var(key, dir.path()) };
            dirs.push(dir);
        }
        Self { prev, _dirs: dirs, _guard: guard }
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        for (key, val) in &self.prev {
            // SAFETY: serialized by ENV_LOCK across tests in this binary.
            unsafe {
                match val {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).output().expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repo whose task T001 (`src/feat.rs`, with its own lock) is waiting in `review`.
struct Fixture {
    store: Store,
    worktree: PathBuf,
    repo: TempDir,
    _env: TempEnv,
}

fn task_in_review() -> Fixture {
    let env = TempEnv::new();
    let repo = tempfile::tempdir().expect("repo tempdir");
    let root = repo.path();
    git(root, &["init"]);
    git(root, &["config", "user.name", "Gary Test"]);
    git(root, &["config", "user.email", "gary@example.com"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn core_fn() {}\n").unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-m", "init"]);

    let mut store = Store::init(root, StoreMode::Global).expect("init");
    let pid = std::process::id();
    sessions::create_session(&mut store, "mm", "claude-code", "1.0", pid, 1, None).unwrap();
    sessions::create_session(&mut store, "w1", "codex-cli", "1.0", pid, 1, None).unwrap();
    sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
    sessions::register(&mut store, "w1", Role::Worker, "sonnet", false).unwrap();
    tasks::plan_tasks(
        &mut store,
        "mm",
        vec![TaskInput {
            task_id: Some("T001".into()),
            title: "Add feat".into(),
            modules: vec!["src/feat.rs".into()],
            ..Default::default()
        }],
        vec![LockInput {
            module_path: "src/feat.rs".into(),
            reason: "owned by T001".into(),
            task_id: Some("T001".into()),
            expires_in_minutes: None,
        }],
    )
    .unwrap();
    let claimed = tasks::claim_task(&mut store, "w1", Some("T001")).unwrap();
    let worktree = PathBuf::from(&claimed.worktree_path);
    std::fs::write(worktree.join("src/feat.rs"), "pub fn feat() {}\n").unwrap();
    tasks::submit(&mut store, "w1", "T001", Some("done")).unwrap();

    Fixture { store, worktree, repo, _env: env }
}

fn set_policy(store: &Store, policy: &str) {
    let cfg = WorkflowConfig { merge_policy: policy.into(), ..Default::default() };
    config::save_workflow_config(store, &cfg).unwrap();
}

/// Everything a refused approval must leave alone.
#[derive(Debug, PartialEq)]
struct Snapshot {
    task: serde_json::Value,
    head: String,
    branch: String,
    root_status: String,
    files: BTreeMap<PathBuf, Vec<u8>>,
    locks: Vec<(i64, String, Option<String>)>,
}

fn collect_files(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).expect("worktree directory must exist") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
}

fn snapshot(fx: &Fixture) -> Snapshot {
    let mut files = BTreeMap::new();
    collect_files(&fx.worktree, &mut files);
    let mut stmt = fx
        .store
        .conn
        .prepare("SELECT lock_id, module_path, task_id FROM locks ORDER BY lock_id")
        .unwrap();
    let locks = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let task = brief::get_task(&fx.store.conn, "T001").unwrap().unwrap();
    Snapshot {
        task: serde_json::to_value(task).unwrap(),
        head: git(fx.repo.path(), &["rev-parse", "HEAD"]),
        branch: git(fx.repo.path(), &["rev-parse", "gary/T001"]),
        root_status: git(fx.repo.path(), &["status", "--porcelain"]),
        files,
        locks,
    }
}

/// Mastermind approval is refused without side effects; a human can then approve.
fn assert_refused_then_human_merges(mut fx: Fixture, policy: &str) {
    let before = snapshot(&fx);
    assert_eq!(before.task["status"], "review");
    assert!(before.files.contains_key(&fx.worktree.join("src/feat.rs")));
    assert!(before.locks.iter().any(|l| l.2.as_deref() == Some("T001")));

    let err = tasks::approve(&mut fx.store, Some("mm"), "T001", Some("LGTM"))
        .expect_err("mastermind approval must be refused")
        .to_string();
    assert!(err.contains(&format!("'{policy}'")), "must name the policy: {err}");
    assert!(err.contains("Review view"), "must say where to approve: {err}");
    assert!(err.contains("gary tui"), "must name the TUI: {err}");
    assert!(err.contains("Desktop App"), "must name the desktop app: {err}");
    assert!(
        !err.contains("mastermind_approve") && !err.contains("gary config"),
        "must not suggest changing the policy: {err}"
    );
    assert_eq!(snapshot(&fx), before, "a refused approval must change nothing");

    let done = tasks::approve(&mut fx.store, None, "T001", Some("ok")).expect("human approval");
    assert_eq!(done.status, "done");
    assert!(fx.repo.path().join("src/feat.rs").exists(), "human approval must merge");
    assert_ne!(git(fx.repo.path(), &["rev-parse", "HEAD"]), before.head);
    assert!(!fx.worktree.exists());
}

#[test]
fn default_config_refuses_mastermind_approval() {
    // No workflow config saved at all: the default is tui_gate.
    assert_refused_then_human_merges(task_in_review(), "tui_gate");
}

#[test]
fn tui_gate_refuses_mastermind_approval() {
    let fx = task_in_review();
    set_policy(&fx.store, "tui_gate");
    assert_refused_then_human_merges(fx, "tui_gate");
}

#[test]
fn unknown_policy_refuses_mastermind_approval() {
    let fx = task_in_review();
    set_policy(&fx.store, "auto_merge");
    assert_refused_then_human_merges(fx, "auto_merge");
}

#[test]
fn near_miss_and_empty_policies_refuse_mastermind_approval() {
    let mut fx = task_in_review();
    let before = snapshot(&fx);
    for policy in ["", " ", "Mastermind_Approve", "mastermind_approve ", "mastermind"] {
        set_policy(&fx.store, policy);
        let err = tasks::approve(&mut fx.store, Some("mm"), "T001", None)
            .expect_err("only the exact value may allow mastermind approval")
            .to_string();
        assert!(err.contains(&format!("'{policy}'")), "policy={policy:?} err={err}");
        assert_eq!(snapshot(&fx), before, "policy={policy:?}");
    }
}

#[test]
fn unreadable_config_refuses_mastermind_approval() {
    let mut fx = task_in_review();
    let before = snapshot(&fx);
    fx.store
        .set_meta(config::WORKFLOW_CONFIG_META_KEY, "{\"merge_policy\":\"mastermind_approve\"")
        .unwrap();
    let err = tasks::approve(&mut fx.store, Some("mm"), "T001", None)
        .expect_err("a broken config must fail closed");
    assert!(err.to_string().contains("Review view"), "err={err}");
    assert_eq!(snapshot(&fx), before);
}

#[test]
fn mastermind_approve_policy_allows_mastermind_approval() {
    let mut fx = task_in_review();
    set_policy(&fx.store, "mastermind_approve");
    let done = tasks::approve(&mut fx.store, Some("mm"), "T001", Some("LGTM")).unwrap();
    assert_eq!(done.status, "done");
    assert!(fx.repo.path().join("src/feat.rs").exists());
}

#[test]
fn worker_session_is_refused_under_every_policy() {
    let mut fx = task_in_review();
    let before = snapshot(&fx);
    for policy in ["tui_gate", "mastermind_approve"] {
        set_policy(&fx.store, policy);
        let err = tasks::approve(&mut fx.store, Some("w1"), "T001", None)
            .expect_err("workers can never approve");
        assert!(err.to_string().contains("mastermind"), "policy={policy} err={err}");
        assert_eq!(snapshot(&fx), before, "policy={policy}");
    }
}
