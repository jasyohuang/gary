# G.A.R.Y. System Architecture

**G.A.R.Y.** (*Get Agents Ready for You*) is a passive side-pane cockpit, offline CodeGraph engine, and multi-agent MCP coordinator compiled into a single static Rust binary. It coordinates a single **Mastermind** architect session and multiple parallel **Worker** sessions across isolated git worktrees backed by a shared SQLite WAL database.

---

## 1. Overall System Architecture

```mermaid
flowchart TB
    subgraph IDE["Host IDE / AI CLIs (Claude Code, Claude Desktop, Antigravity, OpenCode, Codex)"]
        MM["Mastermind Session"]
        W1["Worker Session A"]
        W2["Worker Session B"]
    end

    subgraph BIN["Single Static Binary: gary (src/main.rs -> src/cli/mod.rs)"]
        CLI["CLI Commands (init, index, ask, rethink, setup, install, doctor, config, watch, hook)"]
        TUI["Passive Side-Pane TUI (src/tui/) - Home, Tasks, Files, Review, Plan"]
        MCP["MCP Stdio Server (src/mcp/mod.rs) - rmcp JSON-RPC over stdin/stdout"]
        CORE["Core Domain (src/core/) - tasks, sessions, locks, brief, liveness, config, pet"]
        GRAPH["CodeGraph Engine (src/graph/) - 10 tree-sitter grammars + BLAKE3 + FTS5"]
        WT["Worktree Manager (src/worktree/mod.rs) - system git CLI + pre-commit hook"]
        STORE["Storage Layer (src/store/) - ProjectPaths, Registry, SQLite WAL"]
    end

    subgraph PERSIST["Persistence & Git Isolation"]
        REG["Central Registry (GARY_DATA_DIR/registry.json)"]
        DB["Project SQLite WAL (state.db)"]
        WTDIR["Linked Worktrees (worktrees/<task_id> on branch gary/<task_id>)"]
        HOOK["Git Pre-Commit Lock Guard (.git/hooks/pre-commit -> gary hook pre-commit)"]
    end

    MM -- "stdio JSON-RPC (session_id)" --> MCP
    W1 -- "stdio JSON-RPC (session_id)" --> MCP
    W2 -- "stdio JSON-RPC (session_id)" --> MCP

    MCP --> CORE
    MCP --> GRAPH
    CLI --> CORE
    CLI --> GRAPH
    CLI --> WT
    TUI -- "Secondary WAL conn + liveness sweep" --> STORE
    TUI --> CORE
    TUI --> WT

    CORE --> STORE
    CORE --> WT
    GRAPH --> STORE
    WT --> WTDIR
    WT --> HOOK
    HOOK -- "checks locks table" --> DB
    STORE --> DB
    STORE --> REG
```

### Module Map (`src/`)

| Module | Responsibility |
| :--- | :--- |
| `src/main.rs`, `src/lib.rs` | Binary entrypoint (`gary::cli::run()`) and crate module exports + embedded `THIRD_PARTY_NOTICES`. |
| `src/cli/` | `clap` command router (`init`, `index`, `ask`, `rethink`, `setup`, `install`, `doctor`, `config`, `watch`, `tui`, `mcp`, hidden `hook`), legacy `-init`/`-ask`/`-rethink` alias rewriting (`rewrite_retro_args`), and tracing initialization. |
| `src/store/` | `Local` vs `Global` path resolution (`paths.rs`), central `registry.json` (`registry.rs`), SQLite WAL pragmas and schema migrations (`schema.rs`), and transactional `Store` (`mod.rs`). |
| `src/core/` | Session lifecycle & Mastermind lease (`sessions.rs`), Mastermind continuity doc & takeover log (`mastermind.rs`), task DAG & handoff ledger (`tasks.rs`, `brief.rs`), module locks (`locks.rs`), OS PID/PPID liveness inference (`liveness.rs`), workflow config (`config.rs`), and mascot state (`pet.rs`). |
| `src/graph/` | Offline 10-language `tree-sitter` parser & BLAKE3 incremental indexer (`languages.rs`, `indexer.rs`), two-pass import/call resolver (`resolve.rs`), and 1–2 hop FTS5/SQL query engine (`query.rs`). |
| `src/security/` | Offline security check: rules and scanner (`rules.rs`, `scan.rs`), what stops a commit, submission or merge (`gate.rs`), findings (`store.rs`), rules for workers (`guidance.rs`), optional OSV-Scanner and Betterleaks (`tools.rs`), and what the views show (`overview.rs`). |
| `src/worktree/` | Linked git worktree provisioning, diffing, `--no-ff` merging, stashing, and idempotent pre-commit hook installation (`mod.rs`). |
| `src/mcp/` | `GaryServer` over `rmcp::transport::stdio()` supporting multi-session and multi-repo multiplexing (`mod.rs`). |
| `src/provision/` | Cross-CLI MCP config patching (`jsonc-parser`, `toml_edit`) and embedded skill installation (`mod.rs`, `targets.rs`, `doctor.rs`). |
| `src/tui/` | `ratatui` passive side-pane cockpit (`Home`, `Tasks`, `Files`, `Review`), collision detection, diff viewer, and modal workflows. |
| `src/logging.rs`, `src/util/` | Mode-isolated `tracing` setup (`Mcp`, `Tui`, `Cli`), system `git` CLI wrappers (`util/git.rs`), and clipboard helpers (`util/clipboard.rs`). |

