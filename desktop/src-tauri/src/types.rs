use std::collections::BTreeMap;

use gary::core::brief::{AttemptRecord, ExecutionWave, ModuleOverlap, StarterPrompt, TaskRecord};
use gary::core::config::WorkflowConfig;
use gary::core::locks::LockRecord;
use gary::core::map::ProjectMap;
use gary::core::mastermind::{MastermindDoc, MastermindLogEntry};
use gary::core::pet::PetState;
use gary::core::plan::PlanRecord;
use gary::core::sessions::{SessionRecord, TakeoverRequest};
use gary::security::Finding;
use gary::security::overview::CheckRow;
use gary::graph::query::{
    ActiveLockInfo, CouplingMetrics, EdgeNodeRef, GraphSlice, Hop2Slice, SymbolMatch,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttemptDto {
    pub attempt_id: i64,
    pub task_id: String,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub outcome: String,
    pub summary: String,
    pub error_log: Option<String>,
    pub rejected_approach: Option<String>,
    pub diff_summary: Option<String>,
    pub created_at: i64,
}

impl From<AttemptRecord> for AttemptDto {
    fn from(a: AttemptRecord) -> Self {
        Self {
            attempt_id: a.attempt_id,
            task_id: a.task_id,
            session_id: a.session_id,
            model: a.model,
            outcome: a.outcome,
            summary: a.summary,
            error_log: a.error_log,
            rejected_approach: a.rejected_approach,
            diff_summary: a.diff_summary,
            created_at: a.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskDto {
    pub task_id: String,
    pub title: String,
    pub spec: String,
    pub acceptance_criteria: String,
    pub status: String,
    pub depends_on: Vec<String>,
    pub modules: Vec<String>,
    pub assigned_session_id: Option<String>,
    pub worktree_path: Option<String>,
    pub branch_name: Option<String>,
    pub priority: i64,
    pub wave: usize,
    pub attempts: Vec<AttemptDto>,
    pub created_at: i64,
    pub updated_at: i64,
    pub plan_id: Option<String>,
    pub complexity: Option<String>,
    pub recommended_model: Option<String>,
    /// Unmerged tasks changing the same files, which this task should wait for.
    #[serde(default)]
    pub overlaps_with: Vec<String>,
}

impl TaskDto {
    pub fn from_record(
        task: TaskRecord,
        wave: usize,
        attempts: Vec<AttemptRecord>,
        overlaps_with: Vec<String>,
    ) -> Self {
        Self {
            task_id: task.task_id,
            title: task.title,
            spec: task.spec,
            acceptance_criteria: task.acceptance_criteria,
            status: task.status,
            depends_on: task.depends_on,
            modules: task.modules,
            assigned_session_id: task.assigned_session_id,
            worktree_path: task.worktree_path,
            branch_name: task.branch_name,
            priority: task.priority,
            wave,
            attempts: attempts.into_iter().map(AttemptDto::from).collect(),
            created_at: task.created_at,
            updated_at: task.updated_at,
            plan_id: task.plan_id,
            complexity: task.complexity,
            recommended_model: task.recommended_model,
            overlaps_with,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionDto {
    pub session_id: String,
    pub client_name: String,
    pub client_version: String,
    pub model: Option<String>,
    pub pid: i64,
    pub ppid: i64,
    pub role: String,
    pub status: String,
    pub current_task_id: Option<String>,
    pub started_at: i64,
    pub last_seen: i64,
    pub proc_start_time: Option<i64>,
    pub is_alive: bool,
    pub last_completed_task_id: Option<String>,
    pub completed_tasks_count: u64,
}

impl SessionDto {
    pub fn from_record(s: SessionRecord, is_alive: bool) -> Self {
        Self {
            session_id: s.session_id,
            client_name: s.client_name,
            client_version: s.client_version,
            model: s.model,
            pid: s.pid,
            ppid: s.ppid,
            role: s.role.as_str().to_string(),
            status: s.status,
            current_task_id: s.current_task_id,
            started_at: s.started_at,
            last_seen: s.last_seen,
            proc_start_time: s.proc_start_time,
            is_alive,
            last_completed_task_id: s.last_completed_task_id,
            completed_tasks_count: s.completed_tasks_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockDto {
    pub lock_id: i64,
    pub module_path: String,
    pub owner_session_id: Option<String>,
    pub task_id: Option<String>,
    pub locked_by: String,
    pub reason: String,
    pub expires_at: Option<i64>,
    pub created_at: Option<i64>,
}

impl From<LockRecord> for LockDto {
    fn from(l: LockRecord) -> Self {
        Self {
            lock_id: l.lock_id,
            module_path: l.module_path,
            owner_session_id: l.owner_session_id,
            task_id: l.task_id,
            locked_by: l.locked_by,
            reason: l.reason,
            expires_at: l.expires_at,
            created_at: Some(l.created_at),
        }
    }
}

impl From<ActiveLockInfo> for LockDto {
    fn from(l: ActiveLockInfo) -> Self {
        Self {
            lock_id: l.lock_id,
            module_path: l.module_path,
            owner_session_id: None,
            task_id: l.task_id,
            locked_by: l.locked_by,
            reason: l.reason,
            expires_at: None,
            created_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleOverlapDto {
    pub task_a: String,
    pub task_b: String,
    pub modules: Vec<String>,
}

impl From<ModuleOverlap> for ModuleOverlapDto {
    fn from(o: ModuleOverlap) -> Self {
        Self {
            task_a: o.task_a,
            task_b: o.task_b,
            modules: o.modules,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WaveDto {
    pub wave_number: usize,
    pub mode: String,
    pub task_ids: Vec<String>,
    pub blocked_by_waves: Vec<usize>,
    #[serde(default)]
    pub overlaps: Vec<ModuleOverlapDto>,
}

impl From<ExecutionWave> for WaveDto {
    fn from(w: ExecutionWave) -> Self {
        Self {
            wave_number: w.wave_number,
            mode: w.mode,
            task_ids: w.task_ids,
            blocked_by_waves: w.blocked_by_waves,
            overlaps: w.overlaps.into_iter().map(ModuleOverlapDto::from).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StarterPromptDto {
    pub task_id: String,
    pub title: String,
    pub wave: usize,
    pub execution_mode: String,
    pub can_start_now: bool,
    pub depends_on: Vec<String>,
    pub complexity: Option<String>,
    pub recommended_model: Option<String>,
    pub prompt_text: String,
}

impl From<StarterPrompt> for StarterPromptDto {
    fn from(sp: StarterPrompt) -> Self {
        Self {
            task_id: sp.task_id,
            title: sp.title,
            wave: sp.wave,
            execution_mode: sp.execution_mode,
            can_start_now: sp.can_start_now,
            depends_on: sp.depends_on,
            complexity: sp.complexity,
            recommended_model: sp.recommended_model,
            prompt_text: sp.prompt_text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RadarNodeDto {
    pub key: String,
    pub name: String,
    pub file_path: String,
    pub is_dir: bool,
    pub depth: usize,
    pub language: Option<String>,
    pub fan_in: usize,
    pub fan_out: usize,
    pub node_count: usize,
    pub active_touches: usize,
    pub touching_tasks: Vec<String>,
    pub lock: Option<LockDto>,
    pub collision: Option<String>,
    pub file_count: usize,
    pub indexed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SymbolMatchDto {
    pub symbol: String,
    pub kind: String,
    pub file: String,
    pub start_line: i64,
    pub end_line: i64,
    pub signature: String,
}

impl From<SymbolMatch> for SymbolMatchDto {
    fn from(m: SymbolMatch) -> Self {
        Self {
            symbol: m.symbol,
            kind: m.kind,
            file: m.file,
            start_line: m.start_line,
            end_line: m.end_line,
            signature: m.signature,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeNodeRefDto {
    pub symbol: String,
    pub file: String,
    pub line: i64,
}

impl From<EdgeNodeRef> for EdgeNodeRefDto {
    fn from(e: EdgeNodeRef) -> Self {
        Self {
            symbol: e.symbol,
            file: e.file,
            line: e.line,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hop2SliceDto {
    pub callers: Vec<EdgeNodeRefDto>,
    pub callees: Vec<EdgeNodeRefDto>,
    pub imported_by: Vec<EdgeNodeRefDto>,
}

impl From<Hop2Slice> for Hop2SliceDto {
    fn from(h: Hop2Slice) -> Self {
        Self {
            callers: h.callers.into_iter().map(EdgeNodeRefDto::from).collect(),
            callees: h.callees.into_iter().map(EdgeNodeRefDto::from).collect(),
            imported_by: h
                .imported_by
                .into_iter()
                .map(EdgeNodeRefDto::from)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouplingMetricsDto {
    pub fan_in: usize,
    pub fan_out: usize,
}

impl From<CouplingMetrics> for CouplingMetricsDto {
    fn from(c: CouplingMetrics) -> Self {
        Self {
            fan_in: c.fan_in,
            fan_out: c.fan_out,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GraphSliceDto {
    pub target: String,
    pub matches: Vec<SymbolMatchDto>,
    pub callers: Vec<EdgeNodeRefDto>,
    pub callees: Vec<EdgeNodeRefDto>,
    pub imports: Vec<EdgeNodeRefDto>,
    pub imported_by: Vec<EdgeNodeRefDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hop2: Option<Hop2SliceDto>,
    pub locks: Vec<LockDto>,
    pub coupling: CouplingMetricsDto,
    pub truncated: bool,
}

impl From<GraphSlice> for GraphSliceDto {
    fn from(gs: GraphSlice) -> Self {
        Self {
            target: gs.target,
            matches: gs.matches.into_iter().map(SymbolMatchDto::from).collect(),
            callers: gs.callers.into_iter().map(EdgeNodeRefDto::from).collect(),
            callees: gs.callees.into_iter().map(EdgeNodeRefDto::from).collect(),
            imports: gs.imports.into_iter().map(EdgeNodeRefDto::from).collect(),
            imported_by: gs
                .imported_by
                .into_iter()
                .map(EdgeNodeRefDto::from)
                .collect(),
            hop2: gs.hop2.map(Hop2SliceDto::from),
            locks: gs.locks.into_iter().map(LockDto::from).collect(),
            coupling: CouplingMetricsDto::from(gs.coupling),
            truncated: gs.truncated,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffLineDto {
    pub kind: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffHunkDto {
    pub header: String,
    pub lines: Vec<DiffLineDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffFileDto {
    pub path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub hunks: Vec<DiffHunkDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffPayloadDto {
    pub task_id: String,
    pub branch_name: Option<String>,
    pub base_branch: String,
    pub raw_diff: String,
    pub diff_summary: String,
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
    pub files: Vec<DiffFileDto>,
    pub lock_violations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PetDto {
    pub name: String,
    pub xp: u64,
    pub level: u32,
    pub xp_for_next_level: u64,
    pub happiness: u8,
    pub hunger: u8,
    pub hat_index: usize,
    pub hat_id: String,
    pub hat_emoji: String,
    pub unlocked_hat_count: usize,
    pub tasks_celebrated: u64,
    pub last_interaction_ms: i64,
}

impl From<PetState> for PetDto {
    fn from(p: PetState) -> Self {
        let xp_for_next_level = p.xp_for_next_level();
        let unlocked_hat_count = p.unlocked_hat_count();
        let (hat_id, hat_emoji) = p.current_hat();
        Self {
            name: p.name,
            xp: p.xp,
            level: p.level,
            xp_for_next_level,
            happiness: p.happiness,
            hunger: p.hunger,
            hat_index: p.hat_index,
            hat_id: hat_id.to_string(),
            hat_emoji: hat_emoji.to_string(),
            unlocked_hat_count,
            tasks_celebrated: p.tasks_celebrated,
            last_interaction_ms: p.last_interaction_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectEntryDto {
    pub repo_hash: String,
    pub path: String,
    pub name: String,
    pub mode: String,
    pub last_opened_ms: i64,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CollisionAlertDto {
    pub task_a: String,
    pub task_b: String,
    pub file: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowConfigDto {
    pub review_mode: String,
    pub merge_policy: String,
    pub max_parallel_workers: usize,
    pub preferred_llms: Vec<String>,
    pub test_command: String,
    pub project_notes: String,
    /// "block" or "warn".
    pub security_policy: String,
}

impl From<WorkflowConfig> for WorkflowConfigDto {
    fn from(c: WorkflowConfig) -> Self {
        Self {
            review_mode: c.review_mode,
            merge_policy: c.merge_policy,
            max_parallel_workers: c.max_parallel_workers,
            preferred_llms: c.preferred_llms,
            test_command: c.test_command,
            project_notes: c.project_notes,
            security_policy: c.security_policy,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MastermindDocDto {
    pub revision: u64,
    pub updated_by_session_id: Option<String>,
    pub updated_by_model: Option<String>,
    pub updated_at: i64,
    pub project_goal: String,
    pub architecture_overview: String,
    pub decisions: Vec<String>,
    pub conventions: Vec<String>,
    pub dispatch_mode: String,
    pub current_phase: String,
    pub completed_summary: String,
    pub open_questions: Vec<String>,
    pub next_steps: Vec<String>,
    pub risks_and_constraints: Vec<String>,
    pub takeover_notes: String,
}

impl From<MastermindDoc> for MastermindDocDto {
    fn from(d: MastermindDoc) -> Self {
        Self {
            revision: d.revision,
            updated_by_session_id: d.updated_by_session_id,
            updated_by_model: d.updated_by_model,
            updated_at: d.updated_at,
            project_goal: d.project_goal,
            architecture_overview: d.architecture_overview,
            decisions: d.decisions,
            conventions: d.conventions,
            dispatch_mode: d.dispatch_mode,
            current_phase: d.current_phase,
            completed_summary: d.completed_summary,
            open_questions: d.open_questions,
            next_steps: d.next_steps,
            risks_and_constraints: d.risks_and_constraints,
            takeover_notes: d.takeover_notes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MastermindLogEntryDto {
    pub entry_id: i64,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub event_kind: String,
    pub from_session_id: Option<String>,
    pub from_model: Option<String>,
    pub summary: String,
    pub doc_revision: u64,
    pub created_at: i64,
}

impl From<MastermindLogEntry> for MastermindLogEntryDto {
    fn from(e: MastermindLogEntry) -> Self {
        Self {
            entry_id: e.entry_id,
            session_id: e.session_id,
            model: e.model,
            event_kind: e.event_kind,
            from_session_id: e.from_session_id,
            from_model: e.from_model,
            summary: e.summary,
            doc_revision: e.doc_revision,
            created_at: e.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TakeoverRequestDto {
    pub request_id: i64,
    pub challenger_session_id: String,
    pub challenger_client: String,
    pub challenger_model: String,
    pub current_session_id: String,
    pub current_client: String,
    pub current_model: Option<String>,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

impl From<TakeoverRequest> for TakeoverRequestDto {
    fn from(r: TakeoverRequest) -> Self {
        Self {
            request_id: r.request_id,
            challenger_session_id: r.challenger_session_id,
            challenger_client: r.challenger_client,
            challenger_model: r.challenger_model,
            current_session_id: r.current_session_id,
            current_client: r.current_client,
            current_model: r.current_model,
            reason: r.reason,
            status: r.status,
            created_at: r.created_at,
            decided_at: r.decided_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanDto {
    pub plan_id: String,
    pub title: String,
    pub goal: String,
    pub status: String,
    pub blueprint_path: Option<String>,
    pub created_by_session_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
    pub total_tasks: usize,
    pub done_tasks: usize,
    pub in_progress_tasks: usize,
    pub review_tasks: usize,
    pub ready_tasks: usize,
    pub blocked_or_orphaned_tasks: usize,
    pub percent_done: u8,
}

impl From<PlanRecord> for PlanDto {
    fn from(p: PlanRecord) -> Self {
        Self {
            plan_id: p.plan_id,
            title: p.title,
            goal: p.goal,
            status: p.status,
            blueprint_path: p.blueprint_path,
            created_by_session_id: p.created_by_session_id,
            created_at: p.created_at,
            updated_at: p.updated_at,
            completed_at: p.completed_at,
            total_tasks: p.total_tasks,
            done_tasks: p.done_tasks,
            in_progress_tasks: p.in_progress_tasks,
            review_tasks: p.review_tasks,
            ready_tasks: p.ready_tasks,
            blocked_or_orphaned_tasks: p.blocked_or_orphaned_tasks,
            percent_done: p.percent_done,
        }
    }
}

/// What the Security view shows, and what Review shows about each task.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityDto {
    /// `None` until the first check.
    pub scanned_at: Option<i64>,
    pub files: usize,
    /// Open problems in the project, the ignored ones included.
    pub findings: Vec<SecurityFindingDto>,
    /// The same for tasks that are not merged yet, by task ID.
    pub task_findings: BTreeMap<String, Vec<SecurityFindingDto>>,
    /// Tasks waiting for review that an AI already looked at for security problems.
    pub reviewed_tasks: Vec<String>,
    pub fixed_count: usize,
    pub needs: Vec<String>,
    pub checks: Vec<SecurityCheckDto>,
    pub can_update_list: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityFindingDto {
    pub finding_id: String,
    pub source: String,
    /// "must_fix" or "should_fix".
    pub severity: String,
    pub title: String,
    pub why: String,
    pub fix: String,
    pub owasp: String,
    pub file_path: String,
    pub line: Option<i64>,
    /// The line of code, with secrets hidden.
    pub snippet: String,
    pub task_id: Option<String>,
    pub from_before: bool,
    pub ignored_reason: Option<String>,
}

impl From<Finding> for SecurityFindingDto {
    fn from(f: Finding) -> Self {
        Self {
            finding_id: f.finding_id,
            source: f.source,
            severity: f.severity.as_str().to_string(),
            title: f.title,
            why: f.why,
            fix: f.fix,
            owasp: f.owasp,
            file_path: f.file_path,
            line: f.line,
            snippet: f.snippet,
            task_id: f.task_id,
            from_before: f.from_before,
            ignored_reason: f.ignored_reason,
        }
    }
}

/// A person's choice to merge a task although these serious problems are open.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcceptRiskDto {
    pub reason: String,
    pub finding_ids: Vec<String>,
}

/// One line of "What was checked".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityCheckDto {
    pub id: String,
    pub title: String,
    /// "ok", "partial" or "none".
    pub state: String,
    pub detail: String,
}

impl From<CheckRow> for SecurityCheckDto {
    fn from(c: CheckRow) -> Self {
        Self { id: c.id, title: c.title, state: c.state, detail: c.detail }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesktopSnapshot {
    pub generated_at: i64,
    pub project_name: String,
    pub repo_root: String,
    pub repo_hash: String,
    pub store_mode: String,
    pub blueprint_path: Option<String>,
    pub blueprint_content: Option<String>,
    pub tasks: Vec<TaskDto>,
    pub sessions: Vec<SessionDto>,
    pub locks: Vec<LockDto>,
    pub waves: Vec<WaveDto>,
    pub radar_nodes: Vec<RadarNodeDto>,
    pub collisions: Vec<CollisionAlertDto>,
    pub counts: BTreeMap<String, usize>,
    pub pet: PetDto,
    pub workflow_config: WorkflowConfigDto,
    pub mastermind_doc: MastermindDocDto,
    pub mastermind_log: Vec<MastermindLogEntryDto>,
    pub pending_takeover: Option<TakeoverRequestDto>,
    pub projects: Vec<ProjectEntryDto>,
    pub plans: Vec<PlanDto>,
    pub active_plan_id: Option<String>,
    pub security: SecurityDto,
}

/// The grand map, with the page that draws it.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectMapDto {
    pub page: String,
    pub map: ProjectMap,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateCheckDto {
    pub current_version: String,
    pub latest_version: String,
    pub latest_tag: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub cli_asset_name: Option<String>,
    pub desktop_asset_name: Option<String>,
    pub desktop_download_url: Option<String>,
    pub auto_update_available: bool,
    pub auto_update_reason: Option<String>,
}

impl From<gary::core::update::UpdateCheck> for UpdateCheckDto {
    fn from(c: gary::core::update::UpdateCheck) -> Self {
        Self {
            current_version: c.current_version,
            latest_version: c.latest_version,
            latest_tag: c.latest_tag,
            update_available: c.update_available,
            release_url: c.release_url,
            release_notes: c.release_notes,
            published_at: c.published_at,
            cli_asset_name: c.cli_asset_name,
            desktop_asset_name: c.desktop_asset_name,
            desktop_download_url: c.desktop_download_url,
            auto_update_available: false,
            auto_update_reason: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateProgressDto {
    pub stage: String,
    pub message: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliUpdateResultDto {
    pub previous_version: String,
    pub new_version: String,
    pub installed_path: String,
    pub sha256_verified: bool,
    pub already_up_to_date: bool,
    pub skills_refreshed: bool,
    pub note: Option<String>,
}
