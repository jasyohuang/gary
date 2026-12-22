use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use gary::core::brief::{build_starter_prompt, list_tasks};
use gary::core::config::load_workflow_config;
use gary::core::mastermind::MastermindDocPatch;
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, TaskInput};
use gary::graph::indexer::index_repo;
use gary::graph::overview::build_repo_overview;
use gary::graph::query::query_graph;
use gary::store::schema::{apply_pragmas, migrate};
use gary::store::{Store, StoreMode};
use rusqlite::Connection;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn with_data_dir<F: FnOnce(&Path)>(f: F) {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = tempfile::tempdir().expect("data tempdir");
    let prev = std::env::var_os("GARY_DATA_DIR");
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        std::env::set_var("GARY_DATA_DIR", data_dir.path());
    }
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(data_dir.path())));
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        if let Some(p) = prev {
            std::env::set_var("GARY_DATA_DIR", p);
        } else {
            std::env::remove_var("GARY_DATA_DIR");
        }
    }
    if let Err(payload) = res {
        std::panic::resume_unwind(payload);
    }
}

fn init_git_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir)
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
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    run(&["add", "-A"]);
    run(&["commit", "-m", "init"]);
}

fn create_brownfield_repo() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();

    // Workspace manifests & docs
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/api\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    std::fs::write(root.join("README.md"), "# Brownfield App\n").unwrap();
    std::fs::write(root.join("AGENTS.md"), "Use snake_case in Rust.\n").unwrap();
    std::fs::write(
        root.join("package.json"),
        r#"{"name":"web","scripts":{"test":"vitest run","build":"vite build"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{
  // JSONC comment allowed
  "compilerOptions": {
    "baseUrl": ".",
    "paths": {
      "@/*": ["web/src/*"]
    }
  }
}"#,
    )
    .unwrap();

    // Nested Rust crate (`crates/api/src/...`) + unrelated crate with colliding generic name `new`/`get`
    std::fs::create_dir_all(root.join("crates/api/src")).unwrap();
    std::fs::write(
        root.join("crates/api/Cargo.toml"),
        "[package]\nname = \"api\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/api/src/types.rs"),
        "pub struct AuthUser { pub id: u64 }\npub fn verify_session_token(tok: &str) -> bool { !tok.is_empty() }\npub fn new() -> AuthUser { AuthUser { id: 1 } }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/api/src/lib.rs"),
        "use crate::types::verify_session_token;\npub fn handle_req(tok: &str) -> bool { verify_session_token(tok) }\npub fn unique_cross_file_fn() -> bool { true }\n",
    )
    .unwrap();

    std::fs::create_dir_all(root.join("crates/other/src")).unwrap();
    std::fs::write(
        root.join("crates/other/src/other.rs"),
        "pub fn new() -> i32 { 0 }\npub fn call_generic_and_unique() { let _ = new(); unique_cross_file_fn(); }\n",
    )
    .unwrap();

    // TypeScript with `@/*` path alias
    std::fs::create_dir_all(root.join("web/src/components")).unwrap();
    std::fs::write(
        root.join("web/src/components/Button.tsx"),
        "export function Button(label: string) { return label; }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("web/src/app.ts"),
        "import { Button } from '@/components/Button';\nexport function renderApp() { return Button('go'); }\n",
    )
    .unwrap();

    init_git_repo(root);
    dir
}

#[test]
fn resolver_handles_nested_rust_crate_ts_alias_and_avoids_generic_false_positives() {
    with_data_dir(|_| {
        let repo = create_brownfield_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        index_repo(&mut store, true).expect("index");

        // 1. Nested Rust crate `crate::types` resolved from `crates/api/src/lib.rs`
        let types_slice = query_graph(&store.conn, "crates/api/src/types.rs", 1).unwrap();
        assert!(
            types_slice
                .imported_by
                .iter()
                .any(|r| r.file == "crates/api/src/lib.rs"),
            "expected crates/api/src/lib.rs in imported_by, got {:?}",
            types_slice.imported_by
        );

        // Signature populated on indexed symbols
        let fn_match = types_slice
            .matches
            .iter()
            .find(|m| m.symbol == "verify_session_token")
            .expect("verify_session_token node");
        assert!(
            fn_match.signature.contains("pub fn verify_session_token"),
            "unexpected signature: {:?}",
            fn_match.signature
        );

        // 2. TypeScript `@/components/Button` alias resolved from `web/src/app.ts`
        let btn_slice = query_graph(&store.conn, "web/src/components/Button.tsx", 1).unwrap();
        assert!(
            btn_slice
                .imported_by
                .iter()
                .any(|r| r.file == "web/src/app.ts"),
            "expected web/src/app.ts in imported_by, got {:?}",
            btn_slice.imported_by
        );

        // 3. Unique non-generic call resolves globally, ambiguous generic `new` does NOT false-link
        let unique_edges: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM graph_edges WHERE edge_kind = 'calls' AND dst_name = 'unique_cross_file_fn' AND dst_node_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unique_edges, 1, "unique cross-file call should resolve");

        let bogus_new_edges: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*)
                 FROM graph_edges e
                 JOIN graph_nodes src ON src.node_id = e.src_node_id
                 JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
                 WHERE e.edge_kind = 'calls'
                   AND e.dst_name = 'new'
                   AND src.file_path = 'crates/other/src/other.rs'
                   AND dst.file_path = 'crates/api/src/types.rs'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bogus_new_edges, 0, "generic `new` must not false-link across crates");

        // 4. Repo overview aggregates languages, docs, manifests, commands, and hubs
        let ov = build_repo_overview(&store).unwrap();
        assert_eq!(ov.total_indexed_files, 5);
        assert!(ov.existing_docs.iter().any(|d| d == "AGENTS.md"));
        assert!(ov.existing_docs.iter().any(|d| d == "README.md"));
        assert!(ov.manifests.iter().any(|m| m == "Cargo.toml"));
        assert!(ov.manifests.iter().any(|m| m == "tsconfig.json"));
        assert!(ov.detected_test_commands.contains(&"cargo test --workspace".to_string()));
        assert!(ov.detected_test_commands.contains(&"npm test".to_string()));
        assert!(
            ov.coupling_hubs
                .iter()
                .any(|h| h.file_path == "crates/api/src/types.rs"
                    && h.key_symbols.iter().any(|s| s.contains("AuthUser") || s.contains("verify_session_token")))
        );
    });
}

