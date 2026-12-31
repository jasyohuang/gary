# G.A.R.Y. MCP Server & Skills Specification

Verified against `src/mcp/mod.rs`, `src/core/sessions.rs`, `src/core/tasks.rs`, `src/core/brief.rs`, `src/logging.rs`, and `assets/skills/*/SKILL.md`.

---

## 1. MCP Server Overview & Invariants

`gary mcp` exposes 7 tools over JSON-RPC stdio (`rmcp::transport::stdio()`), reporting server name `"gary"` and version `CARGO_PKG_VERSION`.

### `stdout` JSON-RPC Invariant

`src/mcp/mod.rs` enforces `#![deny(clippy::print_stdout, clippy::print_stderr)]` at the crate/module boundary:
- **Standard output (`stdout`) is strictly reserved for MCP JSON-RPC frames.** Tool handlers and background helpers must never write raw text to `stdout`.
- **`LogMode::Mcp` (`src/logging.rs`):** `tracing` writes to `<GARY_DATA_DIR>/logs/mcp.log` (never `stdout`). It writes to `stderr` **only** when `GARY_LOG` is set in the environment.
- **Clean Shutdown:** `serve()` runs `service.waiting().await` until stdin hits EOF, then iterates every `(session_id, repo_root)` tracked in `McpState.session_repos` and calls `sessions::disconnect(store, &sid)` (marking active owned tasks `orphaned`).

### Project & Store Resolution

When `initialize` runs (or on `on_initialized` via MCP `list_roots` `file://` URIs), the server attempts `init_store_and_session` against `initial_repo` (from `--repo`, defaulting to `.`) or the client's workspace roots:
- If the directory is inside a git repository (`resolve_repo_root`) that has not yet run `gary init`, `open_repo_store` automatically initializes it with `StoreMode::Global` and runs `index_repo(..., true)`.
- If no repository could be resolved at startup (common in global IDE setups), tools return an error prompting the caller to pass `repo_path="/absolute/path/to/repo"` to `register_session` (or `query_graph`).

---

## 2. Shared-Process `session_id` Isolation (IDE Multiplexing)

IDEs such as Antigravity often spawn **one shared `gary mcp` child process** and multiplex multiple independent conversations (Mastermind + several parallel Workers, potentially across different repositories) over it.

`GaryServer` isolates concurrent conversations in `McpContext` / `McpState`:
1. At startup, `McpContext` creates one process-wide `default_session_id` (UUID v4) and keeps `default_session_registered = false`.
2. **First `register_session` without `session_id`:** Binds the initial `default_session_id`, sets `default_session_registered = true`, records `session_repos[sid] = target_root`, and returns the `SessionRecord` containing `session_id`.
3. **Subsequent `register_session` calls without `session_id`:** Because `default_session_registered` is already `true`, `register_session` **allocates a brand-new UUID v4 `fresh_sid`** rather than overwriting the first conversation's role/model/task.
4. **Re-registering an existing conversation:** Passing `session_id="<existing-id>"` updates that specific row in `sessions` and maps `session_repos[explicit_sid] = target_root`.
5. **Passing `session_id` on subsequent tool calls:** When `session_id` is provided, `run_with_session` resolves the repo via `req_repo` -> `state.session_repos[explicit_sid]` -> `state.default_repo` -> `initial_repo`, touches `last_seen`, and executes strictly under that `session_id`.
6. **Fallback disambiguation when `session_id` is omitted:** If multiple sessions are registered for the same repo on one MCP process and a caller omits `session_id`, `disambiguate_shared_session` uses `SessionHint`:
   - `SessionHint::Any` (`query_graph`): picks the first non-disconnected session in sorted order.
   - `SessionHint::Mastermind` (`sync_state`, `plan_tasks`, `submit_or_review(approve|reject)`): succeeds only if **exactly 1** non-disconnected `mastermind` session owns that repo; otherwise errors with `"multiple sessions share this gary MCP server; pass session_id=\"<your-session-id>\" returned by register_session"`.
   - `SessionHint::Worker { task_id }` (`claim_task`, `log_checkpoint`, `submit_or_review(submit)`): if `task_id` is provided and currently assigned to an `owned_sids` member, routes to that owner; otherwise succeeds only if **exactly 1** non-disconnected `worker` session owns that repo, else errors with `"multiple worker sessions share this gary MCP server; pass session_id=\"<your-session-id>\" returned by register_session"`.

**Rule of thumb:** Always pass `repo_path` on `register_session`, save the returned `session_id`, and pass `session_id` on every subsequent tool call.

---

## 3. Single-Mastermind Lease (`force_takeover` & `gary tui` Confirmation)

