use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use gary::cli::rewrite_retro_args;
use gary::store::paths::{ProjectPaths, gary_data_dir, resolve_repo_root};
use gary::store::schema::{apply_pragmas, migrate};
use gary::store::{Store, StoreMode};
use rusqlite::Connection;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn init_temp_git_repo() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("run git");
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
    std::fs::write(dir.path().join("README.md"), "# Test\n").expect("write readme");
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);
    dir
}

fn with_data_dir<F: FnOnce(&Path)>(f: F) {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let data_dir = tempfile::tempdir().expect("data tempdir");
    let prev = std::env::var_os("GARY_DATA_DIR");
    // SAFETY: serialized by ENV_LOCK across tests in this test binary.
    unsafe {
        std::env::set_var("GARY_DATA_DIR", data_dir.path());
    }
    f(data_dir.path());
    // SAFETY: serialized by ENV_LOCK across tests in this test binary.
    unsafe {
        if let Some(p) = prev {
            std::env::set_var("GARY_DATA_DIR", p);
        } else {
            std::env::remove_var("GARY_DATA_DIR");
        }
    }
}

#[test]
fn paths_local_vs_global_resolution() {
    with_data_dir(|data_dir| {
        assert_eq!(gary_data_dir().expect("data dir"), data_dir);

        // Uninitialized repo fails resolution
        let repo_global = init_temp_git_repo();
        let err = Store::open(repo_global.path()).err().expect("must fail");
        assert!(err.to_string().contains("not initialized"), "err={err}");

        // Global init leaves zero files in repo
        let store_g = Store::init(repo_global.path(), StoreMode::Global).expect("global init");
        assert_eq!(store_g.paths.mode, StoreMode::Global);
        assert!(store_g.paths.db_path.starts_with(data_dir));
        let status = Command::new("git")
            .current_dir(repo_global.path())
            .args(["status", "--porcelain"])
            .output()
            .expect("git status");
        assert!(
            String::from_utf8_lossy(&status.stdout).trim().is_empty(),
            "global mode must leave zero untracked files"
        );
        drop(store_g);

        let resolved_g = ProjectPaths::resolve(repo_global.path()).expect("resolve global");
        assert_eq!(resolved_g.mode, StoreMode::Global);

        // Local init creates .gary/ and updates .gitignore
        let repo_local = init_temp_git_repo();
        let store_l = Store::init(repo_local.path(), StoreMode::Local).expect("local init");
        assert_eq!(store_l.paths.mode, StoreMode::Local);
        assert!(repo_local.path().join(".gary/state.db").exists());
        let gitignore =
            std::fs::read_to_string(repo_local.path().join(".gitignore")).expect("gitignore");
        assert!(gitignore.lines().any(|l| l.trim() == "/.gary/"));
        drop(store_l);

        // Subdir resolves back to repo root
        let subdir = repo_local.path().join("nested/dir");
        std::fs::create_dir_all(&subdir).expect("mkdir");
        let root = resolve_repo_root(&subdir).expect("resolve root");
        assert_eq!(
            root,
            gary::store::paths::canonicalize_clean(repo_local.path()).expect("canon")
        );
        let resolved_l = ProjectPaths::resolve(&subdir).expect("resolve local");
        assert_eq!(resolved_l.mode, StoreMode::Local);
    });
}

#[test]
fn migrations_idempotent_and_wal_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("state.db");
    let mut conn = Connection::open(&db_path).expect("open db");
    apply_pragmas(&conn).expect("pragmas");
    migrate(&mut conn).expect("migrate 1");
    migrate(&mut conn).expect("migrate 2 (idempotent)");

    let journal: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal_mode");
    assert_eq!(journal.to_lowercase(), "wal");

    let user_ver: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("user_version");
    assert_eq!(user_ver, 6);

    // Verify all core tables exist
    for table in [
        "sessions",
        "tasks",
        "attempts",
        "locks",
        "graph_files",
        "graph_nodes",
        "graph_edges",
        "graph_fts",
        "meta",
        "mastermind_log",
        "mastermind_takeovers",
        "plans",
    ] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .expect("sqlite_master");
        assert_eq!(count, 1, "missing table {table}");
    }

    let idx_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_single_active_mastermind'",
            [],
            |r| r.get(0),
        )
        .expect("sqlite_master index");
    assert_eq!(idx_count, 1, "missing idx_single_active_mastermind");
}

#[test]
fn retro_alias_rewriting() {
    assert_eq!(
        rewrite_retro_args(["gary", "-init", "--global"]),
        vec!["gary", "init", "--global"]
    );
    assert_eq!(
        rewrite_retro_args(["gary", "-ask", "callers of foo"]),
        vec!["gary", "ask", "callers of foo"]
    );
    assert_eq!(
        rewrite_retro_args(["gary", "-rethink", "--task", "T001"]),
        vec!["gary", "rethink", "--task", "T001"]
    );
    assert_eq!(
        rewrite_retro_args(["gary", "--credits"]),
        vec!["gary", "--credits"]
    );
}

#[test]
fn smoke_grammars_and_fts5() {
    // Verify FTS5 works in bundled SQLite
    let conn = Connection::open_in_memory().expect("in-memory db");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE t USING fts5(x);
         INSERT INTO t(x) VALUES ('hello_world');",
    )
    .expect("fts5 table");
    let hit: String = conn
        .query_row("SELECT x FROM t WHERE t MATCH 'hello*'", [], |r| r.get(0))
        .expect("fts5 match");
    assert_eq!(hit, "hello_world");

    // Verify every statically compiled tree-sitter grammar binds to Parser
    let mut parser = tree_sitter::Parser::new();
    let grammars: &[(&str, tree_sitter::Language)] = &[
        ("rust", tree_sitter_rust::LANGUAGE.into()),
        (
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        ),
        ("tsx", tree_sitter_typescript::LANGUAGE_TSX.into()),
        ("javascript", tree_sitter_javascript::LANGUAGE.into()),
        ("python", tree_sitter_python::LANGUAGE.into()),
        ("go", tree_sitter_go::LANGUAGE.into()),
        ("java", tree_sitter_java::LANGUAGE.into()),
        ("c", tree_sitter_c::LANGUAGE.into()),
        ("cpp", tree_sitter_cpp::LANGUAGE.into()),
        ("bash", tree_sitter_bash::LANGUAGE.into()),
    ];
    for (name, lang) in grammars {
        parser
            .set_language(lang)
            .unwrap_or_else(|e| panic!("failed to set language {name}: {e}"));
    }
}

#[test]
fn connections_that_upgrade_an_old_database_together_all_succeed() {
    for _ in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("state.db");
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let mut conn = rusqlite::Connection::open(&db).unwrap();
                    conn.busy_timeout(std::time::Duration::from_secs(20)).unwrap();
                    start.wait();
                    gary::store::schema::migrate(&mut conn).unwrap();
                });
            }
        });
    }
}
