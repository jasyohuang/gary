use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::liveness;
use crate::provision::targets::{CliTarget, is_executable_file};
use crate::provision::{
    BRAINSTORM_SKILL_MD, MASTERMIND_SKILL_MD, WORKER_SKILL_MD, active_provisioned_map, jsonedit,
    tomledit,
};
use crate::store::paths;
use crate::store::Store;
use crate::util::git;
use crate::worktree;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub healthy: bool,
    pub checks: Vec<DoctorCheck>,
}

pub fn run_doctor(repo: &Path) -> DoctorReport {
    let mut checks = Vec::new();

    // 1. Git binary
    match git::git_version() {
        Ok(v) => checks.push(DoctorCheck {
            name: "git".into(),
            status: CheckStatus::Pass,
            detail: v,
        }),
        Err(e) => checks.push(DoctorCheck {
            name: "git".into(),
            status: CheckStatus::Fail,
            detail: format!("{e:#}"),
        }),
    }

    // 2. Store resolution + SQLite health + liveness sweep + worktrees + hook
    match Store::open(repo) {
        Ok(mut store) => {
            checks.push(DoctorCheck {
                name: "store".into(),
                status: CheckStatus::Pass,
                detail: format!(
                    "{} ({}) at {}",
                    store.paths.mode,
                    store.paths.repo_hash,
                    store.paths.db_path.display()
                ),
            });

            // 3. WAL journal_mode
            let jm: Result<String, _> =
                store.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0));
            match jm {
                Ok(m) if m.eq_ignore_ascii_case("wal") => checks.push(DoctorCheck {
                    name: "sqlite_wal".into(),
                    status: CheckStatus::Pass,
                    detail: "journal_mode=wal".into(),
                }),
                Ok(m) => checks.push(DoctorCheck {
                    name: "sqlite_wal".into(),
                    status: CheckStatus::Fail,
                    detail: format!("expected journal_mode=wal, got '{m}'"),
                }),
                Err(e) => checks.push(DoctorCheck {
                    name: "sqlite_wal".into(),
                    status: CheckStatus::Fail,
                    detail: format!("{e}"),
                }),
            }

            // 4. PRAGMA quick_check
            let qc: Result<String, _> =
                store.conn.query_row("PRAGMA quick_check", [], |r| r.get(0));
            match qc {
                Ok(res) if res.eq_ignore_ascii_case("ok") => checks.push(DoctorCheck {
                    name: "sqlite_quick_check".into(),
                    status: CheckStatus::Pass,
                    detail: "ok".into(),
                }),
                Ok(res) => checks.push(DoctorCheck {
                    name: "sqlite_quick_check".into(),
                    status: CheckStatus::Fail,
                    detail: format!("quick_check returned '{res}'"),
                }),
                Err(e) => checks.push(DoctorCheck {
                    name: "sqlite_quick_check".into(),
                    status: CheckStatus::Fail,
                    detail: format!("{e}"),
                }),
            }

            // 5. Liveness sweep
            match liveness::sweep(&mut store) {
                Ok(sw) => checks.push(DoctorCheck {
                    name: "liveness_sweep".into(),
                    status: CheckStatus::Pass,
                    detail: format!(
                        "cleaned {} dead session(s), orphaned {} task(s)",
                        sw.disconnected_sessions, sw.orphaned_tasks
                    ),
                }),
                Err(e) => checks.push(DoctorCheck {
                    name: "liveness_sweep".into(),
                    status: CheckStatus::Warn,
                    detail: format!("sweep error: {e:#}"),
                }),
            }

            // 6. Worktree consistency (DB active worktree_paths vs `git worktree list`)
            check_worktrees(&store, &mut checks);

            // 7. Pre-commit hook
            check_hook(&store, &mut checks);
        }
        Err(e) => {
            checks.push(DoctorCheck {
                name: "store".into(),
                status: CheckStatus::Fail,
                detail: format!("{e:#}"),
            });
        }
    }

    // 8. Provisioned / detected CLI providers
    check_providers(repo, &mut checks);

    let healthy = !checks.iter().any(|c| c.status == CheckStatus::Fail);
    DoctorReport { healthy, checks }
}

