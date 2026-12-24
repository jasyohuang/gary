use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use gary::worktree;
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
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/shared.rs"), "pub fn shared() {}\n").unwrap();
    std::fs::write(dir.path().join("src/a.rs"), "pub fn a() {}\n").unwrap();
    std::fs::write(dir.path().join("src/b.rs"), "pub fn b() {}\n").unwrap();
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
fn mastermind_lease_conflict_and_force_takeover() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "s1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "s2", "codex", "1.0", pid, 1, None).unwrap();

        let r1 = sessions::register(&mut store, "s1", Role::Mastermind, "opus", false).unwrap();
        assert_eq!(r1.role, Role::Mastermind);

        // Competing claim without force fails
        let err = sessions::register(&mut store, "s2", Role::Mastermind, "gpt5", false)
            .expect_err("must reject competing mastermind");
        assert!(err.to_string().contains("mastermind lease held"), "err={err}");

        // With force_takeover=true, s2 takes over and s1 is demoted to unassigned
        let r2 = sessions::register(&mut store, "s2", Role::Mastermind, "gpt5", true).unwrap();
        assert_eq!(r2.role, Role::Mastermind);
        let s1_after = sessions::get_session(&store.conn, "s1").unwrap().unwrap();
        assert_eq!(s1_after.role, Role::Unassigned);
    });
}

#[test]
fn plan_cycles_deps_priority_and_3x_reject_blocked() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w1", "opencode", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        sessions::register(&mut store, "w1", Role::Worker, "sonnet", false).unwrap();

        // Cycle must be rejected and rolled back cleanly
        let cycle_err = tasks::plan_tasks(
            &mut store,
            "mm",
            vec![
                TaskInput {
                    task_id: Some("C1".into()),
                    title: "c1".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec!["C2".into()],
                    modules: vec![],
                    priority: None,
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("C2".into()),
                    title: "c2".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec!["C1".into()],
                    modules: vec![],
                    priority: None,
                    ..Default::default()
                },
            ],
            vec![],
        )
        .expect_err("cycle must fail");
        assert!(cycle_err.to_string().contains("cycle"), "err={cycle_err}");
        assert!(brief::list_tasks(&store.conn).unwrap().is_empty());

        // Plan T001 (low prio), T002 (high prio, depends on T001), T003 (medium prio, unblocked)
        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![
                TaskInput {
                    task_id: Some("T001".into()),
                    title: "first".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec![],
                    modules: vec!["src/a.rs".into()],
                    priority: Some(50),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T002".into()),
                    title: "depends on T001".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec!["T001".into()],
                    modules: vec!["src/b.rs".into()],
                    priority: Some(500),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T003".into()),
                    title: "higher prio unblocked".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec![],
                    modules: vec!["src/b.rs".into()],
                    priority: Some(200),
                    ..Default::default()
                },
            ],
            vec![],
        )
        .unwrap();

        // Claim without task_id picks T003 (highest priority among unblocked; T002 is blocked by T001)
        let c1 = tasks::claim_task(&mut store, "w1", None).unwrap();
        assert_eq!(c1.task.task_id, "T003");

        // Reject 3 times -> ready, ready, blocked
        for expected_status in ["ready", "ready", "blocked"] {
            let claimed = tasks::claim_task(&mut store, "w1", Some("T003")).unwrap();
            assert_eq!(claimed.task.task_id, "T003");
            tasks::submit(&mut store, "w1", "T003", Some("attempt")).unwrap();
            let after = tasks::reject(&mut store, Some("mm"), "T003", "needs work").unwrap();
            assert_eq!(after.status, expected_status);
        }
    });
}

