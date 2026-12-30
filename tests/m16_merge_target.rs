//! Approving a task must merge only into the branch the task started from.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use gary::tui::app::{AppState, Tab};
use gary::tui::theme::TuiConfig;
use gary::tui::{handle_key, ui};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tempfile::TempDir;

const RECORD_KEY: &str = "base_branch:T001";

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

struct Fixture {
    store: Store,
    repo: TempDir,
    _env: TempEnv,
}

impl Fixture {
    /// A repo with branches `main`, `other` and `release/1.4`, `start` checked out (any
    /// `git checkout` arguments), and task T001 planned but not claimed yet.
    fn planned(start: &[&str]) -> Self {
        let env = TempEnv::new();
        let repo = tempfile::tempdir().expect("repo tempdir");
        let root = repo.path();
        git(root, &["init"]);
        git(root, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(root, &["config", "user.name", "Gary Test"]);
        git(root, &["config", "user.email", "gary@example.com"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub fn core_fn() {}\n").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-m", "init"]);
        git(root, &["branch", "other"]);
        git(root, &["branch", "release/1.4"]);

        let mut store = Store::init(root, StoreMode::Global).expect("init");
        git(root, &[&["checkout", "-q"], start].concat());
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
                spec: "Add one file.".into(),
                acceptance_criteria: "The file exists.".into(),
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
        Self { store, repo, _env: env }
    }

    /// Like `planned`, with T001 implemented and waiting in `review`.
    fn in_review(start: &[&str]) -> Self {
        let mut fx = Self::planned(start);
        fx.claim();
        fx.submit();
        fx
    }

    fn root(&self) -> &Path {
        self.repo.path()
    }

    fn worktree(&self) -> PathBuf {
        self.store.paths.worktrees_dir.join("T001")
    }

    fn checkout(&self, args: &[&str]) {
        git(self.root(), &[&["checkout", "-q"], args].concat());
    }

    fn rev(&self, name: &str) -> String {
        git(self.root(), &["rev-parse", name])
    }

    fn claim(&mut self) {
        tasks::claim_task(&mut self.store, "w1", Some("T001")).expect("claim");
    }

    fn submit(&mut self) {
        std::fs::write(self.worktree().join("src/feat.rs"), "pub fn feat() {}\n").unwrap();
        tasks::submit(&mut self.store, "w1", "T001", Some("done")).expect("submit");
    }

    fn abandon(&mut self) {
        tasks::log_checkpoint(&mut self.store, "w1", "T001", "abandoned", "stop", None, None)
            .expect("abandon");
    }

    fn record(&self) -> Option<String> {
        self.store.get_meta(RECORD_KEY).unwrap()
    }

    fn set_policy(&self, policy: &str) {
        let cfg = WorkflowConfig { merge_policy: policy.into(), ..Default::default() };
        config::save_workflow_config(&self.store, &cfg).unwrap();
    }

    fn snapshot(&self) -> Snapshot {
        let mut files = BTreeMap::new();
        collect_files(&self.worktree(), &mut files);
        let rows = |sql: &str| -> Vec<String> {
            let mut stmt = self.store.conn.prepare(sql).unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.map(Result::unwrap).collect()
        };
        let task = brief::get_task(&self.store.conn, "T001").unwrap().unwrap();
        Snapshot {
            task: serde_json::to_value(task).unwrap(),
            head_file: std::fs::read_to_string(self.root().join(".git/HEAD")).unwrap(),
            refs: git(self.root(), &["for-each-ref"]),
            root_status: git(self.root(), &["status", "--porcelain"]),
            worktrees: git(self.root(), &["worktree", "list", "--porcelain"]),
            files,
            locks: rows("SELECT lock_id || ':' || module_path || ':' || task_id FROM locks"),
            meta: rows("SELECT key || '=' || value FROM meta ORDER BY key"),
        }
    }

    /// Both a human and an authorized mastermind are refused, and nothing changes.
    fn assert_refused(&mut self, names: &[&str]) {
        self.set_policy("mastermind_approve");
        let before = self.snapshot();
        assert_eq!(before.task["status"], "review");
        assert!(before.files.contains_key(&self.worktree().join("src/feat.rs")));
        assert_eq!(before.locks.len(), 1);
        for actor in [None, Some("mm")] {
            let err = tasks::approve(&mut self.store, actor, "T001", Some("LGTM"))
                .expect_err("approval into the wrong branch must be refused")
                .to_string();
            for name in names {
                assert!(err.contains(name), "must name {name}: {err}");
            }
            assert_eq!(self.snapshot(), before, "a refused approval must change nothing");
        }
    }

    fn assert_human_merges_into(&mut self, target: &str) {
        let before = self.rev(&format!("refs/heads/{target}"));
        let task_tip = self.rev("refs/heads/gary/T001");
        let done = tasks::approve(&mut self.store, None, "T001", None).expect("approve");
        assert_eq!(done.status, "done");
        assert_eq!(self.rev(&format!("refs/heads/{target}^1")), before);
        assert_eq!(self.rev(&format!("refs/heads/{target}^2")), task_tip);
        assert!(!self.worktree().exists());
    }
}

/// Everything a refused approval must leave alone.
#[derive(Debug, PartialEq)]
struct Snapshot {
    task: serde_json::Value,
    head_file: String,
    refs: String,
    root_status: String,
    worktrees: String,
    files: BTreeMap<PathBuf, Vec<u8>>,
    locks: Vec<String>,
    meta: Vec<String>,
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

#[test]
fn different_branch_is_refused_until_the_right_one_is_checked_out() {
    let mut fx = Fixture::in_review(&["main"]);
    fx.checkout(&["other"]);
    fx.assert_refused(&["'main'", "'other'"]);

    fx.checkout(&["main"]);
    let other = fx.rev("refs/heads/other");
    fx.assert_human_merges_into("main");
    assert_eq!(fx.rev("refs/heads/other"), other);
}

#[test]
fn detached_head_is_refused_until_the_right_branch_is_checked_out() {
    let mut fx = Fixture::in_review(&["main"]);
    // Same commit as main: only the missing branch name tells them apart.
    fx.checkout(&["--detach"]);
    fx.assert_refused(&["'main'", "detached HEAD"]);

    fx.checkout(&["main"]);
    fx.assert_human_merges_into("main");
}

#[test]
fn task_started_from_a_non_main_branch_merges_into_that_branch() {
    let mut fx = Fixture::planned(&["release/1.4"]);
    // A tag with the branch's name makes the short name ambiguous for git.
    git(fx.root(), &["tag", "release/1.4", "main"]);
    std::fs::write(fx.root().join("src/release.rs"), "pub fn release() {}\n").unwrap();
    git(fx.root(), &["add", "-A"]);
    git(fx.root(), &["commit", "-m", "release work"]);
    fx.claim();
    assert_eq!(fx.record().as_deref(), Some("release/1.4"));
    assert!(fx.worktree().join("src/release.rs").exists(), "must start from the branch tip");
    fx.submit();

    fx.checkout(&["main"]);
    fx.assert_refused(&["'release/1.4'", "'main'"]);

    fx.checkout(&["release/1.4"]);
    let main = fx.rev("refs/heads/main");
    fx.assert_human_merges_into("release/1.4");
    assert_eq!(fx.rev("refs/heads/main"), main);
}

#[test]
fn merge_policy_is_checked_before_the_branch() {
    let mut fx = Fixture::in_review(&["main"]);
    fx.checkout(&["other"]);
    let err = tasks::approve(&mut fx.store, Some("mm"), "T001", None).unwrap_err().to_string();
    assert!(err.contains("merge_policy"), "err={err}");
}

fn merge_toast(fx: Fixture) -> (String, Fixture) {
    let Fixture { store, repo, _env } = fx;
    let mut app = AppState::new(store).unwrap();
    app.confirm_merge("T001");
    let toast = app.active_toast().expect("toast").to_string();
    (toast, Fixture { store: app.store, repo, _env })
}

#[test]
fn toast_names_the_recorded_branch() {
    let (toast, fx) = merge_toast(Fixture::in_review(&["release/1.4"]));
    assert_eq!(toast, "Merged T001 into release/1.4");
    assert!(fx.root().join("src/feat.rs").exists());
}

#[test]
fn task_without_a_record_merges_as_before_and_shows_the_real_branch() {
    let fx = Fixture::in_review(&["main"]);
    // What a task created by an older Gary looks like.
    fx.store.conn.execute("DELETE FROM meta WHERE key = ?1", [RECORD_KEY]).unwrap();
    fx.checkout(&["other"]);
    let main = fx.rev("refs/heads/main");

    let (toast, fx) = merge_toast(fx);
    assert_eq!(toast, "Merged T001 into other");
    assert!(fx.root().join("src/feat.rs").exists());
    assert_eq!(fx.rev("refs/heads/main"), main);
    assert_eq!(fx.rev("refs/heads/other^2"), fx.rev("refs/heads/gary/T001"));
}

#[test]
fn merge_errors_without_a_record_name_the_real_branch() {
    let mut fx = Fixture::in_review(&["main"]);
    fx.store.conn.execute("DELETE FROM meta WHERE key = ?1", [RECORD_KEY]).unwrap();
    fx.checkout(&["other"]);
    std::fs::write(fx.root().join("src/lib.rs"), "dirty\n").unwrap();
    let err = tasks::approve(&mut fx.store, None, "T001", None).unwrap_err().to_string();
    assert!(err.contains("'other'"), "err={err}");
}

#[test]
fn task_created_on_a_detached_head_records_nothing() {
    let mut fx = Fixture::in_review(&["--detach", "main"]);
    assert_eq!(fx.record(), None);
    fx.checkout(&["other"]);
    fx.assert_human_merges_into("other");
}

#[test]
fn reclaiming_a_task_does_not_change_its_record() {
    let mut fx = Fixture::planned(&["main"]);
    fx.claim();
    assert_eq!(fx.record().as_deref(), Some("main"));
    fx.checkout(&["other"]);

    fx.claim(); // idempotent claim while still in progress
    assert_eq!(fx.record().as_deref(), Some("main"));

    fx.abandon();
    fx.claim();
    assert_eq!(fx.record().as_deref(), Some("main"), "abandoned");

    tasks::rethink(&mut fx.store, Some("T001"), "again").unwrap();
    fx.claim();
    assert_eq!(fx.record().as_deref(), Some("main"), "rethink");

    fx.submit();
    tasks::reject(&mut fx.store, None, "T001", "no").unwrap();
    fx.claim();
    assert_eq!(fx.record().as_deref(), Some("main"), "rejected");

    // The worktree is gone but the branch is still there, so it is attached again.
    fx.abandon();
    let wt = fx.worktree();
    git(fx.root(), &["worktree", "remove", "--force", wt.to_str().unwrap()]);
    fx.claim();
    assert!(wt.exists());
    assert_eq!(fx.record().as_deref(), Some("main"), "worktree recreated");
}

#[test]
fn recreated_task_branch_gets_a_new_record() {
    let mut fx = Fixture::planned(&["main"]);
    fx.claim();
    for (start, expected) in [(&["other"][..], Some("other")), (&["--detach"][..], None)] {
        fx.abandon();
        let wt = fx.worktree();
        git(fx.root(), &["worktree", "remove", "--force", wt.to_str().unwrap()]);
        git(fx.root(), &["branch", "-D", "gary/T001"]);
        fx.checkout(start);
        fx.claim();
        assert_eq!(fx.record().as_deref(), expected);
    }
}

/// Open the merge prompt with `M` and return the text inside its popup without whitespace,
/// so that a name wrapped over several rows can still be found.
fn merge_prompt(fx: Fixture, width: u16, height: u16) -> String {
    let Fixture { store, repo: _repo, _env } = fx;
    let mut app = AppState::new_with_config(store, TuiConfig::default()).unwrap();
    app.tab = Tab::Gate;
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('M'), KeyModifiers::SHIFT));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| ui::draw(f, &app)).unwrap();

    let buf = terminal.backend().buffer();
    let cell = |x: u16, y: u16| buf[(x, y)].symbol();
    let title = "Merge";
    let (left, top) = (0..height)
        .flat_map(|y| (0..width - title.len() as u16).map(move |x| (x, y)))
        .find(|&(x, y)| {
            cell(x, y) == "┏"
                && (0..title.len()).all(|i| cell(x + 2 + i as u16, y) == &title[i..=i])
        })
        .expect("the merge prompt must be open");
    let right = (left + 1..width).find(|&x| cell(x, top) == "┓").expect("right edge");
    let bottom = (top + 1..height).find(|&y| cell(left, y) == "┗").expect("bottom edge");
    (top + 1..bottom)
        .flat_map(|y| (left + 1..right).map(move |x| (x, y)))
        .map(|(x, y)| cell(x, y).trim())
        .collect()
}