fn check_worktrees(store: &Store, checks: &mut Vec<DoctorCheck>) {
    let git_wts: HashSet<PathBuf> =
        match git::git(&store.paths.root, &["worktree", "list", "--porcelain"]) {
            Ok(out) => out
                .lines()
                .filter_map(|l| l.strip_prefix("worktree "))
                .map(|p| {
                    let pb = PathBuf::from(p.trim());
                    paths::canonicalize_clean(&pb).unwrap_or(pb)
                })
                .collect(),
            Err(e) => {
                checks.push(DoctorCheck {
                    name: "worktrees".into(),
                    status: CheckStatus::Warn,
                    detail: format!("failed to list git worktrees: {e:#}"),
                });
                return;
            }
        };

    let mut db_wts: Vec<(String, String)> = Vec::new();
    if let Ok(mut stmt) = store.conn.prepare(
        "SELECT task_id, worktree_path FROM tasks
         WHERE worktree_path IS NOT NULL
           AND status IN ('in_progress', 'review', 'orphaned', 'ready', 'blocked')",
    ) && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for r in rows.flatten() {
            db_wts.push(r);
        }
    }

    let mut mismatches = Vec::new();
    for (tid, wt_str) in &db_wts {
        let p = PathBuf::from(wt_str);
        let canon = paths::canonicalize_clean(&p).unwrap_or_else(|_| p.clone());
        if !p.exists() || !git_wts.contains(&canon) {
            mismatches.push(format!("{tid} ({wt_str})"));
        }
    }

    if mismatches.is_empty() {
        checks.push(DoctorCheck {
            name: "worktrees".into(),
            status: CheckStatus::Pass,
            detail: format!("{} active worktree(s) consistent", db_wts.len()),
        });
    } else {
        checks.push(DoctorCheck {
            name: "worktrees".into(),
            status: CheckStatus::Warn,
            detail: format!("missing/unregistered worktrees: {}", mismatches.join(", ")),
        });
    }
}

fn check_hook(store: &Store, checks: &mut Vec<DoctorCheck>) {
    let Ok(dir) = worktree::hooks_dir(&store.paths.root) else {
        checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Warn,
            detail: "unable to determine git hooks dir".into(),
        });
        return;
    };
    let hook = dir.join("pre-commit");
    if !hook.exists() {
        checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Warn,
            detail: format!("pre-commit hook not installed at {}", hook.display()),
        });
        return;
    }
    let content = fs::read_to_string(&hook).unwrap_or_default();
    if !content.contains("# gary-hook") {
        checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Warn,
            detail: format!("pre-commit hook at {} is not managed by G.A.R.Y.", hook.display()),
        });
        return;
    }
    let bin_path = content
        .lines()
        .find_map(|l| l.strip_prefix("GARY_BIN="))
        .map(|v| v.trim().trim_matches('"'));

    match bin_path {
        Some(p) if is_executable_file(Path::new(p)) => checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Pass,
            detail: format!("installed ({p})"),
        }),
        Some(p) => checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Warn,
            detail: format!("hook points to missing/non-executable binary '{p}'"),
        }),
        None => checks.push(DoctorCheck {
            name: "pre_commit_hook".into(),
            status: CheckStatus::Warn,
            detail: "hook missing GARY_BIN target".into(),
        }),
    }
}