#[test]
fn pre_commit_hook_blocks_locked_file_and_rethink_stashes() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let bin = Path::new(env!("CARGO_BIN_EXE_gary"));
        worktree::install_hook_with_bin(&store.paths, bin).expect("install hook");

        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        sessions::register(&mut store, "w1", Role::Worker, "sonnet", false).unwrap();

        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "edit a.rs".into(),
                spec: "".into(),
                acceptance_criteria: "".into(),
                depends_on: vec![],
                modules: vec!["src/a.rs".into()],
                priority: None,
                    ..Default::default()
            }],
            vec![LockInput {
                module_path: "src/shared.rs".into(),
                reason: "shared interface frozen".into(),
                task_id: None,
                expires_in_minutes: None,
            }],
        )
        .unwrap();

        let claimed = tasks::claim_task(&mut store, "w1", Some("T001")).unwrap();
        // Re-install hook pointing to real binary because claim_task installs current_exe()
        worktree::install_hook_with_bin(&store.paths, bin).expect("reinstall hook");
        let wt = Path::new(&claimed.worktree_path);

        // Editing locked src/shared.rs and committing fails pre-commit hook
        std::fs::write(wt.join("src/shared.rs"), "pub fn shared() { /* hack */ }\n").unwrap();
        let add_out = Command::new("git")
            .current_dir(wt)
            .args(["add", "src/shared.rs"])
            .output()
            .unwrap();
        assert!(add_out.status.success());

        let commit_blocked = Command::new("git")
            .current_dir(wt)
            .env("GARY_DATA_DIR", data_dir)
            .args(["commit", "-m", "touch locked"])
            .output()
            .unwrap();
        assert!(
            !commit_blocked.status.success(),
            "expected pre-commit hook to reject locked file commit"
        );
        let stderr = String::from_utf8_lossy(&commit_blocked.stderr);
        assert!(
            stderr.contains("GARY: src/shared.rs is locked"),
            "stderr={stderr}"
        );

        // Unstage & restore src/shared.rs, edit unlocked src/a.rs -> commit succeeds
        Command::new("git")
            .current_dir(wt)
            .args(["reset", "HEAD", "src/shared.rs"])
            .output()
            .unwrap();
        Command::new("git")
            .current_dir(wt)
            .args(["checkout", "--", "src/shared.rs"])
            .output()
            .unwrap();

        std::fs::write(wt.join("src/a.rs"), "pub fn a() -> i32 { 1 }\n").unwrap();
        Command::new("git")
            .current_dir(wt)
            .args(["add", "src/a.rs"])
            .output()
            .unwrap();
        let commit_ok = Command::new("git")
            .current_dir(wt)
            .env("GARY_DATA_DIR", data_dir)
            .args(["commit", "-m", "edit unlocked a.rs"])
            .output()
            .unwrap();
        assert!(
            commit_ok.status.success(),
            "unlocked commit failed: {}",
            String::from_utf8_lossy(&commit_ok.stderr)
        );

        // Now dirty wt and run rethink -> stashes dirty edits, logs abandoned attempt, resets to ready
        std::fs::write(wt.join("src/a.rs"), "pub fn a() -> i32 { 999 }\n").unwrap();
        tasks::log_checkpoint(
            &mut store,
            "w1",
            "T001",
            "failed",
            "tests failed",
            Some("assertion failed"),
            None,
        )
        .unwrap();

        let rt = tasks::rethink(&mut store, Some("T001"), "wrong approach").unwrap();
        assert!(rt.stashed);
        let t_after = brief::get_task(&store.conn, "T001").unwrap().unwrap();
        assert_eq!(t_after.status, "ready");
        assert!(t_after.assigned_session_id.is_none());

        let attempts = brief::list_attempts(&store.conn, "T001").unwrap();
        let abandoned = attempts.last().unwrap();
        assert_eq!(abandoned.outcome, "abandoned");
        assert!(
            abandoned
                .rejected_approach
                .as_deref()
                .unwrap_or("")
                .contains("wrong approach")
        );
        assert_eq!(abandoned.error_log.as_deref(), Some("assertion failed"));
    });
}

