use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::Line;

use crate::core::brief::{
    self, AttemptRecord, ExecutionWave, StarterPrompt, TaskRecord, TaskStage,
    build_starter_prompt, compute_execution_waves, task_wave_map,
};
use crate::core::config::{self, WorkflowConfig};
use crate::core::liveness;
use crate::core::locks::{self, LockRecord};
use crate::core::mastermind::{self, MastermindDoc, MastermindLogEntry};
use crate::core::pet::{self, PetState};
use crate::core::plan::{self, PlanRecord};
use crate::core::sessions::{self, SessionRecord, TakeoverRequest};
use crate::core::tasks;
use crate::graph;
use crate::graph::query::{
    GraphSlice, ModuleCouplingRow, file_neighbors, module_coupling_table, query_graph,
};
use crate::security::overview::{self, SecurityOverview};
use crate::security::{Finding, gate, store as findings};
use crate::store::Store;
use crate::store::paths::{ProjectPaths, gary_data_dir};
use crate::store::registry::{self, RegistryEntry};
use crate::tui::diff;
use crate::tui::theme::TuiConfig;
use crate::util::clipboard;
use crate::util::git;
use crate::worktree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Pulse,
    Board,
    Radar,
    Gate,
    Plan,
    Security,
}

impl Tab {
    pub const ALL: &'static [Tab] = 
        &[Tab::Pulse, Tab::Board, Tab::Radar, Tab::Gate, Tab::Plan, Tab::Security];

