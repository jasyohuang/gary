use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gary::core::mastermind::{self, MastermindDocPatch};
use gary::core::sessions::{self, RegisterOutcome, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use gary::tui::app::{AppState, Modal};
use gary::tui::handle_key;
use gary::tui::theme::TuiConfig;
use gary::tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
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
    std::fs::write(dir.path().join("src/lib.rs"), "pub fn hello() {}\n").unwrap();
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
fn mastermind_doc_patch_log_and_takeover_flow() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "mm2", "codex", "1.0", pid, 1, None).unwrap();

        // 1. Mastermind #1 registers -> 'registered' event logged
        sessions::register(&mut store, "mm1", Role::Mastermind, "claude-opus-4", false).unwrap();
        let log1 = mastermind::list_log(&store.conn, 10).unwrap();
        assert_eq!(log1.len(), 1);
        assert_eq!(log1[0].event_kind, "registered");
        assert_eq!(log1[0].model.as_deref(), Some("claude-opus-4"));

        // 2. plan_tasks_with_doc sets initial living continuity doc (rev 1)
        let plan = tasks::plan_tasks_with_doc(
            &mut store,
            "mm1",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Implement auth router".into(),
                spec: "Add /login route".into(),
                acceptance_criteria: "cargo test passes".into(),
                depends_on: vec![],
                modules: vec!["src/lib.rs".into()],
                priority: Some(200),
                    ..Default::default()
            }],
            vec![LockInput {
                module_path: "src/shared.rs".into(),
                reason: "freeze shared types".into(),
                task_id: None,
                expires_in_minutes: None,
            }],
            Some(&MastermindDocPatch {
                project_goal: Some("Build reliable CLI API server".into()),
                architecture_overview: Some("Modular router + SQLite WAL store".into()),
                decisions: Some(vec!["Use Axum + tower".into()]),
                conventions: Some(vec!["No unwrap() in handlers".into()]),
                dispatch_mode: Some("individual_prompts".into()),
                current_phase: Some("Wave 1 planned".into()),
                next_steps: Some(vec!["Collect T001 review".into()]),
                risks_and_constraints: Some(vec!["Keep shared types frozen".into()]),
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(plan.mastermind_doc.revision, 1);
        assert_eq!(
            plan.mastermind_doc.project_goal,
            "Build reliable CLI API server"
        );

        // 3. Partial checkpoint + handoff=true increments rev -> 2 without wiping untouched fields
        let sync1 = tasks::sync_state_with_checkpoint(
            &mut store,
            "mm1",
            Some(&MastermindDocPatch {
                current_phase: Some("Wave 1 in review".into()),
                completed_summary: Some("Scaffold merged; T001 waiting in Gate".into()),
                next_steps: Some(vec![
                    "Inspect T001 diff".into(),
                    "Plan Wave 2 integration".into(),
                ]),
                takeover_notes: Some("Running low on context window; T001 ready to review.".into()),
                ..Default::default()
            }),
            Some("Context approaching limit; handing off before Wave 2"),
            true,
        )
        .unwrap();
        assert_eq!(sync1.mastermind_doc.revision, 2);
        assert_eq!(
            sync1.mastermind_doc.project_goal,
            "Build reliable CLI API server",
            "partial patch must preserve prior fields"
        );
        assert_eq!(sync1.mastermind_doc.decisions, vec!["Use Axum + tower"]);
        assert_eq!(sync1.mastermind_log[0].event_kind, "handoff");

        // 4. Mastermind #2 takes over with force_takeover=true -> logged with from_session_id/from_model
        sessions::register(&mut store, "mm2", Role::Mastermind, "gpt-5.3-codex", true).unwrap();

        let sync2 = tasks::sync_state(&mut store, "mm2").unwrap();
        assert_eq!(sync2.mastermind_doc.revision, 2);
        assert_eq!(
            sync2.mastermind_doc.takeover_notes,
            "Running low on context window; T001 ready to review."
        );
        assert_eq!(sync2.mastermind_doc.next_steps.len(), 2);

        // Latest event is takeover from mm1 (claude-opus-4) -> mm2 (gpt-5.3-codex)
        let latest = &sync2.mastermind_log[0];
        assert_eq!(latest.event_kind, "takeover");
        assert_eq!(latest.session_id.as_deref(), Some("mm2"));
        assert_eq!(latest.model.as_deref(), Some("gpt-5.3-codex"));
        assert_eq!(latest.from_session_id.as_deref(), Some("mm1"));
        assert_eq!(latest.from_model.as_deref(), Some("claude-opus-4"));

        let kinds: Vec<&str> = sync2
            .mastermind_log
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect();
        assert_eq!(
            kinds,
            vec!["takeover", "handoff", "plan_update", "registered"]
        );
    });
}