In `sessions::register_with_tui_gate` (backed by SQLite partial unique index `idx_single_active_mastermind` enforcing at most 1 non-disconnected Mastermind per repo):
- When `role == "mastermind"`, G.A.R.Y. queries `sessions` for any other row with `role = 'mastermind' AND status != 'disconnected' AND session_id != ?1`.
- For each candidate:
  - **Dead PID cleanup:** Checks `liveness::pid_alive(other_pid, other_start)`. If the OS process is dead, it automatically disconnects that stale session (`disconnect_in_tx`).
  - **Live conflict & `force_takeover = false` (default):** Fails with:
    `mastermind lease held by session <other_id> (<other_client>, model <other_model>, pid <other_pid>); pass force_takeover=true to request takeover confirmation in gary tui`
  - **Live conflict & `force_takeover = true` (TUI-Confirmed Overtake):** Keeps the challenger `role = 'unassigned'` and inserts a `'pending'` row in `mastermind_takeovers`. `gary tui` pops up `ConfirmTakeover` (`y` approve / `n` deny / `Esc`/`Enter` defer):
    - `register_session` polls (up to `GARY_TAKEOVER_WAIT_SECS`, default `20`s) without holding the server mutex.
    - If **approved (`y`)**: atomically demotes the old Mastermind to `role = 'unassigned'`, promotes the challenger to `role = 'mastermind'`, records `"takeover"` (`confirmed in gary tui`) in `mastermind_log`, and returns the challenger's `SessionRecord`.
    - If **denied (`n`)**: returns an MCP error and keeps the existing Mastermind active.
    - If still awaiting confirmation after the wait window: returns `{ "status": "pending_tui_confirmation", "request_id", "session_id", ... }` so the caller can ask the user to confirm in `gary tui`.
- **Takeover after crash/disconnect:** When a new Mastermind registers after a prior Mastermind exited or disconnected (`!alive` or prior holder in `mastermind_log`), G.A.R.Y. acquires the lease immediately and logs `"takeover"` (preserving the full succession chain). Initial registration with no prior Mastermind logs `"registered"`.

---

## 4. Role Enforcement Summary

| Tool | Allowed Role | Enforcement Mechanism |
| :--- | :--- | :--- |
| `register_session` | Any (`"mastermind"` or `"worker"`) | Rejects `"unassigned"` or unknown roles (`invalid role '...': expected 'mastermind' or 'worker'`). |
| `query_graph` | Both (`Mastermind` or `Worker`) | No role gate; works in any registered or unassigned session. |
| `sync_state` | `Mastermind` only | `sessions::require_role(..., Role::Mastermind, "sync_state")` |
| `plan_tasks` | `Mastermind` only | `sessions::require_role(..., Role::Mastermind, "plan_tasks")` |
| `claim_task` | `Worker` only | `sessions::require_role(..., Role::Worker, "claim_task")` |
| `log_checkpoint` | `Worker` only | `sessions::require_role(..., Role::Worker, "log_checkpoint")` |
| `submit_or_review` | Role-split | `action="submit"` -> `Worker` (`require_role(..., Worker)`); `action="approve"`, `"reject"` or `"security_review"` -> `Mastermind` (`require_role(..., Mastermind)`). `"approve"` also requires `merge_policy = mastermind_approve`. |

When a role check fails, the tool returns an MCP error:
`tool <tool_name> requires role <required>; call register_session(role=...) first`.

---

## 5. Exact MCP Tool Specifications

### 5.1 `register_session`

**Role:** Both (`"mastermind"` or `"worker"`)  
**Description:** Register this conversation as mastermind (exclusive lease) or worker and bind to `repo_path`. Always returns a unique `session_id` to pass to subsequent tools when sharing one MCP process.

#### Parameters (`RegisterSessionParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `role` | `string` | **Yes** | — | `"mastermind"` or `"worker"` (case-insensitive, trimmed). |
| `model` | `string` | **Yes** | — | Underlying LLM model identifier (e.g., `"claude-sonnet-4-6"`, `"gpt-5.3-codex"`). |
| `force_takeover` | `boolean \| null` | No | `false` | Request takeover of the single Mastermind lease if another live session holds it (requires user confirmation in `gary tui`). |
| `reason` | `string \| null` | No | `""` | Optional reason displayed to the user in `gary tui`'s overtake confirmation modal. |
| `repo_path` | `string \| null` | No | Server default / `initial_repo` | Absolute path to the target git repository/workspace (binds or switches this session to that project). |
| `session_id` | `string \| null` | No | Auto-assigned UUID | Existing `session_id` to re-register/update; omit to obtain a unique `session_id` for this conversation. |

#### Example Response (`SessionRecord`)

```json
{
  "session_id": "6aee80e5-76e0-4977-98c6-454e818e8600",
  "client_name": "antigravity",
  "client_version": "1.0.0",
  "model": "claude-sonnet-4-6",
  "pid": 74736,
  "ppid": 74685,
  "role": "worker",
  "status": "connected",
  "current_task_id": null,
  "started_at": 1796916000030,
  "last_seen": 1796916000030,
  "proc_start_time": 1796903369
}
```

---

### 5.2 `query_graph`

**Role:** Both  
**Description:** Query 1–2 hop callers, callees, imports, coupling, and active locks around a file or symbol. Automatically runs `graph::ensure_fresh(store, 30_000)` before querying.