    pub fn title(&self) -> &'static str {
        match self {
            Tab::Pulse => "1 Home",
            Tab::Board => "2 Tasks",
            Tab::Radar => "3 Files",
            Tab::Gate => "4 Review",
            Tab::Plan => "5 Plan",
            Tab::Security => "6 Security",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Tab::Pulse => Tab::Board,
            Tab::Board => Tab::Radar,
            Tab::Radar => Tab::Gate,
            Tab::Gate => Tab::Plan,
            Tab::Plan => Tab::Security,
            Tab::Security => Tab::Pulse,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Tab::Pulse => Tab::Security,
            Tab::Board => Tab::Pulse,
            Tab::Radar => Tab::Board,
            Tab::Gate => Tab::Radar,
            Tab::Plan => Tab::Gate,
            Tab::Security => Tab::Plan,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollisionSeverity {
    Red,
    Amber,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionAlert {
    pub task_a: String,
    pub task_b: String,
    pub file: String,
    pub severity: CollisionSeverity,
}

#[derive(Debug, Clone)]
pub struct RadarRow {
    pub coupling: ModuleCouplingRow,
    pub active_touches: usize,
    pub locked: Option<LockRecord>,
    pub collision: Option<CollisionSeverity>,
    pub touching_tasks: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RadarTreeEntry {
    pub key: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub collapsed: bool,
    pub is_last: bool,
    pub guides: Vec<bool>,
    pub has_lock: bool,
    pub collision: Option<CollisionSeverity>,
    pub touching_tasks: Vec<String>,
    pub file_row: Option<RadarRow>,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub enum Modal {
    None,
    Palette {
        query: String,
        selected: usize,
    },
    ProjectSwitcher {
        projects: Vec<(String, RegistryEntry)>,
        selected: usize,
    },
    ConfirmRethink {
        task_id: String,
    },
    ConfirmMerge {
        task_id: String,
        branch: String,
    },
    ConfirmTakeover {
        request: TakeoverRequest,
    },
    ConfirmUnlock {
        path: String,
        locks: Vec<LockRecord>,
    },
    RejectNotes {
        task_id: String,
        input: String,
    },
    /// Merge although these serious security problems are open, with a reason.
    MergeAnyway {
        task_id: String,
        finding_ids: Vec<String>,
        input: String,
    },
    IgnoreFinding {
        finding_id: String,
        title: String,
        input: String,
    },
    Messages {
        scroll: u16,
    },
    Help {
        scroll: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    pub timestamp: String,
    pub created: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    TabPulse,
    TabBoard,
    TabRadar,
    TabGate,
    TabPlan,
    TabSecurity,
    CheckSecurity,
    ToggleInspector,
    TogglePause,
    ToggleMouse,
    StartFilter,
    ProjectSwitcher,
    CopyBrief,
    CopyStarterPrompt,
    CopyMastermindTakeover,
    ReviewTakeover,
    RethinkTask,
    ToggleHumanLock,
    ReindexGraph,
    MergeReview,
    RejectReview,
    ShowMessages,
    ToggleReducedMotion,
    ToggleAscii,
    CycleColorMode,
    ShowHelp,
    Quit,
}

pub struct PaletteItem {
    pub label: &'static str,
    pub shortcut: &'static str,
    pub action: PaletteAction,
}

pub const PALETTE_ITEMS: &[PaletteItem] = &[
    PaletteItem { label: "Go to Home (agents and what needs you)", shortcut: "1", action: PaletteAction::TabPulse },
    PaletteItem { label: "Go to Tasks (board)", shortcut: "2", action: PaletteAction::TabBoard },
    PaletteItem { label: "Go to Files (locks, conflicts, dependencies)", shortcut: "3", action: PaletteAction::TabRadar },
    PaletteItem { label: "Go to Review (check and merge)", shortcut: "4", action: PaletteAction::TabGate },
    PaletteItem { label: "Go to Plan (order of work and progress)", shortcut: "5", action: PaletteAction::TabPlan },
    PaletteItem { label: "Go to Security (problems and what was checked)", shortcut: "6", action: PaletteAction::TabSecurity },
    PaletteItem { label: "Check the project for security problems", shortcut: "c", action: PaletteAction::CheckSecurity },
    PaletteItem { label: "Toggle inspector drawer", shortcut: "i", action: PaletteAction::ToggleInspector },
    PaletteItem { label: "Pause / resume live polling", shortcut: "z", action: PaletteAction::TogglePause },
    PaletteItem { label: "Open session message log", shortcut: "L", action: PaletteAction::ShowMessages },
    PaletteItem { label: "Toggle mouse capture", shortcut: "m", action: PaletteAction::ToggleMouse },
    PaletteItem { label: "Toggle reduced motion (static mode)", shortcut: "-", action: PaletteAction::ToggleReducedMotion },
    PaletteItem { label: "Toggle ASCII borders & glyphs", shortcut: "-", action: PaletteAction::ToggleAscii },
    PaletteItem { label: "Cycle color tier (truecolor/ansi16/mono)", shortcut: "-", action: PaletteAction::CycleColorMode },
    PaletteItem { label: "Filter current list", shortcut: "/", action: PaletteAction::StartFilter },
    PaletteItem { label: "Switch repository (Project Switcher)", shortcut: "p", action: PaletteAction::ProjectSwitcher },
    PaletteItem { label: "Copy handoff brief (OSC 52)", shortcut: "y", action: PaletteAction::CopyBrief },
    PaletteItem { label: "Copy Starter Prompt for worker LLM", shortcut: "s", action: PaletteAction::CopyStarterPrompt },
    PaletteItem { label: "Copy Mastermind Takeover Prompt (OSC 52)", shortcut: "T", action: PaletteAction::CopyMastermindTakeover },
    PaletteItem { label: "Review pending Mastermind overtake request", shortcut: "O", action: PaletteAction::ReviewTakeover },
    PaletteItem { label: "Start the selected task over", shortcut: "r", action: PaletteAction::RethinkTask },
    PaletteItem { label: "Toggle human lock on module", shortcut: "l", action: PaletteAction::ToggleHumanLock },
    PaletteItem { label: "Refresh & re-index CodeGraph", shortcut: "R", action: PaletteAction::ReindexGraph },
    PaletteItem { label: "Merge the selected task", shortcut: "M", action: PaletteAction::MergeReview },
    PaletteItem { label: "Send the selected task back with notes", shortcut: "X", action: PaletteAction::RejectReview },
    PaletteItem { label: "Show keyboard shortcuts help", shortcut: "?", action: PaletteAction::ShowHelp },
    PaletteItem { label: "Quit G.A.R.Y. TUI", shortcut: "q", action: PaletteAction::Quit },
];

#[derive(Debug, Clone)]
pub struct CachedDiff {
    pub sha: String,
    pub lines: Vec<Line<'static>>,
}

#[derive(Debug, Default)]
pub struct TuiSnapshot {
    pub sessions: Vec<SessionRecord>,
    pub tasks: Vec<TaskRecord>,
    pub attempts_by_task: HashMap<String, Vec<AttemptRecord>>,
    pub locks: Vec<LockRecord>,
    pub review_notes: HashMap<String, String>,
    pub coupling: Vec<ModuleCouplingRow>,
    pub dirty_by_task: BTreeMap<String, Vec<String>>,
    pub collisions: Vec<CollisionAlert>,
    pub collision_by_file: HashMap<String, CollisionSeverity>,
    pub radar_rows: Vec<RadarRow>,
    pub pet: PetState,
    pub workflow_config: WorkflowConfig,
    pub waves: Vec<ExecutionWave>,
    pub task_wave: HashMap<String, usize>,
    pub task_stage: HashMap<String, TaskStage>,
    pub starter_prompts: HashMap<String, StarterPrompt>,
    pub selected_module_graph: Option<GraphSlice>,
    pub mastermind_doc: MastermindDoc,
    pub mastermind_log: Vec<MastermindLogEntry>,
    pub pending_takeover: Option<TakeoverRequest>,
    pub plans: Vec<PlanRecord>,
    pub active_plan_id: Option<String>,
    pub security: Option<SecurityOverview>,
    /// Open security problems of tasks that are not merged yet.
    pub task_security: HashMap<String, Vec<Finding>>,
}

pub struct AppState {
    pub store: Store,
    pub snapshot: TuiSnapshot,
    pub config: TuiConfig,
    pub tab: Tab,
    pub show_inspector: bool,
    pub inspector_focused: bool,
    pub inspector_scroll: u16,
    pub mouse_enabled: bool,
    pub paused: bool,
    pub pending_updates: usize,
    pub filter_active: bool,
    pub filter_text: String,
    pub selected_pulse: usize,
    pub selected_board: usize,
    pub selected_radar: usize,
    pub selected_gate: usize,
    pub selected_plan: usize,
    pub selected_security: usize,
    pub selected_plan_filter: Option<String>,
    pub collapsed_radar_dirs: HashSet<String>,
    tracked_pulse_id: Option<String>,
    tracked_board_id: Option<String>,
    tracked_radar_path: Option<String>,
    tracked_gate_id: Option<String>,
    tracked_plan_id: Option<String>,
    tracked_finding_id: Option<String>,
    pub modal: Modal,
    /// How far the help window can scroll at its current size, set when it is drawn.
    pub help_max_scroll: Cell<u16>,
    pub snoozed_takeover_id: Option<i64>,
    pub active_notice: Option<Notice>,
    pub message_log: Vec<Notice>,
    pub diff_cache: HashMap<String, CachedDiff>,
    pub tick_count: u64,
    pub should_quit: bool,
    last_snapshot: Instant,
    last_liveness: Instant,
    last_collision: Instant,
    last_graph_refresh: Instant,
}

impl AppState {
    pub fn new(store: Store) -> anyhow::Result<Self> {
        Self::new_with_config(store, TuiConfig::from_env())
    }

    pub fn new_with_config(mut store: Store, config: TuiConfig) -> anyhow::Result<Self> {
        let now = Instant::now();
        let snapshot = load_snapshot(&mut store, &BTreeMap::new(), &[], &HashMap::new())?;
        let mut app = Self {
            store,
            snapshot,
            config,
            tab: Tab::Pulse,
            show_inspector: true,
            inspector_focused: false,
            inspector_scroll: 0,
            mouse_enabled: false,
            paused: false,
            pending_updates: 0,
            filter_active: false,
            filter_text: String::new(),
            selected_pulse: 0,
            selected_board: 0,
            selected_radar: 0,
            selected_gate: 0,
            selected_plan: 0,
            selected_security: 0,
            selected_plan_filter: None,
            collapsed_radar_dirs: HashSet::new(),
            tracked_pulse_id: None,
            tracked_board_id: None,
            tracked_radar_path: None,
            tracked_gate_id: None,
            tracked_plan_id: None,
            tracked_finding_id: None,
            modal: Modal::None,
            help_max_scroll: Cell::new(0),
            snoozed_takeover_id: None,
            active_notice: None,
            message_log: Vec::new(),
            diff_cache: HashMap::new(),
            tick_count: 0,
            should_quit: false,
            last_snapshot: now,
            last_liveness: now,
            last_collision: now,
            last_graph_refresh: now,
        };
        app.recompute_collisions()?;
        app.refresh_snapshot()?;
        app.sync_tracked_selections();
        Ok(app)
    }

    fn push_notice(&mut self, kind: NoticeKind, msg: impl Into<String>) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let h = (secs / 3600) % 24;
        let m = (secs / 60) % 60;
        let s = secs % 60;
        let notice = Notice {
            kind,
            text: msg.into(),
            timestamp: format!("{h:02}:{m:02}:{s:02}Z"),
            created: Instant::now(),
        };
        self.message_log.push(notice.clone());
        if self.message_log.len() > 200 {
            let drain = self.message_log.len() - 200;
            self.message_log.drain(0..drain);
        }
        self.active_notice = Some(notice);
    }

    pub fn notify_info(&mut self, msg: impl Into<String>) {
        self.push_notice(NoticeKind::Info, msg);
    }

    pub fn notify_success(&mut self, msg: impl Into<String>) {
        self.push_notice(NoticeKind::Success, msg);
    }

    pub fn notify_warn(&mut self, msg: impl Into<String>) {
        self.push_notice(NoticeKind::Warning, msg);
    }

    pub fn notify_error(&mut self, msg: impl Into<String>) {
        self.push_notice(NoticeKind::Error, msg);
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.notify_info(msg);
    }

    pub fn active_notice_display(&self) -> Option<&Notice> {
        self.active_notice.as_ref().and_then(|n| match n.kind {
            NoticeKind::Warning | NoticeKind::Error => Some(n),
            NoticeKind::Info | NoticeKind::Success => {
                if n.created.elapsed().as_secs() < 4 {
                    Some(n)
                } else {
                    None
                }
            }
        })
    }

    pub fn active_toast(&self) -> Option<&str> {
        self.active_notice_display().map(|n| n.text.as_str())
    }

    pub fn dismiss_sticky_notice(&mut self) -> bool {
        if let Some(n) = &self.active_notice
            && matches!(n.kind, NoticeKind::Warning | NoticeKind::Error)
        {
            self.active_notice = None;
            return true;
        }
        false
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            self.notify_info("Live updates PAUSED (press z to resume)");
        } else {
            self.pending_updates = 0;
            let _ = self.recompute_collisions();
            let _ = self.refresh_snapshot();
            self.notify_success("Live updates resumed");
        }
    }

    /// Periodic timer tick (called roughly every 100ms).
    pub fn on_tick(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
        let now = Instant::now();

        if self.paused {
            if now.duration_since(self.last_snapshot).as_secs() >= 1 {
                self.pending_updates = self.pending_updates.saturating_add(1);
                self.last_snapshot = now;
            }
            return;
        }

        if now.duration_since(self.last_liveness).as_secs() >= 2 {
            let _ = liveness::sweep(&mut self.store);
            let _ = liveness::infer_status(&mut self.store);
            self.last_liveness = now;
        }

        if now.duration_since(self.last_graph_refresh).as_secs() >= 60 {
            let _ = graph::ensure_fresh(&mut self.store, 60_000);
            self.last_graph_refresh = now;
        }

        if now.duration_since(self.last_collision).as_secs() >= 5 {
            let _ = self.recompute_collisions();
            self.last_collision = now;
        }

        if now.duration_since(self.last_snapshot).as_secs() >= 1 {
            let _ = self.refresh_snapshot();
            self.last_snapshot = now;
        }
    }

    pub fn refresh_snapshot(&mut self) -> anyhow::Result<()> {
        let prev_dirty = std::mem::take(&mut self.snapshot.dirty_by_task);
        let prev_cols = std::mem::take(&mut self.snapshot.collisions);
        let prev_col_map = std::mem::take(&mut self.snapshot.collision_by_file);
        self.snapshot = load_snapshot(&mut self.store, &prev_dirty, &prev_cols, &prev_col_map)?;
        self.clamp_selections();
        if self.tab == Tab::Gate {
            self.ensure_selected_gate_diff();
        }
        if self.tab == Tab::Radar {
            self.ensure_selected_radar_graph();
        }
        self.sync_takeover_modal();
        Ok(())
    }

    pub fn sync_takeover_modal(&mut self) {
        if let Some(req) = self.snapshot.pending_takeover.clone() {
            if matches!(self.modal, Modal::ConfirmTakeover { .. })
                || (matches!(self.modal, Modal::None)
                    && self.snoozed_takeover_id != Some(req.request_id))
            {
                self.modal = Modal::ConfirmTakeover { request: req };
            }
        } else {
            self.snoozed_takeover_id = None;
            if matches!(self.modal, Modal::ConfirmTakeover { .. }) {
                self.modal = Modal::None;
            }
        }
    }

    pub fn ensure_selected_radar_graph(&mut self) {
        let target = self
            .radar_selected_entry()
            .and_then(|e| e.file_row.map(|r| r.coupling.file_path));
        let Some(path) = target else {
            self.snapshot.selected_module_graph = None;
            return;
        };
        if self
            .snapshot
            .selected_module_graph
            .as_ref()
            .is_some_and(|g| g.target == path)
        {
            return;
        }
        self.snapshot.selected_module_graph = query_graph(&self.store.conn, &path, 1).ok();
    }

    pub fn recompute_collisions(&mut self) -> anyhow::Result<()> {
        let mut dirty_by_task = BTreeMap::new();
        for t in &self.snapshot.tasks {
            if t.status == "in_progress" {
                let wt = t
                    .worktree_path
                    .as_deref()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.store.paths.worktrees_dir.join(&t.task_id));
                let branch = t.branch_name.as_deref().unwrap_or("HEAD");
                let recorded = self.store.get_meta(&worktree::base_branch_key(&t.task_id))?;
                let root = &self.store.paths.root;
                let changed = worktree::changed_files(&wt, root, branch, recorded.as_deref())
                    .unwrap_or_default();
                dirty_by_task.insert(t.task_id.clone(), changed);
            }
        }

        let mut all_changed: HashSet<String> = HashSet::new();
        for files in dirty_by_task.values() {
            all_changed.extend(files.iter().cloned());
        }

        let mut adj_1hop: HashMap<String, HashSet<String>> = HashMap::new();
        let mut adj_2hop: HashMap<String, HashSet<String>> = HashMap::new();
        for f in &all_changed {
            if let Ok(h1) = file_neighbors(&self.store.conn, f, 1) {
                adj_1hop.insert(f.clone(), h1);
            }
            if let Ok(h2) = file_neighbors(&self.store.conn, f, 2) {
                adj_2hop.insert(f.clone(), h2);
            }
        }

        let active_vec: Vec<(String, Vec<String>)> = dirty_by_task
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let collisions = compute_collisions(&active_vec, &adj_1hop, &adj_2hop);
        let mut collision_by_file = HashMap::new();
        for c in &collisions {
            collision_by_file
                .entry(c.file.clone())
                .and_modify(|cur: &mut CollisionSeverity| {
                    if c.severity == CollisionSeverity::Red {
                        *cur = CollisionSeverity::Red;
                    }
                })
                .or_insert(c.severity);
        }

        self.snapshot.dirty_by_task = dirty_by_task;
        self.snapshot.collisions = collisions;
        self.snapshot.collision_by_file = collision_by_file;
        self.snapshot.radar_rows = build_radar_rows(
            &self.snapshot.coupling,
            &self.snapshot.locks,
            &self.snapshot.dirty_by_task,
            &self.snapshot.collision_by_file,
        );
        Ok(())
    }

    pub fn filtered_sessions(&self) -> Vec<&SessionRecord> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        self.snapshot
            .sessions
            .iter()
            .filter(|s| {
                if q.is_empty() {
                    return true;
                }
                s.client_name.to_ascii_lowercase().contains(&q)
                    || s.model.as_deref().unwrap_or("").to_ascii_lowercase().contains(&q)
                    || s.role.as_str().contains(&q)
                    || s.current_task_id
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&q)
            })
            .collect()
    }

    /// What `task` needs next, worked out when the snapshot was loaded.
    pub fn task_stage(&self, task: &TaskRecord) -> TaskStage {
        self.snapshot
            .task_stage
            .get(&task.task_id)
            .copied()
            .unwrap_or(TaskStage::Waiting)
    }

    /// Whether the last task this agent handed in still waits for someone to merge it.
    pub fn awaits_review(&self, session: &SessionRecord) -> bool {
        session.last_completed_task_id.as_deref().is_some_and(|id| {
            self.snapshot.tasks.iter().any(|t| t.task_id == id && t.status == "review")
        })
    }

    /// Whether `task` can run next to every other task in its wave.
    pub fn runs_side_by_side(&self, task: &TaskRecord) -> bool {
        let wave = self.snapshot.task_wave.get(&task.task_id).copied().unwrap_or(1);
        self.snapshot
            .waves
            .iter()
            .find(|w| w.wave_number == wave)
            .is_some_and(|w| {
                w.mode == "parallel"
                    && !w
                        .overlaps
                        .iter()
                        .any(|o| o.task_a == task.task_id || o.task_b == task.task_id)
            })
    }

    /// Board items ordered by what needs a person first: Review, Stuck, Working, Ready, Waiting, Done.
    pub fn ordered_board_tasks(&self) -> Vec<&TaskRecord> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        let mut items: Vec<&TaskRecord> = self
            .snapshot
            .tasks
            .iter()
            .filter(|t| {
                if q.is_empty() {
                    return true;
                }
                t.task_id.to_ascii_lowercase().contains(&q)
                    || t.title.to_ascii_lowercase().contains(&q)
                    || t.status.to_ascii_lowercase().contains(&q)
                    || self.task_stage(t).label().to_ascii_lowercase().contains(&q)
            })
            .collect();
        items.sort_by_key(|t| (self.task_stage(t), std::cmp::Reverse(t.priority), t.created_at));
        items
    }

