use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use gary::graph::indexer::index_repo;
use gary::graph::query::{file_neighbors, module_coupling_table, query_graph};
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
    std::fs::write(dir.path().join(".gitignore"), "").expect("gitignore");
    run(&["add", ".gitignore"]);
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
fn incremental_index_depth2_and_ask_cli() {
    with_data_dir(|data_dir| {
        let repo = init_temp_repo();
        let src_dir = repo.path().join("src");
        let web_dir = repo.path().join("web");
        let py_dir = repo.path().join("scripts");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&web_dir).unwrap();
        std::fs::create_dir_all(&py_dir).unwrap();

        std::fs::write(
            src_dir.join("leaf.rs"),
            r#"
pub fn foo() -> i32 {
    42
}
"#,
        )
        .unwrap();

        std::fs::write(
            src_dir.join("mid.rs"),
            r#"
use crate::leaf::foo;

pub fn mid_caller() -> i32 {
    foo()
}
"#,
        )
        .unwrap();

        std::fs::write(
            src_dir.join("main.rs"),
            r#"
use crate::mid::mid_caller;

pub fn top_caller() -> i32 {
    mid_caller()
}
"#,
        )
        .unwrap();

        std::fs::write(
            web_dir.join("app.ts"),
            r#"
import { helper } from "./helper";
export interface Widget { id: string; }
export function renderApp(): string {
    return helper();
}
"#,
        )
        .unwrap();

        std::fs::write(
            web_dir.join("helper.ts"),
            r#"
export function helper(): string {
    return "ok";
}
"#,
        )
        .unwrap();

        std::fs::write(
            py_dir.join("job.py"),
            r#"
import os

def run_job():
    return helper_py()

def helper_py():
    return 1
"#,
        )
        .unwrap();

        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let stats1 = index_repo(&mut store, false).expect("index 1");
        assert_eq!(stats1.files_scanned, 6);
        assert_eq!(stats1.files_changed, 6);
        assert!(stats1.nodes > 6);
        assert!(stats1.edges > 0);

        // Second run: zero changes
        let stats2 = index_repo(&mut store, false).expect("index 2");
        assert_eq!(stats2.files_scanned, 6);
        assert_eq!(stats2.files_changed, 0);

        // Edit one file: only 1 file re-parsed
        std::fs::write(
            py_dir.join("job.py"),
            r#"
import os

def run_job():
    return helper_py() + 1

def helper_py():
    return 1
"#,
        )
        .unwrap();
        let stats3 = index_repo(&mut store, false).expect("index 3");
        assert_eq!(stats3.files_changed, 1);

        // Depth 2 callers of `foo`
        let slice = query_graph(&store.conn, "foo", 2).expect("query_graph foo");
        assert!(slice.matches.iter().any(|m| m.symbol == "foo"));
        assert!(
            slice.callers.iter().any(|c| c.symbol == "mid_caller"),
            "expected mid_caller in hop1 callers: {:?}",
            slice.callers
        );
        let hop2 = slice.hop2.expect("hop2 present");
        assert!(
            hop2.callers.iter().any(|c| c.symbol == "top_caller"),
            "expected top_caller in hop2 callers: {:?}",
            hop2.callers
        );

        // TS cross-file import + call resolution
        let ts_slice = query_graph(&store.conn, "helper", 1).expect("query_graph helper");
        assert!(
            ts_slice.callers.iter().any(|c| c.symbol == "renderApp"),
            "expected renderApp calling helper: {:?}",
            ts_slice.callers
        );

        // Coupling table & file_neighbors
        let table = module_coupling_table(&store.conn).expect("coupling table");
        assert_eq!(table.len(), 6);
        let neighbors = file_neighbors(&store.conn, "src/leaf.rs", 2).expect("neighbors");
        assert!(neighbors.contains("src/mid.rs"));
        assert!(neighbors.contains("src/main.rs"));

        drop(store);

        // Binary CLI test: `gary ask "callers of foo" --json`
        let out = Command::new(env!("CARGO_BIN_EXE_gary"))
            .env("GARY_DATA_DIR", data_dir)
            .args([
                "--repo",
                repo.path().to_str().unwrap(),
                "ask",
                "callers of foo",
                "--json",
            ])
            .output()
            .expect("run gary ask");
        assert!(
            out.status.success(),
            "gary ask failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: serde_json::Value =
            serde_json::from_slice(&out.stdout).expect("valid json from ask");
        let callers = parsed["callers"].as_array().expect("callers array");
        assert!(
            callers.iter().any(|c| c["symbol"] == "mid_caller"),
            "ask json missing mid_caller: {parsed}"
        );
    });
}

#[test]
fn all_10_languages_parse_and_index() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let files = [
            ("a.rs", "fn rs_fn() { rs_helper(); }\nfn rs_helper() {}\n"),
            ("b.ts", "function tsFn(): void { tsHelper(); }\nfunction tsHelper() {}\n"),
            ("c.tsx", "export function MyComp() { return <div />; }\n"),
            ("d.js", "function jsFn() { jsHelper(); }\nfunction jsHelper() {}\n"),
            ("e.py", "def py_fn():\n    py_helper()\ndef py_helper():\n    pass\n"),
            ("f.go", "package main\nfunc goFn() { goHelper() }\nfunc goHelper() {}\n"),
            ("G.java", "class G { void m() { helper(); } void helper() {} }\n"),
            ("h.c", "#include \"h.h\"\nvoid c_fn() { c_helper(); }\n"),
            ("h.h", "void c_helper(void);\n"),
            ("i.cpp", "class Cpp { public: void run() { cpp_helper(); } };\nvoid cpp_helper() {}\n"),
            ("j.sh", "source ./lib.sh\nmy_sh() {\n  echo hi\n}\nmy_sh\n"),
        ];
        for (name, content) in files {
            std::fs::write(repo.path().join(name), content).unwrap();
        }

        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init");
        let stats = index_repo(&mut store, true).expect("index all langs");
        assert_eq!(stats.files_scanned, files.len());
        assert_eq!(stats.files_changed, files.len());
        assert!(stats.nodes >= files.len() * 2);
    });
}
