use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, bail};
use gary::core::brief::{
    self, TaskRecord, active_overlaps, compute_execution_waves, list_attempts, list_tasks, task_wave_map,
};
use gary::core::config::{self, WorkflowConfig};
use gary::core::liveness;
use gary::core::locks::{self, LockRecord};
use gary::core::mastermind::{self, MastermindDoc};
use gary::core::pet::{self, PetState};
use gary::core::plan;
use gary::core::sessions;
use gary::graph::query::{ModuleCouplingRow, file_neighbors, module_coupling_table};
use gary::security::{overview, store as findings};
use gary::store::paths::{ProjectPaths, StoreMode, gary_data_dir};
use gary::store::{Store, registry};
use gary::util::now_ms;
use gary::worktree;

use crate::types::{
    CollisionAlertDto, DesktopSnapshot, LockDto, MastermindDocDto, MastermindLogEntryDto,
    PetDto, PlanDto, ProjectEntryDto, RadarNodeDto, SecurityDto, SessionDto, TakeoverRequestDto, TaskDto,
    WaveDto, WorkflowConfigDto,
};

#[derive(Debug, Default)]
struct DesktopInner {
    active_repo: Option<PathBuf>,
    last_signature: Option<String>,
}

/// Shared Tauri-managed state tracking the currently active G.A.R.Y. repository
/// and the last emitted snapshot change signature.
pub struct DesktopState {
    inner: Mutex<DesktopInner>,
}

impl Default for DesktopState {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopState {
    /// Initialize desktop state, falling back to the current directory (if inside
    /// an initialized G.A.R.Y. repo) or the most recently opened project in `registry.json`.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(DesktopInner {
                active_repo: resolve_initial_repo(),
                last_signature: None,
            }),
        }
    }

    /// Construct desktop state bound to an explicit optional repository root (useful in tests).
    pub fn with_repo(repo: Option<PathBuf>) -> Self {
        Self {
            inner: Mutex::new(DesktopInner {
                active_repo: repo,
                last_signature: None,
            }),
        }
    }

    pub fn active_repo(&self) -> Option<PathBuf> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.active_repo.clone())
    }

    pub fn set_active_repo(&self, repo: Option<PathBuf>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.active_repo = repo;
            guard.last_signature = None;
        }
    }

    /// Compare `sig` against the last recorded signature and update it if changed.
    /// Returns `true` if the signature differs from the previous value.
    pub fn check_and_update_signature(&self, sig: &str) -> bool {
        if let Ok(mut guard) = self.inner.lock() {
            if guard.last_signature.as_deref() == Some(sig) {
                return false;
            }
            guard.last_signature = Some(sig.to_string());
            true
        } else {
            false
        }
    }

    pub fn set_signature(&self, sig: String) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_signature = Some(sig);
        }
    }

    /// Open a read-write `Store` (running migrations and updating registry timestamp)
    /// for the currently active project.
    pub fn open_active_store(&self) -> anyhow::Result<Store> {
        let Some(root) = self.active_repo() else {
            bail!("no active G.A.R.Y. project selected");
        };
        Store::open(&root)
    }

    /// Open a lightweight `Store` connection using `open_secondary_conn` without
    /// rewriting `registry.json`.
    pub fn open_active_store_lightweight(&self) -> anyhow::Result<Store> {
        let Some(root) = self.active_repo() else {
            bail!("no active G.A.R.Y. project selected");
        };
        open_lightweight_store(&root)
    }
}

/// Open `Store` via `ProjectPaths::resolve` + `Store::open_secondary_conn` so
/// frequent polling/reads do not rewrite `registry.json`.
pub fn open_lightweight_store(repo_path: &Path) -> anyhow::Result<Store> {
    let paths = ProjectPaths::resolve(repo_path)?;
    let conn = Store::open_secondary_conn(&paths)?;
    Ok(Store { paths, conn })
}

/// Resolve an initial repository root gracefully on startup.
pub fn resolve_initial_repo() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(paths) = ProjectPaths::resolve(&cwd)
    {
        return Some(paths.root);
    }

    let data_dir = gary_data_dir().ok()?;
    let reg = registry::load(&data_dir).ok()?;
    let mut entries: Vec<_> = reg.into_values().collect();
    entries.sort_by(|a, b| {
        b.last_opened_ms
            .cmp(&a.last_opened_ms)
            .then_with(|| a.name.cmp(&b.name))
    });

    for entry in entries {
        if !entry.path.exists() {
            continue;
        }
        if let Ok(paths) = ProjectPaths::for_mode(entry.path.clone(), entry.mode)
            && paths.db_path.exists()
        {
            return Some(paths.root);
        }
        if let Ok(paths) = ProjectPaths::resolve(&entry.path) {
            return Some(paths.root);
        }
    }

    None
}

