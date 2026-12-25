pub mod doctor;
pub mod jsonedit;
pub mod targets;
pub mod tomledit;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use jsonc_parser::cst::CstInputValue;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::store::paths::{self, StoreMode};
use crate::store::Store;
use crate::util::now_ms;
use crate::worktree;

pub use targets::CliTarget;

pub const BRAINSTORM_SKILL_MD: &str = include_str!("../../assets/skills/gary-brainstorm/SKILL.md");
pub const MASTERMIND_SKILL_MD: &str = include_str!("../../assets/skills/gary-mastermind/SKILL.md");
pub const WORKER_SKILL_MD: &str = include_str!("../../assets/skills/gary-worker/SKILL.md");

#[derive(Debug, Clone)]
pub struct SetupOptions {
    pub mode: StoreMode,
    pub remove: bool,
    pub only: Vec<CliTarget>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvisionRecord {
    pub target: CliTarget,
    pub scope: StoreMode,
    pub config_path: PathBuf,
    #[serde(default)]
    pub skills_dir: Option<PathBuf>,
    pub exe_path: PathBuf,
    pub updated_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupAction {
    pub target: String,
    pub path: PathBuf,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupReport {
    pub dry_run: bool,
    pub actions: Vec<SetupAction>,
    pub hook_installed: Option<PathBuf>,
}

pub fn provisioned_path(data_dir: &Path) -> PathBuf {
    data_dir.join("provisioned.json")
}

pub fn load_provisioned(data_dir: &Path) -> anyhow::Result<Vec<ProvisionRecord>> {
    let p = provisioned_path(data_dir);
    if !p.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&p)
        .with_context(|| format!("failed to read {}", p.display()))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_str(&raw)?)
}

fn save_provisioned(data_dir: &Path, records: &[ProvisionRecord]) -> anyhow::Result<()> {
    fs::create_dir_all(data_dir)?;
    let p = provisioned_path(data_dir);
    let json = serde_json::to_string_pretty(records)? + "\n";
    atomic_write(&p, json.as_bytes(), false)?;
    Ok(())
}

/// Apply or remove G.A.R.Y. MCP configs and embedded skills across AI CLIs.
pub fn run_setup(repo: &Path, opts: SetupOptions) -> anyhow::Result<SetupReport> {
    let exe_raw =
        std::env::current_exe().context("failed to determine current executable path")?;
    let exe = paths::canonicalize_clean(&exe_raw)
        .context("failed to canonicalize current executable path")?;
    let exe_str = exe.to_string_lossy().into_owned();
    let home = paths::gary_home_dir()?;
    let data_dir = paths::gary_data_dir()?;

    let local_root = match opts.mode {
        StoreMode::Local => Some(
            paths::resolve_repo_root(repo)
                .or_else(|_| paths::canonicalize_clean(repo))
                .with_context(|| format!("failed to resolve local repo path {}", repo.display()))?,
        ),
        StoreMode::Global => None,
    };

    let targets: Vec<CliTarget> = if opts.only.is_empty() {
        CliTarget::ALL.to_vec()
    } else {
        opts.only.clone()
    };

    let mut records = load_provisioned(&data_dir).unwrap_or_default();
    let mut actions = Vec::new();

    for target in targets {
        let cfg_path = target.config_path(&home, local_root.as_deref());
        let skills_dir = target.skills_dir(&home, local_root.as_deref());

        if opts.mode == StoreMode::Local && !target.supports_local() {
            actions.push(SetupAction {
                target: target.as_str().to_string(),
                path: cfg_path,
                status: "skipped (global-only app)".to_string(),
            });
            continue;
        }

        if !opts.remove
            && opts.mode == StoreMode::Global
            && opts.only.is_empty()
            && !target.is_detected(&home)
        {
            actions.push(SetupAction {
                target: target.as_str().to_string(),
                path: cfg_path,
                status: "skipped (CLI not detected)".to_string(),
            });
            continue;
        }

        if opts.remove {
            let mut any_removed = false;
            if cfg_path.exists() {
                let raw = fs::read_to_string(&cfg_path)?;
                let updated = match target {
                    CliTarget::Codex => tomledit::remove_codex_mcp(&raw)?,
                    _ => jsonedit::remove_nested_key(&raw, target.json_key_path())?,
                };
                if let Some(new_content) = updated {
                    if !opts.dry_run {
                        atomic_write(&cfg_path, new_content.as_bytes(), true)?;
                    }
                    any_removed = true;
                    actions.push(SetupAction {
                        target: target.as_str().to_string(),
                        path: cfg_path.clone(),
                        status: dry_label(opts.dry_run, "removed MCP entry"),
                    });
                }
            }

            if let Some(ref sdir) = skills_dir {
                for skill_name in ["gary-brainstorm", "gary-mastermind", "gary-worker"] {
                    let skill_folder = sdir.join(skill_name);
                    let skill_file = skill_folder.join("SKILL.md");
                    if skill_file.exists() && is_gary_skill(&skill_file) {
                        if !opts.dry_run {
                            fs::remove_dir_all(&skill_folder).with_context(|| {
                                format!("failed to remove skill dir {}", skill_folder.display())
                            })?;
                        }
                        any_removed = true;
                        actions.push(SetupAction {
                            target: target.as_str().to_string(),
                            path: skill_file,
                            status: dry_label(opts.dry_run, "removed skill"),
                        });
                    }
                }
            }

            if !any_removed {
                actions.push(SetupAction {
                    target: target.as_str().to_string(),
                    path: cfg_path.clone(),
                    status: "unchanged (nothing to remove)".to_string(),
                });
            }

            if !opts.dry_run {
                records.retain(|r| {
                    !(r.target == target && r.scope == opts.mode && r.config_path == cfg_path)
                });
            }
            continue;
        }

        // Install / update MCP config
        let existing_cfg = if cfg_path.exists() {
            Some(
                fs::read_to_string(&cfg_path)
                    .with_context(|| format!("failed to read {}", cfg_path.display()))?,
            )
        } else {
            None
        };

        let new_cfg = match target {
            CliTarget::Claude => jsonedit::upsert_nested_key(
                existing_cfg.as_deref(),
                target.json_key_path(),
                jsonedit::cst_object(vec![
                    ("type", CstInputValue::String("stdio".to_string())),
                    ("command", CstInputValue::String(exe_str.clone())),
                    ("args", jsonedit::cst_string_array(&["mcp"])),
                ]),
            )?,
            CliTarget::ClaudeDesktop | CliTarget::Antigravity => jsonedit::upsert_nested_key(
                existing_cfg.as_deref(),
                target.json_key_path(),
                jsonedit::cst_object(vec![
                    ("command", CstInputValue::String(exe_str.clone())),
                    ("args", jsonedit::cst_string_array(&["mcp"])),
                ]),
            )?,
            CliTarget::OpenCode => jsonedit::upsert_nested_key(
                existing_cfg.as_deref(),
                target.json_key_path(),
                jsonedit::cst_object(vec![
                    ("type", CstInputValue::String("local".to_string())),
                    ("command", jsonedit::cst_string_array(&[&exe_str, "mcp"])),
                    ("enabled", CstInputValue::Bool(true)),
                ]),
            )?,
            CliTarget::Codex => tomledit::upsert_codex_mcp(existing_cfg.as_deref(), &exe_str)?,
        };

        let cfg_changed = existing_cfg.as_deref() != Some(new_cfg.as_str());
        if cfg_changed {
            if !opts.dry_run {
                atomic_write(&cfg_path, new_cfg.as_bytes(), true)?;
            }
            actions.push(SetupAction {
                target: target.as_str().to_string(),
                path: cfg_path.clone(),
                status: dry_label(
                    opts.dry_run,
                    if existing_cfg.is_some() {
                        "updated MCP config"
                    } else {
                        "created MCP config"
                    },
                ),
            });
        } else {
            actions.push(SetupAction {
                target: target.as_str().to_string(),
                path: cfg_path.clone(),
                status: "unchanged".to_string(),
            });
        }

        // Install / update embedded skills
        if let Some(ref sdir) = skills_dir {
            for (skill_name, content) in [
                ("gary-brainstorm", BRAINSTORM_SKILL_MD),
                ("gary-mastermind", MASTERMIND_SKILL_MD),
                ("gary-worker", WORKER_SKILL_MD),
            ] {
                let skill_file = sdir.join(skill_name).join("SKILL.md");
                let cur = fs::read_to_string(&skill_file).ok();
                if cur.as_deref() != Some(content) {
                    if !opts.dry_run {
                        atomic_write(&skill_file, content.as_bytes(), false)?;
                    }
                    actions.push(SetupAction {
                        target: target.as_str().to_string(),
                        path: skill_file,
                        status: dry_label(
                            opts.dry_run,
                            if cur.is_some() {
                                "updated skill"
                            } else {
                                "installed skill"
                            },
                        ),
                    });
                } else {
                    actions.push(SetupAction {
                        target: target.as_str().to_string(),
                        path: skill_file,
                        status: "skill unchanged".to_string(),
                    });
                }
            }
        }

        if !opts.dry_run {
            let rec = ProvisionRecord {
                target,
                scope: opts.mode,
                config_path: cfg_path.clone(),
                skills_dir: skills_dir.clone(),
                exe_path: exe.clone(),
                updated_ms: now_ms(),
            };
            if let Some(slot) = records
                .iter_mut()
                .find(|r| r.target == target && r.scope == opts.mode && r.config_path == cfg_path)
            {
                *slot = rec;
            } else {
                records.push(rec);
            }
        }
    }

    if !opts.dry_run {
        save_provisioned(&data_dir, &records)?;
    }

    // Install pre-commit hook if repo is already initialized
    let hook_installed = if !opts.dry_run && !opts.remove {
        if let Ok(store) = Store::open(repo) {
            worktree::install_hook(&store.paths).ok()
        } else {
            None
        }
    } else {
        None
    };

    Ok(SetupReport {
        dry_run: opts.dry_run,
        actions,
        hook_installed,
    })
}

fn dry_label(dry: bool, verb: &str) -> String {
    if dry {
        // Labels start with a past-tense verb: "installed skill", "updated MCP entry".
        let (done, rest) = verb.split_once(' ').unwrap_or((verb, ""));
        let base = match done {
            "removed" => "remove",
            "updated" => "update",
            "installed" => "install",
            "created" => "create",
            other => other,
        };
        format!("would {base} {rest}").trim_end().to_string()
    } else {
        verb.to_string()
    }
}

/// Only remove skill dirs whose `SKILL.md` YAML frontmatter contains `name: gary-`.
pub fn is_gary_skill(skill_md: &Path) -> bool {
    let Ok(content) = fs::read_to_string(skill_md) else {
        return false;
    };
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        return false;
    }
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("name:") {
            let name = rest.trim().trim_matches('"').trim_matches('\'');
            if name.starts_with("gary-") {
                return true;
            }
        }
    }
    false
}