#[test]
fn mastermind_takeover_after_disconnect_logged() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm_old", "antigravity", "1.0", pid, 1, None)
            .unwrap();
        sessions::create_session(&mut store, "mm_new", "claude", "1.0", pid, 1, None).unwrap();

        sessions::register(&mut store, "mm_old", Role::Mastermind, "gemini-3-pro", false).unwrap();
        tasks::sync_state_with_checkpoint(
            &mut store,
            "mm_old",
            Some(&MastermindDocPatch {
                project_goal: Some("Zero-token continuity test".into()),
                next_steps: Some(vec!["Resume after reconnect".into()]),
                ..Default::default()
            }),
            Some("Checkpoint before disconnect"),
            false,
        )
        .unwrap();

        sessions::disconnect(&mut store, "mm_old").unwrap();

        // Registering new Mastermind after disconnect works with force_takeover=false AND logs takeover
        sessions::register(&mut store, "mm_new", Role::Mastermind, "claude-opus-4-6", false)
            .unwrap();

        let log = mastermind::list_log(&store.conn, 10).unwrap();
        assert_eq!(log[0].event_kind, "takeover");
        assert_eq!(log[0].session_id.as_deref(), Some("mm_new"));
        assert_eq!(log[0].model.as_deref(), Some("claude-opus-4-6"));
        assert_eq!(log[0].from_session_id.as_deref(), Some("mm_old"));
        assert_eq!(log[0].from_model.as_deref(), Some("gemini-3-pro"));
        assert!(
            log[0].summary.contains("resumed_after_disconnect"),
            "summary={}",
            log[0].summary
        );
    });
}