#### Parameters (`QueryGraphParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `target` | `string` | **Yes** | — | File path, suffix, or symbol name to inspect. |
| `depth` | `integer \| null` (`u8`) | No | `1` | Traversal depth; clamped to `1..=2` (`2` includes `hop2` blast radius). |
| `session_id` | `string \| null` | No | Disambiguated | Session ID returned by `register_session`. |
| `repo_path` | `string \| null` | No | Session/default repo | Optional repository path override. |

#### Example Response (`GraphSlice`)

```json
{
  "target": "src/auth/jwt.rs",
  "matches": [
    {
      "symbol": "validate_jwt",
      "kind": "function",
      "file": "src/auth/jwt.rs",
      "start_line": 14,
      "end_line": 42
    }
  ],
  "callers": [
    { "symbol": "auth_middleware", "file": "src/server/middleware.rs", "line": 28 }
  ],
  "callees": [
    { "symbol": "decode_claims", "file": "src/shared/claims.rs", "line": 9 }
  ],
  "imports": [
    { "symbol": "crate::shared::claims::Claims", "file": "src/auth/jwt.rs", "line": 3 }
  ],
  "imported_by": [
    { "symbol": "src/server/middleware.rs", "file": "src/server/middleware.rs", "line": 1 }
  ],
  "hop2": {
    "callers": [
      { "symbol": "build_router", "file": "src/server/mod.rs", "line": 19 }
    ],
    "callees": [],
    "imported_by": []
  },
  "locks": [
    {
      "lock_id": 1,
      "module_path": "src/shared/claims.rs",
      "locked_by": "mastermind",
      "task_id": null,
      "reason": "Shared Claims struct frozen during parallel auth work"
    }
  ],
  "coupling": { "fan_in": 2, "fan_out": 1 },
  "truncated": false
}
```

Note: `hop2` is omitted (`skip_serializing_if = "Option::is_none"`) when `depth == 1`.

---

### 5.3 `sync_state`

**Role:** `Mastermind` only  
**Description:** Optionally release `mastermind` module locks (`release_locks`), persist a Mastermind continuity checkpoint or pre-takeover handoff (`checkpoint`, `checkpoint_summary`, `handoff`), and return a compressed delta of task changes, failures (`failed`/`abandoned`/`rejected` attempts since `last_sync:<session_id>`, with `error_log` truncated at `1500` chars), orphaned tasks, review queue, dirty modules (up to 30 changed files per `in_progress` task), active locks, connected sessions, task counts, `workflow_config`, `waves`, the living `mastermind_doc`, and the latest 20 `mastermind_log` entries. Updates `last_sync:<session_id>` in `meta`.

#### Parameters (`SyncStateParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `session_id` | `string \| null` | No (required when sharing MCP process) | Disambiguated | Session ID returned by `register_session`. |
| `checkpoint` | `MastermindDocPatchParam \| null` | No | `null` | Partial update to persistent Mastermind continuity documentation (`None` fields preserve prior values). |
| `checkpoint_summary` | `string \| null` | No | Auto-generated | Short summary recorded in `mastermind_log` alongside this snapshot. |
| `handoff` | `boolean \| null` | No | `false` | Set `true` when logging a pre-takeover handoff (records `event_kind = "handoff"` in `mastermind_log`). |
| `full_doc` | `boolean \| null` | No | `false` | Set `true` to return the full `mastermind_doc` even when it is unchanged since the last sync. |
| `release_locks` | `string[] \| null` | No | `null` | Module paths whose active `mastermind` locks to release. Omit to leave all locks alone. |

##### `release_locks` Behavior

