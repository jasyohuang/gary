use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::sessions;
use gary::store::Store;
use gary::tui::app::{AppState, Modal};
use gary::tui::handle_key;
use gary::tui::theme::TuiConfig;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct DataDirGuard {
    prev: Option<std::ffi::OsString>,
}

impl DataDirGuard {
    fn set(path: &Path) -> Self {
        let prev = std::env::var_os("GARY_DATA_DIR");
        // SAFETY: serialized across tests in this binary by `ENV_LOCK`.
        unsafe {
            std::env::set_var("GARY_DATA_DIR", path);
        }
        Self { prev }
    }
}

impl Drop for DataDirGuard {
    fn drop(&mut self) {
        // SAFETY: serialized across tests in this binary by `ENV_LOCK`.
        unsafe {
            if let Some(p) = &self.prev {
                std::env::set_var("GARY_DATA_DIR", p);
            } else {
                std::env::remove_var("GARY_DATA_DIR");
            }
        }
    }
}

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
    run(&["config", "user.name", "Gary E2E"]);
    run(&["config", "user.email", "gary-e2e@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/shared.rs"),
        "pub fn shared_api() -> i32 { 1 }\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/mod_a.rs"),
        "pub fn a() -> i32 { crate::shared::shared_api() }\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/mod_b.rs"),
        "pub fn b() -> i32 { crate::shared::shared_api() }\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("web.ts"),
        "export function ui(): string { return 'ok'; }\n",
    )
    .unwrap();
    run(&["add", "-A"]);
    run(&["commit", "-m", "initial commit"]);
    dir
}

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
    next_id: i64,
}

