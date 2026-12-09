use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::store::paths::{ProjectPaths, StoreMode};
use crate::util::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegistryEntry {
    pub path: PathBuf,
    pub name: String,
    pub mode: StoreMode,
    pub last_opened_ms: i64,
}

pub type Registry = BTreeMap<String, RegistryEntry>;

pub fn registry_path(data_dir: &Path) -> PathBuf {
    data_dir.join("registry.json")
}

/// Load `<data_dir>/registry.json`, returning an empty map if it does not exist.
pub fn load(data_dir: &Path) -> anyhow::Result<Registry> {
    let path = registry_path(data_dir);
    if !path.exists() {
        return Ok(Registry::new());
    }
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed to read registry {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Registry::new());
    }
    let reg: Registry = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse registry {}", path.display()))?;
    Ok(reg)
}

/// Atomically persist `registry.json`.
pub fn save(data_dir: &Path, registry: &Registry) -> anyhow::Result<()> {
    fs::create_dir_all(data_dir)
        .with_context(|| format!("failed to create data_dir {}", data_dir.display()))?;
    let path = registry_path(data_dir);
    let json = serde_json::to_string_pretty(registry)?;
    let mut tmp = NamedTempFile::new_in(data_dir)
        .with_context(|| format!("failed to create temp registry in {}", data_dir.display()))?;
    use std::io::Write;
    tmp.write_all(json.as_bytes())?;
    tmp.write_all(b"\n")?;
    tmp.flush()?;
    tmp.persist(&path)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to persist registry {}", path.display()))?;
    Ok(())
}

/// Upsert a project entry in `<data_dir>/registry.json`.
pub fn register_project(data_dir: &Path, paths: &ProjectPaths) -> anyhow::Result<()> {
    let mut reg = load(data_dir)?;
    let name = paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string();

    reg.insert(
        paths.repo_hash.clone(),
        RegistryEntry {
            path: paths.root.clone(),
            name,
            mode: paths.mode,
            last_opened_ms: now_ms(),
        },
    );
    save(data_dir, &reg)
}