fn assert_prompt(prompt: &str, target: &str) {
    for expected in [
        format!("Merge T001 (gary/T001) into {target}? [y/N]"),
        "git merge --no-ff".to_string(),
        "Press y to merge, or Enter / n / Esc to cancel.".to_string(),
    ] {
        let squeezed: String = expected.split_whitespace().collect();
        assert!(prompt.contains(&squeezed), "missing {expected:?} in {prompt:?}");
    }
}

#[test]
fn merge_prompt_names_the_recorded_branch() {
    let fx = Fixture::in_review(&["release/1.4"]);
    fx.checkout(&["other"]);
    assert_prompt(&merge_prompt(fx, 130, 40), "release/1.4");
}

#[test]
fn merge_prompt_without_a_record_names_the_checked_out_branch() {
    let fx = Fixture::in_review(&["main"]);
    fx.store.conn.execute("DELETE FROM meta WHERE key = ?1", [RECORD_KEY]).unwrap();
    fx.checkout(&["other"]);
    assert_prompt(&merge_prompt(fx, 130, 40), "other");
}

#[test]
fn merge_prompt_shows_a_long_branch_name_in_full() {
    let long = format!("feature/{}-end", "very-long-branch-name-".repeat(5));
    for (width, height) in [(130, 40), (80, 24), (60, 24)] {
        let fx = Fixture::in_review(&["-b", &long, "main"]);
        assert_prompt(&merge_prompt(fx, width, height), &long);
    }
}

