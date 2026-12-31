#![deny(clippy::print_stdout, clippy::print_stderr)]

pub mod paths;
pub mod registry;
pub mod schema;

use std::fs;
use std::path::Path;

use anyhow::Context;
use rusqlite::{Connection, Transaction, TransactionBehavior};

pub use paths::{ProjectPaths, StoreMode};

/// Primary database and workspace state store for a single G.A.R.Y. project.
pub struct Store {
    pub paths: ProjectPaths,
    pub conn: Connection,
}

impl Store {
    /// Open an already-initialized store starting from `start` (any path inside
    /// the git repository or one of its linked worktrees).
    pub fn open(start: &Path) -> anyhow::Result<Self> {
        let paths = ProjectPaths::resolve(start)?;
        Self::open_at_paths(paths)
    }

    /// Open a store given already-resolved `ProjectPaths`.
    pub fn open_at_paths(paths: ProjectPaths) -> anyhow::Result<Self> {
        let mut conn = Connection::open(&paths.db_path)
            .with_context(|| format!("failed to open SQLite db at {}", paths.db_path.display()))?;
        schema::apply_pragmas(&conn)?;
        schema::migrate(&mut conn)?;
        let data_dir = paths::gary_data_dir()?;
        registry::register_project(&data_dir, &paths)?;
        Ok(Self { paths, conn })
    }

    /// Initialize G.A.R.Y. for the git repository containing `start` in the
    /// specified mode (`Local` or `Global`). Idempotent.
    pub fn init(start: &Path, mode: StoreMode) -> anyhow::Result<Self> {
        let root = paths::resolve_repo_root(start)?;
        let paths = ProjectPaths::for_mode(root.clone(), mode)?;

        fs::create_dir_all(&paths.state_dir)
            .with_context(|| format!("create state_dir {}", paths.state_dir.display()))?;
        fs::create_dir_all(&paths.worktrees_dir)
            .with_context(|| format!("create worktrees_dir {}", paths.worktrees_dir.display()))?;
        fs::create_dir_all(&paths.logs_dir)
            .with_context(|| format!("create logs_dir {}", paths.logs_dir.display()))?;

        let mut conn = Connection::open(&paths.db_path)
            .with_context(|| format!("failed to create SQLite db at {}", paths.db_path.display()))?;
        schema::apply_pragmas(&conn)?;
        schema::migrate(&mut conn)?;

        let data_dir = paths::gary_data_dir()?;
        registry::register_project(&data_dir, &paths)?;

        if mode == StoreMode::Local {
            ensure_local_gitignore(&root)?;
        }

        Ok(Self { paths, conn })
    }

    /// Open an additional read/write connection with WAL pragmas (e.g. for TUI
    /// snapshot polling). It upgrades the database too: after an app update this can be the
    /// first connection to a project from an older version.
    pub fn open_secondary_conn(paths: &ProjectPaths) -> anyhow::Result<Connection> {
        let mut conn = Connection::open(&paths.db_path)
            .with_context(|| format!("failed to open SQLite db at {}", paths.db_path.display()))?;
        schema::apply_pragmas(&conn)?;
        schema::migrate(&mut conn)?;
        Ok(conn)
    }

    /// Execute `f` inside an `IMMEDIATE` SQLite transaction.
    pub fn tx<F, T>(&mut self, f: F) -> anyhow::Result<T>
    where
        F: FnOnce(&Transaction<'_>) -> anyhow::Result<T>,
    {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let res = f(&tx)?;
        tx.commit()?;
        Ok(res)
    }

    /// Read a key from `meta`.
    pub fn get_meta(&self, key: &str) -> anyhow::Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT value FROM meta WHERE key = ?1")?;
        let mut rows = stmt.query([key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    /// Upsert a key in `meta`.
    pub fn set_meta(&self, key: &str, value: &str) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }
}

/// Ensure `<root>/.gitignore` ignores `/.gary/` in local mode.
fn ensure_local_gitignore(root: &Path) -> anyhow::Result<()> {
    let gitignore_path = root.join(".gitignore");
    let existing = if gitignore_path.exists() {
        fs::read_to_string(&gitignore_path)
            .with_context(|| format!("failed to read {}", gitignore_path.display()))?
    } else {
        String::new()
    };

    let already_present = existing.lines().any(|line| {
        let trimmed = line.trim();
        matches!(trimmed, "/.gary/" | ".gary/" | ".gary" | "/.gary")
    });

    if !already_present {
        let mut updated = existing;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str("/.gary/\n");
        fs::write(&gitignore_path, updated)
            .with_context(|| format!("failed to write {}", gitignore_path.display()))?;
    }

    Ok(())
}
