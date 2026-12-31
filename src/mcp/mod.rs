#![deny(clippy::print_stdout, clippy::print_stderr)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, InitializeRequestParams, InitializeResult,
    ServerCapabilities, ServerConfig,
};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::{NotificationContext, RequestContext, RoleServer, ServiceExt};
use rmcp::{ErrorData as McpError, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;

use crate::core::brief;
use crate::core::liveness;
use crate::core::locks;
use crate::core::mastermind::MastermindDocPatch;
use crate::core::sessions::{self, RegisterOutcome, Role, TakeoverRequest};
use crate::core::tasks::{self, LockInput, PlanSpec, TaskInput};
use crate::graph;
use crate::security::store::AiFinding;
use crate::store::Store;
use crate::store::paths::{self, ProjectPaths, StoreMode};

struct McpState {
    stores: HashMap<PathBuf, Store>,
    session_repos: HashMap<String, PathBuf>,
    default_repo: Option<PathBuf>,
    default_session_registered: bool,
}

struct McpContext {
    default_session_id: String,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
    initial_repo: PathBuf,
    client_info: Mutex<(String, String)>,
    state: Arc<Mutex<McpState>>,
}

enum SessionHint {
    Any,
    Mastermind,
    Worker { task_id: Option<String> },
}

#[derive(Clone)]
pub struct GaryServer {
    tool_router: ToolRouter<Self>,
    ctx: Arc<McpContext>,
}

enum RegAction {
    NoProject,
    Immediate(String),
    WaitTakeover {
        paths: ProjectPaths,
        req: Box<TakeoverRequest>,
        sid: String,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RegisterSessionParams {
    /// Session role: "mastermind" or "worker"
    pub role: String,
    /// Underlying LLM model identifier (e.g. "claude-sonnet-4-6", "gpt-5.3-codex")
    pub model: String,
    /// Request takeover of the single Mastermind lease if another live session holds it (requires user confirmation in gary tui)
    pub force_takeover: Option<bool>,
    /// Optional reason displayed to the user in gary tui when requesting a Mastermind overtake
    pub reason: Option<String>,
    /// Optional absolute path to the target git repository/workspace (binds or switches this session to that project)
    pub repo_path: Option<String>,
    /// Optional existing session_id to re-register/update; omit to obtain a unique session_id for this conversation
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryGraphParams {
    /// File path, suffix, or symbol name to inspect
    pub target: String,
    /// Traversal depth: 1 (default) or 2 (blast radius)
    pub depth: Option<u8>,
    /// Optional session_id returned by register_session (recommended when sharing one MCP process across conversations)
    pub session_id: Option<String>,
    /// Optional repository path override
    pub repo_path: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct MastermindDocPatchParam {
    /// High-level goal and deliverables for the project
    pub project_goal: Option<String>,
    /// Key modules, data flows, and architectural boundaries
    pub architecture_overview: Option<String>,
    /// Settled technical/user decisions so the next Mastermind does not re-ask them
    pub decisions: Option<Vec<String>>,
    /// Coding style, invariants, and repo rules
    pub conventions: Option<Vec<String>>,
    /// User's chosen dispatch mode: "individual_prompts" or "subthreads"
    pub dispatch_mode: Option<String>,
    /// Current wave or milestone phase
    pub current_phase: Option<String>,
    /// Concise summary of work completed and verified so far
    pub completed_summary: Option<String>,
    /// Unresolved questions or blockers requiring user input
    pub open_questions: Option<Vec<String>>,
    /// Exact ordered next actions for whoever holds Mastermind next
    pub next_steps: Option<Vec<String>>,
    /// Known pitfalls, locked interfaces, or hard constraints
    pub risks_and_constraints: Option<Vec<String>>,
    /// Direct handoff note when approaching token/context limit
    pub takeover_notes: Option<String>,
}

impl From<MastermindDocPatchParam> for MastermindDocPatch {
    fn from(p: MastermindDocPatchParam) -> Self {
        Self {
            project_goal: p.project_goal,
            architecture_overview: p.architecture_overview,
            decisions: p.decisions,
            conventions: p.conventions,
            dispatch_mode: p.dispatch_mode,
            current_phase: p.current_phase,
            completed_summary: p.completed_summary,
            open_questions: p.open_questions,
            next_steps: p.next_steps,
            risks_and_constraints: p.risks_and_constraints,
            takeover_notes: p.takeover_notes,
        }
    }
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SyncStateParams {
    /// Session ID returned by register_session (required when multiple conversations share one MCP server process)
    pub session_id: Option<String>,
    /// Optional partial update to persistent Mastermind continuity documentation
    pub checkpoint: Option<MastermindDocPatchParam>,
    /// Short summary recorded in mastermind_log when saving a checkpoint or handoff
    pub checkpoint_summary: Option<String>,
    /// Set true when logging a pre-takeover handoff (e.g., running low on tokens/context)
    pub handoff: Option<bool>,
    /// Set true to force returning the full mastermind_doc even if its revision is unchanged since last sync
    pub full_doc: Option<bool>,
    /// Optional module paths whose mastermind locks (shared or tied to a task) to release, spelled as in active_locks. All or nothing: a human lock or a path without an active mastermind lock fails the whole call and nothing is released or saved
    pub release_locks: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TaskInputParam {
    pub task_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub spec: String,
    #[serde(default)]
    pub acceptance_criteria: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub modules: Vec<String>,
    pub priority: Option<i64>,
    /// Optional routing complexity: "low", "medium", or "high"
    pub complexity: Option<String>,
    /// Optional recommended worker model/tier hint (e.g. "haiku", "flash", "codex", "opus")
    pub recommended_model: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LockInputParam {
    pub module_path: String,
    pub reason: String,
    pub task_id: Option<String>,
    pub expires_in_minutes: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlanTasksParams {
    /// Tasks to create or update in the DAG
    pub tasks: Vec<TaskInputParam>,
    /// Optional module locks to acquire before workers begin
    pub locks: Option<Vec<LockInputParam>>,
    /// Optional persistent Mastermind continuity doc patch saved atomically with this plan
    pub mastermind_doc: Option<MastermindDocPatchParam>,
    /// Optional target plan ID (e.g. "P002"); omit to use the active plan or auto-create a new plan when previous plans are complete
    pub plan_id: Option<String>,
    /// Optional short title when creating or updating a development plan
    pub plan_title: Option<String>,
    /// Optional high-level goal for this specific development plan
    pub plan_goal: Option<String>,
    /// Set true to force creation of a brand-new separate development plan even if an active plan exists
    pub new_plan: Option<bool>,
    /// Session ID returned by register_session (required when multiple conversations share one MCP server process)
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClaimTaskParams {
    /// Optional explicit task_id; if omitted, claims highest-priority unblocked ready/orphaned task
    pub task_id: Option<String>,
    /// Session ID returned by register_session (required when multiple worker conversations share one MCP server process)
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LogCheckpointParams {
    pub task_id: String,
    /// One of: "checkpoint", "failed", "abandoned"
    pub outcome: String,
    pub summary: String,
    pub error_log: Option<String>,
    pub rejected_approach: Option<String>,
    /// Session ID returned by register_session
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SecurityFindingInput {
    /// The problem in a few plain words, e.g. "Any signed-in user can read other users' orders"
    pub title: String,
    /// "must_fix" (someone could steal, change or destroy data; blocks the merge) or "should_fix"
    pub severity: String,
    pub file_path: String,
    pub line: Option<i64>,
    /// How it can be misused, and how to fix it
    pub detail: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SubmitOrReviewParams {
    pub task_id: String,
    /// Worker: "submit"; Mastermind: "security_review", "approve" or "reject"
    pub action: String,
    pub notes: Option<String>,
    /// For "security_review": the security problems you found in the task's changes. An empty list means you looked and found none.
    pub security_findings: Option<Vec<SecurityFindingInput>>,
    /// Session ID returned by register_session
    pub session_id: Option<String>,
}

#[tool_router]
impl GaryServer {
    pub fn new(initial_repo: PathBuf) -> Self {
        let pid = std::process::id();
        let ppid = current_ppid();
        let proc_start_time = liveness::current_proc_start_time(pid);
        let ctx = Arc::new(McpContext {
            default_session_id: uuid::Uuid::new_v4().to_string(),
            pid,
            ppid,
            proc_start_time,
            initial_repo,
            client_info: Mutex::new(("unknown".to_string(), "0".to_string())),
            state: Arc::new(Mutex::new(McpState {
                stores: HashMap::new(),
                session_repos: HashMap::new(),
                default_repo: None,
                default_session_registered: false,
            })),
        });
        Self {
            tool_router: Self::tool_router(),
            ctx,
        }
    }

    async fn run_with_session<F, R>(
        &self,
        req_sid: Option<String>,
        req_repo: Option<String>,
        hint: SessionHint,
        f: F,
    ) -> Result<CallToolResult, McpError>
    where
        F: FnOnce(&mut Store, &str) -> anyhow::Result<R> + Send + 'static,
        R: serde::Serialize + Send + 'static,
    {
        let state_arc = Arc::clone(&self.ctx.state);
        let default_sid = self.ctx.default_session_id.clone();
        let initial_repo = self.ctx.initial_repo.clone();
        let pid = self.ctx.pid;
        let ppid = self.ctx.ppid;
        let proc_start_time = self.ctx.proc_start_time;
        let (client_name, client_version) = self
            .ctx
            .client_info
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| ("unknown".to_string(), "0".to_string()));

        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Option<String>> {
            let mut state = state_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("MCP state mutex poisoned"))?;

            let req_sid = normalize_opt(req_sid);
            let req_repo = normalize_opt(req_repo);

            let (repo_root, resolved_sid) = if let Some(explicit_sid) = req_sid {
                let root = if let Some(rp) = req_repo {
                    resolve_explicit_repo(&mut state, &rp)?
                } else if let Some(mapped) = state.session_repos.get(&explicit_sid).cloned() {
                    mapped
                } else if let Some(def) = state.default_repo.clone() {
                    def
                } else if let Ok(r) = ensure_store_in_state(&mut state, &initial_repo) {
                    r
                } else {
                    return Ok(None);
                };

                if let Some(store) = state.stores.get(&root)
                    && sessions::get_session(&store.conn, &explicit_sid)?.is_some()
                {
                    state
                        .session_repos
                        .entry(explicit_sid.clone())
                        .or_insert_with(|| root.clone());
                }
                (root, explicit_sid)
            } else {
                let root = if let Some(rp) = req_repo {
                    resolve_explicit_repo(&mut state, &rp)?
                } else if let Some(def) = state.default_repo.clone() {
                    def
                } else if let Ok(r) = ensure_store_in_state(&mut state, &initial_repo) {
                    if let Some(store) = state.stores.get_mut(&r)
                        && sessions::get_session(&store.conn, &default_sid)?.is_none()
                    {
                        let _ = sessions::create_session(
                            store,
                            &default_sid,
                            &client_name,
                            &client_version,
                            pid,
                            ppid,
                            proc_start_time,
                        );
                    }
                    state
                        .session_repos
                        .insert(default_sid.clone(), r.clone());
                    state.default_repo = Some(r.clone());
                    r
                } else {
                    return Ok(None);
                };

                let mut owned_sids: Vec<String> = state
                    .session_repos
                    .iter()
                    .filter_map(|(sid, r)| if r == &root { Some(sid.clone()) } else { None })
                    .collect();
                owned_sids.sort();

                let picked = if owned_sids.is_empty() {
                    if let Some(store) = state.stores.get_mut(&root)
                        && sessions::get_session(&store.conn, &default_sid)?.is_none()
                    {
                        let _ = sessions::create_session(
                            store,
                            &default_sid,
                            &client_name,
                            &client_version,
                            pid,
                            ppid,
                            proc_start_time,
                        );
                    }
                    state
                        .session_repos
                        .insert(default_sid.clone(), root.clone());
                    default_sid
                } else if owned_sids.len() == 1 {
                    owned_sids.remove(0)
                } else {
                    let store = state
                        .stores
                        .get(&root)
                        .ok_or_else(|| anyhow::anyhow!("store missing for {}", root.display()))?;
                    disambiguate_shared_session(store, &owned_sids, hint)?
                };
                (root, picked)
            };

            let store = state
                .stores
                .get_mut(&repo_root)
                .ok_or_else(|| anyhow::anyhow!("store missing for {}", repo_root.display()))?;
            let _ = sessions::touch(store, &resolved_sid);
            let out = f(store, &resolved_sid)?;
            let json = serde_json::to_string(&out)?;
            Ok(Some(json))
        })
        .await
        .map_err(|e| McpError::internal_error(format!("worker join error: {e}"), None))?;

        match res {
            Ok(Some(json)) => Ok(CallToolResult::success(vec![ContentBlock::text(json)])),
            Ok(None) => Ok(CallToolResult::error(vec![ContentBlock::text(
                "no project resolved; pass repo_path=\"/absolute/path/to/repo\" to register_session, or start gary mcp inside a git repository",
            )])),
            Err(e) => Ok(CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))])),
        }
    }

    #[tool(description = "Register this conversation as mastermind (exclusive lease) or worker and bind to repo_path. If another live mastermind holds the lease and is already done (plan complete or handoff logged), handover confirmation pops up automatically in gary tui and the G.A.R.Y. Desktop App even without force_takeover=true. Always returns a unique session_id.")]
    async fn register_session(
        &self,
        Parameters(p): Parameters<RegisterSessionParams>,
    ) -> Result<CallToolResult, McpError> {
        let state_arc = Arc::clone(&self.ctx.state);
        let default_sid = self.ctx.default_session_id.clone();
        let initial_repo = self.ctx.initial_repo.clone();
        let pid = self.ctx.pid;
        let ppid = self.ctx.ppid;
        let proc_start_time = self.ctx.proc_start_time;
        let (client_name, client_version) = self
            .ctx
            .client_info
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| ("unknown".to_string(), "0".to_string()));

        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<RegAction> {
            let mut state = state_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("MCP state mutex poisoned"))?;

            let req_sid = normalize_opt(p.session_id);
            let req_repo = normalize_opt(p.repo_path);

            let target_root = if let Some(rp) = req_repo {
                resolve_explicit_repo(&mut state, &rp)?
            } else if let Some(ref explicit_sid) = req_sid
                && let Some(mapped) = state.session_repos.get(explicit_sid).cloned()
            {
                mapped
            } else if let Some(def) = state.default_repo.clone() {
                def
            } else if let Ok(r) = ensure_store_in_state(&mut state, &initial_repo) {
                r
            } else {
                return Ok(RegAction::NoProject);
            };

            let (sid, created_fresh_row) = if let Some(explicit_sid) = req_sid {
                let store = state.stores.get_mut(&target_root).ok_or_else(|| {
                    anyhow::anyhow!("store missing for {}", target_root.display())
                })?;
                let created = if sessions::get_session(&store.conn, &explicit_sid)?.is_none() {
                    sessions::create_session(
                        store,
                        &explicit_sid,
                        &client_name,
                        &client_version,
                        pid,
                        ppid,
                        proc_start_time,
                    )?;
                    true
                } else {
                    false
                };
                (explicit_sid, created)
            } else if !state.default_session_registered {
                if let Some(prev_root) = state.session_repos.get(&default_sid).cloned()
                    && prev_root != target_root
                    && let Some(old_store) = state.stores.get_mut(&prev_root)
                {
                    let _ = old_store.conn.execute(
                        "DELETE FROM sessions WHERE session_id = ?1 AND role = 'unassigned'",
                        [&default_sid],
                    );
                }
                let store = state.stores.get_mut(&target_root).ok_or_else(|| {
                    anyhow::anyhow!("store missing for {}", target_root.display())
                })?;
                if sessions::get_session(&store.conn, &default_sid)?.is_none() {
                    sessions::create_session(
                        store,
                        &default_sid,
                        &client_name,
                        &client_version,
                        pid,
                        ppid,
                        proc_start_time,
                    )?;
                }
                (default_sid.clone(), false)
            } else {
                // Another conversation on this shared MCP process is registering:
                // allocate a brand-new session_id instead of overwriting the existing session!
                let fresh_sid = uuid::Uuid::new_v4().to_string();
                let store = state.stores.get_mut(&target_root).ok_or_else(|| {
                    anyhow::anyhow!("store missing for {}", target_root.display())
                })?;
                sessions::create_session(
                    store,
                    &fresh_sid,
                    &client_name,
                    &client_version,
                    pid,
                    ppid,
                    proc_start_time,
                )?;
                (fresh_sid, true)
            };

            let role: Role = match p.role.parse() {
                Ok(r) => r,
                Err(e) => {
                    if created_fresh_row && let Some(store) = state.stores.get_mut(&target_root) {
                        let _ = store.conn.execute(
                            "DELETE FROM sessions WHERE session_id = ?1 AND role = 'unassigned'",
                            [&sid],
                        );
                    }
                    return Err(e);
                }
            };

            let (reg_res, paths) = {
                let store = state.stores.get_mut(&target_root).ok_or_else(|| {
                    anyhow::anyhow!("store missing for {}", target_root.display())
                })?;
                let paths = store.paths.clone();
                let out = sessions::register_with_tui_gate(
                    store,
                    &sid,
                    role,
                    &p.model,
                    p.force_takeover.unwrap_or(false),
                    p.reason.as_deref(),
                );
                (out, paths)
            };

            match reg_res {
                Ok(RegisterOutcome::Registered(rec)) => {
                    state.session_repos.insert(sid.clone(), target_root.clone());
                    if state.default_repo.is_none() {
                        state.default_repo = Some(target_root);
                    }
                    if sid == default_sid {
                        state.default_session_registered = true;
                    }
                    let json = serde_json::to_string(&rec)?;
                    Ok(RegAction::Immediate(json))
                }
                Ok(RegisterOutcome::PendingTakeover(req)) => {
                    // Keep challenger session mapped & alive while awaiting TUI confirmation.
                    state.session_repos.insert(sid.clone(), target_root.clone());
                    if state.default_repo.is_none() {
                        state.default_repo = Some(target_root);
                    }
                    if sid == default_sid {
                        state.default_session_registered = true;
                    }
                    Ok(RegAction::WaitTakeover {
                        paths,
                        req: Box::new(req),
                        sid,
                    })
                }
                Err(e) => {
                    if created_fresh_row && let Some(store) = state.stores.get_mut(&target_root) {
                        let _ = store.conn.execute(
                            "DELETE FROM sessions WHERE session_id = ?1 AND role = 'unassigned'",
                            [&sid],
                        );
                    }
                    Err(e)
                }
            }
        })
        .await
        .map_err(|e| McpError::internal_error(format!("worker join error: {e}"), None))?;

        match res {
            Ok(RegAction::NoProject) => Ok(CallToolResult::error(vec![ContentBlock::text(
                "no project resolved; pass repo_path=\"/absolute/path/to/repo\" to register_session, or start gary mcp inside a git repository",
            )])),
            Ok(RegAction::Immediate(json)) => {
                Ok(CallToolResult::success(vec![ContentBlock::text(json)]))
            }
            Ok(RegAction::WaitTakeover { paths, req, sid }) => {
                wait_for_takeover_confirmation(paths, *req, sid).await
            }
            Err(e) => Ok(CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))])),
        }
    }

    #[tool(description = "Query 1-2 hop callers, callees, imports, symbol signatures, coupling, and active locks around a file or symbol. Pass target=\"overview\" for a zero-token repo map (languages, dirs, manifests, docs, detected test commands, and top fan_in hubs).")]
    async fn query_graph(
        &self,
        Parameters(p): Parameters<QueryGraphParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_session(p.session_id, p.repo_path, SessionHint::Any, move |store, _sid| {
            let _ = graph::ensure_fresh(store, 30_000);
            let target_lower = p.target.trim().to_ascii_lowercase();
            if matches!(target_lower.as_str(), "overview" | "*" | "repo" | "architecture") {
                let ov = graph::overview::build_repo_overview(store)?;
                return serde_json::to_value(ov).map_err(Into::into);
            }
            let depth = p.depth.unwrap_or(1).clamp(1, 2);
            let slice = graph::query::query_graph(&store.conn, &p.target, depth)?;
            serde_json::to_value(slice).map_err(Into::into)
        })
        .await
    }

    #[tool(description = "Mastermind only: sync delta (tasks, failures, orphans, reviews, locks, waves), optionally save a continuity checkpoint/handoff or release mastermind module locks (release_locks), and return repo_overview on first sync plus living mastermind_doc (delta-omitted when unchanged unless full_doc=true).")]
    async fn sync_state(
        &self,
        Parameters(p): Parameters<SyncStateParams>,
    ) -> Result<CallToolResult, McpError> {
        let patch = p.checkpoint.map(MastermindDocPatch::from);
        let summary = p.checkpoint_summary;
        let handoff = p.handoff.unwrap_or(false);
        let full_doc = p.full_doc.unwrap_or(false);
        let release = p.release_locks;
        self.run_with_session(p.session_id, None, SessionHint::Mastermind, move |store, sid| {
            // Release before syncing: a refused release must not leave a checkpoint or handoff
            // behind, and active_locks below must show the result. The role check inside
            // sync_state_with_checkpoint would then come too late, so check it here as well.
            let released = match release {
                Some(paths) => {
                    sessions::require_role(&store.conn, sid, Role::Mastermind, "sync_state")?;
                    Some(locks::release_mastermind_locks(store, &paths)?)
                }
                None => None,
            };
            let res = tasks::sync_state_with_checkpoint(
                store,
                sid,
                patch.as_ref(),
                summary.as_deref(),
                handoff,
            )?;
            let mut val = serde_json::to_value(&res)?;
            if let Some(released) = released
                && let Some(obj) = val.as_object_mut()
            {
                obj.insert("released_locks".to_string(), serde_json::to_value(released)?);
            }
            if res.mastermind_doc_unchanged
                && !full_doc
                && let Some(obj) = val.as_object_mut()
            {
                let rev = res.mastermind_doc.revision;
                obj.remove("mastermind_doc");
                obj.insert("mastermind_doc_revision".to_string(), serde_json::json!(rev));
                let delta_log: Vec<_> = res
                    .mastermind_log
                    .into_iter()
                    .filter(|e| e.entry_id > res.last_seen_log_id)
                    .collect();
                obj.insert(
                    "mastermind_log".to_string(),
                    serde_json::to_value(delta_log)?,
                );
            }
            Ok(val)
        })
        .await
    }

    #[tool(description = "Mastermind only: create/update DAG tasks, dependencies, acceptance criteria, module locks, and optional mastermind_doc snapshot. Automatically creates a new separate plan when all prior plans are complete, or when new_plan=true.")]
    async fn plan_tasks(
        &self,
        Parameters(p): Parameters<PlanTasksParams>,
    ) -> Result<CallToolResult, McpError> {
        let doc_patch = p.mastermind_doc.map(MastermindDocPatch::from);
        let plan_spec = if p.plan_id.is_some()
            || p.plan_title.is_some()
            || p.plan_goal.is_some()
            || p.new_plan.unwrap_or(false)
        {
            Some(PlanSpec {
                plan_id: p.plan_id,
                plan_title: p.plan_title,
                plan_goal: p.plan_goal,
                new_plan: p.new_plan.unwrap_or(false),
            })
        } else {
            None
        };
        self.run_with_session(p.session_id, None, SessionHint::Mastermind, move |store, sid| {
            let task_inputs = p
                .tasks
                .into_iter()
                .map(|t| TaskInput {
                    task_id: t.task_id,
                    title: t.title,
                    spec: t.spec,
                    acceptance_criteria: t.acceptance_criteria,
                    depends_on: t.depends_on,
                    modules: t.modules,
                    priority: t.priority,
                    complexity: t.complexity,
                    recommended_model: t.recommended_model,
                })
                .collect();
            let lock_inputs = p
                .locks
                .unwrap_or_default()
                .into_iter()
                .map(|l| LockInput {
                    module_path: l.module_path,
                    reason: l.reason,
                    task_id: l.task_id,
                    expires_in_minutes: l.expires_in_minutes,
                })
                .collect();
            tasks::plan_tasks_with_options(
                store,
                sid,
                task_inputs,
                lock_inputs,
                doc_patch.as_ref(),
                plan_spec.as_ref(),
            )
        })
        .await
    }

    #[tool(description = "Worker only: claim requested or next unblocked ready/orphaned task, provision isolated worktree, and return CodeGraph slice + attempts history.")]
    async fn claim_task(
        &self,
        Parameters(p): Parameters<ClaimTaskParams>,
    ) -> Result<CallToolResult, McpError> {
        let task_hint = p.task_id.clone();
        self.run_with_session(
            p.session_id,
            None,
            SessionHint::Worker { task_id: task_hint },
            move |store, sid| tasks::claim_task(store, sid, p.task_id.as_deref()),
        )
        .await
    }

    #[tool(description = "Worker only: log incremental checkpoint, failure error_log, or dead-end rejected_approach for seamless model handoff.")]
    async fn log_checkpoint(
        &self,
        Parameters(p): Parameters<LogCheckpointParams>,
    ) -> Result<CallToolResult, McpError> {
        let task_hint = Some(p.task_id.clone());
        self.run_with_session(
            p.session_id,
            None,
            SessionHint::Worker { task_id: task_hint },
            move |store, sid| {
                let aid = tasks::log_checkpoint(
                    store,
                    sid,
                    &p.task_id,
                    &p.outcome,
                    &p.summary,
                    p.error_log.as_deref(),
                    p.rejected_approach.as_deref(),
                )?;
                Ok(serde_json::json!({ "attempt_id": aid, "task_id": p.task_id, "outcome": p.outcome }))
            },
        )
        .await
    }

    #[tool(description = "Role-split gate: workers call action='submit'; mastermind calls action='security_review' (record the security_findings of its review), 'approve' (only when merge_policy is mastermind_approve; otherwise a human approves in the Gate) or 'reject'.")]
    async fn submit_or_review(
        &self,
        Parameters(p): Parameters<SubmitOrReviewParams>,
    ) -> Result<CallToolResult, McpError> {
        let action_norm = p.action.trim().to_ascii_lowercase();
        let hint = match action_norm.as_str() {
            "submit" => SessionHint::Worker {
                task_id: Some(p.task_id.clone()),
            },
            "security_review" | "approve" | "reject" => SessionHint::Mastermind,
            _ => SessionHint::Any,
        };
        self.run_with_session(p.session_id, None, hint, move |store, sid| {
            if action_norm == "security_review" {
                let found: Vec<AiFinding> = p
                    .security_findings
                    .ok_or_else(|| anyhow::anyhow!("pass security_findings; an empty list means you looked and found none"))?
                    .into_iter()
                    .map(|f| AiFinding {
                        title: f.title,
                        severity: f.severity,
                        file_path: f.file_path,
                        line: f.line,
                        detail: f.detail,
                    })
                    .collect();
                let notes = p.notes.as_deref().unwrap_or("");
                let open = tasks::record_security_review(store, sid, &p.task_id, notes, &found)?;
                let blocks = open.iter().any(|f| f.is_blocking());
                return Ok(serde_json::json!({
                    "task_id": p.task_id,
                    "recorded": found.len(),
                    "blocks_merge": blocks && crate::security::gate::is_strict(store),
                    "open_findings": open.iter().map(|f| f.for_agent()).collect::<Vec<_>>(),
                }));
            }
            let task = match action_norm.as_str() {
                "submit" => tasks::submit(store, sid, &p.task_id, p.notes.as_deref()),
                "approve" => tasks::approve(store, Some(sid), &p.task_id, p.notes.as_deref()),
                "reject" => tasks::reject(
                    store,
                    Some(sid),
                    &p.task_id,
                    p.notes.as_deref().unwrap_or("rejected by mastermind"),
                ),
                other => anyhow::bail!(
                    "invalid action '{other}': expected 'submit' (worker) or 'security_review'/'approve'/'reject' (mastermind)"
                ),
            }?;
            Ok(serde_json::to_value(task)?)
        })
        .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for GaryServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("gary", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "G.A.R.Y. Air-Traffic Control MCP server. First call register_session(role, model, repo_path?) \
                 and save the returned session_id — pass session_id on subsequent tool calls so multiple conversations \
                 sharing one MCP server stay isolated. Mastermind uses query_graph, plan_tasks, sync_state, \
                 submit_or_review(security_review|approve|reject). Workers use claim_task, query_graph, log_checkpoint, submit_or_review(submit).",
            )
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        context.peer.set_peer_info(request.clone());

        let client_name = request.client_info.name.clone();
        let client_version = request.client_info.version.clone();
        if let Ok(mut guard) = self.ctx.client_info.lock() {
            *guard = (client_name.clone(), client_version.clone());
        }

        let repo = self.ctx.initial_repo.clone();
        let state_arc = Arc::clone(&self.ctx.state);
        let sid = self.ctx.default_session_id.clone();
        let pid = self.ctx.pid;
        let ppid = self.ctx.ppid;
        let proc_start_time = self.ctx.proc_start_time;

        let _ = tokio::task::spawn_blocking(move || {
            init_store_and_session(
                &repo,
                &state_arc,
                &sid,
                &client_name,
                &client_version,
                pid,
                ppid,
                proc_start_time,
            );
        })
        .await;

        self.negotiate_initialize(&request)
    }

    #[allow(deprecated)]
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let already_resolved = self
            .ctx
            .state
            .lock()
            .map(|g| g.default_repo.is_some())
            .unwrap_or(false);
        if already_resolved {
            return;
        }

        if let Ok(roots_res) = context.peer.list_roots().await {
            for root in roots_res.roots {
                if let Some(path) = file_uri_to_path(&root.uri) {
                    let state_arc = Arc::clone(&self.ctx.state);
                    let sid = self.ctx.default_session_id.clone();
                    let pid = self.ctx.pid;
                    let ppid = self.ctx.ppid;
                    let proc_start_time = self.ctx.proc_start_time;
                    let (client_name, client_version) = self
                        .ctx
                        .client_info
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| ("unknown".to_string(), "0".to_string()));

                    let resolved = tokio::task::spawn_blocking(move || {
                        init_store_and_session(
                            &path,
                            &state_arc,
                            &sid,
                            &client_name,
                            &client_version,
                            pid,
                            ppid,
                            proc_start_time,
                        )
                    })
                    .await
                    .unwrap_or(false);

                    if resolved {
                        break;
                    }
                }
            }
        }
    }
}