#[test]
fn mcp_stdio_smoke_test_zero_stdout_pollution() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();

        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp");

        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);

        let mut send = |val: serde_json::Value| {
            let line = serde_json::to_string(&val).unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
        };

        let mut read_json_line = || -> serde_json::Value {
            let mut line = String::new();
            let n = reader.read_line(&mut line).expect("read stdout line");
            assert!(n > 0, "unexpected EOF on MCP stdout");
            let parsed: serde_json::Value = serde_json::from_str(line.trim())
                .unwrap_or_else(|e| panic!("non-JSON stdout line ({e}): {line:?}"));
            assert_eq!(parsed["jsonrpc"], "2.0", "line missing jsonrpc 2.0: {line}");
            parsed
        };

        // 1. initialize
        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        }));
        let init_resp = read_json_line();
        assert_eq!(init_resp["id"], 1);
        assert!(init_resp["result"]["capabilities"]["tools"].is_object());

        // 2. notifications/initialized
        send(serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));

        // 3. tools/list -> exactly 7 tools
        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }));
        let tools_resp = read_json_line();
        assert_eq!(tools_resp["id"], 2);
        let tools = tools_resp["result"]["tools"].as_array().unwrap();
        let names: BTreeSet<&str> = tools
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        let expected: BTreeSet<&str> = [
            "register_session",
            "query_graph",
            "sync_state",
            "plan_tasks",
            "claim_task",
            "log_checkpoint",
            "submit_or_review",
        ]
        .into_iter()
        .collect();
        assert_eq!(names, expected, "unexpected MCP tools: {names:?}");

        // 4. tools/call register_session
        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": { "role": "mastermind", "model": "claude-opus-4" }
            }
        }));
        let reg_resp = read_json_line();
        assert_eq!(reg_resp["id"], 3);
        assert_ne!(reg_resp["result"]["isError"], true, "reg_resp={reg_resp}");

        // Check session row exists in DB before closing
        {
            let store = Store::open(repo.path()).expect("open auto-inited store");
            let list = sessions::list_sessions(&store.conn).unwrap();
            assert!(
                list.iter()
                    .any(|s| s.client_name == "test-client" && s.role == Role::Mastermind),
                "sessions={list:?}"
            );
        }

        // Close stdin and drain any remaining stdout lines (verifying all are JSON-RPC 2.0)
        drop(stdin);
        let mut leftover = String::new();
        while reader.read_line(&mut leftover).unwrap_or(0) > 0 {
            if !leftover.trim().is_empty() {
                let v: serde_json::Value = serde_json::from_str(leftover.trim())
                    .unwrap_or_else(|e| panic!("non-JSON stdout line ({e}): {leftover:?}"));
                assert_eq!(v["jsonrpc"], "2.0");
            }
            leftover.clear();
        }

        let status = child.wait().expect("wait gary mcp");
        assert!(status.success(), "gary mcp exited with {status:?}");
    });
}

#[test]
fn mcp_register_session_binds_via_repo_path_from_non_git_cwd() {
    with_data_dir(|data_dir| {
        let non_git_cwd = tempfile::tempdir().expect("non-git cwd");
        let repo = init_temp_repo();

        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(non_git_cwd.path())
            .env("GARY_DATA_DIR", data_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp");

        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);

        let mut send = |val: serde_json::Value| {
            let line = serde_json::to_string(&val).unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
        };
        let mut read_json_line = || -> serde_json::Value {
            let mut line = String::new();
            let n = reader.read_line(&mut line).expect("read stdout");
            assert!(n > 0);
            let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(parsed["jsonrpc"], "2.0");
            parsed
        };

        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "antigravity-test", "version": "1.0" }
            }
        }));
        let _ = read_json_line();
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": {
                    "role": "mastermind",
                    "model": "claude-opus-4",
                    "repo_path": repo.path().to_str().unwrap()
                }
            }
        }));
        let reg = read_json_line();
        assert_ne!(reg["result"]["isError"], true, "reg={reg}");

        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": {}
            }
        }));
        let sync = read_json_line();
        assert_ne!(sync["result"]["isError"], true, "sync={sync}");

        drop(stdin);
        let status = child.wait().unwrap();
        assert!(status.success());
    });
}

