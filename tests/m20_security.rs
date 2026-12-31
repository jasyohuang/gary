//! Leaked keys and serious flaws can't be committed, submitted or merged, unless a person
//! decides so.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, TaskInput};
use gary::security::gate::Override;
use gary::security::store::{self as findings, AiFinding};
use gary::security::{Finding, overview};
use gary::store::{Store, StoreMode};
use gary::worktree;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV: [&str; 2] = ["GARY_DATA_DIR", "GARY_HOME_DIR"];

const INJECTION: &str = "def find(cur, name):\n    cur.execute(f\"SELECT * FROM users WHERE name = '{name}'\")\n";
const SAFE: &str = "def find(cur, name):\n    cur.execute(\"SELECT * FROM users WHERE name = %s\", (name,))\n";

/// Put together here, so that no text in this file looks like a key.
fn key_line() -> String {
    format!("TOKEN = \"glpat-{}\"\n", "Ab3dEf7hIj9kLm2nOp4q")
}

/// A repo with one Python file, and T001 claimed by a worker.
struct Fixture {
    store: Store,
    wt: PathBuf,
    repo: TempDir,
    prev: Vec<Option<OsString>>,
    _dirs: Vec<TempDir>,
    _guard: MutexGuard<'static, ()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for (key, val) in ENV.iter().zip(&self.prev) {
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

fn git_out(dir: &Path, args: &[&str]) -> Output {
    Command::new("git").current_dir(dir).args(args).output().expect("git")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_out(dir, args);
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

impl Fixture {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = ENV.iter().map(std::env::var_os).collect();
        let dirs: Vec<TempDir> = ENV.iter().map(|_| tempfile::tempdir().unwrap()).collect();
        for (key, dir) in ENV.iter().zip(&dirs) {
            // SAFETY: serialized by ENV_LOCK across tests in this binary.
            unsafe { std::env::set_var(key, dir.path()) };
        }
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Gary Test"]);
        git(root, &["config", "user.email", "gary@example.com"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(root.join("old.py"), INJECTION.replace("find", "old")).unwrap();
        std::fs::write(root.join("docs/BLUEPRINT.md"), "# App\n## 9. Security needs\n- Only the owner sees a note\n").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-m", "init"]);

        let mut store = Store::init(root, StoreMode::Global).unwrap();
        let pid = std::process::id();
        for (id, role) in [("mm", Role::Mastermind), ("w1", Role::Worker)] {
            sessions::create_session(&mut store, id, "claude-code", "1.0", pid, 1, None).unwrap();
            sessions::register(&mut store, id, role, "opus", false).unwrap();
        }
        let task = TaskInput {
            task_id: Some("T001".into()),
            title: "Search users in the database".into(),
            modules: vec!["users.py".into()],
            ..Default::default()
        };
        tasks::plan_tasks(&mut store, "mm", vec![task], vec![]).unwrap();
        let claimed = tasks::claim_task(&mut store, "w1", Some("T001")).unwrap();
        assert!(claimed.security_rules.iter().any(|r| r.contains("query parameters")), "{:?}", claimed.security_rules);
        assert_eq!(claimed.security_needs, ["Only the owner sees a note"]);
        // claim_task installs current_exe() (this test binary), so point the hook back at gary.
        worktree::install_hook_with_bin(&store.paths, Path::new(env!("CARGO_BIN_EXE_gary"))).unwrap();
        Self { wt: PathBuf::from(claimed.worktree_path), store, repo, prev, _dirs: dirs, _guard: guard }
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.wt.join(name), text).unwrap();
    }

    fn submit(&mut self) -> Result<(), String> {
        tasks::submit(&mut self.store, "w1", "T001", None).map(drop).map_err(|e| format!("{e:#}"))
    }

    fn status(&self) -> String {
        brief::get_task(&self.store.conn, "T001").unwrap().unwrap().status
    }

    fn found(&self) -> Vec<Finding> {
        findings::task_findings(&self.store.conn, "T001").unwrap()
    }

    fn set(&self, change: impl FnOnce(&mut WorkflowConfig)) {
        let mut cfg = config::load_workflow_config(&self.store.conn);
        change(&mut cfg);
        config::save_workflow_config(&self.store, &cfg).unwrap();
    }

    /// In review with one serious problem, which was submitted while Gary only warned.
    fn in_review_with_problem() -> Self {
        let mut fx = Self::new();
        fx.write("users.py", INJECTION);
        fx.set(|c| c.security_policy = "warn".into());
        fx.submit().unwrap();
        fx.set(|c| c.security_policy = "block".into());
        fx
    }

    fn merged(&self) -> bool {
        self.repo.path().join("users.py").exists()
    }
}

#[test]
fn a_commit_with_a_key_is_stopped_and_the_key_is_not_repeated() {
    let mut fx = Fixture::new();
    fx.write("users.py", &key_line());
    git(&fx.wt, &["add", "-A"]);
    let out = git_out(&fx.wt, &["commit", "-m", "x"]);
    let text = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(!out.status.success());
    assert!(text.contains("users.py:1") && text.contains("gary security ignore"), "{text}");
    assert!(!text.contains("Ab3dEf7h"), "{text}");

    // Also when the database can't be found. It is not moved away, because Windows
    // refuses that while the store is open.
    let nowhere = tempfile::tempdir().unwrap();
    let out = Command::new("git")
        .current_dir(&fx.wt)
        .env("GARY_DATA_DIR", nowhere.path())
        .args(["commit", "-m", "x"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && text.contains("users.py:1"), "{text}");

    // Submitting commits too.
    let err = fx.submit().unwrap_err();
    assert!(err.contains("users.py:1") && !err.contains("Ab3dEf7h"), "{err}");

    // A person can see and ignore a false alarm.
    let id = fx.found()[0].finding_id.clone();
    findings::ignore_by_person(&mut fx.store, &id, "made up").unwrap();
    git(&fx.wt, &["commit", "-m", "x"]);
    fx.submit().unwrap();
}

#[test]
fn a_serious_problem_is_sent_back_to_the_worker() {
    let mut fx = Fixture::new();
    fx.write("users.py", INJECTION);
    let err = fx.submit().unwrap_err();
    assert!(err.contains("1 serious security problem") && err.contains("users.py:2"), "{err}");
    assert!(!err.contains("old.py"), "what was there before is not the task's: {err}");
    assert_eq!(fx.status(), "in_progress");
    fx.write("users.py", SAFE);
    fx.submit().unwrap();
    assert_eq!(fx.status(), "review");
    assert!(fx.found().is_empty());
}

#[test]
fn a_key_that_was_committed_and_removed_again_still_counts() {
    let mut fx = Fixture::new();
    fx.write("users.py", &key_line());
    git(&fx.wt, &["add", "-A"]);
    git(&fx.wt, &["commit", "--no-verify", "-m", "one"]);
    fx.write("users.py", SAFE);
    let err = fx.submit().unwrap_err();
    assert!(err.contains("earlier commit") && err.contains("git reset --soft"), "{err}");
    let base = git(&fx.wt, &["merge-base", "HEAD", "main"]);
    git(&fx.wt, &["reset", "--soft", &base]);
    fx.submit().unwrap();
}

#[test]
fn only_a_person_with_a_reason_merges_a_serious_problem() {
    let mut fx = Fixture::in_review_with_problem();
    fx.set(|c| c.merge_policy = "mastermind_approve".into());
    let ids: Vec<String> = fx.found().iter().map(|f| f.finding_id.clone()).collect();
    assert_eq!(ids.len(), 1);
    let ok = Override { reason: "only used offline", finding_ids: &ids };
    let no_reason = Override { reason: " ", finding_ids: &ids };
    let unseen = Override { reason: "fine", finding_ids: &[] };
    for (who, accepted, says) in [
        (Some("mm"), None, "Only a person"),
        (Some("mm"), Some(&ok), "Only a person"),
        (None, None, "giving a reason"),
        (None, Some(&no_reason), "say why"),
        (None, Some(&unseen), "other problems"),
    ] {
        let err = tasks::approve_with_override(&mut fx.store, who, "T001", None, accepted).unwrap_err().to_string();
        assert!(err.contains(says), "{says}: {err}");
        assert!(!fx.merged() && fx.status() == "review");
    }
    tasks::approve_with_override(&mut fx.store, None, "T001", None, Some(&ok)).unwrap();
    assert!(fx.merged());
    let kept = fx.store.get_meta("security_override:T001").unwrap();
    assert_eq!(kept.as_deref(), Some("only used offline"));

    // The project's list knows it now, and that it came from this task.
    let seen = overview::load(&fx.store.conn, fx.repo.path());
    let by_file = |name: &str| seen.findings.iter().find(|f| f.file_path == name).unwrap();
    assert_eq!(by_file("users.py").task_id.as_deref(), Some("T001"));
    assert!(!by_file("users.py").from_before);
    assert!(by_file("old.py").from_before && by_file("old.py").task_id.is_none());
    assert_eq!(seen.needs, ["Only the owner sees a note"]);
}

#[test]
fn an_ai_review_can_stop_the_merge_and_a_new_submission_clears_it() {
    let mut fx = Fixture::new();
    fx.write("users.py", SAFE);
    fx.submit().unwrap();
    let ai = |severity: &str| AiFinding {
        title: "Anyone can read every note".into(),
        severity: severity.into(),
        file_path: "users.py".into(),
        line: Some(2),
        detail: "The owner is never checked.".into(),
    };
    assert!(tasks::record_security_review(&mut fx.store, "w1", "T001", "", &[]).is_err());
    assert!(tasks::record_security_review(&mut fx.store, "mm", "T001", "", &[ai("critical")]).is_err());
    tasks::record_security_review(&mut fx.store, "mm", "T001", "", &[ai("must_fix")]).unwrap();
    let queue = tasks::sync_state(&mut fx.store, "mm").unwrap().review_queue;
    assert!(queue[0].security_reviewed && queue[0].security_findings[0].contains("Anyone can read"));
    let err = tasks::approve(&mut fx.store, None, "T001", None).unwrap_err().to_string();
    assert!(err.contains("Anyone can read every note"), "{err}");

    tasks::reject(&mut fx.store, None, "T001", "check the owner").unwrap();
    let again = tasks::claim_task(&mut fx.store, "w1", Some("T001")).unwrap();
    assert!(again.security_findings[0].contains("Anyone can read"), "{:?}", again.security_findings);
    fx.write("users.py", &format!("{SAFE}# owner checked\n"));
    fx.submit().unwrap();
    assert!(fx.found().is_empty());
    tasks::approve(&mut fx.store, None, "T001", None).unwrap();
}

#[test]
fn the_project_list_follows_the_code() {
    let mut fx = Fixture::new();
    overview::run_check(&mut fx.store).unwrap();
    let root = fx.repo.path().to_path_buf();
    let ids = |fx: &Fixture| -> Vec<String> {
        overview::load(&fx.store.conn, &root).findings.iter().map(|f| f.finding_id.clone()).collect()
    };
    let first = ids(&fx);
    assert_eq!(first.len(), 1);
    // Moving a line down keeps it, with its reason.
    findings::ignore_by_person(&mut fx.store, &first[0][..6], "known").unwrap();
    std::fs::write(root.join("old.py"), format!("import os\n\n{}", INJECTION.replace("find", "old"))).unwrap();
    overview::run_check(&mut fx.store).unwrap();
    let seen = overview::load(&fx.store.conn, &root);
    assert_eq!((seen.findings[0].line, seen.findings[0].ignored_reason.as_deref()), (Some(4), Some("known")));
    assert_eq!((seen.open(), seen.ignored(), seen.blocking()), (0, 1, 0));

    std::fs::write(root.join("old.py"), SAFE).unwrap();
    // Not tracked and not ignored: one `git add -A` away from being published.
    std::fs::write(root.join(".env"), "DB_PASSWORD=hunter22\n").unwrap();
    overview::run_check(&mut fx.store).unwrap();
    let seen = overview::load(&fx.store.conn, &root);
    assert_eq!(seen.fixed_count, 1);
    assert_eq!(seen.findings.len(), 1);
    assert_eq!(seen.findings[0].file_path, ".env");
    std::fs::write(root.join(".gitignore"), ".env\n").unwrap();
    overview::run_check(&mut fx.store).unwrap();
    assert!(ids(&fx).is_empty());
}

#[test]
fn ignoring_needs_a_terminal() {
    let mut fx = Fixture::new();
    overview::run_check(&mut fx.store).unwrap();
    let id = overview::load(&fx.store.conn, fx.repo.path()).findings[0].finding_id.clone();
    let gary = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gary")).arg("--repo").arg(fx.repo.path()).args(args).output().unwrap()
    };
    let out = gary(&["security", "ignore", &id, "--reason", "fine"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("person"));
    assert_eq!(overview::load(&fx.store.conn, fx.repo.path()).ignored(), 0);

    assert_eq!(gary(&["security", "--check"]).status.code(), Some(1));
    let out = gary(&["security", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["findings"][0]["finding_id"], id.as_str());
    let out = gary(&["security", "--task", "T001"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("found nothing"));
}

#[test]
fn the_terminal_view_stops_a_merge_and_ignores_with_a_reason() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use gary::tui::app::{AppState, Modal, Tab};
    use gary::tui::{handle_key, ui};
    use ratatui::{Terminal, backend::TestBackend};

    let f = Fixture::in_review_with_problem();
    let mut app = AppState::new(Store::open(f.repo.path()).unwrap()).unwrap();
    let press = |app: &mut AppState, code| handle_key(app, KeyEvent::new(code, KeyModifiers::NONE));
    let draw = |app: &AppState, w: u16, h: u16| {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|frame| ui::draw(frame, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n").collect::<String>()
    };
    let type_in = |app: &mut AppState, text: &str| text.chars().for_each(|c| press(app, KeyCode::Char(c)));

    // Never checked is not the same as safe.
    press(&mut app, KeyCode::Char('6'));
    assert_eq!(app.tab, Tab::Security);
    press(&mut app, KeyCode::Char('c'));
    let screen = draw(&app, 140, 40);
    for text in ["Must fix", "database query", "What was checked", "The running app", "Only the owner sees a note"] {
        assert!(screen.contains(text), "no {text:?} in\n{screen}");
    }

    // Both problems are listed: the old one of the project and the new one of the task.
    let open = |app: &AppState| app.filtered_findings().iter().filter(|x| x.is_blocking()).count();
    assert_eq!(open(&app), 2);
    press(&mut app, KeyCode::Char('e'));
    assert!(matches!(app.modal, Modal::IgnoreFinding { .. }));
    press(&mut app, KeyCode::Enter);
    assert_eq!(open(&app), 2, "a reason is needed");
    type_in(&mut app, "sample");
    draw(&app, 46, 14);
    press(&mut app, KeyCode::Enter);
    assert_eq!(open(&app), 1);
    let ignored = app.filtered_findings().iter().position(|x| x.ignored_reason.is_some()).unwrap();
    app.selected_security = ignored;
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(open(&app), 2);

    // Merging asks for a reason instead of `y`.
    press(&mut app, KeyCode::Char('4'));
    assert!(draw(&app, 140, 40).contains("Must fix"));
    press(&mut app, KeyCode::Char('M'));
    assert!(matches!(app.modal, Modal::MergeAnyway { .. }), "{:?}", app.modal);
    let status = |f: &Fixture| brief::get_task(&f.store.conn, "T001").unwrap().unwrap().status;
    press(&mut app, KeyCode::Enter);
    assert_eq!(status(&f), "review");
    type_in(&mut app, "demo only");
    draw(&app, 46, 14);
    press(&mut app, KeyCode::Enter);
    assert_eq!(status(&f), "done");

    for tab in ['4', '6'] {
        press(&mut app, KeyCode::Char(tab));
        for (w, h) in [(46, 14), (72, 20), (90, 24), (200, 60)] {
            draw(&app, w, h);
        }
    }
}