#[test]
fn merge_prompt_fits_the_smallest_supported_terminal() {
    let fx = Fixture::in_review(&["release/1.4"]);
    assert_prompt(&merge_prompt(fx, ui::MIN_WIDTH, ui::MIN_HEIGHT), "release/1.4");
}

/// Commit a file on `main` that `other` lacks, then claim T001 from `main`.
fn claimed_after_a_commit_on_main() -> Fixture {
    let mut fx = Fixture::planned(&["main"]);
    std::fs::write(fx.root().join("src/main_only.rs"), "pub fn main_only() {}\n").unwrap();
    git(fx.root(), &["add", "-A"]);
    git(fx.root(), &["commit", "-m", "main work"]);
    fx.claim();
    fx
}

/// The diff that Review shows for the only task in review.
fn review_diff(fx: Fixture) -> (String, Fixture) {
    let Fixture { store, repo, _env } = fx;
    let mut app = AppState::new_with_config(store, TuiConfig::default()).unwrap();
    app.tab = Tab::Gate;
    app.ensure_selected_gate_diff();
    let lines = &app.diff_cache.get("T001").expect("diff of T001").lines;
    let text = lines.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    (text, Fixture { store: app.store, repo, _env })
}

fn assert_only_own_file(diff: &str) {
    assert!(diff.contains("src/feat.rs"), "the task's own file is missing: {diff:?}");
    assert!(!diff.contains("main_only"), "lists a commit the task did not make: {diff}");
}

