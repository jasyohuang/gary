use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use gary::core::brief::{self, build_starter_prompt, compute_execution_waves};
use gary::core::config::{load_workflow_config, save_workflow_config};
use gary::core::pet::{self, PetState};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, TaskInput};
use gary::graph::indexer::index_repo;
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
        assert!(out.status.success());
    };
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn alpha() {}\npub fn beta() {}\n",
    )
    .unwrap();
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
fn execution_waves_and_starter_prompts_respect_dag_and_parallelism() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();

        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();

        let plan = tasks::plan_tasks(
            &mut store,
            "mm",
            vec![
                TaskInput {
                    task_id: Some("T001".into()),
                    title: "Build core parser".into(),
                    spec: "Implement parser in src/parser.rs".into(),
                    acceptance_criteria: "cargo test parser".into(),
                    depends_on: vec![],
                    modules: vec!["src/lib.rs".into()],
                    priority: Some(90),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T002".into()),
                    title: "Build renderer".into(),
                    spec: "Implement renderer in src/render.rs".into(),
                    acceptance_criteria: "cargo test render".into(),
                    depends_on: vec![],
                    modules: vec![],
                    priority: Some(80),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T003".into()),
                    title: "Wire CLI loop".into(),
                    spec: "Connect parser + renderer".into(),
                    acceptance_criteria: "End-to-end run succeeds".into(),
                    depends_on: vec!["T001".into(), "T002".into()],
                    modules: vec!["src/lib.rs".into()],
                    priority: Some(70),
                    ..Default::default()
                },
            ],
            vec![],
        )
        .unwrap();

        assert_eq!(plan.waves.len(), 2);
        assert_eq!(plan.waves[0].wave_number, 1);
        assert_eq!(plan.waves[0].mode, "parallel");
        assert_eq!(plan.waves[0].task_ids.len(), 2);
        assert!(plan.waves[0].task_ids.contains(&"T001".to_string()));
        assert!(plan.waves[0].task_ids.contains(&"T002".to_string()));

        assert_eq!(plan.waves[1].wave_number, 2);
        assert_eq!(plan.waves[1].mode, "serial");
        assert_eq!(plan.waves[1].task_ids, vec!["T003".to_string()]);
        assert_eq!(plan.waves[1].blocked_by_waves, vec![1]);

        let all_tasks = brief::list_tasks(&store.conn).unwrap();
        let serial_waves = compute_execution_waves(&all_tasks, 1);
        assert_eq!(serial_waves[0].mode, "serial");

        let sp1 = build_starter_prompt(&store, "T001").unwrap();
        assert_eq!(sp1.wave, 1);
        assert!(sp1.can_start_now);
        assert_eq!(sp1.execution_mode, "parallel");
        assert!(sp1.prompt_text.contains("T001"));
        assert!(sp1.prompt_text.contains("claim_task"));
        assert!(sp1.prompt_text.contains("submit_or_review"));
        assert!(sp1.prompt_text.contains("Implement parser in src/parser.rs"));

        let sp3 = build_starter_prompt(&store, "T003").unwrap();
        assert_eq!(sp3.wave, 2);
        assert!(!sp3.can_start_now);
    });
}

#[test]
fn pet_state_feed_pat_hat_and_task_levelup_persist() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let store = Store::init(repo.path(), StoreMode::Global).unwrap();

        let init = pet::load_pet(&store.conn);
        assert_eq!(init.level, 1);
        assert_eq!(init.unlocked_hat_count(), 2);

        let (fed, _) = pet::feed_pet(&store).unwrap();
        assert!(fed.hunger >= init.hunger);
        assert_eq!(fed.xp, 5);

        let (patted, _) = pet::pat_pet(&store).unwrap();
        assert_eq!(patted.xp, 10);

        // Completing 2 tasks grants +50 XP -> crosses 50 XP threshold to level 2.
        let (_, leveled) = pet::sync_pet_with_tasks(&store, 2)
            .unwrap()
            .expect("should celebrate");
        assert!(leveled);

        let loaded: PetState = pet::load_pet(&store.conn);
        assert!(loaded.level >= 2);
        assert!(loaded.unlocked_hat_count() >= 3);

        // No new completions -> returns None.
        assert!(pet::sync_pet_with_tasks(&store, 2).unwrap().is_none());

        let h1 = pet::cycle_hat(&store).unwrap();
        let h2 = pet::cycle_hat(&store).unwrap();
        assert_ne!(h1.hat_index, h2.hat_index);
    });
}

