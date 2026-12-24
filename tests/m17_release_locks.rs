//! `sync_state(release_locks=[...])`: a mastermind releases its own locks over MCP.
//!
//! Every call goes through the real `gary mcp` stdio server, and commits go through the
//! real pre-commit hook.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};

use gary::core::{locks, mastermind};
use gary::store::Store;
use gary::worktree;
use serde_json::{Value, json};
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// A temporary repo initialized by the real `gary` binary (so the real pre-commit hook is
/// installed). Gary and git state are isolated through variables that child processes inherit.
struct Fixture {
    repo: TempDir,
    previous: Vec<(&'static str, Option<OsString>)>,
    _state: TempDir,
    _guard: MutexGuard<'static, ()>,
}

impl Fixture {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let repo = tempfile::tempdir().expect("repo tempdir");
        let state = tempfile::tempdir().expect("state tempdir");
        let gitconfig = state.path().join("gitconfig");
        std::fs::write(&gitconfig, "").unwrap();
        let mut previous = Vec::new();
        for (key, value) in [
            ("GARY_DATA_DIR", state.path().join("data")),
            ("GARY_HOME_DIR", state.path().join("home")),
            // A global core.hooksPath would bypass the hook these tests rely on.
            ("GIT_CONFIG_GLOBAL", gitconfig),
        ] {
            previous.push((key, std::env::var_os(key)));
            // SAFETY: serialized by ENV_LOCK, which the fixture holds until it is dropped.
            unsafe { std::env::set_var(key, value) };
        }
        let fx = Self { repo, previous, _state: state, _guard: guard };

        let root = fx.repo.path();
        git_ok(root, &["init"]);
        git_ok(root, &["config", "user.name", "Gary Test"]);
        git_ok(root, &["config", "user.email", "gary@example.com"]);
        git_ok(root, &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("src/api")).unwrap();
        std::fs::write(root.join("src/api/mod.rs"), "pub fn api() {}\n").unwrap();
        git_ok(root, &["add", "-A"]);
        git_ok(root, &["commit", "-m", "init"]);

        let out = fx.gary(&["init", "--global", "--yes", "--no-index"]);
        assert!(out.status.success(), "gary init failed: {}", stderr(&out));
        fx
    }

    fn gary(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gary"))
            .arg("--repo")
            .arg(self.repo.path())
            .args(args)
            .output()
            .expect("run gary")
    }

    fn store(&self) -> Store {
        Store::open(self.repo.path()).expect("open store")
    }

    fn lock(&self, path: &str, task_id: Option<&str>, locked_by: &str) {
        self.store()
            .tx(|tx| locks::insert_lock_tx(tx, path, None, task_id, locked_by, "test reason", None))
            .expect("insert lock");
    }

    fn active_paths(&self) -> Vec<String> {
        locks::list_all_active_locks(&self.store().conn)
            .expect("list locks")
            .into_iter()
            .map(|l| l.module_path)
            .collect()
    }

    /// Continuity doc revision and number of log entries.
    fn continuity(&self) -> (u64, usize) {
        let store = self.store();
        let log = mastermind::list_log(&store.conn, 100).expect("list log");
        (mastermind::load_doc(&store.conn).revision, log.len())
    }

    fn worktree(&self, task_id: &str) -> PathBuf {
        worktree::ensure_worktree(&self.store().paths, task_id)
            .expect("ensure worktree")
            .0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for (key, value) in &self.previous {
            // SAFETY: `_guard` is still held here; fields drop after this body.
            unsafe {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git")
}

fn git_ok(dir: &Path, args: &[&str]) {
    let out = git(dir, args);
    assert!(out.status.success(), "git {args:?} failed: {}", stderr(&out));
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A running `gary mcp` server. Declare it after the `Fixture`, so it stops first.
struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl Mcp {
    fn start(fx: &Fixture) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gary"))
            .arg("--repo")
            .arg(fx.repo.path())
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn gary mcp");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Self { child, stdin, stdout, next_id: 0 };
        mcp.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }),
        );
        mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).expect("read MCP stdout");
            assert!(n > 0, "unexpected EOF on MCP stdout");
            let mut message: Value = serde_json::from_str(&line).expect("JSON-RPC line");
            if message["id"] == id {
                assert!(message.get("error").is_none(), "{method} failed: {message}");
                return message["result"].take();
            }
        }
    }

    /// `Ok` holds the tool's JSON result, `Err` the message of a tool error.
    fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = self.request("tools/call", json!({ "name": tool, "arguments": arguments }));
        let text = result["content"][0]["text"].as_str().expect("text content");
        if result["isError"] == true {
            Err(text.to_string())
        } else {
            Ok(serde_json::from_str(text).expect("tool result is JSON"))
        }
    }

    fn register(&mut self, role: &str) -> String {
        let session = self
            .call("register_session", json!({ "role": role, "model": "test-model" }))
            .expect("register session");
        session["session_id"].as_str().unwrap().to_string()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        // The server exits when its stdin closes.
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

fn paths(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap_or_else(|| panic!("expected a list of locks, got {list}"))
        .iter()
        .map(|l| l["module_path"].as_str().unwrap())
        .collect()
}

#[test]
fn mastermind_releases_shared_lock_and_blocked_commit_then_succeeds() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind");
    fx.lock("src/other.rs", None, "mastermind");
    let wt = fx.worktree("T001");
    std::fs::write(wt.join("src/api/mod.rs"), "pub fn api() -> u8 { 1 }\n").unwrap();
    git_ok(&wt, &["add", "-A"]);

    let blocked = git(&wt, &["commit", "-m", "change api"]);
    assert!(!blocked.status.success(), "the hook must block the commit first");
    assert!(
        stderr(&blocked).contains("GARY: src/api/mod.rs is locked by mastermind"),
        "stderr={}",
        stderr(&blocked)
    );

    let mut mcp = Mcp::start(&fx);
    let sid = mcp.register("mastermind");
    let res = mcp
        .call("sync_state", json!({ "session_id": sid, "release_locks": ["./src/api/"] }))
        .expect("release");
    assert_eq!(
        res["released_locks"],
        json!([{ "module_path": "src/api", "task_id": null, "reason": "test reason" }])
    );
    assert_eq!(paths(&res["active_locks"]), ["src/other.rs"]);
    assert_eq!(fx.active_paths(), ["src/other.rs"]);

    let commit = git(&wt, &["commit", "-m", "change api"]);
    assert!(commit.status.success(), "commit still blocked: {}", stderr(&commit));
}