---

## 2. Single Static Binary & Embedded Assets

`Cargo.toml` defines the `gary-helper` package producing the `gary` library (`src/lib.rs`) and `gary` binary (`src/main.rs`), compiled with thin LTO (`lto = "thin"`), `codegen-units = 1`, and `strip = true` in release builds. External runtime dependencies are eliminated by compiling SQLite (`rusqlite` with `features = ["bundled"]`) and all 10 `tree-sitter` language parsers directly into the binary, while delegating git operations to the host `git` CLI (`src/util/git.rs`).

Non-code assets are embedded at compile time via `include_str!`:

| Embedded Constant | Source Asset | Consumer & Deployment Behavior |
| :--- | :--- | :--- |
| `MASTERMIND_SKILL_MD` | `assets/skills/gary-mastermind/SKILL.md` | Written by `gary setup` (`src/provision/mod.rs`) to each detected CLI's skills directory as `gary-mastermind/SKILL.md`. |
| `WORKER_SKILL_MD` | `assets/skills/gary-worker/SKILL.md` | Written by `gary setup` (`src/provision/mod.rs`) to each detected CLI's skills directory as `gary-worker/SKILL.md`. |
| `PRE_COMMIT_TEMPLATE` | `assets/hooks/pre-commit.sh` | Rendered by `worktree::install_hook_with_bin` (`src/worktree/mod.rs`), substituting `__GARY_BIN__` with the canonical executable path and installing to the git hooks directory. |
| `THIRD_PARTY_NOTICES` | `THIRD_PARTY_NOTICES` | Compiled into `src/lib.rs` and printed on `gary --credits` (`src/cli/mod.rs`). |

`gary install` (`src/cli/install.rs`) self-installs the running executable via `std::env::current_exe()` using an atomic temp-file copy (`NamedTempFile::new_in` + `persist`) into `~/.local/bin/gary` (or `--dir`), sets `0o755` permissions on Unix, and optionally appends a `PATH_MARKER` (`# added by gary install`) snippet to `.zshrc`, `.bashrc`, `.config/fish/config.fish`, or `.profile`.

`gary setup` (`src/provision/mod.rs`, `src/provision/targets.rs`) provisions MCP server entries and skills across five `CliTarget`s (`Claude`, `ClaudeDesktop`, `Antigravity`, `OpenCode`, `Codex`) in either `Global` or `Local` scope (`ClaudeDesktop` is global-only and MCP-only, with no skills directory), creating `<path>.gary.bak` backups before first modification and recording provisioned entries in `<data_dir>/provisioned.json`.

---

## 3. Storage Resolution & Central Project Registry

G.A.R.Y. supports two storage modes (`StoreMode` in `src/store/paths.rs`):

- **`StoreMode::Global` (default):** Zero repository footprint. State lives centrally under `<GARY_DATA_DIR>/projects/<repo_hash>/`.
- **`StoreMode::Local`:** Team-shared / repo-local state lives at `<repo_root>/.gary/`, and `Store::init` automatically ensures `/.gary/` is present in `<repo_root>/.gitignore` (`ensure_local_gitignore` in `src/store/mod.rs`).