#[test]
fn cli_ask_takeover_and_mcp_stdio_continuity_roundtrip() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let gary_bin = env!("CARGO_BIN_EXE_gary");

        // Exercise MCP stdio server end-to-end
        let mut child = Command::new(gary_bin)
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

        let mut write_json = |val: &serde_json::Value| {
            let line = serde_json::to_string(val).unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
        };
        let mut next_resp = |write: &mut dyn FnMut(&serde_json::Value)| -> serde_json::Value {
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).expect("read stdout");
                assert!(n > 0, "unexpected EOF on MCP stdout");
                let parsed: serde_json::Value = serde_json::from_str(line.trim())
                    .unwrap_or_else(|e| panic!("non-JSON stdout ({e}): {line:?}"));
                assert_eq!(parsed["jsonrpc"], "2.0");
                if parsed.get("method").and_then(|m| m.as_str()) == Some("roots/list") {
                    write(&serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": parsed["id"],
                        "result": { "roots": [] }
                    }));
                    continue;
                }
                return parsed;
            }
        };

        // Initialize + verify exact 7 MCP tools
        write_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "handoff-test", "version": "1.0" }
            }
        }));
        let _ = next_resp(&mut write_json);
        write_json(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        write_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }));
        let tools_resp = next_resp(&mut write_json);
        let names: BTreeSet<&str> = tools_resp["result"]["tools"]
            .as_array()
            .unwrap()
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
        assert_eq!(names, expected);

        // Register Mastermind
        write_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": {
                    "role": "mastermind",
                    "model": "claude-opus-4-6"
                }
            }
        }));
        let reg = next_resp(&mut write_json);
        assert_ne!(reg["result"]["isError"], true, "reg={reg}");
        let reg_payload: serde_json::Value =
            serde_json::from_str(reg["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let sid = reg_payload["session_id"].as_str().unwrap().to_string();

        // Call plan_tasks with mastermind_doc
        write_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "plan_tasks",
                "arguments": {
                    "session_id": sid,
                    "tasks": [{
                        "task_id": "T010",
                        "title": "Build CLI takeover command",
                        "spec": "Expose gary ask takeover",
                        "acceptance_criteria": "Tests pass",
                        "modules": ["src/lib.rs"]
                    }],
                    "mastermind_doc": {
                        "project_goal": "Seamless Mastermind handoff",
                        "architecture_overview": "SQLite WAL + MCP state continuity",
                        "decisions": ["Keep exactly 7 MCP tools"],
                        "dispatch_mode": "individual_prompts",
                        "current_phase": "Wave 1 active",
                        "next_steps": ["Wait for T010 review"]
                    }
                }
            }
        }));
        let plan_resp = next_resp(&mut write_json);
        assert_ne!(plan_resp["result"]["isError"], true, "plan={plan_resp}");

        // Call sync_state with checkpoint + handoff=true
        write_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": {
                    "session_id": sid,
                    "checkpoint": {
                        "takeover_notes": "Token budget hit 90%; hand off to fresh Mastermind."
                    },
                    "checkpoint_summary": "Pre-takeover flush at 90% context",
                    "handoff": true
                }
            }
        }));
        let sync_resp = next_resp(&mut write_json);
        assert_ne!(sync_resp["result"]["isError"], true, "sync={sync_resp}");
        let sync_payload: serde_json::Value =
            serde_json::from_str(sync_resp["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(sync_payload["mastermind_doc"]["revision"], 2);
        assert_eq!(
            sync_payload["mastermind_doc"]["project_goal"],
            "Seamless Mastermind handoff"
        );
        assert_eq!(
            sync_payload["mastermind_log"][0]["event_kind"],
            "handoff"
        );

        drop(stdin);
        let status = child.wait().unwrap();
        assert!(status.success());

        // Test CLI `gary ask "takeover"` and `--json`
        let ask_text = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "takeover"])
            .output()
            .expect("gary ask takeover");
        assert!(
            ask_text.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&ask_text.stderr)
        );
        let prompt_out = String::from_utf8_lossy(&ask_text.stdout);
        assert!(prompt_out.contains("# G.A.R.Y. Mastermind Takeover Prompt"));
        assert!(prompt_out.contains("force_takeover=true"));
        assert!(prompt_out.contains("Seamless Mastermind handoff"));
        assert!(prompt_out.contains("Keep exactly 7 MCP tools"));
        assert!(prompt_out.contains("Token budget hit 90%"));
        assert!(prompt_out.contains("[handoff]"));

        let ask_json = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "takeover", "--json"])
            .output()
            .expect("gary ask takeover --json");
        assert!(ask_json.status.success());
        let brief_val: serde_json::Value =
            serde_json::from_slice(&ask_json.stdout).expect("parse takeover json");
        assert_eq!(brief_val["doc"]["revision"], 2);

        // Test CLI `gary ask "mastermind log"` and `--json`
        let log_text = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "mastermind log"])
            .output()
            .expect("gary ask mastermind log");
        assert!(log_text.status.success());
        let log_out = String::from_utf8_lossy(&log_text.stdout);
        assert!(log_out.contains("Mastermind Continuity (rev #2"));
        assert!(log_out.contains("Pre-takeover flush at 90% context"));

        let log_json = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "mastermind log", "--json"])
            .output()
            .expect("gary ask mastermind log --json");
        assert!(log_json.status.success());
        let log_val: serde_json::Value =
            serde_json::from_slice(&log_json.stdout).expect("parse mastermind log json");
        assert_eq!(log_val["mastermind_doc"]["revision"], 2);
        assert!(
            log_val["mastermind_log"].as_array().unwrap().len() >= 3,
            "expected registered, plan_update, handoff entries"
        );
    });
}