impl McpClient {
    fn spawn(repo: &Path, data_dir: &Path, home_dir: &Path, client_name: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(repo)
            .env("GARY_DATA_DIR", data_dir)
            .env("GARY_HOME_DIR", home_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gary mcp");

        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut client = Self {
            child,
            stdin: Some(stdin),
            reader: BufReader::new(stdout),
            next_id: 1,
        };

        let init_res = client.request(
            "initialize",
            serde_json::json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": "1.0.0" }
            }),
        );
        assert!(
            init_res["result"]["capabilities"]["tools"].is_object(),
            "unexpected initialize response: {init_res}"
        );
        client.notify("notifications/initialized");
        client
    }

    fn send(&mut self, val: serde_json::Value) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        let line = serde_json::to_string(&val).unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str) {
        self.send(serde_json::json!({
            "jsonrpc": "2.0",
            "method": method
        }));
    }

    fn read_json_line(&mut self) -> serde_json::Value {
        let mut line = String::new();
        let n = self
            .reader
            .read_line(&mut line)
            .expect("read MCP stdout line");
        assert!(n > 0, "unexpected EOF reading MCP stdout");
        let parsed: serde_json::Value = serde_json::from_str(line.trim())
            .unwrap_or_else(|e| panic!("stdout pollution (non-JSON-RPC line, {e}): {line:?}"));
        assert_eq!(
            parsed["jsonrpc"], "2.0",
            "stdout line missing jsonrpc=2.0: {line}"
        );
        parsed
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        loop {
            let msg = self.read_json_line();
            if msg["id"] == id {
                return msg;
            }
        }
    }

    fn call_tool(&mut self, name: &str, arguments: serde_json::Value) -> (bool, serde_json::Value) {
        let resp = self.request(
            "tools/call",
            serde_json::json!({
                "name": name,
                "arguments": arguments
            }),
        );
        let is_err = resp["result"]["isError"].as_bool().unwrap_or(false);
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        let parsed = serde_json::from_str(text)
            .unwrap_or_else(|_| serde_json::Value::String(text.to_string()));
        (is_err, parsed)
    }

    fn close_cleanly(mut self) {
        drop(self.stdin.take());
        let mut line = String::new();
        while self.reader.read_line(&mut line).unwrap_or(0) > 0 {
            if !line.trim().is_empty() {
                let parsed: serde_json::Value = serde_json::from_str(line.trim())
                    .unwrap_or_else(|e| panic!("stdout pollution on shutdown ({e}): {line:?}"));
                assert_eq!(parsed["jsonrpc"], "2.0");
            }
            line.clear();
        }
        let status = self.child.wait().expect("wait mcp child");
        assert!(status.success(), "mcp child exited with {status:?}");
    }

    fn kill_abruptly(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn e2e_full_lifecycle_global_zero_footprint() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let data_dir = tempfile::tempdir().unwrap();
    let home_dir = tempfile::tempdir().unwrap();
    let repo = init_temp_repo();
    let gary_bin = env!("CARGO_BIN_EXE_gary");

    let d = data_dir.path();
    let h = home_dir.path();
    let _data_dir_guard = DataDirGuard::set(d);

    // 1. `gary init --global` -> zero untracked files in repo
    let init_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "init", "--global"])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    let st1 = Command::new("git")
        .current_dir(repo.path())
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&st1.stdout).trim().is_empty());
    config::save_workflow_config(
        &Store::open(repo.path()).unwrap(),
        &WorkflowConfig { merge_policy: "mastermind_approve".into(), ..Default::default() },
    )
    .unwrap();

    // 2. Mastermind lease + competing claim + force_takeover
    let mut mm1 = McpClient::spawn(repo.path(), d, h, "claude-code");
    let (err, _) = mm1.call_tool(
        "register_session",
        serde_json::json!({ "role": "mastermind", "model": "claude-opus-4" }),
    );
    assert!(!err);

    let mut mm2 = McpClient::spawn(repo.path(), d, h, "codex-cli");
    let (err, msg) = mm2.call_tool(
        "register_session",
        serde_json::json!({ "role": "mastermind", "model": "gpt-5" }),
    );
    assert!(err, "competing mastermind should fail: {msg}");

    // Confirm mm2's takeover interactively via gary tui (`ConfirmTakeover` + `y`).
    let repo_for_tui = repo.path().to_path_buf();
    let tui_thread = std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            if let Ok(store) = Store::open(&repo_for_tui)
                && let Ok(Some(_req)) = sessions::latest_pending_takeover(&store.conn)
            {
                let mut app = AppState::new_with_config(store, TuiConfig::default()).unwrap();
                assert!(matches!(app.modal, Modal::ConfirmTakeover { .. }));
                handle_key(&mut app, KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timed out waiting for mm2 takeover request"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    });

    let (err, takeover_res) = mm2.call_tool(
        "register_session",
        serde_json::json!({ "role": "mastermind", "model": "gpt-5", "force_takeover": true }),
    );
    tui_thread.join().unwrap();
    assert!(!err, "force_takeover should succeed after tui confirmation: {takeover_res}");
    assert_eq!(takeover_res["role"], "mastermind");
    assert_eq!(
        sessions::active_mastermind_count(&Store::open(repo.path()).unwrap().conn).unwrap(),
        1
    );
    mm1.close_cleanly();

    // 3. Mastermind plans T001 & T002 + shared lock on src/shared.rs
    let (err, plan_res) = mm2.call_tool(
        "plan_tasks",
        serde_json::json!({
            "tasks": [
                {
                    "task_id": "T001",
                    "title": "Implement module A feature",
                    "spec": "Add feat_a function",
                    "acceptance_criteria": "src/feat_a.rs exists",
                    "modules": ["src/mod_a.rs"],
                    "priority": 200
                },
                {
                    "task_id": "T002",
                    "title": "Implement module B feature",
                    "spec": "Add feat_b function",
                    "acceptance_criteria": "src/feat_b.rs exists",
                    "modules": ["src/mod_b.rs"],
                    "priority": 100
                }
            ],
            "locks": [
                {
                    "module_path": "src/shared.rs",
                    "reason": "shared API frozen by mastermind"
                }
            ]
        }),
    );
    assert!(!err, "plan_tasks failed: {plan_res}");

    // 4. Two workers claim tasks -> different tasks & worktrees outside repo under data_dir
    let mut w_a = McpClient::spawn(repo.path(), d, h, "opencode");
    let (err, _) = w_a.call_tool(
        "register_session",
        serde_json::json!({ "role": "worker", "model": "claude-sonnet-4" }),
    );
    assert!(!err);

    let mut w_b = McpClient::spawn(repo.path(), d, h, "antigravity");
    let (err, _) = w_b.call_tool(
        "register_session",
        serde_json::json!({ "role": "worker", "model": "gemini-3-pro" }),
    );
    assert!(!err);

    let (err, claim_a) = w_a.call_tool("claim_task", serde_json::json!({}));
    assert!(!err, "claim_a failed: {claim_a}");
    let (err, claim_b) = w_b.call_tool("claim_task", serde_json::json!({}));
    assert!(!err, "claim_b failed: {claim_b}");

    let task_a = claim_a["task"]["task_id"].as_str().unwrap().to_string();
    let task_b = claim_b["task"]["task_id"].as_str().unwrap().to_string();
    assert_ne!(task_a, task_b);

    let wt_a = PathBuf::from(claim_a["worktree_path"].as_str().unwrap());
    let wt_b = PathBuf::from(claim_b["worktree_path"].as_str().unwrap());
    assert!(wt_a.exists() && wt_a.starts_with(d));
    assert!(wt_b.exists() && wt_b.starts_with(d));

    // 5. Worker A writes new file + edits locked src/shared.rs -> hook rejects commit
    std::fs::write(wt_a.join("src/feat_a.rs"), "pub fn feat_a() -> i32 { 7 }\n").unwrap();
    std::fs::write(
        wt_a.join("src/shared.rs"),
        "pub fn shared_api() -> i32 { 999 }\n",
    )
    .unwrap();
    Command::new("git")
        .current_dir(&wt_a)
        .args(["add", "-A"])
        .output()
        .unwrap();
    let bad_commit = Command::new("git")
        .current_dir(&wt_a)
        .env("GARY_DATA_DIR", d)
        .args(["commit", "-m", "touch locked file"])
        .output()
        .unwrap();
    assert!(!bad_commit.status.success(), "pre-commit hook must block");

    // Revert shared.rs -> commit succeeds
    Command::new("git")
        .current_dir(&wt_a)
        .args(["reset", "HEAD", "src/shared.rs"])
        .output()
        .unwrap();
    Command::new("git")
        .current_dir(&wt_a)
        .args(["checkout", "--", "src/shared.rs"])
        .output()
        .unwrap();
    let good_commit = Command::new("git")
        .current_dir(&wt_a)
        .env("GARY_DATA_DIR", d)
        .args(["commit", "-m", "implement feat_a"])
        .output()
        .unwrap();
    assert!(
        good_commit.status.success(),
        "unlocked commit failed: {}",
        String::from_utf8_lossy(&good_commit.stderr)
    );

    // 6. Worker B logs failed, then CLI runs `gary rethink --task <task_b> --yes`
    std::fs::write(wt_b.join("src/mod_b.rs"), "pub fn b() -> i32 { 404 }\n").unwrap();
    let (err, _) = w_b.call_tool(
        "log_checkpoint",
        serde_json::json!({
            "task_id": task_b,
            "outcome": "failed",
            "summary": "unit test panics",
            "error_log": "panicked at mod_b test"
        }),
    );
    assert!(!err);

    let rt_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args([
            "--repo",
            repo.path().to_str().unwrap(),
            "rethink",
            "--task",
            &task_b,
            "--note",
            "pivot to cleaner design",
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(
        rt_out.status.success(),
        "rethink failed: {}",
        String::from_utf8_lossy(&rt_out.stderr)
    );

    // Assert abandoned attempt with rejected_approach and task_b == ready
    {
        // SAFETY: serialized by ENV_LOCK across tests in this binary.
        unsafe {
            std::env::set_var("GARY_DATA_DIR", d);
        }
        let store = Store::open(repo.path()).unwrap();
        let tb = brief::get_task(&store.conn, &task_b).unwrap().unwrap();
        assert_eq!(tb.status, "ready");
        let attempts = brief::list_attempts(&store.conn, &task_b).unwrap();
        let last = attempts.last().unwrap();
        assert_eq!(last.outcome, "abandoned");
        assert!(!last.rejected_approach.as_deref().unwrap_or("").is_empty());
    }

    // 7. Worker A re-claims (idempotent) and submits -> Mastermind sync_state & approve
    let (err, reclaim_a) = w_a.call_tool("claim_task", serde_json::json!({}));
    assert!(!err);
    assert_eq!(reclaim_a["task"]["task_id"], task_a);

    let (err, _) = w_a.call_tool(
        "submit_or_review",
        serde_json::json!({
            "task_id": task_a,
            "action": "submit",
            "notes": "tests green"
        }),
    );
    assert!(!err);

    let (err, sync_res) = mm2.call_tool("sync_state", serde_json::json!({}));
    assert!(!err);
    assert!(
        sync_res["review_queue"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["task_id"] == task_a),
        "sync_state missing {task_a} in review_queue: {sync_res}"
    );
    assert!(
        sync_res["failures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["task_id"] == task_b),
        "sync_state missing {task_b} failure: {sync_res}"
    );

    let (err, app_res) = mm2.call_tool(
        "submit_or_review",
        serde_json::json!({
            "task_id": task_a,
            "action": "approve",
            "notes": "LGTM"
        }),
    );
    assert!(!err, "approve failed: {app_res}");
    assert_eq!(app_res["status"], "done");
    assert!(
        repo.path().join("src/feat_a.rs").exists(),
        "merged file must exist in main repo"
    );

    // 8. Worker B claims task_b again, then crashes (child kill) -> `gary doctor` marks task_b orphaned
    let (err, reclaim_b) = w_b.call_tool("claim_task", serde_json::json!({ "task_id": task_b }));
    assert!(!err, "reclaim_b failed: {reclaim_b}");
    w_b.kill_abruptly();

    let doc_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "doctor", "--json"])
        .output()
        .unwrap();
    assert!(
        doc_out.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&doc_out.stderr)
    );
    {
        let store = Store::open(repo.path()).unwrap();
        let tb = brief::get_task(&store.conn, &task_b).unwrap().unwrap();
        assert_eq!(tb.status, "orphaned");
    }

    w_a.close_cleanly();
    mm2.close_cleanly();

    // 9. Final check: zero untracked files in global mode
    let st_final = Command::new("git")
        .current_dir(repo.path())
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&st_final.stdout).trim().is_empty(),
        "expected clean working tree, got: {}",
        String::from_utf8_lossy(&st_final.stdout)
    );
}

#[test]
fn e2e_local_init_creates_gary_dir_and_gitignore() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let data_dir = tempfile::tempdir().unwrap();
    let home_dir = tempfile::tempdir().unwrap();
    let repo = init_temp_repo();

    let out = Command::new(env!("CARGO_BIN_EXE_gary"))
        .env("GARY_DATA_DIR", data_dir.path())
        .env("GARY_HOME_DIR", home_dir.path())
        .args(["--repo", repo.path().to_str().unwrap(), "init", "--local"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "local init failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(repo.path().join(".gary/state.db").exists());
    let gi = std::fs::read_to_string(repo.path().join(".gitignore")).unwrap();
    assert!(gi.lines().any(|l| l.trim() == "/.gary/"));
}