Releases locks by the same rules as [`gary unlock`](cli-reference.md#gary-unlock), for one or more paths. Unlike `gary unlock`, which needs a person to confirm in a terminal, it does not ask: the mastermind role is what allows it.

- **Exact match only:** Releases every active `mastermind` lock on each path, both shared locks and locks tied to a task. A leading `./`, a trailing `/`, and `\` separators are normalized. Locks on parent or child paths stay in place.
- **Human locks are refused** with the same message as `gary unlock`. Only a person can remove them, in `gary tui` (`3 Files`, press `l`) or the Desktop App's Files view.
- **All or nothing:** If any path has a `human` lock or no active `mastermind` lock, the tool returns an error naming it and releases nothing.
- **Order:** The role is checked first, then locks are released, then the checkpoint or handoff is saved. A refused release therefore saves no `checkpoint` or `handoff` from the same call and does not advance `last_sync`.
- **Response:** Adds `released_locks`, a list of `{ "module_path", "task_id", "reason" }` (`task_id` is `null` for a shared lock). The field is absent when `release_locks` is omitted. `active_locks` shows the locks that remain.

#### Example Response (`SyncStateResult`)

```json
{
  "since": 0,
  "now": 1796916010000,
  "tasks_changed": [
    {
      "task_id": "T001",
      "title": "Add JWT token validator",
      "status": "review",
      "assigned_session_id": "6aee80e5-76e0-4977-98c6-454e818e8600"
    }
  ],
  "failures": [],
  "orphaned": [],
  "review_queue": [
    {
      "task_id": "T001",
      "title": "Add JWT token validator",
      "status": "review",
      "assigned_session_id": "6aee80e5-76e0-4977-98c6-454e818e8600",
      "spec": "Implement validate_jwt() in src/auth/jwt.rs.",
      "acceptance_criteria": "cargo test passes; no edits to src/shared/claims.rs.",
      "base_branch": "main"
    }
  ],
  "dirty_modules": {},
  "active_locks": [
    {
      "lock_id": 1,
      "module_path": "src/shared/claims.rs",
      "locked_by": "mastermind",
      "task_id": null,
      "reason": "Shared Claims struct frozen during parallel auth work"
    }
  ],
  "sessions": [
    {
      "session_id": "a1b2c3d4-0000-0000-0000-000000000001",
      "client_name": "antigravity",
      "client_version": "1.0.0",
      "model": "claude-opus-4-6",
      "pid": 74736,
      "ppid": 74685,
      "role": "mastermind",
      "status": "connected",
      "current_task_id": null,
      "started_at": 1796915990000,
      "last_seen": 1796916010000,
      "proc_start_time": 1796903369
    }
  ],
  "counts": { "review": 1, "ready": 1 },
  "workflow_config": {
    "review_mode": "human_triggered",
    "merge_policy": "tui_gate",
    "max_parallel_workers": 2,
    "preferred_llms": [],
    "test_command": "cargo test",
    "project_notes": ""
  },
  "waves": [
    { "wave_number": 1, "mode": "serial", "task_ids": ["T001"], "blocked_by_waves": [] },
    { "wave_number": 2, "mode": "serial", "task_ids": ["T002"], "blocked_by_waves": [1] }
  ],
  "mastermind_doc": {
    "revision": 1,
    "updated_by_session_id": "a1b2c3d4-0000-0000-0000-000000000001",
    "updated_by_model": "claude-opus-4-6",
    "updated_at": 1796916005000,
    "project_goal": "Add JWT authentication and router middleware",
    "architecture_overview": "Token verification in src/auth/jwt.rs; Axum middleware in src/server/middleware.rs.",
    "decisions": ["Use RS256 and shared Claims struct"],
    "conventions": ["Keep src/shared/claims.rs frozen across workers"],
    "dispatch_mode": "individual_prompts",
    "current_phase": "Wave 1 review",
    "completed_summary": "T001 submitted for review",
    "open_questions": [],
    "next_steps": ["Verify T001 diff/tests, approve, then dispatch Wave 2 (T002)"],
    "risks_and_constraints": ["Do not modify Claims fields during T002"],
    "takeover_notes": ""
  },
  "mastermind_log": [
    {
      "entry_id": 2,
      "session_id": "a1b2c3d4-0000-0000-0000-000000000001",
      "model": "claude-opus-4-6",
      "event_kind": "plan_update",
      "from_session_id": null,
      "from_model": null,
      "summary": "Updated plan (2 task(s), 1 lock(s)) + continuity doc",
      "doc_revision": 1,
      "created_at": 1796916005000
    }
  ],
  "pending_takeover": null
}
```

---

### 5.4 `plan_tasks`

**Role:** `Mastermind` only  
**Description:** Upsert DAG tasks (validating `^[A-Za-z0-9_-]{1,40}$` task IDs, checking all `depends_on` targets exist, and rejecting dependency cycles via DFS) and acquire `mastermind` module locks. Existing `ready`/`blocked` tasks update all fields; active/review/done tasks update text/dependency/module/priority fields without altering `status`.

#### Parameters (`PlanTasksParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `tasks` | `TaskInputParam[]` | **Yes** | — | Tasks to create or update in the DAG. |
| `locks` | `LockInputParam[] \| null` | No | `[]` | Module locks to acquire before workers begin (`locked_by = "mastermind"`). |
| `mastermind_doc` | `MastermindDocPatchParam \| null` | No | `null` | Optional persistent Mastermind continuity doc patch saved atomically with the plan (`meta.mastermind_doc` + `mastermind_log`). |
| `session_id` | `string \| null` | No (required when sharing MCP process) | Disambiguated | Session ID returned by `register_session`. |

##### `MastermindDocPatchParam` Fields

Every field is optional; omitted/`null` fields preserve previously stored values: `project_goal`, `architecture_overview`, `decisions` (`string[]`), `conventions` (`string[]`), `dispatch_mode`, `current_phase`, `completed_summary`, `open_questions` (`string[]`), `next_steps` (`string[]`), `risks_and_constraints` (`string[]`), `takeover_notes`.

##### `TaskInputParam` Fields

| Field | Type | Required | Default | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `task_id` | `string \| null` | No | Auto-assigned `T001`, `T002`, ... | Must match `^[A-Za-z0-9_-]{1,40}$`. Provide explicitly when referencing `depends_on` within the same call. |
| `title` | `string` | **Yes** | — | Short imperative title. |
| `spec` | `string` | No | `""` | Detailed behavioral specification, target files, and symbols. |
| `acceptance_criteria` | `string` | No | `""` | Verifiable checks / test commands. |
| `depends_on` | `string[]` | No | `[]` | Upstream `task_id`s that must reach `done` before this task is unblocked. |
| `modules` | `string[]` | No | `[]` | Repo-relative forward-slash paths. |
| `priority` | `integer \| null` (`i64`) | No | `100` | Claim ordering priority (higher numbers claimed first). |

##### `LockInputParam` Fields

| Field | Type | Required | Default | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `module_path` | `string` | **Yes** | — | Repo-relative forward-slash file or directory prefix. |
| `reason` | `string` | **Yes** | — | Human-readable reason for the lock. |
| `task_id` | `string \| null` | No | `null` | Set to grant exclusive write access to one task; omit/`null` to freeze against all workers. |
| `expires_in_minutes` | `integer \| null` (`i64`) | No | `null` (indefinite) | Optional lock TTL in minutes. Without one, a task lock is released when its task is approved, and a shared lock stays until it is released with `sync_state(release_locks)` or `gary unlock`. |

#### Example Response (`PlanResult`)

```json
{
  "task_ids": ["T001", "T002"],
  "lock_ids": [1],
  "waves": [
    { "wave_number": 1, "mode": "serial", "task_ids": ["T001"], "blocked_by_waves": [] },
    { "wave_number": 2, "mode": "serial", "task_ids": ["T002"], "blocked_by_waves": [1] }
  ],
  "starter_prompts": [
    {
      "task_id": "T001",
      "title": "Add JWT token validator",
      "wave": 1,
      "execution_mode": "serial",
      "can_start_now": true,
      "depends_on": [],
      "prompt_text": "Use the `gary-worker` skill for repository `/path/to/repo`.\n..."
    }
  ]
}
```

---

### 5.5 `claim_task`

**Role:** `Worker` only  
**Description:** Claim an explicit `task_id` or the highest-priority unblocked `ready`/`orphaned` task (`ORDER BY priority DESC, created_at ASC, task_id ASC`), provision a linked git worktree on branch `gary/<task_id>`, install the git pre-commit lock hook, and return the full task record, `attempts` history, active `locks`, and up to 5 `graph_slices` (for the first 5 `task.modules`). Idempotent if the caller's `session_id` already holds an `in_progress` task (unless a *different* `task_id` is explicitly requested, which errors).

#### Parameters (`ClaimTaskParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `task_id` | `string \| null` | No | Highest-priority unblocked `ready`/`orphaned` task | Explicit task ID to claim. |
| `session_id` | `string \| null` | No (required when sharing MCP process) | Disambiguated | Session ID returned by `register_session`. |

Without a `task_id`, `claim_task` skips tasks whose files are being changed by a task in progress or in review. Claiming such a task by ID works, and adds an `overlap_warning` to the response.

`base_branch` is the branch the task started from and merges into. It is left out for tasks created before Gary recorded it.

#### Example Response (`ClaimResult`)

```json
{
  "task": {
    "task_id": "T001",
    "title": "Add JWT token validator",
    "spec": "Implement validate_jwt() in src/auth/jwt.rs.",
    "acceptance_criteria": "cargo test passes; no edits to src/shared/claims.rs.",
    "status": "in_progress",
    "depends_on": [],
    "modules": ["src/auth/jwt.rs"],
    "assigned_session_id": "6aee80e5-76e0-4977-98c6-454e818e8600",
    "worktree_path": "/Users/dev/Library/Application Support/gary/projects/6be5fdd4226005f2/worktrees/T001",
    "branch_name": "gary/T001",
    "priority": 200,
    "created_at": 1796915965625,
    "updated_at": 1796916004983
  },
  "worktree_path": "/Users/dev/Library/Application Support/gary/projects/6be5fdd4226005f2/worktrees/T001",
  "branch": "gary/T001",
  "base_branch": "main",
  "attempts": [],
  "locks": [
    {
      "lock_id": 1,
      "module_path": "src/shared/claims.rs",
      "locked_by": "mastermind",
      "task_id": null,
      "reason": "Shared Claims struct frozen during parallel auth work"
    }
  ],
  "graph_slices": []
}
```

---

### 5.6 `log_checkpoint`

**Role:** `Worker` only  
**Description:** Record incremental progress (`"checkpoint"`), failure details (`"failed"`), or task handoff (`"abandoned"`) into the `attempts` forensic ledger. Requires that `task_id` is currently assigned to the caller's `session_id`. When `outcome == "abandoned"`, resets the task to `status = 'ready'`, clears `assigned_session_id`, and sets the worker session to `idle` while preserving the worktree.

#### Parameters (`LogCheckpointParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `task_id` | `string` | **Yes** | — | Assigned task ID. |
| `outcome` | `string` | **Yes** | — | One of `"checkpoint"`, `"failed"`, or `"abandoned"`. |
| `summary` | `string` | **Yes** | — | Concise description of progress or failure. |
| `error_log` | `string \| null` | No | `null` | Exact compiler/test stderr. |
| `rejected_approach` | `string \| null` | No | `null` | Description of the dead-end approach so subsequent workers do not repeat it. |
| `session_id` | `string \| null` | No | Disambiguated | Session ID returned by `register_session`. |

#### Example Response

```json
{
  "attempt_id": 4,
  "task_id": "T001",
  "outcome": "failed"
}
```

---

### 5.7 `submit_or_review`

**Role:** Role-split gate  
**Description:**
- **`action = "submit"` (`Worker` only):** Verifies `task.assigned_session_id == session_id` and `task.status == "in_progress"`. If the worktree is dirty, stages and commits all changes (`gary(<task_id>): <title>`), triggering the `gary hook pre-commit` module lock check. Logs an `attempts` row with `outcome = 'submitted'`, sets task `status = 'review'`, and marks the worker session `idle`.
- **`action = "approve"` (`Mastermind` only):** Refused unless `workflow_config.merge_policy` is exactly `mastermind_approve`. Under the default `tui_gate`, a human approves in Review (`gary tui` or the Desktop App) instead. Verifies `task.status == "review"`. Runs `git merge --no-ff` of `gary/<task_id>` into the branch the task started from: G.A.R.Y. records the branch checked out when the task's branch is created, and refuses to approve, changing nothing, when a different branch or a detached `HEAD` is checked out. Tasks without a recorded branch merge into the checked-out branch. Then removes the linked worktree, sets task `status = 'done'`, releases task-scoped locks, and optionally stores `review_note:<task_id>` in `meta`.
- **`action = "security_review"` (`Mastermind` only):** Records what the review of a task in `review` found in `security_findings`. An empty list means the review found nothing. A `must_fix` finding stops the merge like one of G.A.R.Y.'s own.
- **`action = "reject"` (`Mastermind` only):** Verifies `task.status == "review"`. Logs an `attempts` row with `outcome = 'rejected'` and `rejected_approach = notes` (defaults to `"rejected by mastermind"` if `notes` is omitted). Transitions task to `status = 'blocked'` after **3** rejections, or back to `'ready'` otherwise; preserves the worktree for retry.

#### Parameters (`SubmitOrReviewParams`)

| Parameter | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `task_id` | `string` | **Yes** | — | Target task ID. |
| `action` | `string` | **Yes** | — | Worker: `"submit"`; Mastermind: `"approve"`, `"reject"` or `"security_review"` (case-insensitive, trimmed). |
| `notes` | `string \| null` | No | `"submitted for review"` (on `submit`); `"rejected by mastermind"` (on `reject`) | Test summary on `submit`, approval notes on `approve`, or specific rejection reason on `reject`. |
| `security_findings` | `array \| null` | No | — | For `security_review`: objects with `title`, `severity` (`"must_fix"` or `"should_fix"`), `file_path`, optional `line`, and `detail`. |
| `session_id` | `string \| null` | No | Disambiguated | Session ID returned by `register_session`. |

`submit` and `approve` run the [security check](security.md) and are refused while a serious problem is open, unless `security_policy` is `warn`. No parameter skips it: only a person can ignore a finding or merge anyway.

#### Example Response (`TaskRecord`)

```json
{
  "task_id": "T001",
  "title": "Add JWT token validator",
  "spec": "Implement validate_jwt() in src/auth/jwt.rs.",
  "acceptance_criteria": "cargo test passes; no edits to src/shared/claims.rs.",
  "status": "review",
  "depends_on": [],
  "modules": ["src/auth/jwt.rs"],
  "assigned_session_id": "6aee80e5-76e0-4977-98c6-454e818e8600",
  "worktree_path": "/Users/dev/Library/Application Support/gary/projects/6be5fdd4226005f2/worktrees/T001",
  "branch_name": "gary/T001",
  "priority": 200,
  "created_at": 1796915965625,
  "updated_at": 1796916055120
}
```

---

## 6. Skill Contracts (`assets/skills/*/SKILL.md`)

`gary setup` embeds and installs three skills (`BRAINSTORM_SKILL_MD`, `MASTERMIND_SKILL_MD`, and `WORKER_SKILL_MD`):
- `assets/skills/gary-brainstorm/SKILL.md` (`name: gary-brainstorm`)
- `assets/skills/gary-mastermind/SKILL.md` (`name: gary-mastermind`)
- `assets/skills/gary-worker/SKILL.md` (`name: gary-worker`)

### 6.0 Brainstorm Skill Contract (`gary-brainstorm`)

#### Hard Prohibitions (All 6)
1. **NEVER write implementation source code, scaffold application files, or run `git commit`, `git merge`, or `git worktree`.** Only `docs/BLUEPRINT.md` (or a user-specified `docs/BLUEPRINT-<slug>.md`) may be written, and **only** after explicit user approval, plus `docs/GRAND_MAP.md` when the user asks for a [grand map](grand-map.md).
2. **NEVER call G.A.R.Y. mutating MCP tools** (`register_session`, `plan_tasks`, `sync_state`, `claim_task`, `log_checkpoint`, `submit_or_review`). *(Read-only workspace inspection and read-only `query_graph` are allowed on existing repos.)*
3. **NEVER invent non-existent MCP tools, APIs, libraries, or repository files.**
4. **NEVER rush straight to a final blueprint after one vague prompt.**
5. **NEVER dump 10+ questions at once.** Ask 3–5 sharp questions per round.
6. **NEVER install, download, build, or compile `gary` itself.**

#### 4-Phase Operating Loop & Dual Handoff
- **Phase 1 — Divergent Discovery:** Inspect workspace read-only (works even before `git init`/`gary init`), then ask 3–5 focused questions on core problem/users, platform/UX shape, MVP vs. v2 non-goals, and constraints. Each round asks only what can be decided now, with a recommended answer per question. Settles the project's words, and checks **Rejected ideas** in existing blueprints.
- **Phase 2 — Options & Tradeoffs Comparison:** Compare 2–3 concrete product/architecture approaches with pros, cons, complexity, risks, and one recommendation.
- **Phase 3 — Technical Blueprint Synthesis:** Draft all 9 required sections (Goal, Users/Flows, MVP vs. Non-Goals, Tech Stack & Architecture, Shared Interface Lock Candidates, Verification Bar, Milestones, Settled Decisions & Risks, Security needs) and ask for approval. Non-Goals includes **Rejected ideas** with reasons; Architecture includes **Project words**.
- **Phase 4 — Dual Handoff:** Save **`docs/BLUEPRINT.md`** (asking before overwriting if one exists) **and** print a self-contained copy-paste **`gary-mastermind` Kickoff Prompt**, then stop cleanly.

---

### 6.1 Mastermind Skill Contract (`gary-mastermind`)

#### Hard Prohibitions (All 9)
1. **NEVER edit or write implementation source files directly.** Architecture, decomposition, locking, and review only.
2. **NEVER call Worker-only tools** (`claim_task`, `log_checkpoint`, `submit_or_review(action="submit")`).
3. **NEVER run `git commit`, `git merge`, `git worktree`, or SQLite queries directly via shell.**
4. **NEVER invent MCP tool names or fields.** Only the 5 Mastermind-accessible tools (`register_session`, `query_graph`, `sync_state`, `plan_tasks`, `submit_or_review`) exist for Mastermind.
5. **NEVER call `force_takeover=true` silently.** Stop and ask the user before taking over a live Mastermind lease.
6. **NEVER guess file paths or symbol names.** Verify with `query_graph` or read-only inspection first.
7. **NEVER install, download, build, or compile `gary` itself.**
8. **NEVER dispatch workers without asking the user first** whether they want **individual Starter Prompts** or **sub-threads/subagents created directly** (unless the user already explicitly stated their choice in the current prompt).
9. **NEVER change `merge_policy` yourself** or work around a refused approval. Who merges is the user's decision.

#### Operating Loop
- **Phase 1 — Register & Baseline Sync:** Ensure `.git` has at least one commit (`git init && git commit --allow-empty -m "init"` if brand-new). Read `docs/BLUEPRINT.md` first if present so settled product goals and decisions seed `mastermind_doc`. Call `register_session(role="mastermind", model=..., repo_path=...)` and save `session_id`. Call `sync_state(session_id=...)`.
- **Phase 1.5 — Interactive Discovery (Mandatory Dispatch Choice):** Inspect `workflow_config` and any `docs/BLUEPRINT.md`. If a user arrives with an open-ended fuzzy idea and no `docs/BLUEPRINT.md`, suggest `gary-brainstorm` first (or offer quick inline scoping). **Always ask** (unless already explicitly answered in the user's current prompt, even if `workflow_config` is populated) whether the user wants:
  - **Option A — Individual Starter Prompts:** Output ready-to-copy Starter Prompts (`starter_prompts[*].prompt_text`) so the user can launch separate LLM coder sessions (Claude Code, Codex, OpenCode, Antigravity, etc.).
  - **Option B — Create sub-threads / subagents directly:** Spawn isolated worker sub-threads/subagents directly for the active wave, passing each its exact Starter Prompt.
  - Also clarify missing scope/constraints, parallel worker count/LLMs, validation cadence (`human_triggered` default vs background `gary watch` listener), and merge preference (`tui_gate` default vs `mastermind_approve`; only the user changes `merge_policy`).
- **Phase 2 — CodeGraph Partitioning:** Call `query_graph(target=..., depth=2)`, inspect `coupling` (`fan_in`/`fan_out`), `callers`, `callees`, `imported_by`, and `locks`. Slice work so each task delivers something that works on its own, partition along low-coupling seams, and lock shared types/schemas (`task_id: null`).
- **Phase 3 — Plan, Lock & Dispatch Active Wave:** Call `plan_tasks(tasks, locks)`. Present the Execution Plan by Wave (`Wave 1 [PARALLEL]` vs `Wave 2 [SERIAL after Wave 1]`). Execute Option A (`human_triggered`: stop and wait without polling `sync_state()`; or `auto_watch`: start `gary watch --json --repo <path>` in background) or Option B (spawn sub-threads up to `max_parallel_workers`, each registering its own worker `session_id` and editing only inside its `worktree_path`).
- **Phase 4 — Validation & Architectural Gatekeeper:** Call `sync_state()`. Inspect `review_queue` read-only (`git log -n 3 gary/<task_id>`, `git diff <base_branch>...gary/<task_id>`) in three separate parts: does it do what was asked, is the code good, and is it safe. Record the third with `submit_or_review(action="security_review", security_findings=[...])`. Opinions alone are not a reason to reject. Under `tui_gate`, summarize findings for the human to press `M` in `gary tui` Review or merge in the Desktop App (calling `approve` is refused); under `mastermind_approve`, call `submit_or_review(action="approve")`. Reject flawed work via `submit_or_review(action="reject", notes=...)`. Monitor `failures`, `orphaned`, and `dirty_modules`. After each merge, check that the task is `done`, run the test command on the merged result, then present or spawn every task that can now start without waiting for the rest of its wave. When a plan ends, release its shared locks with `sync_state(release_locks=[...])`.

#### Edge Cases
- Lease conflict -> stop, report holder client/PID, ask before `force_takeover=true`.
- `approve` refused by `merge_policy` -> ask the user to merge in Review; do not change the policy.
- `approve` refused because another branch or a detached `HEAD` is checked out -> ask the user to check out the branch the task started from; do not switch branches or reject the task.
- Merge conflict on `approve` -> do not resolve in the main repository; `reject` so a worker merges the base branch into its task branch in the preserved worktree.
- Task reaches `blocked` (3 rejections) -> inspect all 3 `rejected_approach` entries and split/clarify via `plan_tasks` or ask user.

---

### 6.2 Worker Skill Contract (`gary-worker`)

#### Hard Prohibitions (All 8)
1. **NEVER edit files outside your assigned `worktree_path`.**
2. **NEVER modify locked files** unless the lock explicitly carries your `task_id` (and `locked_by` is not `"human"`).
3. **NEVER bypass git hooks** (e.g., `git commit --no-verify`). The only `git merge` allowed is bringing `base_branch` into the task branch.
4. **NEVER call Mastermind-only tools** (`plan_tasks`, `sync_state`, `submit_or_review(action="approve"|"reject")`).
5. **NEVER invent or fabricate tasks** if `claim_task()` reports no unblocked `ready` or `orphaned` tasks.
6. **NEVER claim tests pass unless you actually ran them inside `worktree_path` after your final edit and observed them pass.**
7. **NEVER repeat an approach listed in `attempts[*].rejected_approach` or `attempts[*].error_log`.**
8. **NEVER install, download, build, or compile `gary` itself.**

#### 5-Phase Operating Loop
- **Phase 1 — Register & Claim:** Read Starter Prompt (`repo_path`, `task_id`, verification command, locked modules). Call `register_session(role="worker", model=..., repo_path=...)` and save `session_id`. Call `claim_task(task_id=..., session_id=...)` (or omit `task_id`). Stop if no unblocked tasks are available.
- **Phase 2 — Mandatory Pre-Edit Forensic Review:** Before editing, inspect `task.spec`, `task.acceptance_criteria`, `locks`, `attempts` (every `rejected_approach` and `error_log` plus `git status`/`git diff` inside `worktree_path`), and `graph_slices` (calling `query_graph(depth=2)` if more context is needed).
- **Phase 3 — Implement & Verify Inside `worktree_path`:** Use absolute paths under `worktree_path` (or `cd <worktree_path>`), write a failing test before changing behavior, reproduce a bug before fixing it (Section 5 of the skill), run tests inside `worktree_path`, and optionally record `log_checkpoint(outcome="checkpoint", ...)`.
- **Phase 4 — Handle Blockers & Failures Cleanly:** Never submit failing code. Call `log_checkpoint` with `outcome="failed"` (continuing to debug) or `outcome="abandoned"` (handing off to another model/worker; resets task to `ready` and preserves worktree), including exact `error_log` and `rejected_approach`.
- **Phase 5 — Submit & Loop:** Merge `base_branch` into the task branch, resolve conflicts keeping both changes, and rerun the tests; repeat if `base_branch` moved meanwhile. Verify `git status` and passing tests in `worktree_path`, then call `submit_or_review(task_id=..., action="submit", session_id=..., notes=...)`. If the pre-commit hook rejects `GARY: <file> is locked`, unstage & restore `<file>` (`git reset HEAD <file> && git checkout -- <file>`) — never use `--no-verify` — and either resubmit if tests still pass without it or call `log_checkpoint(outcome="failed", ...)` explaining the lock blocker.