    pub fn filtered_radar_rows(&self) -> Vec<&RadarRow> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        self.snapshot
            .radar_rows
            .iter()
            .filter(|r| {
                if q.is_empty() {
                    return true;
                }
                r.coupling.file_path.to_ascii_lowercase().contains(&q)
                    || r.coupling.language.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn radar_tree_entries(&self) -> Vec<RadarTreeEntry> {
        let rows = self.filtered_radar_rows();
        let force_expand = !self.filter_text.trim().is_empty();
        build_radar_tree(&rows, &self.collapsed_radar_dirs, force_expand)
    }

    pub fn radar_selected_entry(&self) -> Option<RadarTreeEntry> {
        let entries = self.radar_tree_entries();
        entries.get(self.selected_radar).cloned()
    }

    /// Toggle collapse/expand if the selected Radar row is a directory.
    /// Returns `true` when a directory was toggled.
    pub fn radar_toggle_selected_dir(&mut self) -> bool {
        let Some(entry) = self.radar_selected_entry() else {
            return false;
        };
        if !entry.is_dir {
            return false;
        }
        if !self.collapsed_radar_dirs.remove(&entry.key) {
            self.collapsed_radar_dirs.insert(entry.key);
        }
        self.clamp_selections();
        self.ensure_selected_radar_graph();
        true
    }

    /// Collapse an expanded folder, or jump selection up to the enclosing parent directory.
    pub fn radar_collapse_or_parent(&mut self) {
        let entries = self.radar_tree_entries();
        let Some(cur) = entries.get(self.selected_radar) else {
            return;
        };
        if cur.is_dir && !cur.collapsed {
            self.collapsed_radar_dirs.insert(cur.key.clone());
            self.clamp_selections();
            self.ensure_selected_radar_graph();
            return;
        }
        if cur.depth == 0 {
            return;
        }
        let target_depth = cur.depth - 1;
        for idx in (0..self.selected_radar).rev() {
            if entries[idx].is_dir && entries[idx].depth == target_depth {
                self.selected_radar = idx;
                self.sync_tracked_selections();
                self.inspector_scroll = 0;
                self.ensure_selected_radar_graph();
                break;
            }
        }
    }

    pub fn filtered_gate_tasks(&self) -> Vec<&TaskRecord> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        self.snapshot
            .tasks
            .iter()
            .filter(|t| t.status == "review")
            .filter(|t| {
                if q.is_empty() {
                    return true;
                }
                t.task_id.to_ascii_lowercase().contains(&q)
                    || t.title.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    /// What the Security view lists, in the project and in unmerged tasks: serious problems,
    /// smaller ones, then the ignored ones.
    pub fn filtered_findings(&self) -> Vec<&Finding> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        let in_tasks = self.snapshot.task_security.values().flatten();
        let all = in_tasks.chain(self.snapshot.security.iter().flat_map(|s| &s.findings));
        let mut found: Vec<&Finding> = all
            .filter(|f| {
                q.is_empty()
                    || f.title.to_ascii_lowercase().contains(&q)
                    || f.file_path.to_ascii_lowercase().contains(&q)
                    || f.finding_id.starts_with(&q)
            })
            .collect();
        found.sort_by_key(|f| (f.ignored_reason.is_some(), !f.is_blocking(), &f.task_id, &f.file_path, f.line));
        found
    }

    /// Serious problems that stop merging `task_id`.
    pub fn blocking_findings(&self, task_id: &str) -> Vec<&Finding> {
        if !gate::is_strict(&self.store) {
            return Vec::new();
        }
        let all = self.snapshot.task_security.get(task_id).into_iter().flatten();
        all.filter(|f| f.is_blocking()).collect()
    }

    /// Resolved plan ID currently focused in the Plan view (`None` means All Plans).
    pub fn effective_plan_id(&self) -> Option<&str> {
        match self.selected_plan_filter.as_deref() {
            Some("__all__") => None,
            Some(pid) if self.snapshot.plans.iter().any(|p| p.plan_id == pid) => Some(pid),
            _ => self.snapshot.active_plan_id.as_deref(),
        }
    }

    pub fn cycle_plan(&mut self, dir: i32) {
        if self.snapshot.plans.is_empty() {
            return;
        }
        // Cycle: [P_0, P_1, ..., "__all__"]
        let mut choices: Vec<String> = self
            .snapshot
            .plans
            .iter()
            .map(|p| p.plan_id.clone())
            .collect();
        if choices.len() > 1 {
            choices.push("__all__".to_string());
        }
        if choices.len() <= 1 {
            return;
        }
        let current_key = match self.selected_plan_filter.as_deref() {
            Some("__all__") => "__all__",
            Some(pid) => pid,
            None => self
                .snapshot
                .active_plan_id
                .as_deref()
                .unwrap_or(&choices[0]),
        };
        let cur_idx = choices
            .iter()
            .position(|c| c == current_key)
            .unwrap_or(0);
        let len = choices.len() as isize;
        let next_idx = ((cur_idx as isize) + (dir as isize)).rem_euclid(len) as usize;
        let next_choice = choices[next_idx].clone();
        self.selected_plan_filter = Some(next_choice);
        self.selected_plan = 0;
        self.sync_tracked_selections();
    }

    pub fn plan_scoped_tasks(&self) -> Vec<&TaskRecord> {
        match self.effective_plan_id() {
            Some(pid) => self
                .snapshot
                .tasks
                .iter()
                .filter(|t| t.plan_id.as_deref() == Some(pid))
                .collect(),
            None => self.snapshot.tasks.iter().collect(),
        }
    }

    pub fn ordered_plan_tasks(&self) -> Vec<&TaskRecord> {
        let q = self.filter_text.trim().to_ascii_lowercase();
        let sess_map: HashMap<&str, &SessionRecord> = self
            .snapshot
            .sessions
            .iter()
            .map(|s| (s.session_id.as_str(), s))
            .collect();
        let mut items: Vec<&TaskRecord> = self
            .plan_scoped_tasks()
            .into_iter()
            .filter(|t| {
                if q.is_empty() {
                    return true;
                }
                let worker_match = t
                    .assigned_session_id
                    .as_deref()
                    .and_then(|sid| sess_map.get(sid))
                    .is_some_and(|s| {
                        s.client_name.to_ascii_lowercase().contains(&q)
                            || s.model.as_deref().unwrap_or("").to_ascii_lowercase().contains(&q)
                    });
                t.task_id.to_ascii_lowercase().contains(&q)
                    || t.title.to_ascii_lowercase().contains(&q)
                    || t.status.to_ascii_lowercase().contains(&q)
                    || t.spec.to_ascii_lowercase().contains(&q)
                    || worker_match
            })
            .collect();
        items.sort_by_key(|t| {
            let wave = self.snapshot.task_wave.get(&t.task_id).copied().unwrap_or(1);
            (wave, std::cmp::Reverse(t.priority), t.task_id.clone())
        });
        items
    }

    pub fn selected_task_id(&self) -> Option<String> {
        match self.tab {
            Tab::Pulse => self
                .filtered_sessions()
                .get(self.selected_pulse)
                .and_then(|s| s.current_task_id.clone()),
            Tab::Board => self
                .ordered_board_tasks()
                .get(self.selected_board)
                .map(|t| t.task_id.clone()),
            Tab::Gate => self
                .filtered_gate_tasks()
                .get(self.selected_gate)
                .map(|t| t.task_id.clone()),
            Tab::Radar => self
                .radar_selected_entry()
                .and_then(|e| e.touching_tasks.first().cloned()),
            Tab::Plan => self
                .ordered_plan_tasks()
                .get(self.selected_plan)
                .map(|t| t.task_id.clone()),
            // A finding stays when its task is over, so nothing may be done to that task here.
            Tab::Security => None,
        }
    }

    pub fn ensure_selected_gate_diff(&mut self) {
        let Some(task_id) = self
            .filtered_gate_tasks()
            .get(self.selected_gate)
            .map(|t| t.task_id.clone())
        else {
            return;
        };
        let Some(task) = self.snapshot.tasks.iter().find(|t| t.task_id == task_id) else {
            return;
        };
        let branch = task
            .branch_name
            .clone()
            .unwrap_or_else(|| format!("gary/{task_id}"));
        let wt_path = task
            .worktree_path
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.store.paths.worktrees_dir.join(&task_id));

        let sha = git::git(&self.store.paths.root, &["rev-parse", &branch])
            .unwrap_or_else(|_| "unknown".to_string());

        let needs_refresh = self
            .diff_cache
            .get(&task_id)
            .is_none_or(|c| c.sha != sha);
        if needs_refresh {
            let recorded =
                self.store.get_meta(&worktree::base_branch_key(&task_id)).unwrap_or_default();
            let recorded = recorded.as_deref();
            let text = worktree::diff_text(&wt_path, &self.store.paths.root, &branch, recorded)
                .or_else(|_| {
                    let base = worktree::merge_base(&self.store.paths.root, &branch, recorded)?;
                    git::git_stdout_exact(&self.store.paths.root, &["diff", &format!("{base}..{branch}")])
                })
                .unwrap_or_default();
            let lines = diff::highlight_diff(&text);
            self.diff_cache.insert(task_id, CachedDiff { sha, lines });
        }
    }

    pub fn current_list_len(&self) -> usize {
        match self.tab {
            Tab::Pulse => self.filtered_sessions().len(),
            Tab::Board => self.ordered_board_tasks().len(),
            Tab::Radar => self.radar_tree_entries().len(),
            Tab::Gate => self.filtered_gate_tasks().len(),
            Tab::Plan => self.ordered_plan_tasks().len(),
            Tab::Security => self.filtered_findings().len(),
        }
    }

    pub fn selected_index_mut(&mut self) -> &mut usize {
        match self.tab {
            Tab::Pulse => &mut self.selected_pulse,
            Tab::Board => &mut self.selected_board,
            Tab::Radar => &mut self.selected_radar,
            Tab::Gate => &mut self.selected_gate,
            Tab::Plan => &mut self.selected_plan,
            Tab::Security => &mut self.selected_security,
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.current_list_len();
        let idx = self.selected_index_mut();
        if len == 0 {
            *idx = 0;
        } else {
            let next = (*idx as isize + delta).clamp(0, len as isize - 1) as usize;
            *idx = next;
        }
        self.sync_tracked_selections();
        self.inspector_scroll = 0;
        if self.tab == Tab::Gate {
            self.ensure_selected_gate_diff();
        } else if self.tab == Tab::Radar {
            self.ensure_selected_radar_graph();
        }
    }

    pub fn jump_start(&mut self) {
        if self.inspector_focused {
            self.inspector_scroll = 0;
            return;
        }
        *self.selected_index_mut() = 0;
        self.sync_tracked_selections();
        self.inspector_scroll = 0;
        if self.tab == Tab::Gate {
            self.ensure_selected_gate_diff();
        } else if self.tab == Tab::Radar {
            self.ensure_selected_radar_graph();
        }
    }

    pub fn jump_end(&mut self) {
        if self.inspector_focused {
            self.inspector_scroll = self.inspector_scroll.saturating_add(500);
            return;
        }
        let len = self.current_list_len();
        *self.selected_index_mut() = len.saturating_sub(1);
        self.sync_tracked_selections();
        self.inspector_scroll = 0;
        if self.tab == Tab::Gate {
            self.ensure_selected_gate_diff();
        } else if self.tab == Tab::Radar {
            self.ensure_selected_radar_graph();
        }
    }

    pub fn move_half_page(&mut self, down: bool) {
        if self.inspector_focused {
            if down {
                self.inspector_scroll = self.inspector_scroll.saturating_add(8);
            } else {
                self.inspector_scroll = self.inspector_scroll.saturating_sub(8);
            }
        } else {
            self.move_selection(if down { 8 } else { -8 });
        }
    }

    pub fn jump_gate_hunk(&mut self, next: bool) {
        if self.tab != Tab::Gate {
            return;
        }
        let Some(tid) = self
            .filtered_gate_tasks()
            .get(self.selected_gate)
            .map(|t| t.task_id.clone())
        else {
            return;
        };
        let Some(cached) = self.diff_cache.get(&tid) else {
            return;
        };
        let header_offset: usize = 4;
        let hunk_offsets: Vec<u16> = cached
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                let text: String = line.spans.iter().map(|sp| sp.content.as_ref()).collect();
                if text.trim_start().starts_with("@@") {
                    Some((i + header_offset).min(u16::MAX as usize) as u16)
                } else {
                    None
                }
            })
            .collect();
        if hunk_offsets.is_empty() {
            return;
        }
        if next {
            if let Some(&pos) = hunk_offsets.iter().find(|&&p| p > self.inspector_scroll) {
                self.inspector_scroll = pos;
            } else {
                self.inspector_scroll = hunk_offsets[0];
            }
        } else if let Some(&pos) = hunk_offsets.iter().rev().find(|&&p| p < self.inspector_scroll) {
            self.inspector_scroll = pos;
        } else {
            self.inspector_scroll = *hunk_offsets.last().unwrap_or(&0);
        }
    }

    pub fn sync_tracked_selections(&mut self) {
        self.tracked_pulse_id = self
            .filtered_sessions()
            .get(self.selected_pulse)
            .map(|s| s.session_id.clone());
        self.tracked_board_id = self
            .ordered_board_tasks()
            .get(self.selected_board)
            .map(|t| t.task_id.clone());
        self.tracked_radar_path = self
            .radar_selected_entry()
            .map(|e| e.key);
        self.tracked_gate_id = self
            .filtered_gate_tasks()
            .get(self.selected_gate)
            .map(|t| t.task_id.clone());
        self.tracked_plan_id = self
            .ordered_plan_tasks()
            .get(self.selected_plan)
            .map(|t| t.task_id.clone());
        self.tracked_finding_id =
            self.filtered_findings().get(self.selected_security).map(|f| f.finding_id.clone());
    }

    pub fn clamp_selections(&mut self) {
        let p_ids: Vec<String> = self
            .filtered_sessions()
            .iter()
            .map(|s| s.session_id.clone())
            .collect();
        self.selected_pulse =
            reconcile_selection(&p_ids, self.selected_pulse, &mut self.tracked_pulse_id);

        let b_ids: Vec<String> = self
            .ordered_board_tasks()
            .iter()
            .map(|t| t.task_id.clone())
            .collect();
        self.selected_board =
            reconcile_selection(&b_ids, self.selected_board, &mut self.tracked_board_id);

        let r_ids: Vec<String> = self
            .radar_tree_entries()
            .into_iter()
            .map(|e| e.key)
            .collect();
        self.selected_radar =
            reconcile_selection(&r_ids, self.selected_radar, &mut self.tracked_radar_path);

        let g_ids: Vec<String> = self
            .filtered_gate_tasks()
            .iter()
            .map(|t| t.task_id.clone())
            .collect();
        self.selected_gate =
            reconcile_selection(&g_ids, self.selected_gate, &mut self.tracked_gate_id);

        let pl_ids: Vec<String> = self
            .ordered_plan_tasks()
            .iter()
            .map(|t| t.task_id.clone())
            .collect();
        self.selected_plan =
            reconcile_selection(&pl_ids, self.selected_plan, &mut self.tracked_plan_id);

        let f_ids: Vec<String> =
            self.filtered_findings().iter().map(|f| f.finding_id.clone()).collect();
        self.selected_security =
            reconcile_selection(&f_ids, self.selected_security, &mut self.tracked_finding_id);
    }

    pub fn switch_project(&mut self, entry: &RegistryEntry) -> anyhow::Result<()> {
        let paths = ProjectPaths::for_mode(entry.path.clone(), entry.mode)?;
        let next_store = Store::open_at_paths(paths)?;
        self.store = next_store;
        self.diff_cache.clear();
        self.filter_text.clear();
        self.selected_pulse = 0;
        self.selected_board = 0;
        self.selected_radar = 0;
        self.selected_gate = 0;
        self.selected_plan = 0;
        self.selected_security = 0;
        self.collapsed_radar_dirs.clear();
        self.recompute_collisions()?;
        self.refresh_snapshot()?;
        self.set_toast(format!("Switched to {}", entry.name));
        Ok(())
    }

    pub fn open_project_switcher(&mut self) {
        let Ok(data_dir) = gary_data_dir() else {
            self.set_toast("Unable to locate registry");
            return;
        };
        let reg = registry::load(&data_dir).unwrap_or_default();
        let mut projects: Vec<(String, RegistryEntry)> = reg.into_iter().collect();
        projects.sort_by_key(|a| std::cmp::Reverse(a.1.last_opened_ms));
        self.modal = Modal::ProjectSwitcher {
            projects,
            selected: 0,
        };
    }

    pub fn copy_selected_brief(&mut self) {
        let Some(tid) = self.selected_task_id() else {
            self.set_toast("No task selected");
            return;
        };
        match brief::handoff_brief(&self.store, &tid) {
            Ok(hb) => {
                let md = hb.to_markdown();
                match clipboard::copy(&md) {
                    Ok(via) => self.notify_success(format!("Copied brief for {tid} via {via}")),
                    Err(e) => self.notify_error(format!("Copy failed: {e}")),
                }
            }
            Err(e) => self.notify_error(format!("Brief error: {e}")),
        }
    }

    pub fn copy_selected_starter_prompt(&mut self) {
        let Some(tid) = self.selected_task_id() else {
            self.notify_warn("No task selected");
            return;
        };
        let prompt_res = if let Some(sp) = self.snapshot.starter_prompts.get(&tid) {
            Ok(sp.clone())
        } else {
            build_starter_prompt(&self.store, &tid)
        };
        match prompt_res {
            Ok(sp) => match clipboard::copy(&sp.prompt_text) {
                Ok(via) => self.notify_success(format!(
                    "Copied Wave {} ({}) Starter Prompt for {tid} via {via}",
                    sp.wave, sp.execution_mode
                )),
                Err(e) => self.notify_error(format!("Copy failed: {e}")),
            },
            Err(e) => self.notify_error(format!("Starter prompt error: {e}")),
        }
    }

    pub fn copy_mastermind_takeover(&mut self) {
        match mastermind::build_takeover_brief(&self.store) {
            Ok(tb) => match clipboard::copy(&tb.prompt_text) {
                Ok(via) => self.notify_success(format!(
                    "Copied Mastermind Takeover Prompt (rev #{}) via {via}",
                    tb.doc.revision
                )),
                Err(e) => self.notify_error(format!("Copy failed: {e}")),
            },
            Err(e) => self.notify_error(format!("Takeover prompt error: {e}")),
        }
    }

    pub fn toggle_selected_lock(&mut self) {
        if self.tab != Tab::Radar {
            self.notify_warn("Go to 3 Files to lock or unlock a file");
            return;
        }
        let Some(entry) = self.radar_selected_entry() else {
            self.notify_warn("No module or folder selected");
            return;
        };
        let target_path = if entry.is_dir {
            entry
                .key
                .strip_prefix("dir:")
                .unwrap_or(&entry.key)
                .to_string()
        } else {
            entry
                .file_row
                .map(|r| r.coupling.file_path)
                .unwrap_or(entry.key)
        };
        let active = match locks::list_all_active_locks(&self.store.conn) {
            Ok(active) => active,
            Err(e) => return self.notify_error(format!("Lock error: {e}")),
        };
        let covering: Vec<LockRecord> =
            locks::covering_locks(&active, &target_path).into_iter().cloned().collect();
        if !covering.is_empty() {
            // Your own lock on exactly this entry goes at once; anything else is shown first.
            if covering.iter().all(|l| l.locked_by == "human" && l.module_path == target_path) {
                self.confirm_unlock(&target_path, &covering);
            } else {
                self.modal = Modal::ConfirmUnlock { path: target_path, locks: covering };
            }
            return;
        }
        match locks::toggle_human_lock(&mut self.store, &target_path, "locked by human in TUI") {
            Ok(locked) => {
                let _ = self.refresh_snapshot();
                self.notify_success(if locked {
                    format!("Locked {target_path}")
                } else {
                    format!("Unlocked {target_path}")
                });
            }
            Err(e) => self.notify_error(format!("Lock error: {e}")),
        }
    }

    pub fn confirm_unlock(&mut self, path: &str, shown: &[LockRecord]) {
        let ids: Vec<i64> = shown.iter().map(|l| l.lock_id).collect();
        match locks::release_locks_by_person(&mut self.store, &ids) {
            Ok(_) => {
                let _ = self.refresh_snapshot();
                self.notify_success(format!("Unlocked {path}"));
            }
            Err(e) => self.notify_error(format!("Unlock error: {e}")),
        }
    }

    pub fn execute_palette_action(&mut self, action: PaletteAction) {
        self.modal = Modal::None;
        match action {
            PaletteAction::TabPulse => {
                self.tab = Tab::Pulse;
                self.inspector_focused = false;
            }
            PaletteAction::TabBoard => {
                self.tab = Tab::Board;
                self.inspector_focused = false;
            }
            PaletteAction::TabRadar => {
                self.tab = Tab::Radar;
                self.inspector_focused = false;
                self.ensure_selected_radar_graph();
            }
            PaletteAction::TabGate => {
                self.tab = Tab::Gate;
                self.inspector_focused = false;
                self.ensure_selected_gate_diff();
            }
            PaletteAction::TabPlan => {
                self.tab = Tab::Plan;
                self.inspector_focused = false;
            }
            PaletteAction::TabSecurity => {
                self.tab = Tab::Security;
                self.inspector_focused = false;
            }
            PaletteAction::CheckSecurity => self.check_security(),
            PaletteAction::ToggleInspector => {
                self.show_inspector = !self.show_inspector;
                if !self.show_inspector {
                    self.inspector_focused = false;
                }
            }
            PaletteAction::TogglePause => self.toggle_pause(),
            PaletteAction::ShowMessages => {
                self.modal = Modal::Messages { scroll: 0 };
            }
            PaletteAction::ToggleReducedMotion => {
                self.config.reduced_motion = !self.config.reduced_motion;
                self.notify_info(if self.config.reduced_motion {
                    "Reduced motion ON (static frames)"
                } else {
                    "Reduced motion OFF (animations enabled)"
                });
            }
            PaletteAction::ToggleAscii => {
                self.config.ascii = !self.config.ascii;
                self.notify_info(if self.config.ascii {
                    "ASCII mode ON"
                } else {
                    "Unicode box-drawing ON"
                });
            }
            PaletteAction::CycleColorMode => {
                self.config.color_mode = self.config.color_mode.cycle();
                self.notify_info(format!("Color tier: {}", self.config.color_mode.label()));
            }
            PaletteAction::ToggleMouse => {
                self.mouse_enabled = !self.mouse_enabled;
                self.set_toast(if self.mouse_enabled {
                    "Mouse capture ON"
                } else {
                    "Mouse capture OFF (native selection active)"
                });
            }
            PaletteAction::StartFilter => {
                self.filter_active = true;
            }
            PaletteAction::ProjectSwitcher => self.open_project_switcher(),
            PaletteAction::CopyBrief => self.copy_selected_brief(),
            PaletteAction::CopyStarterPrompt => self.copy_selected_starter_prompt(),
            PaletteAction::CopyMastermindTakeover => self.copy_mastermind_takeover(),
            PaletteAction::ReviewTakeover => self.open_takeover_review(),
            PaletteAction::RethinkTask => {
                if let Some(tid) = self.selected_task_id() {
                    self.modal = Modal::ConfirmRethink { task_id: tid };
                } else {
                    self.set_toast("No task selected");
                }
            }
            PaletteAction::ToggleHumanLock => self.toggle_selected_lock(),
            PaletteAction::ReindexGraph => match graph::indexer::index_repo(&mut self.store, false) {
                Ok(stats) => {
                    let _ = self.recompute_collisions();
                    let _ = self.refresh_snapshot();
                    self.set_toast(format!(
                        "Indexed {} files ({} changed) in {} ms",
                        stats.files_scanned, stats.files_changed, stats.ms
                    ));
                }
                Err(e) => self.set_toast(format!("Index error: {e}")),
            },
            PaletteAction::MergeReview => {
                if !self.ask_merge() {
                    self.set_toast("No task waiting for review");
                }
            }
            PaletteAction::RejectReview => {
                if let Some(t) = self.filtered_gate_tasks().get(self.selected_gate).cloned() {
                    self.modal = Modal::RejectNotes {
                        task_id: t.task_id.clone(),
                        input: String::new(),
                    };
                } else {
                    self.set_toast("No task waiting for review");
                }
            }
            PaletteAction::ShowHelp => {
                self.modal = Modal::Help { scroll: 0 };
            }
            PaletteAction::Quit => {
                self.should_quit = true;
            }
        }
    }

    pub fn confirm_rethink(&mut self, task_id: &str) {
        match tasks::rethink(&mut self.store, Some(task_id), "rethought from TUI") {
            Ok(res) => {
                let _ = self.recompute_collisions();
                let _ = self.refresh_snapshot();
                self.notify_success(format!("Rethought {} (attempt #{})", res.task_id, res.attempt_id));
            }
            Err(e) => self.notify_error(format!("Rethink failed: {e}")),
        }
    }

    /// Branch that approving `task_id` merges into, for display.
    pub fn merge_target(&self, task_id: &str) -> String {
        tasks::merge_target(&self.store, task_id).unwrap_or_else(|_| "HEAD".to_string())
    }

    /// Open the question that fits the selected task in Review. `false` if there is none.
    pub fn ask_merge(&mut self) -> bool {
        let Some(t) = self.filtered_gate_tasks().get(self.selected_gate).copied().cloned() else {
            return false;
        };
        let task_id = t.task_id;
        let finding_ids: Vec<String> =
            self.blocking_findings(&task_id).iter().map(|f| f.finding_id.clone()).collect();
        self.modal = if finding_ids.is_empty() {
            let branch = t.branch_name.unwrap_or_else(|| format!("gary/{task_id}"));
            Modal::ConfirmMerge { task_id, branch }
        } else {
            Modal::MergeAnyway { task_id, finding_ids, input: String::new() }
        };
        true
    }

    pub fn check_security(&mut self) {
        match overview::run_check(&mut self.store) {
            Ok(()) => {
                let _ = self.refresh_snapshot();
                let open = self.snapshot.security.as_ref().map_or(0, |s| s.open());
                self.notify_success(match open {
                    0 => "Security check done: no open problems in the project".to_string(),
                    1 => "Security check done: 1 open problem in the project".to_string(),
                    n => format!("Security check done: {n} open problems in the project"),
                });
            }
            Err(e) => self.notify_error(format!("Security check failed: {e}")),
        }
    }

    /// Ask for the reason to ignore the selected finding, or stop ignoring it.
    pub fn toggle_ignored_finding(&mut self) {
        let Some(f) = self.filtered_findings().get(self.selected_security).copied().cloned() else {
            self.set_toast("No finding selected");
            return;
        };
        if f.ignored_reason.is_none() {
            self.modal =
                Modal::IgnoreFinding { finding_id: f.finding_id, title: f.title, input: String::new() };
            return;
        }
        match findings::stop_ignoring(&mut self.store, &f.finding_id) {
            Ok(_) => {
                let _ = self.refresh_snapshot();
                self.notify_info("The finding counts again");
            }
            Err(e) => self.notify_error(format!("Failed: {e}")),
        }
    }

    pub fn confirm_ignore_finding(&mut self, finding_id: &str, reason: &str) {
        match findings::ignore_by_person(&mut self.store, finding_id, reason) {
            Ok(_) => {
                let _ = self.refresh_snapshot();
                self.notify_success("Finding ignored. It stays listed with your reason");
            }
            Err(e) => self.notify_error(format!("Nothing was ignored: {e}")),
        }
    }

    pub fn confirm_merge(&mut self, task_id: &str) {
        self.merge(task_id, None);
    }

    pub fn confirm_merge_anyway(&mut self, task_id: &str, finding_ids: &[String], reason: &str) {
        self.merge(task_id, Some(&gate::Override { reason, finding_ids }));
    }

    fn merge(&mut self, task_id: &str, accepted: Option<&gate::Override>) {
        let target = self.merge_target(task_id);
        let note = Some("approved in the terminal dashboard");
        match tasks::approve_with_override(&mut self.store, None, task_id, note, accepted) {
            Ok(_) => {
                let _ = self.recompute_collisions();
                let _ = self.refresh_snapshot();
                self.notify_success(format!("Merged {task_id} into {target}"));
            }
            Err(e) => {
                // The check before merging may have found problems that are not shown yet.
                let _ = self.refresh_snapshot();
                self.notify_error(format!("Merge failed: {e}"));
            }
        }
    }

    pub fn confirm_reject(&mut self, task_id: &str, notes: &str) {
        let msg = if notes.trim().is_empty() {
            "sent back from the terminal dashboard"
        } else {
            notes.trim()
        };
        match tasks::reject(&mut self.store, None, task_id, msg) {
            Ok(t) => {
                let _ = self.recompute_collisions();
                let _ = self.refresh_snapshot();
                self.notify_warn(format!("Rejected {task_id} -> {}", t.status));
            }
            Err(e) => self.notify_error(format!("Reject failed: {e}")),
        }
    }

    pub fn open_takeover_review(&mut self) {
        if let Ok(Some(req)) = sessions::latest_pending_takeover(&self.store.conn) {
            self.snoozed_takeover_id = None;
            self.snapshot.pending_takeover = Some(req.clone());
            self.modal = Modal::ConfirmTakeover { request: req };
        } else {
            self.notify_info("No pending Mastermind overtake requests");
        }
    }

    pub fn confirm_approve_takeover(&mut self, request_id: i64) {
        match sessions::approve_takeover(&mut self.store, request_id) {
            Ok((req, _promoted)) => {
                self.snoozed_takeover_id = None;
                let _ = self.refresh_snapshot();
                self.notify_success(format!(
                    "Approved Mastermind overtake #{}: {} -> {}",
                    req.request_id,
                    req.current_model.as_deref().unwrap_or("unknown"),
                    req.challenger_model
                ));
            }
            Err(e) => self.notify_error(format!("Takeover approval failed: {e}")),
        }
    }

    pub fn confirm_deny_takeover(&mut self, request_id: i64) {
        match sessions::deny_takeover(&mut self.store, request_id) {
            Ok(req) => {
                self.snoozed_takeover_id = None;
                let _ = self.refresh_snapshot();
                self.notify_warn(format!(
                    "Denied Mastermind overtake #{} from {} ({})",
                    req.request_id, req.challenger_client, req.challenger_model
                ));
            }
            Err(e) => self.notify_error(format!("Takeover denial failed: {e}")),
        }
    }

    pub fn defer_takeover(&mut self, request_id: i64) {
        self.snoozed_takeover_id = Some(request_id);
        self.notify_warn(format!(
            "Pending Mastermind overtake #{request_id} deferred — press O to review"
        ));
    }
}

fn reconcile_selection(ids: &[String], current_idx: usize, tracked: &mut Option<String>) -> usize {
    if ids.is_empty() {
        *tracked = None;
        return 0;
    }
    if let Some(target) = tracked.as_deref()
        && let Some(pos) = ids.iter().position(|id| id == target)
    {
        return pos;
    }
    let clamped = current_idx.min(ids.len() - 1);
    *tracked = Some(ids[clamped].clone());
    clamped
}

#[derive(Default)]
struct DirNode<'a> {
    dirs: BTreeMap<String, DirNode<'a>>,
    files: Vec<(String, &'a RadarRow)>,
    has_lock: bool,
    collision: Option<CollisionSeverity>,
    touching_tasks: Vec<String>,
    file_count: usize,
}

fn merge_collision(
    a: Option<CollisionSeverity>,
    b: Option<CollisionSeverity>,
) -> Option<CollisionSeverity> {
    match (a, b) {
        (Some(CollisionSeverity::Red), _) | (_, Some(CollisionSeverity::Red)) => {
            Some(CollisionSeverity::Red)
        }
        (Some(CollisionSeverity::Amber), _) | (_, Some(CollisionSeverity::Amber)) => {
            Some(CollisionSeverity::Amber)
        }
        (None, None) => None,
    }
}

fn finalize_dir_node(node: &mut DirNode<'_>) {
    let mut tasks_set = BTreeSet::new();
    let mut count = 0usize;
    let mut locked = false;
    let mut col = None;

    for child in node.dirs.values_mut() {
        finalize_dir_node(child);
        count += child.file_count;
        locked |= child.has_lock;
        col = merge_collision(col, child.collision);
        for t in &child.touching_tasks {
            tasks_set.insert(t.clone());
        }
    }

    node.files.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, row) in &node.files {
        count += 1;
        locked |= row.locked.is_some();
        col = merge_collision(col, row.collision);
        for t in &row.touching_tasks {
            tasks_set.insert(t.clone());
        }
    }