### Repository Root & Path Resolution (`src/store/paths.rs`)

1. **`resolve_repo_root(start)`:** Runs `git rev-parse --show-toplevel` to verify a git working tree, then runs `git rev-parse --path-format=absolute --git-common-dir`. Taking `.parent()` of `--git-common-dir` and canonicalizing it resolves **both** the main checkout and any linked worktree (`worktrees/<task_id>`) back to the single canonical main repository root.
2. **`repo_hash(root)`:** Computes the first 16 hex characters of `blake3::hash(root.to_string_lossy().as_bytes())`.
3. **`gary_data_dir()` / `gary_home_dir()`:** Respect `GARY_DATA_DIR` and `GARY_HOME_DIR` environment overrides first, falling back to OS standard directories via `directories::ProjectDirs::from("", "", "gary")` and `directories::BaseDirs::new()`.
4. **`ProjectPaths::for_mode(root, mode)`:**
   - `Local`: `state_dir = <root>/.gary`
   - `Global`: `state_dir = <data_dir>/projects/<repo_hash>`
   - Shared derived paths: `db_path = <state_dir>/state.db`, `worktrees_dir = <state_dir>/worktrees`, `logs_dir = <data_dir>/logs`.
5. **`ProjectPaths::resolve(start)`:**
   1. Resolves canonical `root` via `resolve_repo_root(start)`.
   2. If `<root>/.gary/state.db` exists, selects `StoreMode::Local`.
   3. Otherwise loads `<data_dir>/registry.json`; if `repo_hash` is present and `<data_dir>/projects/<repo_hash>` exists, selects `StoreMode::Global`.
   4. Otherwise returns `"not initialized — run \`gary init\`"`.

### Central Project Registry (`src/store/registry.rs`)

`<data_dir>/registry.json` stores a `BTreeMap<String, RegistryEntry>` keyed by `repo_hash`, where each `RegistryEntry` records `{ path, name, mode, last_opened_ms }`. `registry::register_project` is called on every `Store::init` and `Store::open_at_paths`, persisting atomically via `NamedTempFile` + `persist`. The TUI project switcher (`p`) reads this registry to switch live views across initialized repositories.

---

## 4. SQLite WAL + FTS5 Schema & `meta` Keys

Every `Store` connection (`src/store/schema.rs`) applies:

```sql
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;
```

Migrations are tracked with `PRAGMA user_version` (`SCHEMA_VERSION = 6`) inside `TransactionBehavior::Immediate`. All write transactions in `Store::tx` (`src/store/mod.rs`) also use `TransactionBehavior::Immediate` so concurrent writers (MCP server, TUI, `gary watch`, pre-commit hook) never deadlock on deferred read-to-write lock upgrades. Secondary read/poll connections (`Store::open_secondary_conn`) share the same WAL pragmas.

### Database Tables (`MIGRATION_V1`–`MIGRATION_V3` in `src/store/schema.rs`)