fn normalize_opt(opt: Option<String>) -> Option<String> {
    opt.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

async fn wait_for_takeover_confirmation(
    paths: ProjectPaths,
    req: TakeoverRequest,
    sid: String,
) -> Result<CallToolResult, McpError> {
    let wait_secs: u64 = std::env::var("GARY_TAKEOVER_WAIT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(wait_secs);

    loop {
        let p = paths.clone();
        let req_id = req.request_id;
        let sid_lookup = sid.clone();
        let check = tokio::task::spawn_blocking(
            move || -> anyhow::Result<(Option<TakeoverRequest>, Option<sessions::SessionRecord>)> {
                let conn = Store::open_secondary_conn(&p)?;
                let cur = sessions::get_takeover_request(&conn, req_id)?;
                let sess = if cur.as_ref().is_some_and(|r| r.status == "approved") {
                    sessions::get_session(&conn, &sid_lookup)?
                } else {
                    None
                };
                Ok((cur, sess))
            },
        )
        .await
        .map_err(|e| McpError::internal_error(format!("takeover check join error: {e}"), None))?;

        match check {
            Ok((Some(cur), sess)) => match cur.status.as_str() {
                "approved" => {
                    if let Some(rec) = sess {
                        let json = serde_json::to_string(&rec).map_err(|e| {
                            McpError::internal_error(format!("json encode error: {e}"), None)
                        })?;
                        return Ok(CallToolResult::success(vec![ContentBlock::text(json)]));
                    }
                    return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                        "takeover request #{} approved, but session '{}' was not found",
                        req.request_id, sid
                    ))]));
                }
                "denied" => {
                    return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                        "mastermind handover request #{} was denied by user in gary tui / Desktop App; existing mastermind retains the lease",
                        req.request_id
                    ))]));
                }
                "cancelled" | "expired" => {
                    return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                        "mastermind overtake request #{} was {}",
                        req.request_id, cur.status
                    ))]));
                }
                _ => {}
            },
            Ok((None, _)) => {
                return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                    "mastermind overtake request #{} vanished",
                    req.request_id
                ))]));
            }
            Err(e) => {
                return Ok(CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]));
            }
        }

        if tokio::time::Instant::now() >= deadline {
            let payload = serde_json::json!({
                "status": "pending_tui_confirmation",
                "request_id": req.request_id,
                "session_id": sid,
                "challenger_model": req.challenger_model,
                "current_mastermind_session_id": req.current_session_id,
                "current_mastermind_model": req.current_model,
                "reason": req.reason,
                "message": format!(
                    "Mastermind handover request #{} requires user approval. Approve or deny the Mastermind Handover popup in gary tui or the G.A.R.Y. Desktop App, then retry `register_session(role=\"mastermind\", model=\"{}\", session_id=\"{}\", force_takeover=true)` or call `sync_state(session_id=\"{}\")`.",
                    req.request_id, req.challenger_model, sid, sid
                ),
            });
            return Ok(CallToolResult::success(vec![ContentBlock::text(
                payload.to_string(),
            )]));
        }

        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