#[test]
fn cli_config_roundtrip_and_watch_wakeup_and_timeout() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let bin = env!("CARGO_BIN_EXE_gary");

        let init_out = Command::new(bin)
            .env("GARY_DATA_DIR", data_dir)
            .current_dir(repo.path())
            .args(["init", "--global", "--yes"])
            .output()
            .unwrap();
        assert!(
            init_out.status.success(),
            "gary init failed: {}",
            String::from_utf8_lossy(&init_out.stderr)
        );

        // Loosening the policy needs a person at a terminal, so set it up through the core.
        // Passing the same value on the command line is then not a change.
        let store = Store::open(repo.path()).unwrap();
        let mut cfg = load_workflow_config(&store.conn);
        cfg.merge_policy = "mastermind_approve".into();
        save_workflow_config(&store, &cfg).unwrap();

        let cfg_out = Command::new(bin)
            .env("GARY_DATA_DIR", data_dir)
            .current_dir(repo.path())
            .args([
                "config",
                "--review-mode",
                "auto_watch",
                "--merge-policy",
                "mastermind_approve",
                "--max-workers",
                "3",
                "--llms",
                "Claude Code,Codex",
                "--test-cmd",
                "cargo test",
                "--json",
            ])
            .output()
            .unwrap();
        assert!(cfg_out.status.success());
        let cfg_json: serde_json::Value =
            serde_json::from_slice(&cfg_out.stdout).expect("valid config json");
        assert_eq!(cfg_json["review_mode"], "auto_watch");
        assert_eq!(cfg_json["merge_policy"], "mastermind_approve");
        assert_eq!(cfg_json["max_parallel_workers"], 3);

        let loaded_cfg = load_workflow_config(&store.conn);
        assert_eq!(loaded_cfg.preferred_llms, vec!["Claude Code", "Codex"]);
        assert_eq!(loaded_cfg.test_command, "cargo test");

        // Create a task, verify `watch` times out with exit code 2 when nothing changes.
        let pid = std::process::id();
        let mut store = store;
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Watchable task".into(),
                spec: "Spec".into(),
                acceptance_criteria: "Tests".into(),
                depends_on: vec![],
                modules: vec![],
                priority: None,
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();

        let timeout_out = Command::new(bin)
            .env("GARY_DATA_DIR", data_dir)
            .current_dir(repo.path())
            .args([
                "watch",
                "--events",
                "review",
                "--timeout",
                "1",
                "--interval-ms",
                "100",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(timeout_out.status.code(), Some(2));

        // Now flip T001 to 'review' from another thread while `gary watch` runs.
        let repo_path = repo.path().to_path_buf();
        let data_path = data_dir.to_path_buf();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(250));
            let s = Store::open(&repo_path).unwrap();
            s.conn
                .execute("UPDATE tasks SET status = 'review' WHERE task_id = 'T001'", [])
                .unwrap();
        });

        let watch_out = Command::new(bin)
            .env("GARY_DATA_DIR", &data_path)
            .current_dir(repo.path())
            .args([
                "watch",
                "--events",
                "review",
                "--timeout",
                "4",
                "--interval-ms",
                "100",
                "--json",
            ])
            .output()
            .unwrap();
        handle.join().unwrap();

        assert_eq!(
            watch_out.status.code(),
            Some(0),
            "watch stderr: {}",
            String::from_utf8_lossy(&watch_out.stderr)
        );
        let report: serde_json::Value =
            serde_json::from_slice(&watch_out.stdout).expect("watch report json");
        assert_eq!(report["events"][0]["kind"], "review");
        assert_eq!(report["events"][0]["task_id"], "T001");
    });
}