| Table | Purpose & Key Columns | Constraints & Indexes |
| :--- | :--- | :--- |
| **`sessions`** | Active and historical MCP client sessions (`session_id` PK, `client_name`, `client_version`, `model`, `pid`, `ppid`, `role`, `status`, `current_task_id`, `started_at`, `last_seen`, `proc_start_time`). | `role IN ('unassigned', 'mastermind', 'worker')`; `status IN ('connected', 'coding', 'testing', 'idle', 'disconnected')`; partial unique index `idx_single_active_mastermind` guarantees at most 1 active `mastermind`. |
| **`tasks`** | Task DAG nodes (`task_id` PK, `title`, `spec`, `acceptance_criteria`, `status`, `depends_on_json`, `modules_json`, `assigned_session_id`, `worktree_path`, `branch_name`, `priority`, `created_at`, `updated_at`). | `status IN ('ready', 'in_progress', 'review', 'blocked', 'done', 'orphaned')`; `assigned_session_id` FK `ON DELETE SET NULL`; index `idx_tasks_status`. |
| **`attempts`** | Append-only forensic handoff ledger (`attempt_id` PK AUTOINCREMENT, `task_id`, `session_id`, `model`, `outcome`, `summary`, `error_log`, `rejected_approach`, `diff_summary`, `created_at`). | `task_id` FK `ON DELETE CASCADE`; `outcome IN ('checkpoint', 'failed', 'abandoned', 'submitted', 'rejected')`. |
| **`mastermind_log`** *(V2)* | Append-only Mastermind succession & continuity ledger (`entry_id` PK AUTOINCREMENT, `session_id`, `model`, `event_kind`, `from_session_id`, `from_model`, `summary`, `doc_revision`, `doc_snapshot_json`, `created_at`). | `event_kind IN ('registered', 'takeover', 'checkpoint', 'plan_update', 'handoff')`; index `idx_mastermind_log_created`. |
| **`mastermind_takeovers`** *(V3)* | TUI confirmation queue for live Mastermind overtake requests (`request_id` PK AUTOINCREMENT, `challenger_session_id`, `challenger_client`, `challenger_model`, `current_session_id`, `current_client`, `current_model`, `reason`, `status`, `created_at`, `decided_at`). | `status IN ('pending', 'approved', 'denied', 'cancelled', 'expired')`; index `idx_mastermind_takeovers_status`. |
| **`locks`** | Module-level write guards (`lock_id` PK AUTOINCREMENT, `module_path`, `owner_session_id`, `task_id`, `locked_by`, `reason`, `expires_at`, `created_at`). | `locked_by IN ('mastermind', 'human', 'worker')`; `expires_at` is optional unix ms timestamp (`NULL` = no expiry). |
| **`graph_files`** | Content-addressed file index (`file_path` PK, `file_hash` BLAKE3 hex, `language`, `indexed_at`). | Parent table for incremental CodeGraph invalidation. |
| **`graph_nodes`** | File and symbol definitions (`node_id` PK AUTOINCREMENT, `file_path`, `file_hash`, `symbol_name`, `kind`, `start_line`, `end_line`). | `file_path` FK `ON DELETE CASCADE`; indexes `idx_graph_nodes_symbol`, `idx_graph_nodes_file`. |
| **`graph_edges`** | Directed call/import/reference edges (`edge_id` PK AUTOINCREMENT, `src_node_id`, `dst_node_id`, `dst_name`, `edge_kind`). | `src_node_id` FK `ON DELETE CASCADE`; `dst_node_id` FK `ON DELETE SET NULL`; `edge_kind IN ('calls', 'imports', 'references')`; indexes `idx_graph_edges_src`, `idx_graph_edges_dst`, `idx_graph_edges_dst_name`. |
| **`graph_fts`** | SQLite FTS5 external-content virtual table (`symbol_name`, `file_path`, `content='graph_nodes'`, `content_rowid='node_id'`). | Kept synchronized by `AFTER INSERT` (`graph_nodes_ai`), `AFTER DELETE` (`graph_nodes_ad`), and `AFTER UPDATE` (`graph_nodes_au`) triggers. |
| **`security_findings`** *(V6)* | Problems found, per task or for the whole project (`scope`, `finding_id`, `rule_id`, `source`, `severity`, `title`, `why`, `fix`, `file_path`, `line`, `snippet` with secrets hidden, `first_seen`, `fixed_at`). | Unique per `scope` and `finding_id`. |
| **`security_ignores`** *(V6)* | Findings a person ignored, with the reason. | `finding_id` PK. |
| **`security_reviews`** *(V6)* | Tasks an AI reviewed for security problems. | `task_id` PK. |
| **`meta`** | Key-value configuration, cursor, and state store (`key` PK, `value`). | Accessed via `Store::get_meta` / `Store::set_meta`. |

### `meta` Table Keys

