use std::path::{Path, PathBuf};

use anyhow::bail;
use gary::core::brief;
use gary::core::config::{self, WorkflowConfig};
use gary::core::locks;
use gary::core::map;
use gary::core::pet;
use gary::core::sessions;
use gary::core::tasks;
use gary::core::update::{
    self, UpdateConfig, UpdateOptions, check_for_update, find_installed_cli_path,
    perform_cli_update,
};
use gary::graph::indexer;
use gary::graph::query::query_graph;
use gary::security::{gate, overview, store as findings, tools};
use gary::store::paths;
use gary::store::{Store, StoreMode};
use gary::util::git;
use gary::worktree;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_updater::UpdaterExt;

use crate::state::{
    DesktopState, build_empty_snapshot, build_snapshot_for_repo, build_snapshot_from_store,
    build_task_dto, list_project_entries,
};
use crate::types::{
    AcceptRiskDto,
    CliUpdateResultDto, DesktopSnapshot, DiffFileDto, DiffHunkDto, DiffLineDto, DiffPayloadDto,
    GraphSliceDto, PetDto, ProjectEntryDto, ProjectMapDto, StarterPromptDto, TakeoverRequestDto, TaskDto,
    UpdateCheckDto, UpdateProgressDto, WorkflowConfigDto,
};
use crate::watcher;

fn err_str(e: anyhow::Error) -> String {
    format!("{e:#}")
}

pub(crate) fn list_projects_impl(state: &DesktopState) -> Vec<ProjectEntryDto> {
    let active = state.active_repo();
    list_project_entries(active.as_deref())
}

pub(crate) fn select_project_impl(
    state: &DesktopState,
    repo_path: &str,
) -> anyhow::Result<DesktopSnapshot> {
    let store = Store::open(Path::new(repo_path))?;
    let root = store.paths.root.clone();
    state.set_active_repo(Some(root));
    build_snapshot_from_store(&store)
}

pub(crate) fn init_project_impl(
    state: &DesktopState,
    repo_path: &str,
    mode: Option<&str>,
) -> anyhow::Result<DesktopSnapshot> {
    let trimmed = repo_path.trim();
    if trimmed.is_empty() {
        bail!("repository path cannot be empty");
    }
    let target = Path::new(trimmed);
    if !target.exists() {
        bail!("repository path does not exist: {}", target.display());
    }
    let store_mode = match mode.map(str::trim).filter(|s| !s.is_empty()) {
        None => StoreMode::Global,
        Some(m) if m.eq_ignore_ascii_case("global") => StoreMode::Global,
        Some(m) if m.eq_ignore_ascii_case("local") => StoreMode::Local,
        Some(other) => bail!("unknown store mode '{other}' (expected 'global' or 'local')"),
    };

    let mut store = Store::init(target, store_mode)?;
    let _ = worktree::install_hook(&store.paths);
    let _ = indexer::index_repo(&mut store, true);
    state.set_active_repo(Some(store.paths.root.clone()));
    build_snapshot_from_store(&store)
}

pub(crate) fn get_snapshot_impl(state: &DesktopState) -> anyhow::Result<DesktopSnapshot> {
    match state.active_repo() {
        Some(root) => build_snapshot_for_repo(&root),
        None => Ok(build_empty_snapshot()),
    }
}

pub(crate) fn get_graph_slice_impl(
    state: &DesktopState,
    target: &str,
    depth: Option<u8>,
) -> anyhow::Result<GraphSliceDto> {
    let store = state.open_active_store_lightweight()?;
    let slice = query_graph(&store.conn, target, depth.unwrap_or(1))?;
    Ok(GraphSliceDto::from(slice))
}

pub(crate) fn get_project_map_impl(state: &DesktopState) -> anyhow::Result<ProjectMapDto> {
    let store = state.open_active_store_lightweight()?;
    Ok(ProjectMapDto {
        page: map::MAP_PAGE.to_string(),
        map: map::build_project_map(&store, &store.paths.root)?,
    })
}

pub(crate) fn get_task_diff_impl(
    state: &DesktopState,
    task_id: &str,
) -> anyhow::Result<DiffPayloadDto> {
    let store = state.open_active_store_lightweight()?;
    build_task_diff_from_store(&store, task_id)
}

pub(crate) fn build_task_diff_from_store(
    store: &Store,
    task_id: &str,
) -> anyhow::Result<DiffPayloadDto> {
    let Some(task) = brief::get_task(&store.conn, task_id)? else {
        bail!("task '{task_id}' not found");
    };

    let branch = task
        .branch_name
        .clone()
        .unwrap_or_else(|| format!("gary/{task_id}"));
    let wt_path = task
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| store.paths.worktrees_dir.join(task_id));

    let base_branch =
        tasks::merge_target(store, task_id).unwrap_or_else(|_| "HEAD".to_string());

    let recorded = store.get_meta(&worktree::base_branch_key(task_id))?;
    let recorded = recorded.as_deref();

    let raw_diff = worktree::diff_text(&wt_path, &store.paths.root, &branch, recorded)
        .or_else(|_| {
            let base = worktree::merge_base(&store.paths.root, &branch, recorded)?;
            git::git_stdout_exact(&store.paths.root, &["diff", &format!("{base}..{branch}")])
        })
        .unwrap_or_default();

    let diff_summary = worktree::diff_stat(&wt_path, &store.paths.root, &branch, recorded)
        .or_else(|_| {
            let base = worktree::merge_base(&store.paths.root, &branch, recorded)?;
            git::git(
                &store.paths.root,
                &["diff", "--stat", &format!("{base}..{branch}")],
            )
        })
        .unwrap_or_default();

    let files = parse_unified_diff(&raw_diff);
    let files_changed = files.len();
    let insertions: usize = files.iter().map(|f| f.additions).sum();
    let deletions: usize = files.iter().map(|f| f.deletions).sum();

    let mut changed = worktree::changed_files(&wt_path, &store.paths.root, &branch, recorded)
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.replace('\\', "/"))
        .collect::<Vec<_>>();
    if changed.is_empty() && !files.is_empty() {
        changed = files.iter().map(|f| f.path.clone()).collect();
    }

    let violations = locks::check_staged_violations(&store.conn, Some(task_id), &changed)?;
    let lock_violations = violations
        .into_iter()
        .map(|v| format!("{} (locked by {}: {})", v.file_path, v.locked_by, v.reason))
        .collect();

    Ok(DiffPayloadDto {
        task_id: task.task_id,
        branch_name: task.branch_name.or(Some(branch)),
        base_branch,
        raw_diff,
        diff_summary,
        files_changed,
        insertions,
        deletions,
        files,
        lock_violations,
    })
}