/// Atomically write `bytes` to `path`, creating parent dirs and (when
/// `backup_on_first_modify` is true) saving `<path>.gary.bak` if `path`
/// already exists and no backup exists yet.
pub fn atomic_write(
    path: &Path,
    bytes: &[u8],
    backup_on_first_modify: bool,
) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .context("target path has no parent directory")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("failed to create dir {}", parent.display()))?;

    if backup_on_first_modify && path.exists() {
        let mut bak_os = path.as_os_str().to_os_string();
        bak_os.push(".gary.bak");
        let bak_path = PathBuf::from(bak_os);
        if !bak_path.exists() {
            fs::copy(path, &bak_path).with_context(|| {
                format!(
                    "failed to back up {} to {}",
                    path.display(),
                    bak_path.display()
                )
            })?;
        }
    }

    let mut tmp = NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temp file in {}", parent.display()))?;
    use std::io::Write;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.persist(path)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to persist {}", path.display()))?;
    Ok(())
}

/// Return unique provisioned records deduplicated by target+scope+path (helper for doctor).
pub fn active_provisioned_map(data_dir: &Path) -> BTreeMap<(CliTarget, PathBuf), ProvisionRecord> {
    let mut map = BTreeMap::new();
    if let Ok(list) = load_provisioned(data_dir) {
        for r in list {
            map.insert((r.target, r.config_path.clone()), r);
        }
    }
    map
}
