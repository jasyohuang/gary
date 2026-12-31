/** Shared IPC Data Transfer Objects mirrored 1:1 with `desktop/src-tauri/src/types.rs`. */

export type TaskStatus =
  | "ready"
  | "in_progress"
  | "review"
  | "done"
  | "orphaned";

export type SessionRole = "unassigned" | "mastermind" | "worker";

export type WaveMode = "parallel" | "serial";

export type CollisionSeverity = "red" | "amber";

export type StoreMode = "local" | "global";

export type DiffLineKind = "context" | "add" | "remove" | "hunk" | "header";

export type DiffFileStatus = "added" | "modified" | "deleted" | "renamed";

export interface AttemptDto {
  attempt_id: number;
  task_id: string;
  session_id: string | null;
  model: string | null;
  outcome: string;
  summary: string;
  error_log: string | null;
  rejected_approach: string | null;
  diff_summary: string | null;
  created_at: number;
}

export interface TaskDto {
  task_id: string;
  title: string;
  spec: string;
  acceptance_criteria: string;
  status: TaskStatus | string;
  depends_on: string[];
  modules: string[];
  assigned_session_id: string | null;
  worktree_path: string | null;
  branch_name: string | null;
  priority: number;
  wave: number;
  attempts: AttemptDto[];
  created_at: number;
  updated_at: number;
  plan_id: string | null;
  complexity?: string | null;
  recommended_model?: string | null;
  /** Unmerged tasks changing the same files, which this task should wait for. */
  overlaps_with?: string[];
}

export interface PlanDto {
  plan_id: string;
  title: string;
  goal: string;
  status: "active" | "completed" | "archived" | string;
  blueprint_path: string | null;
  created_by_session_id: string | null;
  created_at: number;
  updated_at: number;
  completed_at: number | null;
  total_tasks: number;
  done_tasks: number;
  in_progress_tasks: number;
  review_tasks: number;
  ready_tasks: number;
  blocked_or_orphaned_tasks: number;
  percent_done: number;
}

export interface SessionDto {
  session_id: string;
  client_name: string;
  client_version: string;
  model: string | null;
  pid: number;
  ppid: number;
  role: SessionRole | string;
  status: string;
  current_task_id: string | null;
  started_at: number;
  last_seen: number;
  proc_start_time: number | null;
  is_alive: boolean;
  last_completed_task_id: string | null;
  completed_tasks_count: number;
}

export interface LockDto {
  lock_id: number;
  module_path: string;
  owner_session_id: string | null;
  task_id: string | null;
  locked_by: string;
  reason: string;
  expires_at: number | null;
  created_at: number | null;
}

export interface ModuleOverlapDto {
  task_a: string;
  task_b: string;
  modules: string[];
}

export interface WaveDto {
  wave_number: number;
  mode: WaveMode | string;
  task_ids: string[];
  blocked_by_waves: number[];
  overlaps?: ModuleOverlapDto[];
}

export interface StarterPromptDto {
  task_id: string;
  title: string;
  wave: number;
  execution_mode: WaveMode | string;
  can_start_now: boolean;
  depends_on: string[];
  complexity?: string | null;
  recommended_model?: string | null;
  prompt_text: string;
}

export interface RadarNodeDto {
  key: string;
  name: string;
  file_path: string;
  is_dir: boolean;
  depth: number;
  language: string | null;
  fan_in: number;
  fan_out: number;
  node_count: number;
  active_touches: number;
  touching_tasks: string[];
  lock: LockDto | null;
  collision: CollisionSeverity | null;
  file_count: number;
  indexed_at: number | null;
}

export interface SymbolMatchDto {
  symbol: string;
  kind: string;
  file: string;
  start_line: number;
  end_line: number;
  signature?: string;
}

export interface EdgeNodeRefDto {
  symbol: string;
  file: string;
  line: number;
}

export interface Hop2SliceDto {
  callers: EdgeNodeRefDto[];
  callees: EdgeNodeRefDto[];
  imported_by: EdgeNodeRefDto[];
}

export interface CouplingMetricsDto {
  fan_in: number;
  fan_out: number;
}

export interface GraphSliceDto {
  target: string;
  matches: SymbolMatchDto[];
  callers: EdgeNodeRefDto[];
  callees: EdgeNodeRefDto[];
  imports: EdgeNodeRefDto[];
  imported_by: EdgeNodeRefDto[];
  hop2?: Hop2SliceDto | null;
  locks: LockDto[];
  coupling: CouplingMetricsDto;
  truncated: boolean;
}

export interface DiffLineDto {
  kind: DiffLineKind | string;
  old_line: number | null;
  new_line: number | null;
  content: string;
}

export interface DiffHunkDto {
  header: string;
  lines: DiffLineDto[];
}

export interface DiffFileDto {
  path: string;
  status: DiffFileStatus | string;
  additions: number;
  deletions: number;
  hunks: DiffHunkDto[];
}