    node.file_count = count;
    node.has_lock = locked;
    node.collision = col;
    node.touching_tasks = tasks_set.into_iter().collect();
}

fn flatten_dir_node(
    node: &DirNode<'_>,
    parent_path: &str,
    depth: usize,
    guides: &[bool],
    collapsed_dirs: &HashSet<String>,
    force_expand: bool,
    out: &mut Vec<RadarTreeEntry>,
) {
    let total = node.dirs.len() + node.files.len();
    let mut idx = 0usize;

    for (dname, dnode) in &node.dirs {
        let is_last = idx + 1 == total;
        idx += 1;
        let dir_path = if parent_path.is_empty() {
            dname.clone()
        } else {
            format!("{parent_path}/{dname}")
        };
        let key = format!("dir:{dir_path}");
        let collapsed = !force_expand && collapsed_dirs.contains(&key);

        out.push(RadarTreeEntry {
            key,
            name: dname.clone(),
            depth,
            is_dir: true,
            collapsed,
            is_last,
            guides: guides.to_vec(),
            has_lock: dnode.has_lock,
            collision: dnode.collision,
            touching_tasks: dnode.touching_tasks.clone(),
            file_row: None,
            file_count: dnode.file_count,
        });

        if !collapsed {
            let mut next_guides = guides.to_vec();
            next_guides.push(!is_last);
            flatten_dir_node(
                dnode,
                &dir_path,
                depth + 1,
                &next_guides,
                collapsed_dirs,
                force_expand,
                out,
            );
        }
    }

    for (fname, row) in &node.files {
        let is_last = idx + 1 == total;
        idx += 1;
        out.push(RadarTreeEntry {
            key: row.coupling.file_path.clone(),
            name: fname.clone(),
            depth,
            is_dir: false,
            collapsed: false,
            is_last,
            guides: guides.to_vec(),
            has_lock: row.locked.is_some(),
            collision: row.collision,
            touching_tasks: row.touching_tasks.clone(),
            file_row: Some((*row).clone()),
            file_count: 1,
        });
    }
}