pub(crate) fn approve_task_impl(
    state: &DesktopState,
    task_id: &str,
    notes: Option<String>,
    accept_risk: Option<AcceptRiskDto>,
) -> anyhow::Result<TaskDto> {
    let mut store = state.open_active_store()?;
    let accepted = accept_risk
        .as_ref()
        .map(|a| gate::Override { reason: &a.reason, finding_ids: &a.finding_ids });
    let rec = tasks::approve_with_override(
        &mut store,
        None,
        task_id,
        notes.as_deref(),
        accepted.as_ref(),
    )?;
    build_task_dto(&store, rec)
}

pub(crate) fn reject_task_impl(
    state: &DesktopState,
    task_id: &str,
    notes: &str,
) -> anyhow::Result<TaskDto> {
    let mut store = state.open_active_store()?;
    let clean = if notes.trim().is_empty() {
        "rejected in Desktop Gate"
    } else {
        notes.trim()
    };
    let rec = tasks::reject(&mut store, None, task_id, clean)?;
    build_task_dto(&store, rec)
}

pub(crate) fn rethink_task_impl(
    state: &DesktopState,
    task_id: &str,
    note: &str,
) -> anyhow::Result<TaskDto> {
    let mut store = state.open_active_store()?;
    tasks::rethink(&mut store, Some(task_id), note.trim())?;
    let rec = brief::get_task(&store.conn, task_id)?
        .ok_or_else(|| anyhow::anyhow!("task '{task_id}' not found after rethink"))?;
    build_task_dto(&store, rec)
}

pub(crate) fn toggle_human_lock_impl(
    state: &DesktopState,
    module_path: &str,
    reason: Option<String>,
) -> anyhow::Result<bool> {
    let mut store = state.open_active_store()?;
    let clean_reason = reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("locked by human in Desktop");
    locks::toggle_human_lock(&mut store, module_path, clean_reason)
}

pub(crate) fn release_locks_impl(state: &DesktopState, lock_ids: &[i64]) -> anyhow::Result<()> {
    let mut store = state.open_active_store()?;
    locks::release_locks_by_person(&mut store, lock_ids)?;
    Ok(())
}

pub(crate) fn reindex_graph_impl(state: &DesktopState) -> anyhow::Result<DesktopSnapshot> {
    let mut store = state.open_active_store()?;
    indexer::index_repo(&mut store, false)?;
    build_snapshot_from_store(&store)
}

pub(crate) fn check_security_impl(state: &DesktopState) -> anyhow::Result<DesktopSnapshot> {
    let mut store = state.open_active_store()?;
    overview::run_check(&mut store)?;
    build_snapshot_from_store(&store)
}

/// Download the list of known flaws, then check against it.
pub(crate) fn update_flaw_list_impl(state: &DesktopState) -> anyhow::Result<DesktopSnapshot> {
    let mut store = state.open_active_store()?;
    tools::update_list(&store.paths.root)?;
    overview::run_check(&mut store)?;
    build_snapshot_from_store(&store)
}

pub(crate) fn ignore_finding_impl(
    state: &DesktopState,
    finding_id: &str,
    reason: &str,
) -> anyhow::Result<()> {
    let mut store = state.open_active_store()?;
    findings::ignore_by_person(&mut store, finding_id, reason)?;
    Ok(())
}

pub(crate) fn unignore_finding_impl(state: &DesktopState, finding_id: &str) -> anyhow::Result<()> {
    let mut store = state.open_active_store()?;
    findings::stop_ignoring(&mut store, finding_id)?;
    Ok(())
}

pub(crate) fn feed_gary_impl(state: &DesktopState) -> anyhow::Result<PetDto> {
    let store = state.open_active_store_lightweight()?;
    let (pet_state, _) = pet::feed_pet(&store)?;
    Ok(PetDto::from(pet_state))
}

pub(crate) fn pat_gary_impl(state: &DesktopState) -> anyhow::Result<PetDto> {
    let store = state.open_active_store_lightweight()?;
    let (pet_state, _) = pet::pat_pet(&store)?;
    Ok(PetDto::from(pet_state))
}

pub(crate) fn cycle_gary_hat_impl(state: &DesktopState) -> anyhow::Result<PetDto> {
    let store = state.open_active_store_lightweight()?;
    let pet_state = pet::cycle_hat(&store)?;
    Ok(PetDto::from(pet_state))
}

pub(crate) fn update_workflow_config_impl(
    state: &DesktopState,
    dto: WorkflowConfigDto,
) -> anyhow::Result<WorkflowConfigDto> {
    let store = state.open_active_store()?;
    let cfg = WorkflowConfig {
        review_mode: dto.review_mode,
        merge_policy: dto.merge_policy,
        max_parallel_workers: dto.max_parallel_workers.max(1),
        preferred_llms: dto.preferred_llms,
        test_command: dto.test_command,
        project_notes: dto.project_notes,
        // Only the exact word turns the protection off.
        security_policy: if dto.security_policy == gate::WARN { gate::WARN } else { gate::BLOCK }
            .to_string(),
    };
    config::save_workflow_config(&store, &cfg)?;
    Ok(WorkflowConfigDto::from(cfg))
}

pub(crate) fn get_starter_prompt_impl(
    state: &DesktopState,
    task_id: &str,
) -> anyhow::Result<StarterPromptDto> {
    let store = state.open_active_store_lightweight()?;
    let sp = brief::build_starter_prompt(&store, task_id)?;
    Ok(StarterPromptDto::from(sp))
}

pub(crate) fn approve_takeover_impl(
    state: &DesktopState,
    request_id: i64,
) -> anyhow::Result<TakeoverRequestDto> {
    let mut store = state.open_active_store()?;
    let (req, _) = sessions::approve_takeover(&mut store, request_id)?;
    Ok(TakeoverRequestDto::from(req))
}

pub(crate) fn deny_takeover_impl(
    state: &DesktopState,
    request_id: i64,
) -> anyhow::Result<TakeoverRequestDto> {
    let mut store = state.open_active_store()?;
    let req = sessions::deny_takeover(&mut store, request_id)?;
    Ok(TakeoverRequestDto::from(req))
}

