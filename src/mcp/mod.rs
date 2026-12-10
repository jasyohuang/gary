#![deny(clippy::print_stdout, clippy::print_stderr)]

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

use crate::core::liveness;
use crate::core::sessions::{self, Role};
use crate::core::tasks::{self, LockInput, TaskInput};
use crate::graph;
use crate::store::paths::{self, StoreMode};
use crate::store::Store;

struct McpContext {
    session_id: String,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
    initial_repo: PathBuf,
    client_info: Mutex<(String, String)>,
    store: Arc<Mutex<Option<Store>>>,
}

#[derive(Clone)]
pub struct GaryServer {
    tool_router: ToolRouter<Self>,
    ctx: Arc<McpContext>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RegisterSessionParams {
    /// Session role: "mastermind" or "worker"
    pub role: String,
    /// Underlying LLM model identifier (e.g. "claude-sonnet-4-6", "gpt-5.3-codex")
    pub model: String,
    /// Force-claim the single Mastermind lease if another live session holds it
    pub force_takeover: Option<bool>,
    /// Optional absolute path to the target git repository/workspace (binds or switches this MCP session to that project)
    pub repo_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryGraphParams {
    /// File path, suffix, or symbol name to inspect
    pub target: String,
    /// Traversal depth: 1 (default) or 2 (blast radius)
    pub depth: Option<u8>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SyncStateParams {}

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
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClaimTaskParams {
    /// Optional explicit task_id; if omitted, claims highest-priority unblocked ready/orphaned task
    pub task_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LogCheckpointParams {
    pub task_id: String,
    /// One of: "checkpoint", "failed", "abandoned"
    pub outcome: String,
    pub summary: String,
    pub error_log: Option<String>,
    pub rejected_approach: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SubmitOrReviewParams {
    pub task_id: String,
    /// Worker: "submit"; Mastermind: "approve" or "reject"
    pub action: String,
    pub notes: Option<String>,
}

#[tool_router]
impl GaryServer {
    pub fn new(initial_repo: PathBuf) -> Self {
        let pid = std::process::id();
        let ppid = current_ppid();
        let proc_start_time = liveness::current_proc_start_time(pid);
        let ctx = Arc::new(McpContext {
            session_id: uuid::Uuid::new_v4().to_string(),
            pid,
            ppid,
            proc_start_time,
            initial_repo,
            client_info: Mutex::new(("unknown".to_string(), "0".to_string())),
            store: Arc::new(Mutex::new(None)),
        });
        Self {
            tool_router: Self::tool_router(),
            ctx,
        }
    }

    async fn run_with_store<F, R>(&self, f: F) -> Result<CallToolResult, McpError>
    where
        F: FnOnce(&mut Store, &str) -> anyhow::Result<R> + Send + 'static,
        R: serde::Serialize + Send + 'static,
    {
        let store_arc = Arc::clone(&self.ctx.store);
        let sid = self.ctx.session_id.clone();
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
            let mut guard = store_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("store mutex poisoned"))?;
            if guard.is_none()
                && let Ok(s) = open_and_create_session(
                    &initial_repo,
                    &sid,
                    &client_name,
                    &client_version,
                    pid,
                    ppid,
                    proc_start_time,
                )
            {
                *guard = Some(s);
            }
            let Some(store) = guard.as_mut() else {
                return Ok(None);
            };
            let _ = sessions::touch(store, &sid);
            let out = f(store, &sid)?;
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

    #[tool(description = "Register this MCP session as mastermind (acquires exclusive lease) or worker, record its model, and optionally bind/switch to repo_path.")]
    async fn register_session(
        &self,
        Parameters(p): Parameters<RegisterSessionParams>,
    ) -> Result<CallToolResult, McpError> {
        let store_arc = Arc::clone(&self.ctx.store);
        let sid = self.ctx.session_id.clone();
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
            let mut guard = store_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("store mutex poisoned"))?;

            if let Some(rp) = p.repo_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let target_root = paths::resolve_repo_root(Path::new(rp)).map_err(|_| {
                    anyhow::anyhow!(
                        "could not resolve git repository at '{rp}'; ensure the directory is a git repo (run `git init`)"
                    )
                })?;

                let need_replace = match guard.as_ref() {
                    Some(existing) => existing.paths.root != target_root,
                    None => true,
                };
                if need_replace {
                    if let Some(old_store) = guard.as_mut() {
                        let _ = sessions::disconnect(old_store, &sid);
                    }
                    let new_store = open_and_create_session(
                        &target_root,
                        &sid,
                        &client_name,
                        &client_version,
                        pid,
                        ppid,
                        proc_start_time,
                    )?;
                    *guard = Some(new_store);
                }
            } else if guard.is_none()
                && let Ok(s) = open_and_create_session(
                    &initial_repo,
                    &sid,
                    &client_name,
                    &client_version,
                    pid,
                    ppid,
                    proc_start_time,
                )
            {
                *guard = Some(s);
            }

            let Some(store) = guard.as_mut() else {
                return Ok(None);
            };
            let role: Role = p.role.parse()?;
            let rec = sessions::register(
                store,
                &sid,
                role,
                &p.model,
                p.force_takeover.unwrap_or(false),
            )?;
            let json = serde_json::to_string(&rec)?;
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

    #[tool(description = "Query 1-2 hop callers, callees, imports, coupling, and active locks around a file or symbol.")]
    async fn query_graph(
        &self,
        Parameters(p): Parameters<QueryGraphParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(move |store, _sid| {
            let _ = graph::ensure_fresh(store, 30_000);
            let depth = p.depth.unwrap_or(1).clamp(1, 2);
            graph::query::query_graph(&store.conn, &p.target, depth)
        })
        .await
    }

    #[tool(description = "Mastermind only: return compressed delta of task changes, failures, orphans, review queue, dirty modules, and locks since last sync.")]
    async fn sync_state(
        &self,
        Parameters(_p): Parameters<SyncStateParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(tasks::sync_state).await
    }

    #[tool(description = "Mastermind only: create/update DAG tasks, dependencies, acceptance criteria, and acquire module locks.")]
    async fn plan_tasks(
        &self,
        Parameters(p): Parameters<PlanTasksParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(move |store, sid| {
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
            tasks::plan_tasks(store, sid, task_inputs, lock_inputs)
        })
        .await
    }

    #[tool(description = "Worker only: claim requested or next unblocked ready/orphaned task, provision isolated worktree, and return CodeGraph slice + attempts history.")]
    async fn claim_task(
        &self,
        Parameters(p): Parameters<ClaimTaskParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(move |store, sid| {
            tasks::claim_task(store, sid, p.task_id.as_deref())
        })
        .await
    }

    #[tool(description = "Worker only: log incremental checkpoint, failure error_log, or dead-end rejected_approach for seamless model handoff.")]
    async fn log_checkpoint(
        &self,
        Parameters(p): Parameters<LogCheckpointParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(move |store, sid| {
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
        })
        .await
    }

    #[tool(description = "Role-split gate: workers call action='submit'; mastermind calls action='approve' or 'reject'.")]
    async fn submit_or_review(
        &self,
        Parameters(p): Parameters<SubmitOrReviewParams>,
    ) -> Result<CallToolResult, McpError> {
        self.run_with_store(move |store, sid| {
            match p.action.trim().to_ascii_lowercase().as_str() {
                "submit" => tasks::submit(store, sid, &p.task_id, p.notes.as_deref()),
                "approve" => tasks::approve(store, Some(sid), &p.task_id, p.notes.as_deref()),
                "reject" => tasks::reject(
                    store,
                    Some(sid),
                    &p.task_id,
                    p.notes.as_deref().unwrap_or("rejected by mastermind"),
                ),
                other => anyhow::bail!(
                    "invalid action '{other}': expected 'submit' (worker) or 'approve'/'reject' (mastermind)"
                ),
            }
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
                "G.A.R.Y. Air-Traffic Control MCP server. First call register_session(role, model). \
                 Mastermind uses query_graph, plan_tasks, sync_state, submit_or_review(approve|reject). \
                 Workers use claim_task, query_graph, log_checkpoint, submit_or_review(submit).",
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
        let store_arc = Arc::clone(&self.ctx.store);
        let sid = self.ctx.session_id.clone();
        let pid = self.ctx.pid;
        let ppid = self.ctx.ppid;
        let proc_start_time = self.ctx.proc_start_time;

        let _ = tokio::task::spawn_blocking(move || {
            init_store_and_session(
                &repo,
                &store_arc,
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
            .store
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if already_resolved {
            return;
        }

        if let Ok(roots_res) = context.peer.list_roots().await {
            for root in roots_res.roots {
                if let Some(path) = file_uri_to_path(&root.uri) {
                    let store_arc = Arc::clone(&self.ctx.store);
                    let sid = self.ctx.session_id.clone();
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
                            &store_arc,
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

#[allow(clippy::too_many_arguments)]
fn open_and_create_session(
    start: &Path,
    session_id: &str,
    client_name: &str,
    client_version: &str,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
) -> anyhow::Result<Store> {
    let mut store = match Store::open(start) {
        Ok(s) => s,
        Err(_) => {
            paths::resolve_repo_root(start)?;
            let mut s = Store::init(start, StoreMode::Global)?;
            let _ = graph::indexer::index_repo(&mut s, true);
            s
        }
    };

    if let Err(e) = sessions::create_session(
        &mut store,
        session_id,
        client_name,
        client_version,
        pid,
        ppid,
        proc_start_time,
    ) {
        tracing::warn!("failed to create session row: {e:#}");
    }

    Ok(store)
}

#[allow(clippy::too_many_arguments)]
fn init_store_and_session(
    start: &Path,
    store_arc: &Arc<Mutex<Option<Store>>>,
    session_id: &str,
    client_name: &str,
    client_version: &str,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
) -> bool {
    match open_and_create_session(
        start,
        session_id,
        client_name,
        client_version,
        pid,
        ppid,
        proc_start_time,
    ) {
        Ok(store) => {
            if let Ok(mut guard) = store_arc.lock() {
                *guard = Some(store);
                true
            } else {
                false
            }
        }
        Err(e) => {
            tracing::debug!("init_store_and_session skipped for {}: {e:#}", start.display());
            false
        }
    }
}

fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = rest.replace("%20", " ");
    Some(PathBuf::from(decoded))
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

/// Run the stdio JSON-RPC MCP server until EOF, then disconnect the session cleanly.
pub async fn serve(initial_repo: PathBuf) -> anyhow::Result<()> {
    let server = GaryServer::new(initial_repo);
    let store_arc = Arc::clone(&server.ctx.store);
    let sid = server.ctx.session_id.clone();

    let service = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| anyhow::anyhow!("MCP stdio server failed to start: {e}"))?;
    let _quit = service.waiting().await?;

    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(mut guard) = store_arc.lock()
            && let Some(store) = guard.as_mut()
        {
            let _ = sessions::disconnect(store, &sid);
        }
    })
    .await;

    Ok(())
}
