//! Tasks that change the same files must not be started side by side, and the
//! dashboards must say what each task needs next.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gary::core::brief::{self, TaskStage};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, TaskInput};
use gary::store::{Store, StoreMode};
use gary::tui::app::{AppState, Modal, Tab};
use gary::tui::theme::TuiConfig;
use gary::tui::{handle_key, ui};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Fixture {
    store: Store,
    repo: TempDir,
    data: TempDir,
    _guard: MutexGuard<'static, ()>,
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(dir).args(args).output().expect("git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn task(id: &str, depends_on: &[&str], modules: &[&str]) -> TaskInput {
    TaskInput {
        task_id: Some(id.into()),
        title: format!("Task {id}"),
        acceptance_criteria: "it compiles".into(),
        depends_on: depends_on.iter().map(ToString::to_string).collect(),
        modules: modules.iter().map(ToString::to_string).collect(),
        ..Default::default()
    }
}

impl Fixture {
    /// T001 owns `src/`, T002 one file inside it, T003 is independent, T004 waits for T003.
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialized by ENV_LOCK across tests in this binary.
        unsafe {
            std::env::set_var("GARY_DATA_DIR", data.path());
            std::env::set_var("GARY_HOME_DIR", data.path());
        }
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Gary Test"]);
        git(root, &["config", "user.email", "gary@example.com"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "pub fn a() {}\n").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-m", "init"]);

        let mut store = Store::init(root, StoreMode::Global).unwrap();
        let pid = std::process::id();
        for (id, role) in [("mm", Role::Mastermind), ("w1", Role::Worker), ("w2", Role::Worker)] {
            sessions::create_session(&mut store, id, "codex-cli", "1.0", pid, 1, None).unwrap();
            sessions::register(&mut store, id, role, "sonnet", false).unwrap();
        }
        let plan = vec![
            task("T001", &[], &["src/"]),
            task("T002", &[], &["src/a.rs"]),
            task("T003", &[], &["docs/x.md"]),
            task("T004", &["T003"], &["docs/y.md"]),
        ];
        tasks::plan_tasks(&mut store, "mm", plan, vec![]).unwrap();
        Self { store, repo, data, _guard: guard }
    }

    fn stage(&self, id: &str) -> TaskStage {
        let all = brief::list_tasks(&self.store.conn).unwrap();
        brief::task_stage(all.iter().find(|t| t.task_id == id).unwrap(), &all)
    }

    fn status(&self, id: &str) -> String {
        brief::get_task(&self.store.conn, id).unwrap().unwrap().status
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(self.repo.path())
            .env("GARY_DATA_DIR", self.data.path())
            .env("GARY_HOME_DIR", self.data.path())
            .args(args)
            .output()
            .unwrap()
    }

    fn app(self) -> (AppState, TempDir, TempDir, MutexGuard<'static, ()>) {
        let app = AppState::new_with_config(self.store, TuiConfig::default()).unwrap();
        (app, self.repo, self.data, self._guard)
    }
}

fn screen(app: &AppState, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| ui::draw(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
        .collect()
}

fn press(app: &mut AppState, code: KeyCode) {
    handle_key(app, KeyEvent::new(code, KeyModifiers::NONE));
}

#[test]
fn a_wave_names_the_tasks_that_share_files() {
    let fx = Fixture::new();
    let all = brief::list_tasks(&fx.store.conn).unwrap();
    let waves = brief::compute_execution_waves(&all, 4);
    assert_eq!(waves[0].overlaps.len(), 1);
    let overlap = &waves[0].overlaps[0];
    assert_eq!((overlap.task_a.as_str(), overlap.task_b.as_str()), ("T001", "T002"));
    assert_eq!(overlap.modules, ["src/a.rs"]);

    // T003 is still independent, so the wave stays parallel. Two sharing tasks alone are not.
    assert_eq!(waves[0].mode, "parallel");
    let sharing: Vec<_> = all.into_iter().filter(|t| t.task_id < "T003".to_string()).collect();
    assert_eq!(brief::compute_execution_waves(&sharing, 4)[0].mode, "serial");
}

#[test]
fn starter_prompts_only_call_independent_tasks_safe() {
    let fx = Fixture::new();
    let prompt = brief::build_starter_prompt(&fx.store, "T001").unwrap().prompt_text;
    let line = |start: &str| {
        prompt.lines().find(|l| l.contains(start)).unwrap_or_else(|| panic!("{start}: {prompt}"))
    };
    assert!(line("Not alongside").contains("T002"));
    assert!(line("safe alongside").contains("T003"));
    assert!(!line("safe alongside").contains("T002"));
}

#[test]
fn claiming_skips_tasks_that_share_files_with_running_ones() {
    let mut fx = Fixture::new();
    tasks::claim_task(&mut fx.store, "w1", Some("T001")).unwrap();
    assert_eq!(fx.stage("T001"), TaskStage::InProgress);
    assert_eq!(fx.stage("T002"), TaskStage::Waiting);
    assert_eq!(fx.stage("T003"), TaskStage::Ready);
    assert_eq!(fx.stage("T004"), TaskStage::Waiting);
    assert!(!brief::build_starter_prompt(&fx.store, "T002").unwrap().can_start_now);

    let picked = tasks::claim_task(&mut fx.store, "w2", None).unwrap();
    assert_eq!(picked.task.task_id, "T003");
    assert!(picked.overlap_warning.is_none());
}

#[test]
fn claiming_an_overlapping_task_by_name_warns() {
    let mut fx = Fixture::new();
    tasks::claim_task(&mut fx.store, "w1", Some("T001")).unwrap();
    let claim = tasks::claim_task(&mut fx.store, "w2", Some("T002")).unwrap();
    assert!(claim.overlap_warning.unwrap().contains("T001"));
}

#[test]
fn a_claim_without_a_worktree_gives_the_task_back() {
    let mut fx = Fixture::new();
    // A non-empty folder in the way makes `git worktree add` fail.
    let blocked = fx.store.paths.worktrees_dir.join("T003");
    std::fs::create_dir_all(&blocked).unwrap();
    std::fs::write(blocked.join("notes.txt"), "mine").unwrap();
    let err = tasks::claim_task(&mut fx.store, "w1", Some("T003")).unwrap_err();
    assert!(err.to_string().contains("released"), "{err:#}");
    assert_eq!(fx.status("T003"), "ready");
    let session = sessions::get_session(&fx.store.conn, "w1").unwrap().unwrap();
    assert_eq!(session.current_task_id, None);

    std::fs::remove_dir_all(&blocked).unwrap();
    tasks::claim_task(&mut fx.store, "w1", Some("T003")).unwrap();
}

#[test]
fn an_empty_submission_needs_a_reason() {
    let mut fx = Fixture::new();
    tasks::claim_task(&mut fx.store, "w1", Some("T003")).unwrap();
    let err = tasks::submit(&mut fx.store, "w1", "T003", None).unwrap_err();
    assert!(err.to_string().contains("no changes"), "{err:#}");
    assert_eq!(fx.status("T003"), "in_progress");
    tasks::submit(&mut fx.store, "w1", "T003", Some("already documented")).unwrap();
    assert_eq!(fx.status("T003"), "review");
}

#[test]
fn a_merged_task_cannot_be_started_over() {
    let mut fx = Fixture::new();
    fx.store.conn.execute("UPDATE tasks SET status = 'done' WHERE task_id = 'T003'", []).unwrap();
    assert!(tasks::rethink(&mut fx.store, Some("T003"), "again").is_err());
    assert_eq!(fx.status("T003"), "done");
}

#[test]
fn the_command_line_explains_mistakes() {
    let fx = Fixture::new();
    let text = |o: &Output| {
        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    };
    let watch = fx.cli(&["watch", "--events", "reveiw"]);
    assert!(!watch.status.success());
    assert!(text(&watch).contains("unknown event 'reveiw'"), "{}", text(&watch));

    let known = fx.cli(&["ask", "T003"]);
    assert!(known.status.success() && text(&known).contains("Task T003"), "{}", text(&known));
    let missing = fx.cli(&["ask", "T999"]);
    assert!(!missing.status.success());
    assert!(text(&missing).contains("task 'T999' not found"), "{}", text(&missing));
}

#[test]
fn the_dashboard_says_what_needs_you() {
    let mut fx = Fixture::new();
    tasks::claim_task(&mut fx.store, "w1", Some("T001")).unwrap();
    tasks::claim_task(&mut fx.store, "w2", Some("T003")).unwrap();
    tasks::submit(&mut fx.store, "w2", "T003", Some("Docs were already there")).unwrap();
    let (mut app, _repo, _data, _guard) = fx.app();

    let home = screen(&app, 140, 40);
    assert!(home.contains("T003 to review (press 4)"), "{home}");
    assert!(home.contains("SUBMITTED"), "{home}");

    app.tab = Tab::Board;
    let order: Vec<_> = app.ordered_board_tasks().iter().map(|t| t.task_id.clone()).collect();
    assert_eq!(order, ["T003", "T001", "T002", "T004"]);
    app.selected_board = 2;
    let board = screen(&app, 140, 40);
    assert!(board.contains("changes the same files as T001"), "{board}");

    app.tab = Tab::Gate;
    let review = screen(&app, 140, 40);
    assert!(review.contains("Done when: it compiles"), "{review}");
    assert!(review.contains("Docs were already there"), "{review}");
}

#[test]
fn help_scrolls_to_its_last_line_on_a_small_terminal() {
    let (mut app, _repo, _data, _guard) = Fixture::new().app();
    press(&mut app, KeyCode::Char('?'));
    assert!(!screen(&app, 80, 24).contains("Switch project"));
    for _ in 0..40 {
        press(&mut app, KeyCode::Down);
        screen(&app, 80, 24);
    }
    let end = screen(&app, 80, 24);
    assert!(end.contains("NO_COLOR=1"), "{end}");
    let Modal::Help { scroll: bottom } = app.modal else { panic!("help closed") };
    press(&mut app, KeyCode::Up);
    assert!(matches!(app.modal, Modal::Help { scroll } if scroll + 1 == bottom));
    press(&mut app, KeyCode::Esc);
    assert!(matches!(app.modal, Modal::None));
}