pub fn build_radar_tree(
    rows: &[&RadarRow],
    collapsed_dirs: &HashSet<String>,
    force_expand: bool,
) -> Vec<RadarTreeEntry> {
    let mut root = DirNode::default();
    for row in rows {
        let parts: Vec<&str> = row
            .coupling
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
        cur.files.push((fname, *row));
    }
    finalize_dir_node(&mut root);
    let mut out = Vec::new();
    flatten_dir_node(&root, "", 0, &[], collapsed_dirs, force_expand, &mut out);
    out
}

/// Pure layout breakpoint: horizontal 60/40 at `width >= 80`, vertical stack below 80.
pub fn split_main_layout(area: Rect, show_inspector: bool) -> (Rect, Option<Rect>) {
    if !show_inspector {
        return (area, None);
    }
    if area.width >= 80 {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(area);
        (chunks[0], Some(chunks[1]))
    } else {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area);
        (chunks[0], Some(chunks[1]))
    }
}

/// Self-written subsequence fuzzy scorer. Higher score = better match; `None` = no match.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.to_ascii_lowercase();
    let c_chars: Vec<char> = c.chars().collect();
    let mut score: i64 = 0;
    let mut ci = 0usize;
    let mut prev_match: Option<usize> = None;

    for qc in q.chars() {
        let mut found = None;
        while ci < c_chars.len() {
            if c_chars[ci] == qc {
                found = Some(ci);
                ci += 1;
                break;
            }
            ci += 1;
        }
        let pos = found?;
        score += 10;
        if pos == 0 || matches!(c_chars.get(pos.saturating_sub(1)), Some(' ' | '_' | '-' | '/' | '(')) {
            score += 15;
        }
        if let Some(prev) = prev_match
            && pos == prev + 1
        {
            score += 20;
        }
        prev_match = Some(pos);
    }

    score -= (c_chars.len() as i64) / 4;
    Some(score)
}

