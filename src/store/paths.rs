use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use directories::{BaseDirs, ProjectDirs};
use serde::{Deserialize, Serialize};

use crate::store::registry;
use crate::util::git;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreMode {
    Local,
    Global,
}

impl std::fmt::Display for StoreMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreMode::Local => write!(f, "local"),
            StoreMode::Global => write!(f, "global"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProjectPaths {
    pub mode: StoreMode,
    pub root: PathBuf,
    pub repo_hash: String,
    pub state_dir: PathBuf,
    pub db_path: PathBuf,
    pub worktrees_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl ProjectPaths {
    /// Construct `ProjectPaths` for a canonical main repository `root` and `mode`.
    pub fn for_mode(root: PathBuf, mode: StoreMode) -> anyhow::Result<Self> {
        let hash = repo_hash(&root);
        let data_dir = gary_data_dir()?;
        let state_dir = match mode {
            StoreMode::Local => root.join(".gary"),
            StoreMode::Global => data_dir.join("projects").join(&hash),
        };
        let db_path = state_dir.join("state.db");
        let worktrees_dir = state_dir.join("worktrees");
        let logs_dir = data_dir.join("logs");

        Ok(Self {
            mode,
            root,
            repo_hash: hash,
            state_dir,
            db_path,
            worktrees_dir,
            logs_dir,
        })
    }

    /// Resolve `ProjectPaths` from any directory inside a git repo or linked worktree.
    /// Resolution order:
    /// 1. `<root>/.gary/state.db` exists -> Local
    /// 2. Global registry has `repo_hash` and global state dir/db exists -> Global
    /// 3. Error: `"not initialized — run `gary init`"`
    pub fn resolve(start: &Path) -> anyhow::Result<Self> {
        let root = resolve_repo_root(start)?;
        let local_paths = Self::for_mode(root.clone(), StoreMode::Local)?;
        if local_paths.db_path.exists() {
            return Ok(local_paths);
        }

        let data_dir = gary_data_dir()?;
        let hash = repo_hash(&root);
        let reg = registry::load(&data_dir)?;
        if reg.contains_key(&hash) {
            let global_paths = Self::for_mode(root, StoreMode::Global)?;
            if global_paths.state_dir.exists() {
                return Ok(global_paths);
            }
        }

        bail!("not initialized — run `gary init`")
    }
}

/// Resolve the canonical main repository root from `start` (mapping linked
/// worktrees back to the main repository root via `--git-common-dir`).
pub fn resolve_repo_root(start: &Path) -> anyhow::Result<PathBuf> {
    let start_dir = if start.is_file() {
        start.parent().unwrap_or(start)
    } else {
        start
    };

    // Ensure we are inside a git worktree first.
    let _toplevel = git::git(start_dir, &["rev-parse", "--show-toplevel"])
        .with_context(|| format!("{} is not inside a git repository", start_dir.display()))?;

    let common_dir_str = git::git(
        start_dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let common_dir = PathBuf::from(&common_dir_str);
    let main_root = common_dir
        .parent()
        .with_context(|| format!("invalid git common dir: {}", common_dir.display()))?;

    let canonical = main_root
        .canonicalize()
        .with_context(|| format!("failed to canonicalize repo root {}", main_root.display()))?;
    Ok(canonical)
}

/// Compute the 16-char hex BLAKE3 prefix for a canonical repository root path.
pub fn repo_hash(root: &Path) -> String {
    let hash = blake3::hash(root.to_string_lossy().as_bytes());
    hash.to_hex()[..16].to_string()
}

/// Resolve G.A.R.Y.'s central data directory (`GARY_DATA_DIR` override or OS
/// standard via `directories::ProjectDirs`).
pub fn gary_data_dir() -> anyhow::Result<PathBuf> {
    if let Some(val) = std::env::var_os("GARY_DATA_DIR")
        && !val.is_empty()
    {
        return Ok(PathBuf::from(val));
    }
    let proj = ProjectDirs::from("", "", "gary")
        .context("unable to determine OS application data directory for gary")?;
    Ok(proj.data_dir().to_path_buf())
}

/// Resolve the user's home directory (`GARY_HOME_DIR` override or OS standard
/// via `directories::BaseDirs`).
pub fn gary_home_dir() -> anyhow::Result<PathBuf> {
    if let Some(val) = std::env::var_os("GARY_HOME_DIR")
        && !val.is_empty()
    {
        return Ok(PathBuf::from(val));
    }
    let base = BaseDirs::new().context("unable to determine user home directory")?;
    Ok(base.home_dir().to_path_buf())
}
