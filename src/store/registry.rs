use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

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

/// Windows refuses to replace a file that another process is reading, and to read one that is
/// being replaced. Both take moments, so try again for up to a second.
fn while_in_use<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..50 {
        match attempt() {
            Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
    attempt()
}

/// Load `<data_dir>/registry.json`, returning an empty map if it does not exist.
pub fn load(data_dir: &Path) -> anyhow::Result<Registry> {
    let path = registry_path(data_dir);
    if !path.exists() {
        return Ok(Registry::new());
    }
    let raw = while_in_use(|| fs::read_to_string(&path))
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
    let mut tmp = Some(tmp);
    while_in_use(|| {
        let file = tmp.take().expect("put back after a failed attempt");
        file.persist(&path).map(|_| ()).map_err(|e| {
            tmp = Some(e.file);
            e.error
        })
    })
    .with_context(|| format!("failed to persist registry {}", path.display()))?;
    Ok(())
}

/// Upsert a project entry in `<data_dir>/registry.json`.
pub fn register_project(data_dir: &Path, paths: &ProjectPaths) -> anyhow::Result<()> {
    fs::create_dir_all(data_dir)
        .with_context(|| format!("failed to create data_dir {}", data_dir.display()))?;
    // Held until this returns, so projects registered at the same time are all kept.
    let lock_path = data_dir.join("registry.lock");
    let lock = fs::File::create(&lock_path)
        .with_context(|| format!("failed to create {}", lock_path.display()))?;
    lock.lock().with_context(|| format!("failed to lock {}", lock_path.display()))?;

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Several Gary processes open projects at the same time, and others read the list.
    #[test]
    fn projects_registered_at_the_same_time_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path();
        std::thread::scope(|scope| {
            for thread in 0..8 {
                scope.spawn(move || {
                    for n in 0..10 {
                        let id = format!("{thread}-{n}");
                        let paths = ProjectPaths {
                            mode: StoreMode::Global,
                            root: data_dir.join(&id),
                            repo_hash: id,
                            state_dir: data_dir.into(),
                            db_path: data_dir.into(),
                            worktrees_dir: data_dir.into(),
                            logs_dir: data_dir.into(),
                        };
                        register_project(data_dir, &paths).unwrap();
                        load(data_dir).unwrap();
                    }
                });
            }
        });
        assert_eq!(load(data_dir).unwrap().len(), 80);
    }
}