#[test]
fn worker_session_is_refused_before_any_lock_is_looked_at() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind");
    fx.lock("src/human.rs", None, "human");

    let mut mcp = Mcp::start(&fx);
    mcp.register("mastermind");
    let worker = mcp.register("worker");
    for path in ["src/api", "src/human.rs", "src/missing.rs"] {
        let err = mcp
            .call("sync_state", json!({ "session_id": worker, "release_locks": [path] }))
            .expect_err("a worker must be refused");
        assert!(err.contains("sync_state requires role mastermind"), "{path}: {err}");
    }
    assert_eq!(fx.active_paths(), ["src/api", "src/human.rs"]);
}

#[test]
fn human_lock_is_refused_with_the_same_message_as_gary_unlock() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "human");
    fx.lock("src/api", None, "mastermind");

    let mut mcp = Mcp::start(&fx);
    let sid = mcp.register("mastermind");
    let err = mcp
        .call("sync_state", json!({ "session_id": sid, "release_locks": ["src/api"] }))
        .expect_err("a human lock must be refused");
    assert!(err.contains("src/api has a human lock"), "{err}");

    let cli = fx.gary(&["unlock", "src/api"]);
    assert_eq!(stderr(&cli).trim(), format!("error: {err}"));
    assert_eq!(fx.active_paths(), ["src/api", "src/api"]);
}

#[test]
fn one_bad_path_releases_nothing_and_saves_no_checkpoint_or_handoff() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind");
    fx.lock("src/human.rs", None, "human");

    let mut mcp = Mcp::start(&fx);
    let sid = mcp.register("mastermind");
    let first = mcp.call("sync_state", json!({ "session_id": sid })).unwrap();
    let before = fx.continuity();

    for bad in ["src/missing.rs", "src/human.rs"] {
        let err = mcp
            .call(
                "sync_state",
                json!({
                    "session_id": sid,
                    "release_locks": ["src/api", bad],
                    "checkpoint": { "current_phase": "plan finished" },
                    "checkpoint_summary": "locks released",
                    "handoff": true
                }),
            )
            .expect_err("one bad path must fail the whole call");
        assert!(err.contains(bad), "the error must name {bad}: {err}");
        assert_eq!(fx.active_paths(), ["src/api", "src/human.rs"], "{bad}");
        assert_eq!(fx.continuity(), before, "{bad}: checkpoint was saved");
    }

    // The failed calls did not consume the delta, and the corrected call does everything.
    let res = mcp
        .call(
            "sync_state",
            json!({
                "session_id": sid,
                "release_locks": ["src/api"],
                "checkpoint": { "current_phase": "plan finished" },
                "handoff": true
            }),
        )
        .expect("corrected call");
    assert_eq!(res["since"], first["now"]);
    assert_eq!(paths(&res["released_locks"]), ["src/api"]);
    assert_eq!(res["mastermind_doc"]["current_phase"], "plan finished");
    assert_eq!(fx.active_paths(), ["src/human.rs"]);
    assert_eq!(fx.continuity(), (before.0 + 1, before.1 + 1));
}

#[test]
fn omitting_release_locks_changes_nothing() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind");
    fx.lock("src/human.rs", None, "human");
    fx.lock("src/task.rs", Some("T001"), "mastermind");
    let all = ["src/api", "src/human.rs", "src/task.rs"];

    let mut mcp = Mcp::start(&fx);
    let sid = mcp.register("mastermind");
    for args in [
        json!({ "session_id": sid }),
        json!({ "session_id": sid, "release_locks": null }),
        json!({ "session_id": sid, "checkpoint_summary": "still working" }),
    ] {
        let res = mcp.call("sync_state", args.clone()).expect("sync");
        assert!(res.get("released_locks").is_none(), "{args}: {res}");
        assert_eq!(paths(&res["active_locks"]).len(), all.len(), "{args}");
        assert_eq!(fx.active_paths(), all, "{args}");
    }
}

#[test]
fn server_still_lists_exactly_seven_tools_and_sync_state_offers_release_locks() {
    let fx = Fixture::new();
    let mut mcp = Mcp::start(&fx);
    let result = mcp.request("tools/list", json!({}));
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 7);
    let names: BTreeSet<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let expected = BTreeSet::from([
        "register_session",
        "query_graph",
        "sync_state",
        "plan_tasks",
        "claim_task",
        "log_checkpoint",
        "submit_or_review",
    ]);
    assert_eq!(names, expected);

    let sync = tools.iter().find(|t| t["name"] == "sync_state").unwrap();
    let schema = &sync["inputSchema"];
    assert!(schema["properties"]["release_locks"].is_object(), "schema={schema}");
    let required = schema["required"].as_array().cloned().unwrap_or_default();
    assert!(!required.contains(&json!("release_locks")), "schema={schema}");
}