/// Compute 1-hop / 2-hop / direct collisions across pairs of `in_progress` tasks.
pub fn compute_collisions(
    in_progress: &[(String, Vec<String>)],
    adj_1hop: &HashMap<String, HashSet<String>>,
    adj_2hop: &HashMap<String, HashSet<String>>,
) -> Vec<CollisionAlert> {
    let mut alerts = Vec::new();
    for i in 0..in_progress.len() {
        for j in (i + 1)..in_progress.len() {
            let (ta, files_a) = &in_progress[i];
            let (tb, files_b) = &in_progress[j];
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
                    alerts.push(CollisionAlert {
                        task_a: ta.clone(),
                        task_b: tb.clone(),
                        file: fa.clone(),
                        severity: CollisionSeverity::Red,
                    });
                } else if hop2 {
                    alerts.push(CollisionAlert {
                        task_a: ta.clone(),
                        task_b: tb.clone(),
                        file: fa.clone(),
                        severity: CollisionSeverity::Amber,
                    });
                }
            }
        }
    }
    alerts
}

fn build_radar_rows(
    coupling: &[ModuleCouplingRow],
    locks: &[LockRecord],
    dirty_by_task: &BTreeMap<String, Vec<String>>,
    collision_by_file: &HashMap<String, CollisionSeverity>,
) -> Vec<RadarRow> {
    let mut rows: Vec<RadarRow> = coupling
        .iter()
        .map(|c| {
            let mut touching_tasks = Vec::new();
            for (tid, files) in dirty_by_task {
                if files.iter().any(|f| f == &c.file_path) {
                    touching_tasks.push(tid.clone());
                }
            }
            let locked = locks
                .iter()
                .find(|l| locks::module_matches_file(&l.module_path, &c.file_path))
                .cloned();
            let collision = collision_by_file.get(&c.file_path).copied();
            RadarRow {
                coupling: c.clone(),
                active_touches: touching_tasks.len(),
                locked,
                collision,
                touching_tasks,
            }
        })
        .collect();

    rows.sort_by(|a, b| {
        b.active_touches
            .cmp(&a.active_touches)
            .then_with(|| (b.coupling.fan_in + b.coupling.fan_out).cmp(&(a.coupling.fan_in + a.coupling.fan_out)))
            .then_with(|| a.coupling.file_path.cmp(&b.coupling.file_path))
    });
    rows
}