fn open_repo_store(start: &Path) -> anyhow::Result<Store> {
    match Store::open(start) {
        Ok(s) => Ok(s),
        Err(_) => {
            paths::resolve_repo_root(start)?;
            let mut s = Store::init(start, StoreMode::Global)?;
            let _ = graph::indexer::index_repo(&mut s, true);
            Ok(s)
        }
    }
}

fn ensure_store_in_state(state: &mut McpState, start: &Path) -> anyhow::Result<PathBuf> {
    let root = paths::resolve_repo_root(start)?;
    if state.stores.contains_key(&root) {
        return Ok(root);
    }
    let store = open_repo_store(&root)?;
    let canon = store.paths.root.clone();
    state.stores.insert(canon.clone(), store);
    Ok(canon)
}

fn resolve_explicit_repo(state: &mut McpState, repo_path: &str) -> anyhow::Result<PathBuf> {
    let target_root = paths::resolve_repo_root(Path::new(repo_path)).map_err(|_| {
        anyhow::anyhow!(
            "could not resolve git repository at '{repo_path}'; ensure the directory is a git repo (run `git init`)"
        )
    })?;
    ensure_store_in_state(state, &target_root)
}

fn disambiguate_shared_session(
    store: &Store,
    owned_sids: &[String],
    hint: SessionHint,
) -> anyhow::Result<String> {
    match hint {
        SessionHint::Any => {
            for sid in owned_sids {
                if let Ok(Some(sess)) = sessions::get_session(&store.conn, sid)
                    && sess.status != "disconnected"
                {
                    return Ok(sid.clone());
                }
            }
            Ok(owned_sids[0].clone())
        }
        SessionHint::Mastermind => {
            let mut matches = Vec::new();
            for sid in owned_sids {
                if let Ok(Some(sess)) = sessions::get_session(&store.conn, sid)
                    && sess.role == Role::Mastermind
                    && sess.status != "disconnected"
                {
                    matches.push(sid.clone());
                }
            }
            if matches.len() == 1 {
                Ok(matches.remove(0))
            } else {
                anyhow::bail!(
                    "multiple sessions share this gary MCP server; pass session_id=\"<your-session-id>\" returned by register_session"
                );
            }
        }
        SessionHint::Worker { task_id } => {
            if let Some(tid) = task_id
                && let Ok(Some(task)) = brief::get_task(&store.conn, &tid)
                && let Some(owner) = task.assigned_session_id
                && owned_sids.contains(&owner)
            {
                return Ok(owner);
            }
            let mut matches = Vec::new();
            for sid in owned_sids {
                if let Ok(Some(sess)) = sessions::get_session(&store.conn, sid)
                    && sess.role == Role::Worker
                    && sess.status != "disconnected"
                {
                    matches.push(sid.clone());
                }
            }
            if matches.len() == 1 {
                Ok(matches.remove(0))
            } else {
                anyhow::bail!(
                    "multiple worker sessions share this gary MCP server; pass session_id=\"<your-session-id>\" returned by register_session"
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn init_store_and_session(
    start: &Path,
    state_arc: &Arc<Mutex<McpState>>,
    session_id: &str,
    client_name: &str,
    client_version: &str,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
) -> bool {
    let mut state = match state_arc.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let root = match ensure_store_in_state(&mut state, start) {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("init_store_and_session skipped for {}: {e:#}", start.display());
            return false;
        }
    };
    if let Some(store) = state.stores.get_mut(&root)
        && sessions::get_session(&store.conn, session_id).ok().flatten().is_none()
        && let Err(e) = sessions::create_session(
            store,
            session_id,
            client_name,
            client_version,
            pid,
            ppid,
            proc_start_time,
        )
    {
        tracing::warn!("failed to create session row: {e:#}");
    }
    state
        .session_repos
        .insert(session_id.to_string(), root.clone());
    if state.default_repo.is_none() {
        state.default_repo = Some(root);
    }
    true
}

fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = rest.replace("%20", " ");
    let bytes = decoded.as_bytes();
    let trimmed = if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };
    Some(PathBuf::from(trimmed))
}

fn current_ppid() -> u32 {
    #[cfg(unix)]
    {
        std::os::unix::process::parent_id()
    }
    #[cfg(not(unix))]
    {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
        let pid = Pid::from_u32(std::process::id());
        let Ok(mut sys) = System::new() else {
            return 0;
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        sys.process(pid)
            .and_then(|p| p.parent())
            .map(|p| p.as_u32())
            .unwrap_or(0)
    }
}

/// Run the stdio JSON-RPC MCP server until EOF, then disconnect all owned sessions cleanly.
pub async fn serve(initial_repo: PathBuf) -> anyhow::Result<()> {
    let server = GaryServer::new(initial_repo);
    let state_arc = Arc::clone(&server.ctx.state);

    let service = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| anyhow::anyhow!("MCP stdio server failed to start: {e}"))?;
    let _quit = service.waiting().await?;

    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(mut state) = state_arc.lock() {
            let pairs: Vec<(String, PathBuf)> = state
                .session_repos
                .iter()
                .map(|(s, r)| (s.clone(), r.clone()))
                .collect();
            for (sid, root) in pairs {
                if let Some(store) = state.stores.get_mut(&root) {
                    let _ = sessions::disconnect(store, &sid);
                }
            }
        }
    })
    .await;

    Ok(())
}
