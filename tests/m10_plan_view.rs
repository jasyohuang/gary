use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use gary::core::config::{self, WorkflowConfig};
use gary::core::mastermind::MastermindDocPatch;
use gary::core::plan;
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn init_temp_repo() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {:?} failed", args);
    };
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "pub fn core_fn() {}\n").unwrap();
    run(&["add", "-A"]);
    run(&["commit", "-m", "init"]);
    dir
}

fn with_data_dir<F: FnOnce(&Path)>(f: F) {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let data_dir = tempfile::tempdir().expect("data tempdir");
    let prev = std::env::var_os("GARY_DATA_DIR");
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        std::env::set_var("GARY_DATA_DIR", data_dir.path());
    }
    f(data_dir.path());
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        if let Some(p) = prev {
            std::env::set_var("GARY_DATA_DIR", p);
        } else {
            std::env::remove_var("GARY_DATA_DIR");
        }
    }
}

#[test]
fn development_plan_tracks_progress_waves_and_workers() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        config::save_workflow_config(
            &store,
            &WorkflowConfig { merge_policy: "mastermind_approve".into(), ..Default::default() },
        )
        .unwrap();
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm", "claude-code", "2.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w1", "antigravity", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w2", "codex-cli", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "claude-opus-4-6", false).unwrap();
        sessions::register(&mut store, "w1", Role::Worker, "gemini-3-pro", false).unwrap();
        sessions::register(&mut store, "w2", Role::Worker, "gpt-5.3-codex", false).unwrap();

        tasks::plan_tasks_with_doc(
            &mut store,
            "mm",
            vec![
                TaskInput {
                    task_id: Some("T001".into()),
                    title: "Scaffold auth crate".into(),
                    spec: "Build token validator".into(),
                    acceptance_criteria: "cargo test passes".into(),
                    depends_on: vec![],
                    modules: vec!["src/lib.rs".into()],
                    priority: Some(200),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T002".into()),
                    title: "Build REST routes".into(),
                    spec: "Expose /status endpoint".into(),
                    acceptance_criteria: "routes respond 200".into(),
                    depends_on: vec!["T001".into()],
                    modules: vec!["src/routes.rs".into()],
                    priority: Some(150),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T003".into()),
                    title: "Write integration smoke tests".into(),
                    spec: "Verify end-to-end flows".into(),
                    acceptance_criteria: "tests green".into(),
                    depends_on: vec!["T001".into()],
                    modules: vec!["tests/smoke.rs".into()],
                    priority: Some(100),
                    ..Default::default()
                },
            ],
            vec![LockInput {
                module_path: "src/shared.rs".into(),
                reason: "freeze shared types".into(),
                task_id: None,
                expires_in_minutes: None,
            }],
            Some(&MastermindDocPatch {
                project_goal: Some("Ship multi-agent Auth service".into()),
                current_phase: Some("Wave 1 & Wave 2 active".into()),
                decisions: Some(vec!["Use JWT RS256".into()]),
                next_steps: Some(vec!["Approve T002 once tests pass".into()]),
                ..Default::default()
            }),
        )
        .unwrap();

        // Worker w1 completes T001 (done), then w1 claims T002 (in_progress), leaving T003 ready.
        tasks::claim_task(&mut store, "w1", Some("T001")).unwrap();
        tasks::submit(&mut store, "w1", "T001", Some("done T001")).unwrap();
        tasks::approve(&mut store, Some("mm"), "T001", Some("LGTM")).unwrap();

        tasks::claim_task(&mut store, "w1", Some("T002")).unwrap();

        let dp = plan::build_development_plan(&store).unwrap();
        assert_eq!(dp.summary.total, 3);
        assert_eq!(dp.summary.done, 1);
        assert_eq!(dp.summary.in_progress, 1);
        assert_eq!(dp.summary.ready, 1);
        assert_eq!(dp.summary.percent_done, 33);
        assert_eq!(dp.waves.len(), 2);

        // Wave 1 (T001) is 100% done and attributes prior contributor w1 (gemini-3-pro).
        assert_eq!(dp.waves[0].wave_number, 1);
        assert_eq!(dp.waves[0].percent_done, 100);
        let t1 = &dp.waves[0].tasks[0];
        assert_eq!(t1.task_id, "T001");
        let w_done = t1.worker.as_ref().expect("past contributor recorded");
        assert!(!w_done.is_active);
        assert_eq!(w_done.model.as_deref(), Some("gemini-3-pro"));

        // Wave 2 has T002 (in_progress by w1) and T003 (unassigned).
        assert_eq!(dp.waves[1].wave_number, 2);
        assert_eq!(dp.waves[1].mode, "parallel");
        assert_eq!(dp.waves[1].percent_done, 0);
        let t2 = dp.waves[1].tasks.iter().find(|t| t.task_id == "T002").unwrap();
        let w_live = t2.worker.as_ref().expect("live assigned worker");
        assert!(w_live.is_active);
        assert_eq!(w_live.client_name.as_deref(), Some("antigravity"));
        assert_eq!(w_live.model.as_deref(), Some("gemini-3-pro"));

        let t3 = dp.waves[1].tasks.iter().find(|t| t.task_id == "T003").unwrap();
        assert!(t3.worker.is_none());

        // Exercise CLI: `gary plan`, `gary plan --wave 2`, `gary plan --status done`, `gary plan --json`, and `gary ask "plan"`
        let gary_bin = env!("CARGO_BIN_EXE_gary");

        let plan_txt = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["plan"])
            .output()
            .expect("gary plan");
        assert!(plan_txt.status.success());
        let out_str = String::from_utf8_lossy(&plan_txt.stdout);
        assert!(out_str.contains("Ship multi-agent Auth service"), "out={out_str}");
        assert!(out_str.contains("1/3 done (33%)"), "out={out_str}");
        assert!(out_str.contains("gemini-3-pro"), "out={out_str}");
        assert!(out_str.contains("Build REST routes"), "out={out_str}");

        let wave2_txt = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["plan", "--wave", "2"])
            .output()
            .expect("gary plan --wave 2");
        assert!(wave2_txt.status.success());
        let w2_str = String::from_utf8_lossy(&wave2_txt.stdout);
        assert!(w2_str.contains("T002"));
        assert!(!w2_str.contains("Scaffold auth crate"));

        let plan_json = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["plan", "--status", "done", "--json"])
            .output()
            .expect("gary plan --json");
        assert!(plan_json.status.success());
        let parsed: serde_json::Value = serde_json::from_slice(&plan_json.stdout).unwrap();
        assert_eq!(parsed["waves"].as_array().unwrap().len(), 1);
        assert_eq!(parsed["waves"][0]["tasks"][0]["task_id"], "T001");

        let ask_plan = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "roadmap"])
            .output()
            .expect("gary ask roadmap");
        assert!(ask_plan.status.success());
        assert!(String::from_utf8_lossy(&ask_plan.stdout).contains("Overall Progress:"));
    });
}