export interface DiffPayloadDto {
  task_id: string;
  branch_name: string | null;
  base_branch: string;
  raw_diff: string;
  diff_summary: string;
  files_changed: number;
  insertions: number;
  deletions: number;
  files: DiffFileDto[];
  lock_violations: string[];
}

export interface PetDto {
  name: string;
  xp: number;
  level: number;
  xp_for_next_level: number;
  happiness: number;
  hunger: number;
  hat_index: number;
  hat_id: string;
  hat_emoji: string;
  unlocked_hat_count: number;
  tasks_celebrated: number;
  last_interaction_ms: number;
}

export interface ProjectEntryDto {
  repo_hash: string;
  path: string;
  name: string;
  mode: StoreMode | string;
  last_opened_ms: number;
  is_active: boolean;
}

export interface CollisionAlertDto {
  task_a: string;
  task_b: string;
  file: string;
  severity: CollisionSeverity | string;
}

export interface WorkflowConfigDto {
  review_mode: string;
  merge_policy: string;
  max_parallel_workers: number;
  preferred_llms: string[];
  test_command: string;
  project_notes: string;
  security_policy: "block" | "warn" | string;
}

export interface MastermindDocDto {
  revision: number;
  updated_by_session_id: string | null;
  updated_by_model: string | null;
  updated_at: number;
  project_goal: string;
  architecture_overview: string;
  decisions: string[];
  conventions: string[];
  dispatch_mode: string;
  current_phase: string;
  completed_summary: string;
  open_questions: string[];
  next_steps: string[];
  risks_and_constraints: string[];
  takeover_notes: string;
}

export interface MastermindLogEntryDto {
  entry_id: number;
  session_id: string | null;
  model: string | null;
  event_kind: string;
  from_session_id: string | null;
  from_model: string | null;
  summary: string;
  doc_revision: number;
  created_at: number;
}

export interface TakeoverRequestDto {
  request_id: number;
  challenger_session_id: string;
  challenger_client: string;
  challenger_model: string;
  current_session_id: string;
  current_client: string;
  current_model: string | null;
  reason: string;
  status: string;
  created_at: number;
  decided_at: number | null;
}

export interface SecurityFindingDto {
  finding_id: string;
  source: string;
  severity: "must_fix" | "should_fix" | string;
  title: string;
  why: string;
  fix: string;
  owasp: string;
  file_path: string;
  line: number | null;
  snippet: string;
  task_id: string | null;
  from_before: boolean;
  ignored_reason: string | null;
}

export interface SecurityCheckDto {
  id: string;
  title: string;
  state: "ok" | "partial" | "none" | string;
  detail: string;
}

export interface AcceptRiskDto {
  reason: string;
  finding_ids: string[];
}

export interface SecurityDto {
  scanned_at: number | null;
  files: number;
  findings: SecurityFindingDto[];
  task_findings: Record<string, SecurityFindingDto[]>;
  reviewed_tasks: string[];
  fixed_count: number;
  needs: string[];
  checks: SecurityCheckDto[];
  can_update_list: boolean;
}

export interface DesktopSnapshot {
  generated_at: number;
  project_name: string;
  repo_root: string;
  repo_hash: string;
  store_mode: StoreMode | string;
  blueprint_path: string | null;
  blueprint_content: string | null;
  tasks: TaskDto[];
  sessions: SessionDto[];
  locks: LockDto[];
  waves: WaveDto[];
  radar_nodes: RadarNodeDto[];
  collisions: CollisionAlertDto[];
  counts: Record<string, number>;
  pet: PetDto;
  workflow_config: WorkflowConfigDto;
  mastermind_doc: MastermindDocDto;
  mastermind_log: MastermindLogEntryDto[];
  pending_takeover: TakeoverRequestDto | null;
  projects: ProjectEntryDto[];
  plans: PlanDto[];
  active_plan_id: string | null;
  security: SecurityDto;
}

export interface ProjectMapDto {
  page: string;
  /** Drawn by `page`; the app only passes it on. */
  map: unknown;
}

export interface UpdateCheckDto {
  current_version: string;
  latest_version: string;
  latest_tag: string;
  update_available: boolean;
  release_url: string;
  release_notes: string;
  published_at: string | null;
  cli_asset_name: string | null;
  desktop_asset_name: string | null;
  desktop_download_url: string | null;
  auto_update_available: boolean;
  auto_update_reason: string | null;
}

export interface UpdateProgressDto {
  stage: "checking" | "updating_cli" | "downloading" | "installing" | "restarting";
  message: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
}

export interface CliUpdateResultDto {
  previous_version: string;
  new_version: string;
  installed_path: string;
  sha256_verified: boolean;
  already_up_to_date: boolean;
  skills_refreshed: boolean;
  note: string | null;
}