fn last_diff_summary(fx: &Fixture, outcome: &str) -> String {
    let attempts = brief::list_attempts(&fx.store.conn, "T001").unwrap();
    let attempt = attempts.iter().rfind(|a| a.outcome == outcome).expect(outcome);
    attempt.diff_summary.clone().unwrap_or_default()
}

#[test]
fn review_diff_leaves_out_commits_of_the_base_branch() {
    let mut fx = claimed_after_a_commit_on_main();
    fx.submit();
    fx.checkout(&["other"]);
    assert_only_own_file(&review_diff(fx).0);
}

#[test]
fn saved_diff_summaries_leave_out_commits_of_the_base_branch() {
    let mut fx = claimed_after_a_commit_on_main();
    fx.checkout(&["other"]);
    fx.submit();
    assert_only_own_file(&last_diff_summary(&fx, "submitted"));
    tasks::reject(&mut fx.store, None, "T001", "no").unwrap();
    assert_only_own_file(&last_diff_summary(&fx, "rejected"));
    tasks::rethink(&mut fx.store, Some("T001"), "again").unwrap();
    assert_only_own_file(&last_diff_summary(&fx, "abandoned"));
}

#[test]
fn commits_of_the_base_branch_do_not_count_as_work_in_progress() {
    let mut fx = claimed_after_a_commit_on_main();
    fx.checkout(&["other"]);
    let state = tasks::sync_state(&mut fx.store, "mm").unwrap();
    assert_eq!(state.dirty_modules["T001"], Vec::<String>::new());
    let err = tasks::submit(&mut fx.store, "w1", "T001", None).unwrap_err().to_string();
    assert!(err.contains("has no changes"), "err={err}");
}