#[test]
fn init_autodetects_test_cmd_and_ask_overview_works() {
    with_data_dir(|data_dir| {
        let repo = create_brownfield_repo();
        let gary_bin = env!("CARGO_BIN_EXE_gary");

        let init_out = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["init", "-y"])
            .output()
            .expect("gary init -y");
        assert!(
            init_out.status.success(),
            "init stderr: {}",
            String::from_utf8_lossy(&init_out.stderr)
        );
        let init_stdout = String::from_utf8_lossy(&init_out.stdout);
        assert!(
            init_stdout.contains("cargo test --workspace"),
            "stdout: {init_stdout}"
        );

        let store = Store::open(repo.path()).unwrap();
        let cfg = load_workflow_config(&store.conn);
        assert_eq!(cfg.test_command, "cargo test --workspace");

        let ask_out = Command::new(gary_bin)
            .current_dir(repo.path())
            .env("GARY_DATA_DIR", data_dir)
            .args(["ask", "overview", "--json"])
            .output()
            .expect("gary ask overview --json");
        assert!(
            ask_out.status.success(),
            "ask stderr: {}",
            String::from_utf8_lossy(&ask_out.stderr)
        );
        let parsed: serde_json::Value = serde_json::from_slice(&ask_out.stdout).unwrap();
        assert_eq!(parsed["total_indexed_files"], 5);
        assert!(!parsed["coupling_hubs"].as_array().unwrap().is_empty());
    });
}