| Key / Pattern | Module | Value & Usage |
| :--- | :--- | :--- |
| `mastermind_doc` (`MASTERMIND_DOC_META_KEY`) | `src/core/mastermind.rs` | JSON `MastermindDoc` (`revision`, `updated_by_session_id`, `updated_by_model`, `project_goal`, `architecture_overview`, `decisions`, `conventions`, `dispatch_mode`, `current_phase`, `completed_summary`, `open_questions`, `next_steps`, `risks_and_constraints`, `takeover_notes`). |
| `workflow_config` (`WORKFLOW_CONFIG_META_KEY`) | `src/core/config.rs` | JSON `WorkflowConfig` (`review_mode`, `merge_policy`, `max_parallel_workers`, `preferred_llms`, `test_command`, `project_notes`, `security_policy`). |
| `gary_pet_state` (`PET_STATE_META_KEY`) | `src/core/pet.rs` | JSON `PetState` (`name`, `xp`, `level`, `happiness`, `hunger`, `hat_index`, `tasks_celebrated`, `last_interaction_ms`) for the TUI companion snail. |
| `review_note:<task_id>` | `src/core/tasks.rs`, `src/tui/app.rs` | Optional approval notes stored when `tasks::approve` merges a task and displayed in the TUI. |
| `base_branch:<task_id>` | `src/worktree/mod.rs`, `src/core/tasks.rs` | Branch checked out in the main checkout when `ensure_worktree` created `gary/<task_id>`; the only branch `tasks::approve` merges the task into. Kept while the task branch is reused, replaced when it is created again, absent if `HEAD` was detached. |
| `security_scan` | `src/security/store.rs` | JSON record of the last check of the whole project. |
| `security_override:<task_id>` | `src/security/store.rs` | Why a person merged the task with serious problems open. |
| `last_sync:<session_id>` | `src/core/tasks.rs` | Unix ms cursor stored per Mastermind `session_id` by `sync_state` to compute incremental task/failure deltas. |
| `last_index_ms` | `src/graph/mod.rs`, `src/graph/indexer.rs` | Unix ms timestamp of the last CodeGraph index; `graph::ensure_fresh(store, 30_000)` triggers incremental re-indexing in `query_graph` if older than 30 seconds. |

---

## 5. Task DAG Lifecycle State Machine

`src/core/tasks.rs` manages the task DAG (`plan_tasks` validates all `depends_on` references and enforces acyclicity via `validate_dag_tx` / `dfs_cycle`), execution waves (`brief::compute_execution_waves`), and the role-split review gate (`submit`, `approve`, `reject`, `rethink`):

```mermaid
stateDiagram-v2
    [*] --> ready : "plan_tasks()"

    ready --> in_progress : "claim_task() [all depends_on == done]"
    orphaned --> in_progress : "claim_task() [re-claimed by worker]"

    in_progress --> in_progress : "log_checkpoint(checkpoint | failed)"
    in_progress --> ready : "log_checkpoint(abandoned) or rethink()"
    in_progress --> orphaned : "liveness::sweep() or MCP EOF disconnect"
    in_progress --> review : "submit_or_review(submit) [commits & runs hook]"

    orphaned --> ready : "rethink() [stashes diff, logs abandoned]"

    review --> done : "submit_or_review(approve) or M in the terminal dashboard [merge --no-ff + remove worktree + release locks]"
    review --> ready : "submit_or_review(reject) or X in the terminal dashboard [rejected_count < 3]"
    review --> blocked : "submit_or_review(reject) or X in the terminal dashboard [rejected_count >= 3]"
```

- **Priority & Dependency Scheduling:** When `claim_task` is invoked without an explicit `task_id`, it selects the highest `priority` (descending), earliest `created_at` (ascending) task in `ready` or `orphaned` whose `depends_on` tasks are all `done`. Calling `claim_task` while the same `session_id` already holds an `in_progress` task is idempotent if `task_id` matches or is omitted.
- **Forensic Handoff Ledger (`attempts`):** Every `checkpoint`, `failed`, `abandoned`, `submitted`, and `rejected` event appends an `AttemptRecord` containing `summary`, optional `error_log`, `rejected_approach`, and `diff_summary`. Both `claim_task` and `build_starter_prompt` surface prior `attempts` so subsequent workers or models avoid repeating failed approaches.

---

## 6. Offline 10-Language `tree-sitter` + BLAKE3 CodeGraph Engine

`src/graph/` builds and queries a local symbol and dependency graph without network calls or external language servers:

1. **10 Supported Languages (`src/graph/languages.rs`):** `LangId` covers `Rust` (`.rs`), `TypeScript` (`.ts`), `Tsx` (`.tsx`), `JavaScript` (`.js`, `.jsx`, `.mjs`, `.cjs`), `Python` (`.py`), `Go` (`.go`), `Java` (`.java`), `C` (`.c`, `.h`), `Cpp` (`.cc`, `.cpp`, `.hpp`, `.cxx`), and `Bash` (`.sh`, `.bash`). Each `CompiledLanguage` pairs the grammar's `TAGS_QUERY` (with `TS_FALLBACK_JS_TAGS_QUERY` fallback for TypeScript/TSX), optional `extra_query` patterns (Rust/C/C++/Bash calls and defs), and a language-specific `import_query`.
2. **Incremental BLAKE3 Indexing (`src/graph/indexer.rs`):**
   - `index_repo(store, full)` walks the repository via `ignore::WalkBuilder` (honoring `.gitignore`, skipping `.git`, `.gary`, `worktrees_dir`, and files exceeding `MAX_FILE_BYTES = 1_048_576`).
   - Computes `blake3::hash(&bytes)` for each file. When `full == false`, files matching `graph_files.file_hash` are skipped, deleted files are purged from `graph_files` (cascading to `graph_nodes`, `graph_edges`, and `graph_fts` via triggers), and only modified/new files are re-parsed.
   - Each parsed file emits a synthetic `"file"` node (`1..=line_count`) plus definition nodes (`ParsedDef`). Call sites are attributed to the tightest enclosing definition (`enclosing_def`, falling back to the file node) as `"calls"` edges; imports attach to the file node as `"imports"` edges.
3. **Two-Pass Edge Resolution (`src/graph/resolve.rs`):**
   - **Pass 1 (`imports`):** Resolves `dst_node_id` to target `"file"` nodes using language-aware rules (JS/TS relative + `index.*`, Python relative/dotted + `__init__.py`, Rust `crate::`/`self::`/`super::`/`mod`, Go package directory suffixes, C/C++ relative/suffix `#include`s, Java `.java` path suffixes, Bash `source`/`.`).
   - **Pass 2 (`calls`):** Resolves `dst_node_id` by preferring (1) a matching symbol in the same file, (2) a matching symbol in a file imported by `src_file`, or (3) the first lexicographical match across the repo.
4. **Depth-1 / Depth-2 Queries (`src/graph/query.rs`):**
   - `resolve_target` resolves the query string in 4 tiers: (1) exact `file_path`, (2) path suffix (`LIKE '%/<target>'`), (3) exact `symbol_name`, (4) `graph_fts` `bm25(graph_fts)` prefix search (`"token"*`).
   - `query_graph(conn, target, depth)` clamps `depth` to `1..=2`, returns 1-hop `callers`, `callees`, `imports`, `imported_by`, optional `hop2: Option<Hop2Slice>` (for `depth == 2`, deduplicated against hop-1 and target files), active overlapping `locks`, and file-level `CouplingMetrics { fan_in, fan_out }`. Result lists are capped at `LIST_CAP = 50` (setting `truncated = true`).
   - `module_coupling_table` and `file_neighbors` power the Files view and 1–2 hop collision detection.

---

## 7. Linked Git Worktrees & Pre-Commit Lock-Guard Hook

All file-system git isolation in `src/worktree/mod.rs` shells out to the system `git` binary via `src/util/git.rs`:

- **Task Worktree Provisioning:** `validate_task_id` enforces `^[A-Za-z0-9_-]{1,40}$`. `ensure_worktree` creates `<worktrees_dir>/<task_id>` on branch `gary/<task_id>` (reusing an existing registered checkout if `git worktree list --porcelain` confirms it, or attaching the existing branch, or creating it from the branch checked out in the main checkout). Creating the task branch records that base branch in `meta` as `base_branch:<task_id>`; if `HEAD` is detached, nothing is recorded.
- **Branch Diffs, Stashing & Merging:** `changed_files`, `diff_text`, and `diff_stat` compute changes relative to `merge_base(root, branch, recorded)` plus dirty/untracked files. `rethink` calls `worktree::stash` (`git stash push -u`) before resetting the task to `ready`. `approve` calls `merge_task_branch` (refusing before any change if the main checkout is not on the recorded `base_branch:<task_id>` or `HEAD` is detached, and if tracked files there are dirty, running `git merge --no-ff --no-edit <branch>`, and running `git merge --abort` on conflict) followed by `remove_worktree` (`git worktree remove --force`, preserving the branch ref). A task without a record, such as one created by an older version, merges into whatever is checked out. `merge_base` compares the task branch with `refs/heads/<recorded>`, the branch the task started from, so diffs do not depend on what is checked out in the main checkout. For a task without a record, or whose recorded branch no longer exists, it uses the `HEAD` of the main checkout instead.
- **Pre-Commit Hook Guard (`assets/hooks/pre-commit.sh`, `src/cli/hook.rs`):**
  - `install_hook_with_bin` locates the hooks dir via `git rev-parse --path-format=absolute --git-path hooks` (`core.hooksPath`-aware), preserves any existing non-G.A.R.Y. `pre-commit` script by renaming it to `pre-commit.gary-chained`, and writes `assets/hooks/pre-commit.sh` with `__GARY_BIN__` substituted (`0o755`).
  - On commit, the hook runs `pre-commit.gary-chained` (if executable) and then `exec "$GARY_BIN" hook pre-commit`.
  - `src/cli/hook.rs` checks `git rev-parse --abbrev-ref HEAD`; commits on non-`gary/*` branches immediately succeed. On `gary/<task_id>`, it opens `Store::open(repo)` (resolving via `--git-common-dir` to the shared `state.db`), collects `git diff --cached --name-only`, and runs `locks::check_staged_violations`. Any staged file matching an unexpired lock where `locked_by == "human"` or `lock.task_id != Some(task_id)` aborts the commit with exit code `1` and prints `GARY: <file> is locked by <locked_by> (<reason>)`.

---

## 8. OS PID/PPID Liveness Inference (`src/core/liveness.rs`)

G.A.R.Y. avoids stale heartbeat assumptions by inspecting live OS process trees with `sysinfo::System`:

- **PID-Reuse-Safe Dead Session Sweeping (`liveness::sweep`):** At registration, `GaryServer::new` records `pid`, `ppid`, and `proc_start_time` (`current_proc_start_time(pid)`). `sweep(store)` refreshes all OS processes and compares both `pid` and `proc_start_time == proc.start_time()`. Dead sessions are passed to `sessions::disconnect_in_tx`, setting `sessions.status = 'disconnected'`, clearing `current_task_id`, and marking their `in_progress` tasks as `orphaned` while leaving worktrees intact on disk.
- **Worker Activity Inference (`liveness::infer_status`):** For every active `worker` session holding an `in_progress` task, `infer_status` inspects:
  1. **Descendant Test Runners (`'testing'`):** Builds a parent-to-children PID map and DFS-walks descendants of the session's `ppid` (the parent IDE/CLI process tree) matching `TEST_RUNNER_MARKERS` (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `npm test`, `pnpm test`, `mvn`, `gradle`).
  2. **Recent Worktree File Activity (`'coding'`):** If no test runner is active, walks up to 2,000 non-`.git` files in `worktree_path` via `ignore::WalkBuilder`; if any file's mtime is within the last 60,000 ms, sets `'coding'`.
  3. **Idle Fallback (`'idle'`):** Otherwise transitions the session to `'idle'`.

---

## 9. Multi-Session / Multi-Repo MCP Server Multiplexing & Stdout Invariant

### Stdout JSON-RPC Safety Invariant

Because `gary mcp` communicates over `stdin`/`stdout` using `rmcp::transport::stdio()`, **any** stray byte written to `stdout` corrupts JSON-RPC framing. G.A.R.Y. enforces this invariant at two levels:

1. **Compile-time lints:** `#![deny(clippy::print_stdout, clippy::print_stderr)]` is declared in `src/mcp/mod.rs`, `src/store/mod.rs`, `src/graph/mod.rs`, and `src/worktree/mod.rs`.
2. **Mode-isolated tracing (`src/logging.rs`):** `LogMode::Mcp` directs `tracing` output solely to `<GARY_DATA_DIR>/logs/mcp.log` (plus `stderr` only when `GARY_LOG` is explicitly set) and never writes to `stdout`. (`LogMode::Tui` writes only to `tui.log`; `LogMode::Cli` writes to `stderr`.)