/// Load a read snapshot from SQLite using a separate read connection.
pub fn load_snapshot(
    store: &mut Store,
    dirty_by_task: &BTreeMap<String, Vec<String>>,
    collisions: &[CollisionAlert],
    collision_by_file: &HashMap<String, CollisionSeverity>,
) -> anyhow::Result<TuiSnapshot> {
    let conn = Store::open_secondary_conn(&store.paths)?;
    let sessions = sessions::list_sessions(&conn)?;
    let tasks = brief::list_tasks(&conn)?;
    let locks = locks::list_all_active_locks(&conn)?;
    let coupling = module_coupling_table(&conn)?;

    let mut attempts_by_task: HashMap<String, Vec<AttemptRecord>> = HashMap::new();
    for t in &tasks {
        attempts_by_task.insert(t.task_id.clone(), brief::list_attempts(&conn, &t.task_id)?);
    }

    let mut review_notes = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM meta WHERE key LIKE 'review_note:%'")
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for (k, v) in rows.flatten() {
            if let Some(tid) = k.strip_prefix("review_note:") {
                review_notes.insert(tid.to_string(), v);
            }
        }
    }

    let radar_rows = build_radar_rows(&coupling, &locks, dirty_by_task, collision_by_file);
    let workflow_config = config::load_workflow_config(&conn);
    let pet = pet::load_pet(&conn);
    let mastermind_doc = mastermind::load_doc(&conn);
    let mastermind_log = mastermind::list_log(&conn, 12)?;
    let pending_takeover = sessions::latest_pending_takeover(&conn)?;
    let plans = plan::list_plans(&conn)?;
    let active_plan_id = plan::active_or_latest_plan_id(&plans);
    let task_wave = task_wave_map(&tasks);
    let waves = compute_execution_waves(&tasks, workflow_config.max_parallel_workers);
    let task_stage = tasks
        .iter()
        .map(|t| (t.task_id.clone(), brief::task_stage(t, &tasks)))
        .collect();
    let mut starter_prompts = HashMap::new();
    for t in &tasks {
        if t.status != "done"
            && let Ok(sp) = build_starter_prompt(store, &t.task_id)
        {
            starter_prompts.insert(t.task_id.clone(), sp);
        }
    }

    let security = Some(overview::load(&conn, &store.paths.root));
    let mut task_security = HashMap::new();
    for t in tasks.iter().filter(|t| t.status != "done") {
        let mut found = findings::task_findings(&conn, &t.task_id).unwrap_or_default();
        found.iter_mut().for_each(|f| f.task_id = Some(t.task_id.clone()));
        if !found.is_empty() {
            task_security.insert(t.task_id.clone(), found);
        }
    }

    Ok(TuiSnapshot {
        sessions,
        tasks,
        attempts_by_task,
        locks,
        review_notes,
        coupling,
        dirty_by_task: dirty_by_task.clone(),
        collisions: collisions.to_vec(),
        collision_by_file: collision_by_file.clone(),
        radar_rows,
        pet,
        workflow_config,
        waves,
        task_wave,
        task_stage,
        starter_prompts,
        selected_module_graph: None,
        mastermind_doc,
        mastermind_log,
        pending_takeover,
        plans,
        active_plan_id,
        security,
        task_security,
    })
}