/// List all known projects from `<gary_data_dir>/registry.json`, marking the active one.
pub fn list_project_entries(active_root: Option<&Path>) -> Vec<ProjectEntryDto> {
    let Ok(data_dir) = gary_data_dir() else {
        return Vec::new();
    };
    let Ok(reg) = registry::load(&data_dir) else {
        return Vec::new();
    };
    let active_canon = active_root.map(|p| {
        gary::store::paths::canonicalize_clean(p)
            .unwrap_or_else(|_| gary::store::paths::strip_windows_verbatim(p))
    });

    let mut entries: Vec<ProjectEntryDto> = reg
        .into_iter()
        .map(|(repo_hash, entry)| {
            let entry_canon = gary::store::paths::canonicalize_clean(&entry.path)
                .unwrap_or_else(|_| gary::store::paths::strip_windows_verbatim(&entry.path));
            let is_active = active_canon
                .as_ref()
                .is_some_and(|a| *a == entry_canon || *a == entry.path);
            ProjectEntryDto {
                repo_hash,
                path: entry.path.to_string_lossy().into_owned(),
                name: entry.name,
                mode: entry.mode.to_string(),
                last_opened_ms: entry.last_opened_ms,
                is_active,
            }
        })
        .collect();

    entries.sort_by(|a, b| {
        b.last_opened_ms
            .cmp(&a.last_opened_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

const MAX_BLUEPRINT_BYTES: usize = 32 * 1024;

/// Detect `<repo_root>/docs/BLUEPRINT.md` (fallback `<repo_root>/BLUEPRINT.md`),
/// returning `(repo_relative_path, utf8_content_truncated_to_32kib)` when present.
pub(crate) fn detect_blueprint(repo_root: &Path) -> (Option<String>, Option<String>) {
    let candidates = [
        ("docs/BLUEPRINT.md", repo_root.join("docs").join("BLUEPRINT.md")),
        ("BLUEPRINT.md", repo_root.join("BLUEPRINT.md")),
    ];
    for (rel_path, full_path) in candidates {
        if !full_path.is_file() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&full_path) else {
            continue;
        };
        let truncated = if content.len() > MAX_BLUEPRINT_BYTES {
            let mut end = MAX_BLUEPRINT_BYTES;
            while end > 0 && !content.is_char_boundary(end) {
                end -= 1;
            }
            content[..end].to_string()
        } else {
            content
        };
        return (Some(rel_path.to_string()), Some(truncated));
    }
    (None, None)
}

/// Return an empty fallback `DesktopSnapshot` when no project is selected/initialized.
pub fn build_empty_snapshot() -> DesktopSnapshot {
    DesktopSnapshot {
        generated_at: now_ms(),
        project_name: String::new(),
        repo_root: String::new(),
        repo_hash: String::new(),
        store_mode: StoreMode::Global.to_string(),
        blueprint_path: None,
        blueprint_content: None,
        tasks: Vec::new(),
        sessions: Vec::new(),
        locks: Vec::new(),
        waves: Vec::new(),
        radar_nodes: Vec::new(),
        collisions: Vec::new(),
        counts: BTreeMap::new(),
        pet: PetDto::from(PetState::default()),
        workflow_config: WorkflowConfigDto::from(WorkflowConfig::default()),
        mastermind_doc: MastermindDocDto::from(MastermindDoc::default()),
        mastermind_log: Vec::new(),
        pending_takeover: None,
        projects: list_project_entries(None),
        plans: Vec::new(),
        active_plan_id: None,
        security: SecurityDto::default(),
    }
}

/// Build a full `DesktopSnapshot` for the initialized G.A.R.Y. repository at `repo_path`.
pub fn build_snapshot_for_repo(repo_path: &Path) -> anyhow::Result<DesktopSnapshot> {
    let store = open_lightweight_store(repo_path)
        .with_context(|| format!("failed to open store for {}", repo_path.display()))?;
    build_snapshot_from_store(&store)
}

/// Build a full `DesktopSnapshot` from an already-open `Store`.
pub fn build_snapshot_from_store(store: &Store) -> anyhow::Result<DesktopSnapshot> {
    let task_records = list_tasks(&store.conn)?;
    let wave_map = task_wave_map(&task_records);
    let workflow_config = config::load_workflow_config(&store.conn);
    let waves: Vec<WaveDto> =
        compute_execution_waves(&task_records, workflow_config.max_parallel_workers)
            .into_iter()
            .map(WaveDto::from)
            .collect();

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut tasks = Vec::with_capacity(task_records.len());
    let mut done_count = 0u64;

    for t in &task_records {
        *counts.entry(t.status.clone()).or_insert(0) += 1;
        if t.status == "done" {
            done_count += 1;
        }
        let wave = wave_map.get(&t.task_id).copied().unwrap_or(1);
        let attempts = list_attempts(&store.conn, &t.task_id)?;
        tasks.push(TaskDto::from_record(
            t.clone(),
            wave,
            attempts,
            active_overlaps(t, &task_records),
        ));
    }

    let session_records = sessions::list_sessions(&store.conn)?;
    let sessions: Vec<SessionDto> = session_records
        .into_iter()
        .map(|s| {
            let is_alive = s.status != "disconnected"
                && s.pid > 0
                && liveness::pid_alive(s.pid as u32, s.proc_start_time.map(|t| t as u64));
            SessionDto::from_record(s, is_alive)
        })
        .collect();

    let lock_records = locks::list_all_active_locks(&store.conn)?;
    let locks: Vec<LockDto> = lock_records.iter().cloned().map(LockDto::from).collect();

    // Sync Gary the Snail with `done` task count (best-effort if DB is read-only).
    let _ = pet::sync_pet_with_tasks(store, done_count);
    let pet = PetDto::from(pet::load_pet(&store.conn));

    let mastermind_doc = MastermindDocDto::from(mastermind::load_doc(&store.conn));
    let mastermind_log: Vec<MastermindLogEntryDto> = mastermind::list_log(&store.conn, 20)?
        .into_iter()
        .map(MastermindLogEntryDto::from)
        .collect();
    let pending_takeover = sessions::latest_pending_takeover(&store.conn)?
        .map(TakeoverRequestDto::from);
    let plan_records = plan::list_plans(&store.conn)?;
    let active_plan_id = plan::active_or_latest_plan_id(&plan_records);
    let plans: Vec<PlanDto> = plan_records.into_iter().map(PlanDto::from).collect();

    // Compute dirty worktree files per `in_progress` task and 1-hop / 2-hop collisions.
    let mut dirty_by_task: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for t in &task_records {
        if t.status == "in_progress" {
            let wt = t
                .worktree_path
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| store.paths.worktrees_dir.join(&t.task_id));
            let branch = t.branch_name.as_deref().unwrap_or("HEAD");
            let recorded = store.get_meta(&worktree::base_branch_key(&t.task_id))?;
            let root = &store.paths.root;
            let changed: Vec<String> = worktree::changed_files(&wt, root, branch, recorded.as_deref())
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.replace('\\', "/"))
                .collect();
            dirty_by_task.insert(t.task_id.clone(), changed);
        }
    }

    let collisions = compute_collisions_for_dirty(store, &dirty_by_task);
    let mut collision_by_file: HashMap<String, String> = HashMap::new();
    for c in &collisions {
        collision_by_file
            .entry(c.file.clone())
            .and_modify(|cur| {
                if c.severity == "red" {
                    *cur = "red".to_string();
                }
            })
            .or_insert_with(|| c.severity.clone());
    }

    let coupling = module_coupling_table(&store.conn)?;
    let radar_nodes = build_radar_tree_nodes(
        &coupling,
        &lock_records,
        &dirty_by_task,
        &collision_by_file,
    );

    let project_name = store
        .paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string();
    let projects = list_project_entries(Some(&store.paths.root));
    let (blueprint_path, blueprint_content) = detect_blueprint(&store.paths.root);

    Ok(DesktopSnapshot {
        generated_at: now_ms(),
        project_name,
        repo_root: store.paths.root.to_string_lossy().into_owned(),
        repo_hash: store.paths.repo_hash.clone(),
        store_mode: store.paths.mode.to_string(),
        blueprint_path,
        blueprint_content,
        tasks,
        sessions,
        locks,
        waves,
        radar_nodes,
        collisions,
        counts,
        pet,
        workflow_config: WorkflowConfigDto::from(workflow_config),
        mastermind_doc,
        mastermind_log,
        pending_takeover,
        projects,
        plans,
        active_plan_id,
        security: build_security_dto(store, &task_records)?,
    })
}

fn build_security_dto(store: &Store, tasks: &[TaskRecord]) -> anyhow::Result<SecurityDto> {
    let seen = overview::load(&store.conn, &store.paths.root);
    let mut task_findings = BTreeMap::new();
    let mut reviewed_tasks = Vec::new();
    for t in tasks.iter().filter(|t| t.status != "done") {
        let found = findings::task_findings(&store.conn, &t.task_id)?;
        if !found.is_empty() {
            task_findings.insert(t.task_id.clone(), found.into_iter().map(Into::into).collect());
        }
        if t.status == "review" && findings::is_reviewed(&store.conn, &t.task_id)? {
            reviewed_tasks.push(t.task_id.clone());
        }
    }
    Ok(SecurityDto {
        scanned_at: seen.scanned_at,
        files: seen.files,
        findings: seen.findings.into_iter().map(Into::into).collect(),
        task_findings,
        reviewed_tasks,
        fixed_count: seen.fixed_count,
        needs: seen.needs,
        checks: seen.checks.into_iter().map(Into::into).collect(),
        can_update_list: seen.can_update_list,
    })
}

/// Convert a `TaskRecord` into a `TaskDto` enriched with its topological wave
/// number and forensic attempt ledger.
pub fn build_task_dto(store: &Store, task: TaskRecord) -> anyhow::Result<TaskDto> {
    let all_tasks = list_tasks(&store.conn)?;
    let wave_map = task_wave_map(&all_tasks);
    let wave = wave_map.get(&task.task_id).copied().unwrap_or(1);
    let attempts = list_attempts(&store.conn, &task.task_id)?;
    let overlaps = active_overlaps(&task, &all_tasks);
    Ok(TaskDto::from_record(task, wave, attempts, overlaps))
}

fn compute_collisions_for_dirty(
    store: &Store,
    dirty_by_task: &BTreeMap<String, Vec<String>>,
) -> Vec<CollisionAlertDto> {
    let mut all_changed: HashSet<String> = HashSet::new();
    for files in dirty_by_task.values() {
        all_changed.extend(files.iter().cloned());
    }

    let mut adj_1hop: HashMap<String, HashSet<String>> = HashMap::new();
    let mut adj_2hop: HashMap<String, HashSet<String>> = HashMap::new();
    for f in &all_changed {
        if let Ok(h1) = file_neighbors(&store.conn, f, 1) {
            adj_1hop.insert(f.clone(), h1);
        }
        if let Ok(h2) = file_neighbors(&store.conn, f, 2) {
            adj_2hop.insert(f.clone(), h2);
        }
    }

    let active_vec: Vec<(String, Vec<String>)> = dirty_by_task
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let mut alerts = Vec::new();
    for i in 0..active_vec.len() {
        for j in (i + 1)..active_vec.len() {
            let (ta, files_a) = &active_vec[i];
            let (tb, files_b) = &active_vec[j];
            let set_b: HashSet<&str> = files_b.iter().map(String::as_str).collect();

            for fa in files_a {
                let direct = set_b.contains(fa.as_str());
                let hop1 = !direct
                    && adj_1hop
                        .get(fa)
                        .is_some_and(|n| files_b.iter().any(|fb| n.contains(fb)));
                let hop2 = !direct
                    && !hop1
                    && adj_2hop
                        .get(fa)
                        .is_some_and(|n| files_b.iter().any(|fb| n.contains(fb)));

                if direct || hop1 {
                    alerts.push(CollisionAlertDto {
                        task_a: ta.clone(),
                        task_b: tb.clone(),
                        file: fa.clone(),
                        severity: "red".to_string(),
                    });
                } else if hop2 {
                    alerts.push(CollisionAlertDto {
                        task_a: ta.clone(),
                        task_b: tb.clone(),
                        file: fa.clone(),
                        severity: "amber".to_string(),
                    });
                }
            }
        }
    }
    alerts
}

#[derive(Default)]
struct RadarDirNode {
    dirs: BTreeMap<String, RadarDirNode>,
    files: Vec<(String, RadarNodeDto)>,
    fan_in: usize,
    fan_out: usize,
    node_count: usize,
    touching_tasks: Vec<String>,
    collision: Option<String>,
    file_count: usize,
    indexed_at: Option<i64>,
}

fn merge_collision_str(a: Option<&str>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some("red"), _) | (_, Some("red")) => Some("red".to_string()),
        (Some("amber"), _) | (_, Some("amber")) => Some("amber".to_string()),
        (Some(x), _) => Some(x.to_string()),
        (None, Some(y)) => Some(y.to_string()),
        (None, None) => None,
    }
}