#[test]
fn multi_model_routing_slim_prompt_worker_repo_context_and_v4_to_v5_migration() {
    with_data_dir(|_| {
        // Part A: schema v4 -> v5 migration clears last_index_ms so signatures re-index
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("v4.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            apply_pragmas(&conn).unwrap();
            // Simulate legacy v4 table shape
            conn.execute_batch(
                "CREATE TABLE sessions (session_id TEXT PRIMARY KEY);
                 CREATE TABLE tasks (task_id TEXT PRIMARY KEY, title TEXT NOT NULL);
                 CREATE TABLE graph_files (file_path TEXT PRIMARY KEY, file_hash TEXT NOT NULL, language TEXT NOT NULL, indexed_at INTEGER NOT NULL);
                 CREATE TABLE graph_nodes (node_id INTEGER PRIMARY KEY AUTOINCREMENT, file_path TEXT NOT NULL, file_hash TEXT NOT NULL, symbol_name TEXT NOT NULL, kind TEXT NOT NULL, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL);
                 CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta (key, value) VALUES ('last_index_ms', '9999999999');
                 INSERT INTO graph_files VALUES ('a.rs', 'oldhash', 'rust', 1);
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        {
            let mut conn = Connection::open(&db_path).unwrap();
            migrate(&mut conn).expect("migrate v4 -> v5");
            let ver: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(ver, 5);
            let meta_cnt: i64 = conn
                .query_row("SELECT COUNT(*) FROM meta WHERE key = 'last_index_ms'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(meta_cnt, 0, "migration v5 must clear last_index_ms");
            let hash: String = conn
                .query_row("SELECT file_hash FROM graph_files WHERE file_path = 'a.rs'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(hash, "", "migration v5 must clear file_hash to populate signatures");
        }

        // Part B: multi-model routing + slim starter prompt + claim_task repo_context
        let repo = create_brownfield_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();

        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "wk", "opencode", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        sessions::register(&mut store, "wk", Role::Worker, "haiku", false).unwrap();

        let plan = tasks::plan_tasks_with_options(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Add button variant".into(),
                spec: "Add secondary variant to Button component in web/src/components/Button.tsx. ".repeat(8),
                acceptance_criteria: "npm test passes".into(),
                depends_on: vec![],
                modules: vec!["web/src/components/Button.tsx".into()],
                priority: Some(100),
                complexity: Some("low".into()),
                recommended_model: Some("haiku".into()),
            }],
            vec![],
            Some(&MastermindDocPatch {
                architecture_overview: Some("Rust workspace API + TS web frontend with @/* aliases.".into()),
                conventions: Some(vec!["Keep functions small and typed".into()]),
                risks_and_constraints: Some(vec!["Do not break Button props".into()]),
                ..Default::default()
            }),
            None,
        )
        .unwrap();
        assert_eq!(plan.task_ids, vec!["T001"]);

        let saved_tasks = list_tasks(&store.conn).unwrap();
        assert_eq!(saved_tasks[0].complexity.as_deref(), Some("low"));
        assert_eq!(saved_tasks[0].recommended_model.as_deref(), Some("haiku"));

        let sp = build_starter_prompt(&store, "T001").unwrap();
        assert_eq!(sp.complexity.as_deref(), Some("low"));
        assert_eq!(sp.recommended_model.as_deref(), Some("haiku"));
        assert!(sp.prompt_text.contains("Model Routing:** low · haiku"));
        assert!(sp.prompt_text.contains("claim_task()"));
        assert!(
            !sp.prompt_text.contains("### Acceptance Criteria"),
            "slim starter prompt should not duplicate acceptance criteria wall"
        );

        let claimed = tasks::claim_task(&mut store, "wk", Some("T001")).unwrap();
        let rc = claimed.repo_context.expect("repo_context injected");
        assert!(rc.architecture_overview.contains("Rust workspace API"));
        assert_eq!(rc.conventions, vec!["Keep functions small and typed"]);
        assert_eq!(rc.risks_and_constraints, vec!["Do not break Button props"]);
        assert!(!claimed.graph_slices.is_empty());
        assert!(
            claimed.graph_slices[0]
                .matches
                .iter()
                .any(|m| m.signature.contains("function Button(label: string)")),
            "claim_task graph slice should include symbol signatures"
        );
    });
}

#[test]
fn mcp_sync_state_returns_overview_then_delta_omits_unchanged_doc() {
    with_data_dir(|data_dir| {
        let repo = create_brownfield_repo();
        let gary_bin = env!("CARGO_BIN_EXE_gary");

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

        let init_line = serde_json::to_string(&serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        }))
        .unwrap();
        writeln!(stdin, "{init_line}").unwrap();
        stdin.flush().unwrap();
        let mut init_resp = String::new();
        reader.read_line(&mut init_resp).unwrap();

        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        stdin.flush().unwrap();

        let mut send = |val: serde_json::Value| -> serde_json::Value {
            let line = serde_json::to_string(&val).unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
            let mut resp = String::new();
            reader.read_line(&mut resp).unwrap();
            serde_json::from_str(&resp).unwrap()
        };

        let reg = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "register_session",
                "arguments": {
                    "role": "mastermind",
                    "model": "opus",
                    "repo_path": repo.path().display().to_string()
                }
            }
        }));
        let reg_txt = reg["result"]["content"][0]["text"].as_str().unwrap();
        let reg_json: serde_json::Value = serde_json::from_str(reg_txt).unwrap();
        let sid = reg_json["session_id"].as_str().unwrap().to_string();

        // 1. query_graph(target="overview") works over MCP
        let ov_resp = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {
                "name": "query_graph",
                "arguments": { "target": "overview", "session_id": sid }
            }
        }));
        let ov_json: serde_json::Value =
            serde_json::from_str(ov_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(ov_json["total_indexed_files"], 5);

        // 2. First sync_state includes repo_overview when mastermind_doc is empty
        let s1 = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": { "session_id": sid }
            }
        }));
        let s1_json: serde_json::Value =
            serde_json::from_str(s1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(s1_json["repo_overview"].is_object(), "first sync should include repo_overview");

        // 3. Save a checkpoint so mastermind_doc.revision > 0
        let s2 = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": {
                    "session_id": sid,
                    "checkpoint": { "project_goal": "Brownfield feature" },
                    "checkpoint_summary": "Seeded doc"
                }
            }
        }));
        let s2_json: serde_json::Value =
            serde_json::from_str(s2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(s2_json["mastermind_doc"].is_object());
        assert_eq!(s2_json["mastermind_doc_unchanged"], false);

        // 4. Repeat sync_state without changes delta-omits mastermind_doc
        let s3 = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": { "session_id": sid }
            }
        }));
        let s3_json: serde_json::Value =
            serde_json::from_str(s3["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(s3_json["mastermind_doc_unchanged"], true);
        assert!(s3_json.get("mastermind_doc").is_none(), "unchanged doc should be omitted");
        assert!(s3_json["mastermind_doc_revision"].as_i64().unwrap() >= 1);

        // 5. full_doc=true forces returning full mastermind_doc
        let s4 = send(serde_json::json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {
                "name": "sync_state",
                "arguments": { "session_id": sid, "full_doc": true }
            }
        }));
        let s4_json: serde_json::Value =
            serde_json::from_str(s4["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(s4_json["mastermind_doc"].is_object(), "full_doc=true must include mastermind_doc");

        drop(stdin);
        let _ = child.wait();
    });
}