fn check_providers(repo: &Path, checks: &mut Vec<DoctorCheck>) {
    let Ok(home) = paths::gary_home_dir() else {
        return;
    };
    let Ok(data_dir) = paths::gary_data_dir() else {
        return;
    };
    let current_exe = std::env::current_exe()
        .ok()
        .and_then(|p| paths::canonicalize_clean(&p).ok());
    let repo_root = paths::resolve_repo_root(repo).ok();

    let prov_map = active_provisioned_map(&data_dir);
    let mut to_check: Vec<(CliTarget, PathBuf, Option<PathBuf>)> = Vec::new();
    let mut seen = HashSet::new();

    for rec in prov_map.values() {
        seen.insert((rec.target, rec.config_path.clone()));
        to_check.push((rec.target, rec.config_path.clone(), rec.skills_dir.clone()));
    }

    for &t in CliTarget::ALL {
        if t.is_detected(&home) {
            let cfg = t.config_path(&home, None);
            if seen.insert((t, cfg.clone())) {
                to_check.push((t, cfg, t.skills_dir(&home, None)));
            }
        }
        if t.supports_local()
            && let Some(root) = &repo_root
        {
            let local_cfg = t.config_path(&home, Some(root));
            if local_cfg.exists() && seen.insert((t, local_cfg.clone())) {
                to_check.push((t, local_cfg, t.skills_dir(&home, Some(root))));
            }
        }
    }

    for (target, cfg_path, skills_dir) in to_check {
        let name = format!("provider:{}", target.as_str());
        if !cfg_path.exists() {
            checks.push(DoctorCheck {
                name,
                status: CheckStatus::Warn,
                detail: format!("missing config at {} (run `gary setup`)", cfg_path.display()),
            });
            continue;
        }
        let raw = match fs::read_to_string(&cfg_path) {
            Ok(s) => s,
            Err(e) => {
                checks.push(DoctorCheck {
                    name,
                    status: CheckStatus::Warn,
                    detail: format!("unreadable {}: {e}", cfg_path.display()),
                });
                continue;
            }
        };

        let cmd_res = match target {
            CliTarget::Codex => tomledit::read_codex_command(&raw),
            _ => match jsonedit::read_nested_value(&raw, target.json_key_path()) {
                Ok(Some(val)) => jsonedit::extract_command_from_entry(&val),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            },
        };

        let mut warnings = Vec::new();
        match cmd_res {
            Ok(Some(cmd)) => {
                let cmd_path = Path::new(&cmd);
                if !is_executable_file(cmd_path) {
                    warnings.push(format!("configured command '{cmd}' does not exist or is not executable"));
                } else if let Some(cur) = &current_exe
                    && paths::canonicalize_clean(cmd_path).ok().as_ref() != Some(cur)
                {
                    warnings.push(format!(
                        "configured command '{cmd}' differs from current exe '{}'",
                        cur.display()
                    ));
                }
            }
            Ok(None) => {
                warnings.push(format!("no 'gary' MCP entry in {}", cfg_path.display()));
            }
            Err(e) => {
                warnings.push(format!("failed to parse {}: {e:#}", cfg_path.display()));
            }
        }

        if let Some(ref sdir) = skills_dir {
            for (sname, expected) in [
                ("gary-brainstorm", BRAINSTORM_SKILL_MD),
                ("gary-mastermind", MASTERMIND_SKILL_MD),
                ("gary-worker", WORKER_SKILL_MD),
            ] {
                let spath = sdir.join(sname).join("SKILL.md");
                match fs::read_to_string(&spath) {
                    Ok(cur) if cur == expected => {}
                    Ok(_) => warnings.push(format!("skill outdated at {}", spath.display())),
                    Err(_) => warnings.push(format!("skill missing at {}", spath.display())),
                }
            }
        }

        if warnings.is_empty() {
            let detail = if skills_dir.is_some() {
                format!("{} + skills ok", cfg_path.display())
            } else {
                format!("{} ok (MCP only)", cfg_path.display())
            };
            checks.push(DoctorCheck {
                name,
                status: CheckStatus::Pass,
                detail,
            });
        } else {
            checks.push(DoctorCheck {
                name,
                status: CheckStatus::Warn,
                detail: warnings.join("; "),
            });
        }
    }
}