fn finalize_radar_dir(node: &mut RadarDirNode) {
    let mut tasks_set = BTreeSet::new();
    let mut fan_in = 0usize;
    let mut fan_out = 0usize;
    let mut node_count = 0usize;
    let mut file_count = 0usize;
    let mut collision: Option<String> = None;
    let mut indexed_at: Option<i64> = None;

    for child in node.dirs.values_mut() {
        finalize_radar_dir(child);
        fan_in += child.fan_in;
        fan_out += child.fan_out;
        node_count += child.node_count;
        file_count += child.file_count;
        collision = merge_collision_str(collision.as_deref(), child.collision.as_deref());
        if let Some(ts) = child.indexed_at {
            indexed_at = Some(indexed_at.map_or(ts, |cur| cur.max(ts)));
        }
        for t in &child.touching_tasks {
            tasks_set.insert(t.clone());
        }
    }

    node.files.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, file) in &node.files {
        fan_in += file.fan_in;
        fan_out += file.fan_out;
        node_count += file.node_count;
        file_count += 1;
        collision = merge_collision_str(collision.as_deref(), file.collision.as_deref());
        if let Some(ts) = file.indexed_at {
            indexed_at = Some(indexed_at.map_or(ts, |cur| cur.max(ts)));
        }
        for t in &file.touching_tasks {
            tasks_set.insert(t.clone());
        }
    }

    node.fan_in = fan_in;
    node.fan_out = fan_out;
    node.node_count = node_count;
    node.file_count = file_count;
    node.collision = collision;
    node.indexed_at = indexed_at;
    node.touching_tasks = tasks_set.into_iter().collect();
}