/// Parse a unified `git diff` string into structured `DiffFileDto` entries with
/// old/new line numbers and per-file/total counts.
pub fn parse_unified_diff(raw_diff: &str) -> Vec<DiffFileDto> {
    let mut files: Vec<DiffFileDto> = Vec::new();
    let mut cur_file: Option<DiffFileDto> = None;
    let mut cur_hunk: Option<DiffHunkDto> = None;
    let mut old_line: usize = 0;
    let mut new_line: usize = 0;

    let flush_hunk = |file: &mut Option<DiffFileDto>, hunk: &mut Option<DiffHunkDto>| {
        if let (Some(f), Some(h)) = (file.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    };

    let flush_file = |files: &mut Vec<DiffFileDto>,
                      file: &mut Option<DiffFileDto>,
                      hunk: &mut Option<DiffHunkDto>| {
        flush_hunk(file, hunk);
        if let Some(f) = file.take() {
            files.push(f);
        }
    };

    for line in raw_diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_file(&mut files, &mut cur_file, &mut cur_hunk);
            let path = extract_diff_git_path(rest);
            cur_file = Some(DiffFileDto {
                path,
                status: "modified".to_string(),
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
            });
            continue;
        }

        let Some(file) = cur_file.as_mut() else {
            continue;
        };

        if cur_hunk.is_none() {
            if line.starts_with("new file mode ") {
                file.status = "added".to_string();
                continue;
            }
            if line.starts_with("deleted file mode ") {
                file.status = "deleted".to_string();
                continue;
            }
            if line.starts_with("rename from ") {
                file.status = "renamed".to_string();
                continue;
            }
            if let Some(to_path) = line.strip_prefix("rename to ") {
                file.status = "renamed".to_string();
                file.path = clean_diff_path(to_path);
                continue;
            }
            if let Some(plus_path) = line.strip_prefix("+++ ") {
                let cleaned = plus_path.trim();
                if cleaned == "/dev/null" {
                    file.status = "deleted".to_string();
                } else {
                    file.path = clean_diff_path(cleaned.strip_prefix("b/").unwrap_or(cleaned));
                }
                continue;
            }
            if let Some(minus_path) = line.strip_prefix("--- ") {
                if minus_path.trim() == "/dev/null" {
                    file.status = "added".to_string();
                }
                continue;
            }
        }

        if line.starts_with("@@ ")
            && let Some((o_start, n_start)) = parse_hunk_header(line)
        {
            flush_hunk(&mut cur_file, &mut cur_hunk);
            old_line = o_start;
            new_line = n_start;
            cur_hunk = Some(DiffHunkDto {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }

        if let Some(hunk) = cur_hunk.as_mut() {
            if let Some(content) = line.strip_prefix('+') {
                file.additions += 1;
                let line_num = new_line;
                new_line += 1;
                hunk.lines.push(DiffLineDto {
                    kind: "add".to_string(),
                    old_line: None,
                    new_line: Some(line_num),
                    content: content.to_string(),
                });
            } else if let Some(content) = line.strip_prefix('-') {
                file.deletions += 1;
                let line_num = old_line;
                old_line += 1;
                hunk.lines.push(DiffLineDto {
                    kind: "remove".to_string(),
                    old_line: Some(line_num),
                    new_line: None,
                    content: content.to_string(),
                });
            } else if let Some(content) = line.strip_prefix(' ') {
                let o = old_line;
                let n = new_line;
                old_line += 1;
                new_line += 1;
                hunk.lines.push(DiffLineDto {
                    kind: "context".to_string(),
                    old_line: Some(o),
                    new_line: Some(n),
                    content: content.to_string(),
                });
            } else if line.starts_with('\\') {
                hunk.lines.push(DiffLineDto {
                    kind: "header".to_string(),
                    old_line: None,
                    new_line: None,
                    content: line.to_string(),
                });
            }
        }
    }

    flush_file(&mut files, &mut cur_file, &mut cur_hunk);
    files
}

fn clean_diff_path(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .replace('\\', "/")
}

fn extract_diff_git_path(rest: &str) -> String {
    if let Some((_, b_side)) = rest.rsplit_once(" b/") {
        return clean_diff_path(b_side);
    }
    if let Some((_, b_side)) = rest.rsplit_once(" \"b/") {
        return clean_diff_path(b_side);
    }
    clean_diff_path(
        rest.split_whitespace()
            .last()
            .unwrap_or(rest)
            .strip_prefix("b/")
            .unwrap_or(rest),
    )
}

fn parse_hunk_header(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.split_whitespace();
    let marker = parts.next()?;
    if marker != "@@" {
        return None;
    }
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let old_start = old_part.split(',').next()?.parse::<usize>().ok()?;
    let new_start = new_part.split(',').next()?.parse::<usize>().ok()?;
    Some((old_start, new_start))
}

// These are `async` so Tauri runs them off the main thread: Git and indexing can
// take seconds, and the window freezes while the main thread is busy.

#[tauri::command(rename_all = "snake_case")]
pub async fn list_projects(state: State<'_, DesktopState>) -> Result<Vec<ProjectEntryDto>, String> {
    Ok(list_projects_impl(&state))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn select_project(
    repo_path: String,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<DesktopSnapshot, String> {
    let snap = select_project_impl(&state, &repo_path).map_err(err_str)?;
    watcher::emit_snapshot(&app, &state, &snap);
    Ok(snap)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn init_project(
    app: AppHandle,
    state: State<'_, DesktopState>,
    repo_path: String,
    mode: Option<String>,
) -> Result<DesktopSnapshot, String> {
    let _ = &state;
    let app_handle = app.clone();
    let snap = tauri::async_runtime::spawn_blocking(move || {
        let st = app_handle.state::<DesktopState>();
        init_project_impl(&st, &repo_path, mode.as_deref())
    })
    .await
    .map_err(|e| format!("init_project task failed: {e}"))?
    .map_err(err_str)?;
    watcher::emit_snapshot(&app, &state, &snap);
    Ok(snap)
}

/// Let the person choose a repository with the system folder dialog. `None` if cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a Git repository")
            .blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("folder dialog failed: {e}"))?;
    picked
        .map(|folder| {
            folder
                .into_path()
                .map(|p| p.to_string_lossy().into_owned())
                .map_err(|e| format!("can't use that folder: {e}"))
        })
        .transpose()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_snapshot(state: State<'_, DesktopState>) -> Result<DesktopSnapshot, String> {
    get_snapshot_impl(&state).map_err(err_str)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_graph_slice(
    target: String,
    depth: Option<u8>,
    state: State<'_, DesktopState>,
) -> Result<GraphSliceDto, String> {
    get_graph_slice_impl(&state, &target, depth).map_err(err_str)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_project_map(state: State<'_, DesktopState>) -> Result<ProjectMapDto, String> {
    get_project_map_impl(&state).map_err(err_str)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_task_diff(
    task_id: String,
    state: State<'_, DesktopState>,
) -> Result<DiffPayloadDto, String> {
    get_task_diff_impl(&state, &task_id).map_err(err_str)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn approve_task(
    task_id: String,
    notes: Option<String>,
    accept_risk: Option<AcceptRiskDto>,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<TaskDto, String> {
    let merged = approve_task_impl(&state, &task_id, notes, accept_risk).map_err(err_str);
    // Also after a refusal, so that Review shows the problems that stopped it.
    watcher::emit_current_snapshot(&app, &state);
    merged
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reject_task(
    task_id: String,
    notes: String,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<TaskDto, String> {
    let dto = reject_task_impl(&state, &task_id, &notes).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(dto)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn rethink_task(
    task_id: String,
    note: String,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<TaskDto, String> {
    let dto = rethink_task_impl(&state, &task_id, &note).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(dto)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn toggle_human_lock(
    module_path: String,
    reason: Option<String>,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<bool, String> {
    let locked = toggle_human_lock_impl(&state, &module_path, reason).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(locked)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn release_locks(
    lock_ids: Vec<i64>,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<(), String> {
    let released = release_locks_impl(&state, &lock_ids).map_err(err_str);
    // Also after a failure, so that the window shows the locks as they are now.
    watcher::emit_current_snapshot(&app, &state);
    released
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reindex_graph(
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<DesktopSnapshot, String> {
    let snap = reindex_graph_impl(&state).map_err(err_str)?;
    watcher::emit_snapshot(&app, &state, &snap);
    Ok(snap)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn check_security(
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<DesktopSnapshot, String> {
    let snap = check_security_impl(&state).map_err(err_str)?;
    watcher::emit_snapshot(&app, &state, &snap);
    Ok(snap)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_flaw_list(
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<DesktopSnapshot, String> {
    let snap = update_flaw_list_impl(&state).map_err(err_str)?;
    watcher::emit_snapshot(&app, &state, &snap);
    Ok(snap)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn ignore_finding(
    finding_id: String,
    reason: String,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<(), String> {
    ignore_finding_impl(&state, &finding_id, &reason).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn unignore_finding(
    finding_id: String,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<(), String> {
    unignore_finding_impl(&state, &finding_id).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn feed_gary(state: State<'_, DesktopState>, app: AppHandle) -> Result<PetDto, String> {
    let pet = feed_gary_impl(&state).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(pet)
}

#[tauri::command(rename_all = "snake_case")]
pub fn pat_gary(state: State<'_, DesktopState>, app: AppHandle) -> Result<PetDto, String> {
    let pet = pat_gary_impl(&state).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(pet)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cycle_gary_hat(state: State<'_, DesktopState>, app: AppHandle) -> Result<PetDto, String> {
    let pet = cycle_gary_hat_impl(&state).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(pet)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_workflow_config(
    config: WorkflowConfigDto,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<WorkflowConfigDto, String> {
    let updated = update_workflow_config_impl(&state, config).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(updated)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_starter_prompt(
    task_id: String,
    state: State<'_, DesktopState>,
) -> Result<StarterPromptDto, String> {
    get_starter_prompt_impl(&state, &task_id).map_err(err_str)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn approve_takeover(
    request_id: i64,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<TakeoverRequestDto, String> {
    let req = approve_takeover_impl(&state, request_id).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(req)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn deny_takeover(
    request_id: i64,
    state: State<'_, DesktopState>,
    app: AppHandle,
) -> Result<TakeoverRequestDto, String> {
    let req = deny_takeover_impl(&state, request_id).map_err(err_str)?;
    watcher::emit_current_snapshot(&app, &state);
    Ok(req)
}

pub fn validate_external_release_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() != url.len()
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("invalid URL: contains leading/trailing whitespace or control characters".to_string());
    }
    let is_repo_url = trimmed == "https://github.com/jasyohuang/gary"
        || trimmed.starts_with("https://github.com/jasyohuang/gary/");
    let is_cdn_url = trimmed.starts_with("https://objects.githubusercontent.com/");
    if is_repo_url || is_cdn_url {
        Ok(())
    } else {
        Err(format!(
            "refusing to open external URL outside GitHub releases: {trimmed}"
        ))
    }
}

fn emit_update_progress(app: &AppHandle, progress: UpdateProgressDto) {
    let _ = app.emit("gary://update-progress", progress);
}

#[tauri::command(rename_all = "snake_case")]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateCheckDto, String> {
    let mut config = UpdateConfig::from_env();
    config.current_version = env!("CARGO_PKG_VERSION").to_string();
    let mut dto = check_for_update(&config, None)
        .await
        .map(UpdateCheckDto::from)
        .map_err(err_str)?;

    if dto.update_available {
        match app.updater() {
            Ok(updater) => match updater.check().await {
                Ok(Some(_)) => {
                    dto.auto_update_available = true;
                    dto.auto_update_reason = None;
                }
                Ok(None) => {
                    dto.auto_update_available = false;
                    dto.auto_update_reason = Some(
                        "No signed auto-update package found for this platform on this release; download the installer below."
                            .to_string(),
                    );
                }
                Err(e) => {
                    dto.auto_update_available = false;
                    dto.auto_update_reason = Some(format!(
                        "Signed auto-update manifest (latest.json) unavailable for this release ({e}); use the direct installer download below."
                    ));
                }
            },
            Err(e) => {
                dto.auto_update_available = false;
                dto.auto_update_reason = Some(format!(
                    "Built-in updater unavailable ({e}); use the direct installer download below."
                ));
            }
        }
    }

    Ok(dto)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_desktop_update(
    include_cli: Option<bool>,
    app: AppHandle,
) -> Result<(), String> {
    emit_update_progress(
        &app,
        UpdateProgressDto {
            stage: "checking".to_string(),
            message: "Verifying signed update manifest…".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
        },
    );

    let updater = app
        .updater()
        .map_err(|e| format!("updater unavailable: {e}"))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("failed to check signed update manifest: {e}"))?
    else {
        return Err(
            "G.A.R.Y. Desktop is already up to date (or no signed update is available)."
                .to_string(),
        );
    };

    if include_cli.unwrap_or(true) {
        emit_update_progress(
            &app,
            UpdateProgressDto {
                stage: "updating_cli".to_string(),
                message: "Updating gary CLI & AI skills…".to_string(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: None,
            },
        );
        let _ = update_gary_cli().await;
    }

    let app_dl = app.clone();
    let app_finish = app.clone();
    let mut downloaded: u64 = 0;
    let mut last_emitted_bytes: u64 = 0;
    let mut last_emitted_percent: Option<u8> = None;

    update
        .download_and_install(
            move |chunk_length, content_length| {
                let first = downloaded == 0;
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let percent = content_length
                    .filter(|&t| t > 0)
                    .map(|total| ((downloaded.saturating_mul(100)) / total).min(100) as u8);
                let should_emit = first
                    || downloaded.saturating_sub(last_emitted_bytes) >= 128 * 1024
                    || percent != last_emitted_percent;
                if should_emit {
                    last_emitted_bytes = downloaded;
                    last_emitted_percent = percent;
                    let mb = (downloaded as f64) / (1024.0 * 1024.0);
                    let message = match content_length.filter(|&t| t > 0) {
                        Some(total) => {
                            let total_mb = (total as f64) / (1024.0 * 1024.0);
                            format!("Downloading signed update… {mb:.1} / {total_mb:.1} MB")
                        }
                        None => format!("Downloading signed update… {mb:.1} MB"),
                    };
                    emit_update_progress(
                        &app_dl,
                        UpdateProgressDto {
                            stage: "downloading".to_string(),
                            message,
                            downloaded_bytes: downloaded,
                            total_bytes: content_length,
                            percent,
                        },
                    );
                }
            },
            move || {
                emit_update_progress(
                    &app_finish,
                    UpdateProgressDto {
                        stage: "installing".to_string(),
                        message: "Installing update…".to_string(),
                        downloaded_bytes: 0,
                        total_bytes: None,
                        percent: Some(100),
                    },
                );
            },
        )
        .await
        .map_err(|e| format!("failed to install signed desktop update: {e}"))?;

    emit_update_progress(
        &app,
        UpdateProgressDto {
            stage: "restarting".to_string(),
            message: "Update installed! Restarting G.A.R.Y.…".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: Some(100),
        },
    );

    app.restart();
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_external_url(url: String) -> Result<(), String> {
    validate_external_release_url(&url)?;
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("failed to open browser: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("failed to open browser: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()
            .map_err(|e| format!("failed to open browser: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Err("opening external URLs is not supported on this OS".to_string())
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_gary_cli() -> Result<CliUpdateResultDto, String> {
    let bin_name = if cfg!(windows) { "gary.exe" } else { "gary" };
    let target = match find_installed_cli_path() {
        Some(path) => path,
        None => {
            let home = paths::gary_home_dir().map_err(err_str)?;
            home.join(".local").join("bin").join(bin_name)
        }
    };

    let target_exists = target.is_file();
    let mut config = UpdateConfig::from_env();
    config.current_version = env!("CARGO_PKG_VERSION").to_string();
    if target_exists
        && let Ok(out) = tokio::process::Command::new(&target)
            .arg("--version")
            .output()
            .await
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        if let Some(ver) = stdout.trim().strip_prefix("gary ") {
            let trimmed = update::strip_version_prefix(ver).trim();
            if !trimmed.is_empty() {
                config.current_version = trimmed.to_string();
            }
        }
    }

    let opts = UpdateOptions {
        version: None,
        force: !target_exists,
        skip_verify: false,
        target_path: Some(target),
    };
    let outcome = perform_cli_update(&config, &opts).await.map_err(err_str)?;

    if outcome.already_up_to_date {
        return Ok(CliUpdateResultDto {
            previous_version: outcome.previous_version,
            new_version: outcome.new_version,
            installed_path: outcome.installed_path.display().to_string(),
            sha256_verified: outcome.sha256_verified,
            already_up_to_date: true,
            skills_refreshed: false,
            note: Some("gary CLI is already on the latest release.".to_string()),
        });
    }

    let (skills_refreshed, note) = match tokio::process::Command::new(&outcome.installed_path)
        .arg("setup")
        .output()
        .await
    {
        Ok(out) if out.status.success() => (
            true,
            Some(
                "Restart any running AI CLI or IDE session to reload the updated `gary mcp` binary."
                    .to_string(),
            ),
        ),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if stderr.is_empty() {
                format!(
                    "Binary updated, but `gary setup` exited with status {}. Run `gary setup` manually.",
                    out.status
                )
            } else {
                format!(
                    "Binary updated, but `gary setup` failed ({stderr}). Run `gary setup` manually."
                )
            };
            (false, Some(msg))
        }
        Err(err) => (
            false,
            Some(format!(
                "Binary updated, but failed to run `gary setup`: {err}"
            )),
        ),
    };

    Ok(CliUpdateResultDto {
        previous_version: outcome.previous_version,
        new_version: outcome.new_version,
        installed_path: outcome.installed_path.display().to_string(),
        sha256_verified: outcome.sha256_verified,
        already_up_to_date: false,
        skills_refreshed,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{init_temp_git_repo, with_isolated_data_dir};
    use gary::core::liveness;
    use gary::core::sessions::{RegisterOutcome, Role};
    use gary::core::tasks::TaskInput;
    use gary::store::StoreMode;

    #[test]
    fn the_app_opens_a_project_last_used_with_2_x() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let state = DesktopState::new();
            init_project_impl(&state, &repo.path().to_string_lossy(), None).expect("init");
            let mut store = state.open_active_store().unwrap();
            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();
            let task = TaskInput {
                task_id: Some("T001".to_string()),
                title: "Build backend".to_string(),
                spec: "Add IPC".to_string(),
                acceptance_criteria: "Tests pass".to_string(),
                ..Default::default()
            };
            tasks::plan_tasks(&mut store, "mm-1", vec![task], vec![]).unwrap();
            store
                .conn
                .execute_batch(
                    "DROP TABLE security_findings; DROP TABLE security_ignores;
                     DROP TABLE security_reviews; PRAGMA user_version = 5;",
                )
                .unwrap();
            drop(store);

            let snap = get_snapshot_impl(&state).expect("first read after the update");
            assert_eq!(snap.tasks.len(), 1);
        });
    }

    #[test]
    fn project_map_comes_with_the_page_that_draws_it() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let state = DesktopState::new();
            init_project_impl(&state, &repo.path().to_string_lossy(), None).expect("init");
            let dto = get_project_map_impl(&state).expect("draft map");
            assert!(!dto.map.written);
            assert!(dto.page.contains("gary-map:ready"));

            std::fs::create_dir_all(repo.path().join("docs")).unwrap();
            std::fs::write(repo.path().join("docs/GRAND_MAP.md"), "# My shop\n").unwrap();
            let dto = get_project_map_impl(&state).expect("written map");
            assert_eq!(dto.map.project_name, "My shop");
        });
    }

    #[test]
    fn parse_unified_diff_handles_added_modified_deleted_renamed_and_hunks() {
        let sample = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,3 +1,4 @@
 fn a() {
-    old();
+    new1();
+    new2();
 }
@@ -10,2 +11,2 @@
-    tail_old();
+    tail_new();
\\ No newline at end of file
diff --git a/src/added.rs b/src/added.rs
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/src/added.rs
@@ -0,0 +1,2 @@
+pub fn created() {}
+pub fn second() {}
diff --git a/src/removed.rs b/src/removed.rs
deleted file mode 100644
index 4444444..0000000
--- a/src/removed.rs
+++ /dev/null
@@ -1,1 +0,0 @@
-pub fn dead() {}
diff --git a/src/old_mod.rs b/src/new_mod.rs
similarity index 100%
rename from src/old_mod.rs
rename to src/new_mod.rs
";

        let files = parse_unified_diff(sample);
        assert_eq!(files.len(), 4);

        let modified = &files[0];
        assert_eq!(modified.path, "src/lib.rs");
        assert_eq!(modified.status, "modified");
        assert_eq!(modified.additions, 3);
        assert_eq!(modified.deletions, 2);
        assert_eq!(modified.hunks.len(), 2);
        assert_eq!(modified.hunks[0].lines[0].kind, "context");
        assert_eq!(modified.hunks[0].lines[0].old_line, Some(1));
        assert_eq!(modified.hunks[0].lines[0].new_line, Some(1));
        assert_eq!(modified.hunks[0].lines[1].kind, "remove");
        assert_eq!(modified.hunks[0].lines[1].old_line, Some(2));
        assert_eq!(modified.hunks[0].lines[1].new_line, None);
        assert_eq!(modified.hunks[0].lines[2].kind, "add");
        assert_eq!(modified.hunks[0].lines[2].old_line, None);
        assert_eq!(modified.hunks[0].lines[2].new_line, Some(2));
        assert_eq!(
            modified.hunks[1].lines.last().unwrap().kind,
            "header"
        );

        let added = &files[1];
        assert_eq!(added.path, "src/added.rs");
        assert_eq!(added.status, "added");
        assert_eq!(added.additions, 2);
        assert_eq!(added.deletions, 0);
        assert_eq!(added.hunks[0].lines[0].new_line, Some(1));

        let deleted = &files[2];
        assert_eq!(deleted.path, "src/removed.rs");
        assert_eq!(deleted.status, "deleted");
        assert_eq!(deleted.additions, 0);
        assert_eq!(deleted.deletions, 1);
        assert_eq!(deleted.hunks[0].lines[0].old_line, Some(1));

        let renamed = &files[3];
        assert_eq!(renamed.path, "src/new_mod.rs");
        assert_eq!(renamed.status, "renamed");
        assert!(renamed.hunks.is_empty());
    }

    #[test]
    fn pet_and_lock_and_config_and_starter_prompt_commands_work() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let mut store = Store::init(repo.path(), StoreMode::Local).expect("init store");
            let state = DesktopState::with_repo(Some(store.paths.root.clone()));

            // Pet commands
            let fed = feed_gary_impl(&state).expect("feed");
            assert_eq!(fed.hunger, 100);
            assert_eq!(fed.happiness, 90);
            assert_eq!(fed.xp, 5);

            let patted = pat_gary_impl(&state).expect("pat");
            assert_eq!(patted.happiness, 100);
            assert_eq!(patted.xp, 10);

            let hatted = cycle_gary_hat_impl(&state).expect("cycle hat");
            assert_ne!(hatted.hat_index, fed.hat_index);

            // Human lock toggle
            let locked =
                toggle_human_lock_impl(&state, "src/b.rs", Some("manual freeze".to_string()))
                    .expect("lock");
            assert!(locked);
            let id = locks::list_all_active_locks(&store.conn).unwrap()[0].lock_id;
            release_locks_impl(&state, &[id]).expect("unlock");
            assert!(locks::list_all_active_locks(&store.conn).unwrap().is_empty());
            assert!(release_locks_impl(&state, &[id]).is_err());

            // Workflow config update
            let next_cfg = WorkflowConfigDto {
                review_mode: "auto_watch".to_string(),
                merge_policy: "mastermind_approve".to_string(),
                max_parallel_workers: 4,
                preferred_llms: vec!["claude-sonnet".to_string()],
                test_command: "cargo test -p gary-desktop".to_string(),
                project_notes: "Keep IPC exact".to_string(),
                security_policy: "warn".to_string(),
            };
            let saved = update_workflow_config_impl(&state, next_cfg.clone()).expect("update cfg");
            assert_eq!(saved, next_cfg);

            // Starter prompt
            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();
            tasks::plan_tasks(
                &mut store,
                "mm-1",
                vec![TaskInput {
                    task_id: Some("T001".to_string()),
                    title: "Build backend".to_string(),
                    spec: "Add IPC".to_string(),
                    acceptance_criteria: "Tests pass".to_string(),
                    depends_on: vec![],
                    modules: vec!["src/lib.rs".to_string()],
                    priority: Some(100),
                    ..Default::default()
                }],
                vec![],
            )
            .unwrap();

            let sp = get_starter_prompt_impl(&state, "T001").expect("starter prompt");
            assert_eq!(sp.task_id, "T001");
            assert_eq!(sp.wave, 1);
            assert!(sp.can_start_now);
            assert!(sp.prompt_text.contains("cargo test -p gary-desktop"));
        });
    }

    #[test]
    fn diff_rethink_reject_and_approve_task_lifecycle_commands() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let mut store = Store::init(repo.path(), StoreMode::Local).expect("init store");
            let state = DesktopState::with_repo(Some(store.paths.root.clone()));

            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();
            sessions::create_session(&mut store, "w-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "w-1", Role::Worker, "sonnet", false).unwrap();

            tasks::plan_tasks(
                &mut store,
                "mm-1",
                vec![TaskInput {
                    task_id: Some("T001".to_string()),
                    title: "Update lib".to_string(),
                    spec: "Edit src/lib.rs".to_string(),
                    acceptance_criteria: "Clean diff".to_string(),
                    depends_on: vec![],
                    modules: vec!["src/lib.rs".to_string()],
                    priority: Some(100),
                    ..Default::default()
                }],
                vec![],
            )
            .unwrap();

            // Human lock on src/b.rs to test lock violation detection in get_task_diff.
            assert!(
                toggle_human_lock_impl(&state, "src/b.rs", Some("do not touch b".to_string()))
                    .unwrap()
            );

            let claim = tasks::claim_task(&mut store, "w-1", Some("T001")).unwrap();
            let wt = Path::new(&claim.worktree_path);
            std::fs::write(
                wt.join("src/lib.rs"),
                "mod b;\npub fn entry() { b::helper(); }\npub fn added_by_t1() {}\n",
            )
            .unwrap();
            std::fs::write(wt.join("src/b.rs"), "pub fn helper() { /* bad */ }\n").unwrap();

            // The diff names the branch the task started from, not the one checked out now.
            let started_from = git::git(repo.path(), &["symbolic-ref", "--short", "HEAD"]).unwrap();
            git::git(repo.path(), &["checkout", "-b", "elsewhere"]).unwrap();
            let diff = get_task_diff_impl(&state, "T001").expect("get_task_diff");
            git::git(repo.path(), &["checkout", &started_from]).unwrap();
            assert_eq!(diff.base_branch, started_from);
            assert_eq!(diff.task_id, "T001");
            assert_eq!(diff.files_changed, 2);
            assert!(diff.insertions >= 2);
            assert!(
                diff.lock_violations
                    .iter()
                    .any(|v| v.contains("src/b.rs")),
                "expected lock violation for src/b.rs, got {:?}",
                diff.lock_violations
            );

            // Rethink freezes dirty attempt and resets to ready.
            let rethought = rethink_task_impl(&state, "T001", "stuck on locked b.rs")
                .expect("rethink_task");
            assert_eq!(rethought.status, "ready");
            assert!(
                rethought
                    .attempts
                    .iter()
                    .any(|a| a.outcome == "abandoned")
            );

            // Unlock b.rs, re-claim, modify only src/lib.rs, submit, then reject.
            assert!(!toggle_human_lock_impl(&state, "src/b.rs", None).unwrap());
            let claim2 = tasks::claim_task(&mut store, "w-1", Some("T001")).unwrap();
            let wt2 = Path::new(&claim2.worktree_path);
            std::fs::write(
                wt2.join("src/lib.rs"),
                "mod b;\npub fn entry() { b::helper(); }\npub fn v1() {}\n",
            )
            .unwrap();
            tasks::submit(&mut store, "w-1", "T001", Some("first try")).unwrap();

            let rejected = reject_task_impl(&state, "T001", "rename v1 to v2")
                .expect("reject_task");
            assert_eq!(rejected.status, "ready");
            assert!(rejected.attempts.iter().any(|a| a.outcome == "rejected"));

            // Re-claim, update, submit, then approve -> merged into the base branch & done.
            let claim3 = tasks::claim_task(&mut store, "w-1", Some("T001")).unwrap();
            let wt3 = Path::new(&claim3.worktree_path);
            std::fs::write(
                wt3.join("src/lib.rs"),
                "mod b;\npub fn entry() { b::helper(); }\npub fn v2() {}\n",
            )
            .unwrap();
            tasks::submit(&mut store, "w-1", "T001", Some("renamed to v2")).unwrap();

            let approved = approve_task_impl(&state, "T001", Some("LGTM".to_string()), None)
                .expect("approve_task");
            assert_eq!(approved.status, "done");
            let main_lib = std::fs::read_to_string(repo.path().join("src/lib.rs")).unwrap();
            assert!(main_lib.contains("v2"));
        });
    }

    #[test]
    fn serious_problems_stop_a_merge_until_a_person_accepts_them() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let mut store = Store::init(repo.path(), StoreMode::Local).expect("init store");
            let state = DesktopState::with_repo(Some(store.paths.root.clone()));
            let set_policy = |policy: &str| {
                let mut cfg = build_snapshot_from_store(&store).unwrap().workflow_config;
                cfg.security_policy = policy.to_string();
                update_workflow_config_impl(&state, cfg).unwrap().security_policy
            };
            assert_eq!(set_policy("anything else"), "block");
            assert_eq!(set_policy("warn"), "warn");

            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();
            sessions::create_session(&mut store, "w-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "w-1", Role::Worker, "sonnet", false).unwrap();
            let task = TaskInput {
                task_id: Some("T001".to_string()),
                title: "Upload files".to_string(),
                modules: vec!["src/keys.py".to_string()],
                ..Default::default()
            };
            tasks::plan_tasks(&mut store, "mm-1", vec![task], vec![]).unwrap();
            let claim = tasks::claim_task(&mut store, "w-1", Some("T001")).unwrap();
            let key = ["AKIA", "Q3EGRZ7XNPLW2MVT"].concat();
            std::fs::create_dir_all(Path::new(&claim.worktree_path).join("src")).unwrap();
            std::fs::write(
                Path::new(&claim.worktree_path).join("src/keys.py"),
                format!("AWS_KEY = \"{key}\"\n"),
            )
            .unwrap();
            // Only a warning lets it get as far as Review.
            tasks::submit(&mut store, "w-1", "T001", Some("done")).unwrap();
            let mut cfg = build_snapshot_from_store(&store).unwrap().workflow_config;
            cfg.security_policy = "block".to_string();
            update_workflow_config_impl(&state, cfg).unwrap();

            let snap = build_snapshot_from_store(&store).unwrap();
            let found = &snap.security.task_findings["T001"];
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].severity, "must_fix");
            assert!(!serde_json::to_string(&snap).unwrap().contains(&key), "the key is hidden");

            let accept = |ids: Vec<String>| {
                Some(AcceptRiskDto { reason: "demo key".to_string(), finding_ids: ids })
            };
            assert!(approve_task_impl(&state, "T001", None, None).is_err());
            assert!(approve_task_impl(&state, "T001", None, accept(vec![])).is_err());
            let id = found[0].finding_id.clone();
            let merged = approve_task_impl(&state, "T001", None, accept(vec![id.clone()])).unwrap();
            assert_eq!(merged.status, "done");

            // Merged means it is now a problem of the project.
            let security = check_security_impl(&state).unwrap().security;
            assert!(security.scanned_at.is_some() && security.task_findings.is_empty());
            assert_eq!(security.findings[0].task_id.as_deref(), Some("T001"));
            assert!(ignore_finding_impl(&state, &id, "  ").is_err());
            ignore_finding_impl(&state, &id, "demo key").unwrap();
            let ignored = |s: &Store| {
                build_snapshot_from_store(s).unwrap().security.findings[0].ignored_reason.clone()
            };
            assert_eq!(ignored(&store).as_deref(), Some("demo key"));
            unignore_finding_impl(&state, &id).unwrap();
            assert_eq!(ignored(&store), None);
        });
    }

    #[test]
    fn task_diff_leaves_out_commits_of_the_base_branch() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let root = repo.path();
            let mut store = Store::init(root, StoreMode::Local).expect("init store");
            let state = DesktopState::with_repo(Some(store.paths.root.clone()));
            git::git(root, &["branch", "elsewhere"]).unwrap();
            std::fs::write(root.join("src/base_only.rs"), "pub fn base_only() {}\n").unwrap();
            git::git(root, &["add", "src/base_only.rs"]).unwrap();
            git::git(root, &["commit", "-m", "work on the base branch"]).unwrap();

            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();
            sessions::create_session(&mut store, "w-1", "test", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "w-1", Role::Worker, "sonnet", false).unwrap();
            tasks::plan_tasks(
                &mut store,
                "mm-1",
                vec![TaskInput {
                    task_id: Some("T001".to_string()),
                    title: "Add feat".to_string(),
                    modules: vec!["src/feat.rs".to_string()],
                    ..Default::default()
                }],
                vec![],
            )
            .unwrap();
            assert!(toggle_human_lock_impl(&state, "src/base_only.rs", None).unwrap());

            let claim = tasks::claim_task(&mut store, "w-1", Some("T001")).unwrap();
            let feat = Path::new(&claim.worktree_path).join("src/feat.rs");
            std::fs::write(feat, "pub fn feat() {}\n").unwrap();
            git::git(root, &["checkout", "elsewhere"]).unwrap();

            let snapshot = get_snapshot_impl(&state).expect("get_snapshot");
            let touched: Vec<&str> = snapshot
                .radar_nodes
                .iter()
                .filter(|n| !n.is_dir && !n.touching_tasks.is_empty())
                .map(|n| n.file_path.as_str())
                .collect();
            assert_eq!(touched, ["src/feat.rs"]);

            tasks::submit(&mut store, "w-1", "T001", Some("done")).unwrap();
            let diff = get_task_diff_impl(&state, "T001").expect("get_task_diff");
            let files: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
            assert_eq!(files, ["src/feat.rs"]);
            assert!(diff.diff_summary.contains("src/feat.rs"), "{}", diff.diff_summary);
            assert!(!diff.diff_summary.contains("base_only"), "{}", diff.diff_summary);
            assert_eq!(diff.lock_violations, Vec::<String>::new());
        });
    }

    #[test]
    fn takeover_approve_and_deny_commands() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let mut store = Store::init(repo.path(), StoreMode::Local).expect("init store");
            let state = DesktopState::with_repo(Some(store.paths.root.clone()));

            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);
            sessions::create_session(&mut store, "mm-1", "claude", "1.0", pid, 1, start).unwrap();
            sessions::register(&mut store, "mm-1", Role::Mastermind, "opus", false).unwrap();

            sessions::create_session(&mut store, "mm-2", "codex", "1.0", pid, 1, start).unwrap();
            let req1 = match sessions::register_with_tui_gate(
                &mut store,
                "mm-2",
                Role::Mastermind,
                "gpt-5",
                true,
                Some("takeover test 1"),
            )
            .unwrap()
            {
                RegisterOutcome::PendingTakeover(r) => r,
                RegisterOutcome::Registered(_) => panic!("expected pending takeover"),
            };

            let denied = deny_takeover_impl(&state, req1.request_id).expect("deny takeover");
            assert_eq!(denied.status, "denied");
            assert_eq!(
                sessions::get_session(&store.conn, "mm-1").unwrap().unwrap().role,
                Role::Mastermind
            );

            let req2 = match sessions::register_with_tui_gate(
                &mut store,
                "mm-2",
                Role::Mastermind,
                "gpt-5",
                true,
                Some("takeover test 2"),
            )
            .unwrap()
            {
                RegisterOutcome::PendingTakeover(r) => r,
                RegisterOutcome::Registered(_) => panic!("expected pending takeover"),
            };

            let approved =
                approve_takeover_impl(&state, req2.request_id).expect("approve takeover");
            assert_eq!(approved.status, "approved");
            assert_eq!(
                sessions::get_session(&store.conn, "mm-2").unwrap().unwrap().role,
                Role::Mastermind
            );
            assert_eq!(
                sessions::get_session(&store.conn, "mm-1").unwrap().unwrap().role,
                Role::Unassigned
            );
        });
    }

    #[test]
    fn list_projects_select_project_reindex_and_graph_slice_commands() {
        with_isolated_data_dir(|_| {
            let repo1 = init_temp_git_repo();
            let repo2 = init_temp_git_repo();
            let s1 = Store::init(repo1.path(), StoreMode::Local).expect("init 1");
            let s2 = Store::init(repo2.path(), StoreMode::Global).expect("init 2");

            let state = DesktopState::with_repo(Some(s1.paths.root.clone()));
            let projects = list_projects_impl(&state);
            assert_eq!(projects.len(), 2);
            assert!(projects.iter().any(|p| p.repo_hash == s1.paths.repo_hash && p.is_active));
            assert!(projects.iter().any(|p| p.repo_hash == s2.paths.repo_hash && !p.is_active));

            let switched = select_project_impl(&state, &s2.paths.root.to_string_lossy())
                .expect("select repo2");
            assert_eq!(switched.repo_hash, s2.paths.repo_hash);
            assert_eq!(switched.store_mode, "global");

            let reindexed = reindex_graph_impl(&state).expect("reindex");
            assert!(reindexed.radar_nodes.iter().any(|n| n.key == "src/lib.rs"));

            let slice = get_graph_slice_impl(&state, "src/lib.rs", Some(2)).expect("graph slice");
            assert_eq!(slice.target, "src/lib.rs");
            assert!(!slice.matches.is_empty());
            assert!(slice.hop2.is_some());
        });
    }

    #[test]
    fn init_project_initializes_global_and_local_repos_and_validates_inputs() {
        with_isolated_data_dir(|_| {
            let repo_global = init_temp_git_repo();
            let repo_local = init_temp_git_repo();
            std::fs::write(repo_local.path().join("BLUEPRINT.md"), "# Local Plan\n").unwrap();

            let state = DesktopState::with_repo(None);

            // Reject missing path and unknown mode.
            assert!(init_project_impl(&state, "/nonexistent/gary/repo/path", None).is_err());
            assert!(
                init_project_impl(&state, &repo_global.path().to_string_lossy(), Some("invalid"))
                    .is_err()
            );

            // Default (None -> global) initializes, indexes, and sets active repo.
            let snap_global = init_project_impl(
                &state,
                &repo_global.path().to_string_lossy(),
                None,
            )
            .expect("init global project");
            assert_eq!(snap_global.store_mode, "global");
            assert!(!repo_global.path().join(".gary").exists());
            assert!(snap_global.radar_nodes.iter().any(|n| n.key == "src/lib.rs"));
            assert_eq!(
                state.active_repo().as_deref(),
                Some(Path::new(&snap_global.repo_root))
            );

            // Explicit local mode creates .gary, detects blueprint, and switches active repo.
            let snap_local = init_project_impl(
                &state,
                &repo_local.path().to_string_lossy(),
                Some("local"),
            )
            .expect("init local project");
            assert_eq!(snap_local.store_mode, "local");
            assert!(repo_local.path().join(".gary/state.db").exists());
            assert_eq!(snap_local.blueprint_path.as_deref(), Some("BLUEPRINT.md"));
            assert_eq!(
                snap_local.blueprint_content.as_deref(),
                Some("# Local Plan\n")
            );
            assert_eq!(
                state.active_repo().as_deref(),
                Some(Path::new(&snap_local.repo_root))
            );
            assert!(
                snap_local
                    .projects
                    .iter()
                    .any(|p| p.repo_hash == snap_local.repo_hash && p.is_active)
            );
        });
    }

    #[test]
    fn validate_external_release_url_accepts_github_and_rejects_others() {
        assert!(validate_external_release_url("https://github.com/jasyohuang/gary").is_ok());
        assert!(
            validate_external_release_url(
                "https://github.com/jasyohuang/gary/releases/tag/v1.1.0"
            )
            .is_ok()
        );
        assert!(
            validate_external_release_url(
                "https://objects.githubusercontent.com/github-production-release-asset/123"
            )
            .is_ok()
        );

        assert!(validate_external_release_url("http://github.com/jasyohuang/gary").is_err());
        assert!(validate_external_release_url("https://evil.example.com/gary").is_err());
        assert!(validate_external_release_url("https://github.com/jasyohuang/gary-evil").is_err());
        assert!(validate_external_release_url("file:///etc/passwd").is_err());
        assert!(validate_external_release_url("javascript:alert(1)").is_err());
        assert!(
            validate_external_release_url("https://github.com/jasyohuang/gary\nopen").is_err()
        );
    }

    #[test]
    fn updater_config_files_are_valid() {
        let conf_str = include_str!("../tauri.conf.json");
        let conf: serde_json::Value =
            serde_json::from_str(conf_str).expect("parse tauri.conf.json");
        let pubkey = conf["plugins"]["updater"]["pubkey"]
            .as_str()
            .unwrap_or_default();
        assert!(!pubkey.trim().is_empty(), "updater pubkey must be non-empty");
        let endpoints = conf["plugins"]["updater"]["endpoints"]
            .as_array()
            .expect("updater endpoints array");
        assert!(endpoints.iter().any(|v| {
            v.as_str()
                == Some("https://github.com/jasyohuang/gary/releases/latest/download/latest.json")
        }));
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], false);

        let updater_conf_str = include_str!("../tauri.updater.conf.json");
        let updater_conf: serde_json::Value =
            serde_json::from_str(updater_conf_str).expect("parse tauri.updater.conf.json");
        assert_eq!(updater_conf["bundle"]["createUpdaterArtifacts"], true);
    }
}