#[test]
fn single_mastermind_partial_unique_index_enforced() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "m1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "m2", "codex", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "m1", Role::Mastermind, "claude-opus-4", false).unwrap();

        // Direct SQL attempting a second active Mastermind must fail at DB layer.
        let err = store
            .conn
            .execute(
                "UPDATE sessions SET role = 'mastermind' WHERE session_id = 'm2'",
                [],
            )
            .expect_err("idx_single_active_mastermind must reject second active mastermind");
        assert!(
            err.to_string().contains("UNIQUE constraint failed"),
            "err={err}"
        );
        assert_eq!(sessions::active_mastermind_count(&store.conn).unwrap(), 1);
    });
}

#[test]
fn tui_modal_auto_opens_and_handles_defer_deny_and_approve() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let pid = std::process::id();

        sessions::create_session(&mut store, "mm1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "mm2", "codex", "1.0", pid, 1, None).unwrap();

        let r1 = sessions::register_with_tui_gate(
            &mut store,
            "mm1",
            Role::Mastermind,
            "claude-opus-4-6",
            false,
            None,
        )
        .unwrap();
        assert!(matches!(r1, RegisterOutcome::Registered(_)));

        // Competing session requests overtake -> queued in mastermind_takeovers, challenger remains unassigned
        let out = sessions::register_with_tui_gate(
            &mut store,
            "mm2",
            Role::Mastermind,
            "gpt-5.3-codex",
            true,
            Some("context exhausted at 95%"),
        )
        .unwrap();
        let req1 = match out {
            RegisterOutcome::PendingTakeover(r) => r,
            other => panic!("expected PendingTakeover, got {other:?}"),
        };
        assert_eq!(req1.status, "pending");
        assert_eq!(sessions::active_mastermind_count(&store.conn).unwrap(), 1);
        assert_eq!(
            sessions::get_session(&store.conn, "mm1").unwrap().unwrap().role,
            Role::Mastermind
        );
        assert_eq!(
            sessions::get_session(&store.conn, "mm2").unwrap().unwrap().role,
            Role::Unassigned
        );

        // Open TUI -> Modal::ConfirmTakeover opens automatically and renders cleanly
        let tui_store = Store::open(repo.path()).unwrap();
        let mut app = AppState::new_with_config(tui_store, TuiConfig::default()).unwrap();
        assert!(matches!(app.modal, Modal::ConfirmTakeover { .. }));

        let backend = TestBackend::new(100, 32);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();

        // Enter must NEVER approve; it defers cleanly
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(app.modal, Modal::None));
        assert_eq!(app.snoozed_takeover_id, Some(req1.request_id));
        assert_eq!(
            sessions::get_session(&app.store.conn, "mm1").unwrap().unwrap().role,
            Role::Mastermind
        );

        // Background refresh respects snooze until user presses 'O'
        app.refresh_snapshot().unwrap();
        assert!(matches!(app.modal, Modal::None));
        handle_key(&mut app, KeyEvent::new(KeyCode::Char('O'), KeyModifiers::SHIFT));
        assert!(matches!(app.modal, Modal::ConfirmTakeover { .. }));

        // Pressing 'n' denies takeover; mm1 keeps lease, count stays 1
        handle_key(&mut app, KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(matches!(app.modal, Modal::None));
        assert_eq!(
            sessions::get_takeover_request(&app.store.conn, req1.request_id)
                .unwrap()
                .unwrap()
                .status,
            "denied"
        );
        assert_eq!(
            sessions::get_session(&app.store.conn, "mm1").unwrap().unwrap().role,
            Role::Mastermind
        );
        assert_eq!(sessions::active_mastermind_count(&app.store.conn).unwrap(), 1);

        // Challenger requests takeover again -> TUI opens modal -> press 'y' to approve!
        let out2 = sessions::register_with_tui_gate(
            &mut app.store,
            "mm2",
            Role::Mastermind,
            "gpt-5.3-codex",
            true,
            Some("user approved switch"),
        )
        .unwrap();
        let req2 = match out2 {
            RegisterOutcome::PendingTakeover(r) => r,
            other => panic!("expected PendingTakeover, got {other:?}"),
        };
        app.refresh_snapshot().unwrap();
        assert!(matches!(app.modal, Modal::ConfirmTakeover { .. }));

        handle_key(&mut app, KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(matches!(app.modal, Modal::None));
        assert_eq!(
            sessions::get_takeover_request(&app.store.conn, req2.request_id)
                .unwrap()
                .unwrap()
                .status,
            "approved"
        );
        assert_eq!(sessions::active_mastermind_count(&app.store.conn).unwrap(), 1);
        assert_eq!(
            sessions::get_session(&app.store.conn, "mm1").unwrap().unwrap().role,
            Role::Unassigned
        );
        assert_eq!(
            sessions::get_session(&app.store.conn, "mm2").unwrap().unwrap().role,
            Role::Mastermind
        );

        // mm1 sync_state is now rejected; mm2 succeeds and sees logged TUI takeover
        let err = tasks::sync_state(&mut app.store, "mm1").expect_err("demoted mm1 must fail");
        assert!(err.to_string().contains("requires role mastermind"), "err={err}");

        let sync2 = tasks::sync_state(&mut app.store, "mm2").unwrap();
        assert_eq!(sync2.mastermind_log[0].event_kind, "takeover");
        assert!(
            sync2.mastermind_log[0]
                .summary
                .contains("confirmed in gary tui"),
            "summary={}",
            sync2.mastermind_log[0].summary
        );
    });
}