fn flatten_radar_dir(
    node: &RadarDirNode,
    parent_path: &str,
    depth: usize,
    locks: &[LockRecord],
    out: &mut Vec<RadarNodeDto>,
) {
    for (dname, dnode) in &node.dirs {
        let dir_path = if parent_path.is_empty() {
            dname.clone()
        } else {
            format!("{parent_path}/{dname}")
        };
        let lock = locks
            .iter()
            .find(|l| locks::module_matches_file(&l.module_path, &dir_path))
            .cloned()
            .map(LockDto::from);

        out.push(RadarNodeDto {
            key: format!("dir:{dir_path}"),
            name: dname.clone(),
            file_path: dir_path.clone(),
            is_dir: true,
            depth,
            language: None,
            fan_in: dnode.fan_in,
            fan_out: dnode.fan_out,
            node_count: dnode.node_count,
            active_touches: dnode.touching_tasks.len(),
            touching_tasks: dnode.touching_tasks.clone(),
            lock,
            collision: dnode.collision.clone(),
            file_count: dnode.file_count,
            indexed_at: dnode.indexed_at,
        });

        flatten_radar_dir(dnode, &dir_path, depth + 1, locks, out);
    }

    for (_, file_node) in &node.files {
        out.push(file_node.clone());
    }
}