#[test]
fn mcp_shared_process_isolates_mastermind_and_parallel_workers() {
    with_data_dir(|data_dir| {
        let non_git_cwd = tempfile::tempdir().expect("non-git cwd");
        let repo = init_temp_repo();
        let repo_str = repo.path().to_str().unwrap().to_string();

        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(non_git_cwd.path())
            .env("GARY_DATA_DIR", data_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp");

        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);

        // Send initialize + notifications/initialized before creating the `call` closure
        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "antigravity-shared", "version": "2.0" }
            }
        });
        writeln!(stdin, "{}", serde_json::to_string(&init_req).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut init_line = String::new();
        assert!(reader.read_line(&mut init_line).unwrap() > 0);
        writeln!(
            stdin,
            "{}",
            serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .unwrap();
        stdin.flush().unwrap();

        let mut next_id = 2i64;
        let mut call = |method: &str, params: serde_json::Value| -> serde_json::Value {
            let id = next_id;
            next_id += 1;
            let msg = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            });
            writeln!(stdin, "{}", serde_json::to_string(&msg).unwrap()).unwrap();
            stdin.flush().unwrap();

            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).expect("read stdout");
                assert!(n > 0);
                let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                assert_eq!(parsed["jsonrpc"], "2.0");
                if parsed.get("method").and_then(|m| m.as_str()) == Some("roots/list") {
                    let reply = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": parsed["id"],
                        "result": { "roots": [] }
                    });
                    writeln!(stdin, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
                    stdin.flush().unwrap();
                    continue;
                }
                assert_eq!(parsed["id"], id, "unexpected message: {parsed}");
                return parsed;
            }
        };
        let parse_payload = |resp: &serde_json::Value| -> serde_json::Value {
            assert_ne!(resp["result"]["isError"], true, "tool error: {resp}");
            let txt = resp["result"]["content"][0]["text"].as_str().unwrap();
            serde_json::from_str(txt).unwrap()
        };

        // 1. Mastermind registers and creates T005 & T006
        let mm_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "register_session",
                "arguments": { "role": "mastermind", "model": "opus", "repo_path": repo_str }
            }),
        );
        let mm = parse_payload(&mm_resp);
        let sid_mm = mm["session_id"].as_str().unwrap().to_string();
        assert_eq!(mm["role"], "mastermind");
        config::save_workflow_config(
            &Store::open(repo.path()).unwrap(),
            &WorkflowConfig { merge_policy: "mastermind_approve".into(), ..Default::default() },
        )
        .unwrap();

        let plan_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "plan_tasks",
                "arguments": {
                    "session_id": sid_mm,
                    "tasks": [
                        { "task_id": "T005", "title": "Parallel A", "modules": ["src/a.rs"] },
                        { "task_id": "T006", "title": "Parallel B", "modules": ["src/b.rs"] }
                    ]
                }
            }),
        );
        let _ = parse_payload(&plan_resp);

        // 2. Two parallel workers register on the SAME `gary mcp` process -> must get distinct session_ids
        let w1_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "register_session",
                "arguments": { "role": "worker", "model": "sonnet", "repo_path": repo_str }
            }),
        );
        let w1 = parse_payload(&w1_resp);
        let sid_w1 = w1["session_id"].as_str().unwrap().to_string();
        assert_eq!(w1["role"], "worker");
        assert_ne!(sid_w1, sid_mm);

        let w2_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "register_session",
                "arguments": { "role": "worker", "model": "gpt5", "repo_path": repo_str }
            }),
        );
        let w2 = parse_payload(&w2_resp);
        let sid_w2 = w2["session_id"].as_str().unwrap().to_string();
        assert_eq!(w2["role"], "worker");
        assert_ne!(sid_w2, sid_mm);
        assert_ne!(sid_w2, sid_w1);

        // 3. Mastermind role was NOT overwritten by worker registrations
        let sync_explicit = call(
            "tools/call",
            serde_json::json!({ "name": "sync_state", "arguments": { "session_id": sid_mm } }),
        );
        let _ = parse_payload(&sync_explicit);
        let sync_inferred = call(
            "tools/call",
            serde_json::json!({ "name": "sync_state", "arguments": {} }),
        );
        let _ = parse_payload(&sync_inferred);

        // 4. Both parallel workers claim distinct tasks concurrently
        let c1_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "claim_task",
                "arguments": { "task_id": "T005", "session_id": sid_w1 }
            }),
        );
        let c1 = parse_payload(&c1_resp);
        assert_eq!(c1["task"]["task_id"], "T005");
        assert_eq!(c1["task"]["assigned_session_id"], sid_w1);

        let c2_resp = call(
            "tools/call",
            serde_json::json!({
                "name": "claim_task",
                "arguments": { "task_id": "T006", "session_id": sid_w2 }
            }),
        );
        let c2 = parse_payload(&c2_resp);
        assert_eq!(c2["task"]["task_id"], "T006");
        assert_eq!(c2["task"]["assigned_session_id"], sid_w2);

        // Ambiguous claim_task without session_id when 2 workers share process must fail clearly
        let ambig_claim = call(
            "tools/call",
            serde_json::json!({ "name": "claim_task", "arguments": {} }),
        );
        assert_eq!(ambig_claim["result"]["isError"], true);
        let ambig_msg = ambig_claim["result"]["content"][0]["text"].as_str().unwrap();
        assert!(ambig_msg.contains("session_id"), "msg={ambig_msg}");

        // 5. Workers edit their isolated worktrees, submit, and Mastermind approves T005
        std::fs::write(
            std::path::Path::new(c1["worktree_path"].as_str().unwrap()).join("src/a.rs"),
            "pub fn a() -> i32 { 5 }\n",
        )
        .unwrap();
        std::fs::write(
            std::path::Path::new(c2["worktree_path"].as_str().unwrap()).join("src/b.rs"),
            "pub fn b() -> i32 { 6 }\n",
        )
        .unwrap();

        let sub1 = parse_payload(&call(
            "tools/call",
            serde_json::json!({
                "name": "submit_or_review",
                "arguments": { "task_id": "T005", "action": "submit", "session_id": sid_w1 }
            }),
        ));
        assert_eq!(sub1["status"], "review");

        let sub2 = parse_payload(&call(
            "tools/call",
            serde_json::json!({
                "name": "submit_or_review",
                "arguments": { "task_id": "T006", "action": "submit", "session_id": sid_w2 }
            }),
        ));
        assert_eq!(sub2["status"], "review");

        let app1 = parse_payload(&call(
            "tools/call",
            serde_json::json!({
                "name": "submit_or_review",
                "arguments": { "task_id": "T005", "action": "approve", "session_id": sid_mm }
            }),
        ));
        assert_eq!(app1["status"], "done");

        // 6. Competing mastermind without force_takeover fails and leaves no stray unassigned row
        let comp = call(
            "tools/call",
            serde_json::json!({
                "name": "register_session",
                "arguments": { "role": "mastermind", "model": "gemini", "repo_path": repo_str }
            }),
        );
        assert_eq!(comp["result"]["isError"], true);
        {
            let store = Store::open(repo.path()).unwrap();
            let sessions_now = sessions::list_sessions(&store.conn).unwrap();
            assert_eq!(sessions_now.len(), 3, "unexpected leftover sessions: {sessions_now:?}");
        }

        // 7. Close stdin -> all 3 owned sessions disconnect cleanly
        drop(stdin);
        let status = child.wait().unwrap();
        assert!(status.success());

        let store = Store::open(repo.path()).unwrap();
        let sessions_after = sessions::list_sessions(&store.conn).unwrap();
        assert_eq!(sessions_after.len(), 3);
        assert!(
            sessions_after.iter().all(|s| s.status == "disconnected"),
            "expected all sessions disconnected: {sessions_after:?}"
        );
    });
}