#[test]
fn mcp_stdio_register_session_waits_for_tui_confirmation_and_timeout() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let gary_bin = env!("CARGO_BIN_EXE_gary");

        // 1. Test timeout (GARY_TAKEOVER_WAIT_SECS=0) returns pending_tui_confirmation immediately
        {
            let mut child = Command::new(gary_bin)
                .current_dir(repo.path())
                .env("GARY_DATA_DIR", data_dir)
                .env("GARY_TAKEOVER_WAIT_SECS", "0")
                .arg("mcp")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn gary mcp (timeout check)");
            let mut stdin = child.stdin.take().unwrap();
            let mut reader = BufReader::new(child.stdout.take().unwrap());

            let mut write_json = |val: &serde_json::Value| {
                writeln!(stdin, "{}", serde_json::to_string(val).unwrap()).unwrap();
                stdin.flush().unwrap();
            };
            let mut next_resp = |write: &mut dyn FnMut(&serde_json::Value)| -> serde_json::Value {
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                    if parsed.get("method").and_then(|m| m.as_str()) == Some("roots/list") {
                        write(&serde_json::json!({
                            "jsonrpc": "2.0", "id": parsed["id"], "result": { "roots": [] }
                        }));
                        continue;
                    }
                    return parsed;
                }
            };

            write_json(&serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "client-a", "version": "1.0" } }
            }));
            let _ = next_resp(&mut write_json);
            write_json(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

            // mm1 registers cleanly
            write_json(&serde_json::json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "register_session", "arguments": { "role": "mastermind", "model": "claude-opus-4-6" } }
            }));
            let r1 = next_resp(&mut write_json);
            assert_ne!(r1["result"]["isError"], true);

            // mm2 requests force_takeover -> with WAIT_SECS=0 returns pending_tui_confirmation
            write_json(&serde_json::json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": {
                    "name": "register_session",
                    "arguments": {
                        "role": "mastermind",
                        "model": "gpt-5.3-codex",
                        "force_takeover": true,
                        "reason": "context full"
                    }
                }
            }));
            let r2 = next_resp(&mut write_json);
            assert_ne!(r2["result"]["isError"], true, "r2={r2}");
            let payload: serde_json::Value =
                serde_json::from_str(r2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(payload["status"], "pending_tui_confirmation");
            assert!(payload["request_id"].as_i64().unwrap() >= 1);
            assert!(payload["session_id"].as_str().is_some());

            drop(stdin);
            assert!(child.wait().unwrap().success());
        }

        // 2. Test live TUI confirmation unblocks waiting register_session (GARY_TAKEOVER_WAIT_SECS=5)
        let repo2 = init_temp_repo();
        let mut child = Command::new(gary_bin)
            .current_dir(repo2.path())
            .env("GARY_DATA_DIR", data_dir)
            .env("GARY_TAKEOVER_WAIT_SECS", "5")
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp (wait check)");
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());

        let mut write_json = |val: &serde_json::Value| {
            writeln!(stdin, "{}", serde_json::to_string(val).unwrap()).unwrap();
            stdin.flush().unwrap();
        };
        let mut next_resp = |write: &mut dyn FnMut(&serde_json::Value)| -> serde_json::Value {
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                let parsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                if parsed.get("method").and_then(|m| m.as_str()) == Some("roots/list") {
                    write(&serde_json::json!({
                        "jsonrpc": "2.0", "id": parsed["id"], "result": { "roots": [] }
                    }));
                    continue;
                }
                return parsed;
            }
        };

        write_json(&serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "shared-ide", "version": "2.0" } }
        }));
        let _ = next_resp(&mut write_json);
        write_json(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        write_json(&serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "register_session", "arguments": { "role": "mastermind", "model": "claude-opus-4-6" } }
        }));
        let r1 = next_resp(&mut write_json);
        let mm1_rec: serde_json::Value =
            serde_json::from_str(r1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let mm1_sid = mm1_rec["session_id"].as_str().unwrap().to_string();

        // Spawn simulated TUI thread that waits for the pending request and presses 'y'
        let repo2_path = repo2.path().to_path_buf();
        let tui_thread = std::thread::spawn(move || {
            let start = Instant::now();
            loop {
                if let Ok(store) = Store::open(&repo2_path)
                    && let Ok(Some(_req)) = sessions::latest_pending_takeover(&store.conn)
                {
                    let mut app = AppState::new_with_config(store, TuiConfig::default()).unwrap();
                    assert!(matches!(app.modal, Modal::ConfirmTakeover { .. }));
                    handle_key(&mut app, KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(4), "timed out waiting for pending takeover");
                std::thread::sleep(Duration::from_millis(50));
            }
        });

        // Challenger calls register_session(force_takeover=true) and blocks until TUI confirms
        write_json(&serde_json::json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": {
                    "role": "mastermind",
                    "model": "gpt-5.3-codex",
                    "force_takeover": true,
                    "reason": "mastermind handoff"
                }
            }
        }));
        let r2 = next_resp(&mut write_json);
        tui_thread.join().unwrap();
        assert_ne!(r2["result"]["isError"], true, "r2={r2}");
        let mm2_rec: serde_json::Value =
            serde_json::from_str(r2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mm2_rec["role"], "mastermind");
        assert_eq!(mm2_rec["model"], "gpt-5.3-codex");
        let mm2_sid = mm2_rec["session_id"].as_str().unwrap().to_string();
        assert_ne!(mm1_sid, mm2_sid);

        // Old Mastermind mm1 is now rejected on sync_state; mm2 succeeds
        write_json(&serde_json::json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "sync_state", "arguments": { "session_id": mm1_sid } }
        }));
        let s1 = next_resp(&mut write_json);
        assert_eq!(s1["result"]["isError"], true, "demoted mm1 must fail: {s1}");

        write_json(&serde_json::json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "sync_state", "arguments": { "session_id": mm2_sid } }
        }));
        let s2 = next_resp(&mut write_json);
        assert_ne!(s2["result"]["isError"], true, "promoted mm2 must succeed: {s2}");

        drop(stdin);
        assert!(child.wait().unwrap().success());
    });
}