/// Build flattened directory-rolled-up Radar tree nodes from CodeGraph coupling
/// rows, active locks, dirty worktree files, and collision alerts.
pub fn build_radar_tree_nodes(
    coupling: &[ModuleCouplingRow],
    locks: &[LockRecord],
    dirty_by_task: &BTreeMap<String, Vec<String>>,
    collision_by_file: &HashMap<String, String>,
) -> Vec<RadarNodeDto> {
    let mut by_path: HashMap<String, RadarNodeDto> = HashMap::new();

    for c in coupling {
        let norm_path = c.file_path.replace('\\', "/");
        let mut touching_tasks = Vec::new();
        for (tid, files) in dirty_by_task {
            if files.iter().any(|f| f == &norm_path) {
                touching_tasks.push(tid.clone());
            }
        }
        let lock = locks
            .iter()
            .find(|l| locks::module_matches_file(&l.module_path, &norm_path))
            .cloned()
            .map(LockDto::from);
        let collision = collision_by_file.get(&norm_path).cloned();
        let parts: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
        let name = parts.last().copied().unwrap_or(norm_path.as_str()).to_string();
        let depth = parts.len().saturating_sub(1);

        by_path.insert(
            norm_path.clone(),
            RadarNodeDto {
                key: norm_path.clone(),
                name,
                file_path: norm_path,
                is_dir: false,
                depth,
                language: if c.language.is_empty() {
                    None
                } else {
                    Some(c.language.clone())
                },
                fan_in: c.fan_in,
                fan_out: c.fan_out,
                node_count: c.node_count,
                active_touches: touching_tasks.len(),
                touching_tasks,
                lock,
                collision,
                file_count: 1,
                indexed_at: Some(c.indexed_at),
            },
        );
    }

    // Ensure dirty worktree files not yet indexed in CodeGraph also appear on Radar.
    for (tid, files) in dirty_by_task {
        for raw_file in files {
            let norm_path = raw_file.replace('\\', "/");
            if let Some(existing) = by_path.get_mut(&norm_path) {
                if !existing.touching_tasks.contains(tid) {
                    existing.touching_tasks.push(tid.clone());
                    existing.active_touches = existing.touching_tasks.len();
                }
                continue;
            }
            let lock = locks
                .iter()
                .find(|l| locks::module_matches_file(&l.module_path, &norm_path))
                .cloned()
                .map(LockDto::from);
            let collision = collision_by_file.get(&norm_path).cloned();
            let parts: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
            if parts.is_empty() {
                continue;
            }
            let name = parts.last().copied().unwrap_or(norm_path.as_str()).to_string();
            let depth = parts.len().saturating_sub(1);
            by_path.insert(
                norm_path.clone(),
                RadarNodeDto {
                    key: norm_path.clone(),
                    name,
                    file_path: norm_path,
                    is_dir: false,
                    depth,
                    language: None,
                    fan_in: 0,
                    fan_out: 0,
                    node_count: 0,
                    active_touches: 1,
                    touching_tasks: vec![tid.clone()],
                    lock,
                    collision,
                    file_count: 1,
                    indexed_at: None,
                },
            );
        }
    }

    let mut root = RadarDirNode::default();
    for file_node in by_path.into_values() {
        let parts: Vec<&str> = file_node
            .file_path
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut cur = &mut root;
        for &dir in &parts[..parts.len() - 1] {
            cur = cur.dirs.entry(dir.to_string()).or_default();
        }
        let fname = parts[parts.len() - 1].to_string();
        cur.files.push((fname, file_node));
    }

    finalize_radar_dir(&mut root);
    let mut out = Vec::new();
    flatten_radar_dir(&root, "", 0, locks, &mut out);
    out
}