#[test]
fn review_diff_keeps_work_already_merged_into_the_checked_out_branch() {
    let mut fx = claimed_after_a_commit_on_main();
    fx.submit();
    fx.checkout(&["other"]);
    git(fx.root(), &["merge", "--no-ff", "--no-edit", "gary/T001"]);
    assert_only_own_file(&review_diff(fx).0);
}

#[test]
fn review_diff_without_a_usable_record_compares_with_the_checked_out_head() {
    for branch_deleted in [false, true] {
        let mut fx = claimed_after_a_commit_on_main();
        fx.submit();
        fx.checkout(&["other"]);
        if branch_deleted {
            git(fx.root(), &["branch", "-D", "main"]);
            assert_eq!(fx.record().as_deref(), Some("main"));
        } else {
            fx.store.conn.execute("DELETE FROM meta WHERE key = ?1", [RECORD_KEY]).unwrap();
        }
        let (diff, _fx) = review_diff(fx);
        assert!(diff.contains("src/feat.rs"), "branch_deleted={branch_deleted}: {diff:?}");
        assert!(diff.contains("src/main_only.rs"), "branch_deleted={branch_deleted}: {diff}");
    }
}

#[test]
fn review_diff_is_not_misled_by_a_tag_named_like_the_base_branch() {
    let mut fx = claimed_after_a_commit_on_main();
    fx.submit();
    fx.checkout(&["other"]);
    // Points at the commit before the one the task started from.
    git(fx.root(), &["tag", "main", "other"]);
    assert_only_own_file(&review_diff(fx).0);
}

#[test]
fn review_queue_says_what_was_asked_and_where_the_task_started() {
    let mut fx = Fixture::in_review(&["-b", "develop"]);
    let sync = tasks::sync_state(&mut fx.store, "mm").unwrap();

    let item = serde_json::to_value(&sync.review_queue[0]).unwrap();
    assert_eq!(item["spec"], "Add one file.");
    assert_eq!(item["acceptance_criteria"], "The file exists.");
    assert_eq!(item["base_branch"], "develop");

    let changed = serde_json::to_value(&sync.tasks_changed[0]).unwrap();
    assert!(changed.get("spec").is_none(), "only the review queue needs the full text: {changed}");
}

#[test]
fn claim_puts_the_long_code_context_last() {
    let mut fx = Fixture::planned(&["-b", "develop"]);
    let claim = tasks::claim_task(&mut fx.store, "w1", Some("T001")).unwrap();
    let text = serde_json::to_string(&claim).unwrap();
    let context = text.find("\"graph_slices\"").unwrap();
    for key in ["\"task\"", "\"base_branch\"", "\"attempts\"", "\"locks\""] {
        assert!(text.find(key).unwrap() < context, "{key} must come before graph_slices");
    }
}