#[test]
fn mcp_lazy_resolves_after_late_git_init() {
    with_data_dir(|data_dir| {
        let project_dir = tempfile::tempdir().expect("empty dir");

        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(project_dir.path())
            .env("GARY_DATA_DIR", data_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp");

        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);

        let mut send = |val: serde_json::Value| {
            let line = serde_json::to_string(&val).unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
        };
        let mut read_json_line = || -> serde_json::Value {
            let mut line = String::new();
            let n = reader.read_line(&mut line).expect("read stdout");
            assert!(n > 0);
            let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(parsed["jsonrpc"], "2.0");
            parsed
        };

        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "late-git-client", "version": "1.0" }
            }
        }));
        let _ = read_json_line();
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        // Initialize git AFTER `gary mcp` already started
        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(project_dir.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success());
        };
        run_git(&["init"]);
        run_git(&["config", "user.name", "Gary Test"]);
        run_git(&["config", "user.email", "gary@example.com"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        run_git(&["commit", "--allow-empty", "-m", "init"]);

        // Now register_session without repo_path resolves lazily!
        send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": {
                    "role": "mastermind",
                    "model": "claude-opus-4"
                }
            }
        }));
        let reg = read_json_line();
        assert_ne!(reg["result"]["isError"], true, "late git init reg={reg}");

        drop(stdin);
        let status = child.wait().unwrap();
        assert!(status.success());
    });
}