/// Build a lightweight change signature for `snapshot` (excluding `generated_at`)
/// so the background watcher only emits `gary://snapshot` when state actually changes.
pub fn snapshot_signature(snapshot: &DesktopSnapshot) -> String {
    let mut normalized = snapshot.clone();
    normalized.generated_at = 0;
    serde_json::to_string(&normalized).unwrap_or_default()
}

/// Compute a fast file + worktree mtime/state fingerprint before building a full snapshot.
pub fn fast_repo_fingerprint(repo_path: &Path) -> anyhow::Result<String> {
    let paths = ProjectPaths::resolve(repo_path)?;
    let mut sig = String::new();

    for p in [&paths.db_path, &paths.db_path.with_extension("db-wal")] {
        if let Ok(meta) = std::fs::metadata(p) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            sig.push_str(&format!("{}:{}:{};", p.display(), meta.len(), mtime));
        }
    }

    if let Ok(data_dir) = gary_data_dir() {
        let reg_path = registry::registry_path(&data_dir);
        if let Ok(meta) = std::fs::metadata(&reg_path) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            sig.push_str(&format!("reg:{}:{};", meta.len(), mtime));
        }
    }

    for bp in [
        paths.root.join("docs").join("BLUEPRINT.md"),
        paths.root.join("BLUEPRINT.md"),
    ] {
        if let Ok(meta) = std::fs::metadata(&bp) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            sig.push_str(&format!("bp:{}:{}:{};", bp.display(), meta.len(), mtime));
        }
    }

    // Include dirty file lists / newest mtimes of active `in_progress` worktrees so
    // code edits inside a worker's worktree also trigger watcher updates.
    if let Ok(store) = open_lightweight_store(repo_path)
        && let Ok(tasks) = brief::list_tasks(&store.conn)
    {
        for t in tasks {
            if t.status == "in_progress" {
                let wt = t
                    .worktree_path
                    .as_deref()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| store.paths.worktrees_dir.join(&t.task_id));
                let branch = t.branch_name.as_deref().unwrap_or("HEAD");
                let recorded = store.get_meta(&worktree::base_branch_key(&t.task_id))?;
                let root = &store.paths.root;
                let changed = worktree::changed_files(&wt, root, branch, recorded.as_deref())
                    .unwrap_or_default();
                let activity = liveness::recent_worktree_activity_ms(&wt).unwrap_or(0);
                sig.push_str(&format!(
                    "wt:{}:{}:{:?};",
                    t.task_id,
                    activity,
                    changed
                ));
            }
        }
    }

    Ok(sig)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{init_temp_git_repo, with_isolated_data_dir};
    use gary::core::mastermind::MastermindDocPatch;
    use gary::core::sessions::Role;
    use gary::core::tasks::{self, LockInput, TaskInput};
    use gary::graph::indexer;

    #[test]
    fn empty_snapshot_fallback_serializes_cleanly() {
        with_isolated_data_dir(|_| {
            let state = DesktopState::with_repo(None);
            assert!(state.active_repo().is_none());

            let snap = build_empty_snapshot();
            assert_eq!(snap.repo_root, "");
            assert_eq!(snap.project_name, "");
            assert_eq!(snap.store_mode, "global");
            assert_eq!(snap.blueprint_path, None);
            assert_eq!(snap.blueprint_content, None);
            assert!(snap.tasks.is_empty());
            assert_eq!(snap.pet.name, "Gary");

            let json = serde_json::to_string(&snap).expect("serialize empty snapshot");
            let back: DesktopSnapshot = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, snap);
        });
    }

    #[test]
    fn build_snapshot_for_repo_computes_waves_liveness_radar_collisions_and_pet() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            let mut store = Store::init(repo.path(), StoreMode::Local).expect("init store");
            indexer::index_repo(&mut store, true).expect("index repo");

            let pid = std::process::id();
            let start = liveness::current_proc_start_time(pid);

            sessions::create_session(&mut store, "mm-1", "test-client", "1.0", pid, 1, start)
                .expect("create mm");
            sessions::register(&mut store, "mm-1", Role::Mastermind, "claude-opus", false)
                .expect("register mm");

            sessions::create_session(&mut store, "w-1", "test-client", "1.0", pid, 1, start)
                .expect("create w1");
            sessions::register(&mut store, "w-1", Role::Worker, "claude-sonnet", false)
                .expect("register w1");

            sessions::create_session(&mut store, "w-2", "test-client", "1.0", pid, 1, start)
                .expect("create w2");
            sessions::register(&mut store, "w-2", Role::Worker, "gpt-5", false)
                .expect("register w2");

            let doc_patch = MastermindDocPatch {
                project_goal: Some("Desktop cockpit verification".to_string()),
                ..Default::default()
            };
            tasks::plan_tasks_with_doc(
                &mut store,
                "mm-1",
                vec![
                    TaskInput {
                        task_id: Some("T001".to_string()),
                        title: "Edit lib".to_string(),
                        spec: "Update entry".to_string(),
                        acceptance_criteria: "compiles".to_string(),
                        depends_on: vec![],
                        modules: vec!["src/lib.rs".to_string()],
                        priority: Some(200),
                    ..Default::default()
                    },
                    TaskInput {
                        task_id: Some("T002".to_string()),
                        title: "Edit b".to_string(),
                        spec: "Update helper".to_string(),
                        acceptance_criteria: "compiles".to_string(),
                        depends_on: vec![],
                        modules: vec!["src/b.rs".to_string()],
                        priority: Some(150),
                    ..Default::default()
                    },
                    TaskInput {
                        task_id: Some("T003".to_string()),
                        title: "Follow-up".to_string(),
                        spec: "Depends on T001".to_string(),
                        acceptance_criteria: "passes".to_string(),
                        depends_on: vec!["T001".to_string()],
                        modules: vec![],
                        priority: Some(100),
                    ..Default::default()
                    },
                ],
                vec![LockInput {
                    module_path: "src/b.rs".to_string(),
                    reason: "protected helper".to_string(),
                    task_id: Some("T002".to_string()),
                    expires_in_minutes: None,
                }],
                Some(&doc_patch),
            )
            .expect("plan tasks");

            // Claim T001 and T002 and dirty adjacent files in their worktrees to trigger 1-hop collision.
            let c1 = tasks::claim_task(&mut store, "w-1", Some("T001")).expect("claim T001");
            std::fs::write(
                Path::new(&c1.worktree_path).join("src/lib.rs"),
                "mod b;\npub fn entry() { b::helper(); /* t1 */ }\n",
            )
            .expect("dirty T001");

            let c2 = tasks::claim_task(&mut store, "w-2", Some("T002")).expect("claim T002");
            std::fs::write(
                Path::new(&c2.worktree_path).join("src/b.rs"),
                "pub fn helper() { /* t2 */ }\n",
            )
            .expect("dirty T002");

            let snap = build_snapshot_for_repo(repo.path()).expect("build snapshot");
            assert_eq!(snap.store_mode, "local");
            assert_eq!(snap.tasks.len(), 3);
            assert_eq!(snap.counts.get("in_progress").copied(), Some(2));
            assert_eq!(snap.counts.get("ready").copied(), Some(1));

            let t1 = snap.tasks.iter().find(|t| t.task_id == "T001").unwrap();
            let t3 = snap.tasks.iter().find(|t| t.task_id == "T003").unwrap();
            assert_eq!(t1.wave, 1);
            assert_eq!(t3.wave, 2);
            assert_eq!(snap.waves.len(), 2);
            assert_eq!(snap.waves[0].mode, "parallel");
            assert_eq!(snap.waves[1].blocked_by_waves, vec![1]);

            assert!(snap.sessions.iter().any(|s| s.session_id == "mm-1" && s.is_alive));
            assert!(!snap.locks.is_empty());
            assert_eq!(snap.mastermind_doc.project_goal, "Desktop cockpit verification");
            assert!(!snap.mastermind_log.is_empty());

            // 1-hop collision between src/lib.rs (T001) and src/b.rs (T002)
            assert!(
                !snap.collisions.is_empty(),
                "expected 1-hop collision alert between T001 and T002"
            );
            assert!(snap.collisions.iter().any(|c| c.severity == "red"));

            // Radar directory rollup + file entries
            let dir_src = snap
                .radar_nodes
                .iter()
                .find(|n| n.key == "dir:src")
                .expect("dir:src rollup node");
            assert!(dir_src.is_dir);
            assert_eq!(dir_src.file_count, 2);
            assert_eq!(dir_src.active_touches, 2);
            assert_eq!(dir_src.collision.as_deref(), Some("red"));

            // JSON roundtrip & exact key shape check
            let val = serde_json::to_value(&snap).expect("to_value");
            for key in [
                "generated_at",
                "project_name",
                "repo_root",
                "repo_hash",
                "store_mode",
                "blueprint_path",
                "blueprint_content",
                "tasks",
                "sessions",
                "locks",
                "waves",
                "radar_nodes",
                "collisions",
                "counts",
                "pet",
                "workflow_config",
                "mastermind_doc",
                "mastermind_log",
                "pending_takeover",
                "projects",
            ] {
                assert!(val.get(key).is_some(), "missing JSON key {key}");
            }
            let roundtrip: DesktopSnapshot =
                serde_json::from_value(val).expect("deserialize snapshot");
            assert_eq!(roundtrip, snap);

            // Submit & approve T001 so pet syncs on done count.
            tasks::submit(&mut store, "w-1", "T001", Some("done")).expect("submit T001");
            tasks::approve(&mut store, None, "T001", Some("ok")).expect("approve T001");
            let snap_after = build_snapshot_for_repo(repo.path()).expect("snapshot after done");
            assert_eq!(snap_after.pet.tasks_celebrated, 1);
            assert_eq!(snap_after.pet.xp, 25);
        });
    }

    #[test]
    fn build_radar_tree_nodes_rolls_up_dirs_and_unindexed_dirty_files() {
        let coupling = vec![ModuleCouplingRow {
            file_path: "src/core/mod.rs".to_string(),
            language: "rust".to_string(),
            fan_in: 3,
            fan_out: 2,
            node_count: 5,
            indexed_at: 1000,
        }];
        let locks = vec![LockRecord {
            lock_id: 1,
            module_path: "src/core".to_string(),
            owner_session_id: None,
            task_id: None,
            locked_by: "human".to_string(),
            reason: "freeze".to_string(),
            expires_at: None,
            created_at: 1000,
        }];
        let mut dirty = BTreeMap::new();
        dirty.insert(
            "T001".to_string(),
            vec![
                "src/core/mod.rs".to_string(),
                "src/core/new_file.rs".to_string(),
            ],
        );
        let mut cols = HashMap::new();
        cols.insert("src/core/new_file.rs".to_string(), "amber".to_string());

        let nodes = build_radar_tree_nodes(&coupling, &locks, &dirty, &cols);
        assert_eq!(nodes.len(), 4);
        assert_eq!(nodes[0].key, "dir:src");
        assert_eq!(nodes[0].file_count, 2);
        assert_eq!(nodes[0].fan_in, 3);
        assert_eq!(nodes[0].fan_out, 2);
        assert_eq!(nodes[0].collision.as_deref(), Some("amber"));
        assert!(nodes[0].lock.is_none());

        assert_eq!(nodes[1].key, "dir:src/core");
        assert!(nodes[1].lock.is_some());
        assert_eq!(nodes[1].touching_tasks, vec!["T001".to_string()]);

        let unindexed = nodes.iter().find(|n| n.key == "src/core/new_file.rs").unwrap();
        assert!(!unindexed.is_dir);
        assert_eq!(unindexed.depth, 2);
        assert_eq!(unindexed.active_touches, 1);
        assert!(unindexed.lock.is_some());
    }

    #[test]
    fn detect_blueprint_prefers_docs_falls_back_to_root_and_truncates_utf8() {
        with_isolated_data_dir(|_| {
            let repo = init_temp_git_repo();
            Store::init(repo.path(), StoreMode::Local).expect("init store");

            let snap_none = build_snapshot_for_repo(repo.path()).expect("snap without blueprint");
            assert_eq!(snap_none.blueprint_path, None);
            assert_eq!(snap_none.blueprint_content, None);

            // Fallback to root BLUEPRINT.md when docs/BLUEPRINT.md is absent.
            std::fs::write(repo.path().join("BLUEPRINT.md"), "# Root Blueprint\n").unwrap();
            let snap_root = build_snapshot_for_repo(repo.path()).expect("snap root blueprint");
            assert_eq!(snap_root.blueprint_path.as_deref(), Some("BLUEPRINT.md"));
            assert_eq!(
                snap_root.blueprint_content.as_deref(),
                Some("# Root Blueprint\n")
            );

            // Prefer docs/BLUEPRINT.md over root BLUEPRINT.md and truncate cleanly at <= 32 KiB.
            std::fs::create_dir_all(repo.path().join("docs")).unwrap();
            let oversized = "🦀".repeat(9000); // 4 bytes * 9000 = 36,000 bytes > 32 KiB
            std::fs::write(repo.path().join("docs/BLUEPRINT.md"), &oversized).unwrap();

            let snap_docs = build_snapshot_for_repo(repo.path()).expect("snap docs blueprint");
            assert_eq!(
                snap_docs.blueprint_path.as_deref(),
                Some("docs/BLUEPRINT.md")
            );
            let content = snap_docs.blueprint_content.expect("blueprint content");
            assert!(content.len() <= MAX_BLUEPRINT_BYTES);
            assert!(content.chars().all(|c| c == '🦀'));
            assert_eq!(content.len(), MAX_BLUEPRINT_BYTES); // 32768 is divisible by 4
        });
    }
}


