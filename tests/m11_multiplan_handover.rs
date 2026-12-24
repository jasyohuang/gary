use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use gary::core::config::{self, WorkflowConfig};
use gary::core::plan;
use gary::core::sessions::{self, RegisterOutcome, Role};
use gary::core::tasks::{self, TaskInput};
use gary::store::{Store, StoreMode};
use gary::tui::app::AppState;
use gary::tui::theme::TuiConfig;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use rusqlite::Connection;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn with_temp_repo<F: FnOnce(&Path, &Path, &Path)>(f: F) {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let data_dir = tempfile::tempdir().expect("data tempdir");
    let home_dir = tempfile::tempdir().expect("home tempdir");

    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(repo_dir.path())
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init"]);
    run_git(&["config", "user.name", "Gary Test"]);
    run_git(&["config", "user.email", "gary@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    std::fs::write(repo_dir.path().join("README.md"), "# test\n").unwrap();
    run_git(&["add", "-A"]);
    run_git(&["commit", "-m", "init"]);

    let prev_data = std::env::var_os("GARY_DATA_DIR");
    let prev_home = std::env::var_os("GARY_HOME_DIR");
    // SAFETY: serialized via ENV_LOCK across tests in this file.
    unsafe {
        std::env::set_var("GARY_DATA_DIR", data_dir.path());
        std::env::set_var("GARY_HOME_DIR", home_dir.path());
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f(repo_dir.path(), data_dir.path(), home_dir.path());
    }));
    unsafe {
        match prev_data {
            Some(v) => std::env::set_var("GARY_DATA_DIR", v),
            None => std::env::remove_var("GARY_DATA_DIR"),
        }
        match prev_home {
            Some(v) => std::env::set_var("GARY_HOME_DIR", v),
            None => std::env::remove_var("GARY_HOME_DIR"),
        }
    }
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

fn buffer_text(term: &Terminal<TestBackend>) -> String {
    let buf = term.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn auto_handover_when_previous_mastermind_plan_complete_or_handoff_logged() {
    with_temp_repo(|repo, _data, _home| {
        let mut store = Store::init(repo, StoreMode::Local).unwrap();
        config::save_workflow_config(
            &store,
            &WorkflowConfig { merge_policy: "mastermind_approve".into(), ..Default::default() },
        )
        .unwrap();
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm1", "claude-code", "1.0", pid, pid, None).unwrap();
        sessions::create_session(&mut store, "mm2", "codex-cli", "0.9", pid, pid, None).unwrap();
        sessions::create_session(&mut store, "wk1", "opencode", "1.0", pid, pid, None).unwrap();

        sessions::register_with_tui_gate(&mut store, "mm1", Role::Mastermind, "claude-opus-4", false, None)
            .unwrap();
        sessions::register(&mut store, "wk1", Role::Worker, "qwen3-coder", false).unwrap();

        let p1 = tasks::plan_tasks(
            &mut store,
            "mm1",
            vec![TaskInput {
                task_id: Some("T001".to_string()),
                title: "Initial feature".to_string(),
                spec: "Add hello.txt".to_string(),
                acceptance_criteria: "File exists".to_string(),
                depends_on: vec![],
                modules: vec!["hello.txt".to_string()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        assert_eq!(p1.plan_id, "P001");
        assert!(p1.created_new_plan);

        // While T001 is still unfinished and no handoff logged, mm2 WITHOUT force_takeover fails.
        let blocked = sessions::register_with_tui_gate(
            &mut store,
            "mm2",
            Role::Mastermind,
            "gpt-5",
            false,
            None,
        );
        assert!(blocked.is_err(), "active mid-flight mastermind must remain protected");

        // Worker claims, edits, submits T001 -> Mastermind approves -> Plan P001 completes.
        let claimed = tasks::claim_task(&mut store, "wk1", Some("T001")).unwrap();
        std::fs::write(std::path::Path::new(&claimed.worktree_path).join("hello.txt"), "hi\n")
            .unwrap();
        tasks::submit(&mut store, "wk1", "T001", Some("done")).unwrap();
        tasks::approve(&mut store, Some("mm1"), "T001", Some("looks good")).unwrap();

        // Now mm2 (different LLM app!) calls register_session WITHOUT force_takeover=true:
        // must automatically open a pending handover request for GUI/TUI confirmation.
        let out = sessions::register_with_tui_gate(
            &mut store,
            "mm2",
            Role::Mastermind,
            "gpt-5",
            false,
            None,
        )
        .unwrap();
        let req = match out {
            RegisterOutcome::PendingTakeover(r) => r,
            RegisterOutcome::Registered(_) => panic!("expected pending handover popup request"),
        };
        assert_eq!(req.current_session_id, "mm1");
        assert_eq!(req.challenger_session_id, "mm2");
        assert!(
            req.reason.to_ascii_lowercase().contains("completed"),
            "unexpected handover reason: {}",
            req.reason
        );

        // Approving in GUI/TUI transfers lease cleanly to mm2.
        let (approved, _sess) = sessions::approve_takeover(&mut store, req.request_id).unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(sessions::active_mastermind_count(&store.conn).unwrap(), 1);
        assert_eq!(
            sessions::get_session(&store.conn, "mm2").unwrap().unwrap().role,
            Role::Mastermind
        );
        assert_eq!(
            sessions::get_session(&store.conn, "mm1").unwrap().unwrap().role,
            Role::Unassigned
        );

        // Also verify handoff=true enables auto-handover even when a plan has unfinished tasks.
        tasks::plan_tasks(
            &mut store,
            "mm2",
            vec![TaskInput {
                task_id: Some("T002".to_string()),
                title: "Second feature".to_string(),
                spec: "Add second.txt".to_string(),
                acceptance_criteria: "File exists".to_string(),
                depends_on: vec![],
                modules: vec!["second.txt".to_string()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        tasks::sync_state_with_checkpoint(&mut store, "mm2", None, Some("handing off"), true)
            .unwrap();

        let out2 = sessions::register_with_tui_gate(
            &mut store,
            "mm1",
            Role::Mastermind,
            "claude-opus-4",
            false,
            None,
        )
        .unwrap();
        assert!(
            matches!(out2, RegisterOutcome::PendingTakeover(r) if r.reason.to_ascii_lowercase().contains("handoff")),
            "expected handoff pending request"
        );
    });
}

#[test]
fn multi_plan_auto_rollover_and_cli_plan_filter() {
    with_temp_repo(|repo, data, home| {
        let mut store = Store::init(repo, StoreMode::Local).unwrap();
        config::save_workflow_config(
            &store,
            &WorkflowConfig { merge_policy: "mastermind_approve".into(), ..Default::default() },
        )
        .unwrap();
        let pid = std::process::id();
        sessions::create_session(&mut store, "mm1", "claude-code", "1.0", pid, pid, None).unwrap();
        sessions::create_session(&mut store, "wk1", "opencode", "1.0", pid, pid, None).unwrap();
        sessions::register(&mut store, "mm1", Role::Mastermind, "claude-opus-4", false).unwrap();
        sessions::register(&mut store, "wk1", Role::Worker, "qwen3-coder", false).unwrap();

        // Plan 1
        let p1 = tasks::plan_tasks(
            &mut store,
            "mm1",
            vec![TaskInput {
                task_id: Some("T001".to_string()),
                title: "Build Plan 1 item".to_string(),
                spec: "Write p1.txt".to_string(),
                acceptance_criteria: "p1.txt exists".to_string(),
                depends_on: vec![],
                modules: vec!["p1.txt".to_string()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        assert_eq!(p1.plan_id, "P001");
        assert!(p1.created_new_plan);

        // Complete Plan 1 -> auto marks P001 completed
        let c1 = tasks::claim_task(&mut store, "wk1", Some("T001")).unwrap();
        std::fs::write(std::path::Path::new(&c1.worktree_path).join("p1.txt"), "one\n").unwrap();
        tasks::submit(&mut store, "wk1", "T001", Some("p1 done")).unwrap();
        tasks::approve(&mut store, Some("mm1"), "T001", None).unwrap();

        let plans_mid = plan::list_plans(&store.conn).unwrap();
        assert_eq!(plans_mid.len(), 1);
        assert_eq!(plans_mid[0].plan_id, "P001");
        assert_eq!(plans_mid[0].status, "completed");
        assert_eq!(plans_mid[0].percent_done, 100);

        // Same Mastermind plans a new feature -> auto-creates separate plan P002!
        let p2 = tasks::plan_tasks(
            &mut store,
            "mm1",
            vec![TaskInput {
                task_id: Some("T002".to_string()),
                title: "Build Plan 2 feature".to_string(),
                spec: "Write p2.txt".to_string(),
                acceptance_criteria: "p2.txt exists".to_string(),
                depends_on: vec![],
                modules: vec!["p2.txt".to_string()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        assert_eq!(p2.plan_id, "P002");
        assert!(p2.created_new_plan);
        assert_eq!(p2.waves.len(), 1);
        assert_eq!(p2.waves[0].wave_number, 1);

        let plans_after = plan::list_plans(&store.conn).unwrap();
        assert_eq!(plans_after.len(), 2);
        assert_eq!(plans_after[0].plan_id, "P002");
        assert_eq!(plans_after[0].status, "active");
        assert_eq!(plans_after[1].plan_id, "P001");
        assert_eq!(plans_after[1].status, "completed");

        // Completed worker indicator & no-wait claim_task error (when only T002 is unclaimed, claim T002 first)
        let wk_after_p1 = sessions::get_session(&store.conn, "wk1").unwrap().unwrap();
        assert!(wk_after_p1.is_completed_worker());
        assert_eq!(wk_after_p1.last_completed_task_id.as_deref(), Some("T001"));
        assert_eq!(wk_after_p1.completed_tasks_count, 1);

        // Render TUI Pulse and verify completed worker indicator appears
        let app = AppState::new_with_config(Store::open(repo).unwrap(), TuiConfig::default()).unwrap();
        let mut term = Terminal::new(TestBackend::new(110, 32)).unwrap();
        term.draw(|f| gary::tui::ui::draw(f, &app)).unwrap();
        let pulse_txt = buffer_text(&term);
        assert!(
            pulse_txt.contains("DONE") && pulse_txt.contains("done:T001"),
            "expected completed worker badge in TUI Pulse:\n{pulse_txt}"
        );

        // CLI `gary plan --plan P001 --json` and `--plan all --json`
        let bin = env!("CARGO_BIN_EXE_gary");
        let out_p1 = Command::new(bin)
            .env("GARY_DATA_DIR", data)
            .env("GARY_HOME_DIR", home)
            .args(["--repo", repo.to_str().unwrap(), "plan", "--plan", "P001", "--json"])
            .output()
            .unwrap();
        assert!(out_p1.status.success());
        let json_p1: serde_json::Value = serde_json::from_slice(&out_p1.stdout).unwrap();
        assert_eq!(json_p1["selected_plan_id"], "P001");
        assert_eq!(json_p1["summary"]["total"], 1);
        assert_eq!(json_p1["summary"]["done"], 1);

        let out_all = Command::new(bin)
            .env("GARY_DATA_DIR", data)
            .env("GARY_HOME_DIR", home)
            .args(["--repo", repo.to_str().unwrap(), "plan", "--plan", "all", "--json"])
            .output()
            .unwrap();
        assert!(out_all.status.success());
        let json_all: serde_json::Value = serde_json::from_slice(&out_all.stdout).unwrap();
        assert!(json_all["selected_plan_id"].is_null());
        assert_eq!(json_all["summary"]["total"], 2);

        // Claim & complete T002, then verify empty-queue message tells worker no need to wait
        let c2 = tasks::claim_task(&mut store, "wk1", Some("T002")).unwrap();
        std::fs::write(std::path::Path::new(&c2.worktree_path).join("p2.txt"), "two\n").unwrap();
        tasks::submit(&mut store, "wk1", "T002", Some("p2 done")).unwrap();
        let err = tasks::claim_task(&mut store, "wk1", None).unwrap_err();
        assert!(
            err.to_string().contains("does not need to wait"),
            "unexpected empty claim_task message: {err}"
        );
    });
}

#[test]
fn migration_v3_to_v4_backfills_legacy_plan_and_completed_workers() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("legacy.db");
    let mut conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        CREATE TABLE sessions (
            session_id TEXT PRIMARY KEY, client_name TEXT NOT NULL, client_version TEXT NOT NULL,
            model TEXT, pid INTEGER NOT NULL, ppid INTEGER NOT NULL,
            role TEXT NOT NULL DEFAULT 'unassigned',
            status TEXT NOT NULL DEFAULT 'connected',
            current_task_id TEXT NULL, started_at INTEGER NOT NULL, last_seen INTEGER NOT NULL,
            proc_start_time INTEGER NULL
        );
        CREATE TABLE tasks (
            task_id TEXT PRIMARY KEY, title TEXT NOT NULL, spec TEXT NOT NULL DEFAULT '',
            acceptance_criteria TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'ready',
            depends_on_json TEXT NOT NULL DEFAULT '[]', modules_json TEXT NOT NULL DEFAULT '[]',
            assigned_session_id TEXT NULL, worktree_path TEXT, branch_name TEXT,
            priority INTEGER NOT NULL DEFAULT 100, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
        );
        CREATE TABLE attempts (
            attempt_id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL,
            session_id TEXT NULL, model TEXT, outcome TEXT NOT NULL,
            summary TEXT NOT NULL DEFAULT '', error_log TEXT, rejected_approach TEXT,
            diff_summary TEXT, created_at INTEGER NOT NULL
        );
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE graph_files (file_path TEXT PRIMARY KEY, file_hash TEXT NOT NULL, language TEXT NOT NULL, indexed_at INTEGER NOT NULL);
        CREATE TABLE graph_nodes (node_id INTEGER PRIMARY KEY AUTOINCREMENT, file_path TEXT NOT NULL, file_hash TEXT NOT NULL, symbol_name TEXT NOT NULL, kind TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL);
        INSERT INTO meta VALUES ('mastermind_doc', '{\"project_goal\":\"Legacy Goal\\nDetails\"}');
        INSERT INTO sessions VALUES ('wk-old', 'claude', '1.0', 'sonnet', 100, 99, 'worker', 'idle', NULL, 10, 20, NULL);
        INSERT INTO tasks VALUES ('T001', 'Old Task', '', '', 'done', '[]', '[]', NULL, NULL, NULL, 100, 10, 20);
        INSERT INTO attempts (task_id, session_id, model, outcome, summary, created_at)
        VALUES ('T001', 'wk-old', 'sonnet', 'submitted', 'done', 20);
        PRAGMA user_version = 3;
        ",
    )
    .unwrap();

    gary::store::schema::migrate(&mut conn).unwrap();
    let ver: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(ver, 5);

    let (pid, title, status): (String, String, String) = conn
        .query_row("SELECT plan_id, title, status FROM plans WHERE plan_id = 'P001'", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(pid, "P001");
    assert_eq!(title, "Legacy Goal");
    assert_eq!(status, "completed");

    let task_plan: Option<String> = conn
        .query_row("SELECT plan_id FROM tasks WHERE task_id = 'T001'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(task_plan.as_deref(), Some("P001"));

    let (last_task, count): (Option<String>, i64) = conn
        .query_row(
            "SELECT last_completed_task_id, completed_tasks_count FROM sessions WHERE session_id = 'wk-old'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(last_task.as_deref(), Some("T001"));
    assert_eq!(count, 1);
}