### Shared IDE MCP Server Multiplexing (`src/mcp/mod.rs`)

IDEs such as Antigravity or Claude Code frequently launch a single long-lived `gary mcp` process shared across multiple concurrent agent conversations and even multiple workspace repositories. `GaryServer` isolates them inside `McpState` (protected by `Arc<Mutex<McpState>>` and executed via `tokio::task::spawn_blocking`):

```mermaid
sequenceDiagram
    participant C1 as "Conversation 1 (Mastermind, Repo A)"
    participant C2 as "Conversation 2 (Worker, Repo A)"
    participant C3 as "Conversation 3 (Worker, Repo B)"
    participant MCP as "Shared gary mcp Process (McpState)"
    participant SA as "Store A (state.db)"
    participant SB as "Store B (state.db)"

    MCP->>SA: "initialize / on_initialized (initial_repo or list_roots)"
    C1->>MCP: "register_session(role='mastermind', repo_path=A)"
    MCP->>SA: "create/register default_session_id (default_session_registered=true)"
    MCP-->>C1: "session_id = SID_1"

    C2->>MCP: "register_session(role='worker', repo_path=A)"
    Note over MCP: "default_session_registered is true -> allocates fresh UUID"
    MCP->>SA: "create/register fresh SID_2"
    MCP-->>C2: "session_id = SID_2"

    C3->>MCP: "register_session(role='worker', repo_path=B)"
    MCP->>SB: "open_repo_store(B) -> Store::init(Global) + index_repo"
    MCP->>SB: "create/register fresh SID_3"
    MCP-->>C3: "session_id = SID_3"

    C2->>MCP: "claim_task(task_id='T001', session_id=SID_2)"
    MCP->>MCP: "run_with_session looks up session_repos[SID_2] -> Repo A"
    MCP->>SA: "tasks::claim_task(Store A, SID_2)"
    MCP-->>C2: "worktree_path + graph_slices + locks + attempts"

    C3->>MCP: "query_graph(target='main.rs', session_id=SID_3)"
    MCP->>MCP: "run_with_session looks up session_repos[SID_3] -> Repo B"
    MCP->>SB: "graph::query::query_graph(Store B)"
    MCP-->>C3: "GraphSlice for Repo B"
```

- **State Maps in `McpState`:**
  - `stores: HashMap<PathBuf, Store>`: caches an open `Store` per canonical repository root (auto-initializing in `StoreMode::Global` and running `index_repo(..., true)` via `open_repo_store` if a git repo has not been initialized yet).
  - `session_repos: HashMap<String, PathBuf>`: binds each `session_id` to its target canonical repository root.
  - `default_session_id` & `default_session_registered`: the first `register_session` call without an explicit `session_id` binds the server's initial `default_session_id`; every subsequent `register_session` call without an explicit `session_id` generates a fresh `uuid::Uuid::new_v4()` so parallel conversations never overwrite each other.
- **Session Routing (`run_with_session`):** When callers pass `session_id`, `run_with_session` resolves the exact `(repo_root, session_id)` pair from `session_repos` (or explicit `repo_path`). If `session_id` is omitted, `disambiguate_shared_session` attempts role/task-based disambiguation (`SessionHint::Any`, `Mastermind`, `Worker { task_id }`) and fails with an explicit error if multiple sessions share the process ambiguously.
- **Role Enforcement & Mastermind Lease:** `sessions::require_role` gates `plan_tasks`, `sync_state`, and `submit_or_review(approve|reject)` to `Role::Mastermind`, and `claim_task`, `log_checkpoint`, and `submit_or_review(submit)` to `Role::Worker`. Registering as `Role::Mastermind` checks `liveness::pid_alive` on any other active Mastermind session—auto-disconnecting dead owners and rejecting live conflicts unless `force_takeover = true`.
- **Clean EOF Shutdown:** When the MCP stdio transport closes (`service.waiting().await`), `serve()` disconnects every tracked `(sid, root)` pair in `session_repos`, transitioning any unfinished `in_progress` tasks to `orphaned` for seamless handoff.
