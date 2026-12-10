# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**Run multiple AI coding agents on one repository without file collisions, lost context, or messy branches.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![GitHub Releases](https://img.shields.io/github/v/release/jasyohuang/gary?label=Download%20Release)](https://github.com/jasyohuang/gary/releases)

G.A.R.Y. (`gary`) is a **single standalone binary** combining a passive side-pane TUI cockpit (`gary tui`), an offline `tree-sitter` CodeGraph (`gary ask`), an MCP air-traffic controller (`gary mcp`), and a cross-CLI config provisioner (`gary setup`). It never wraps or hijacks your AI terminals — run **Claude Code**, **Google Antigravity**, **OpenCode**, or **Codex CLI** normally while `gary` coordinates tasks, worktrees, module locks, and handoffs behind the scenes.

---

## Step 1: Download & Install

Only **`git`** is required on your `PATH`. SQLite (WAL + FTS5), all 10 language grammars, skills, and git hooks are compiled directly into the single `gary` binary.

### Option A: One-Line Installer (macOS / Linux)

```sh
curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

To pin a specific release tag:

```sh
GARY_VERSION=v0.1.0 curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

### Option B: Manual Download from GitHub Releases

1. Download `gary-<os>-<arch>.tar.gz` from [GitHub Releases](https://github.com/jasyohuang/gary/releases).
2. Extract and run the built-in installer to place `gary` into `~/.local/bin` and configure your shell `PATH`:

```sh
tar -xzf gary-*.tar.gz
./gary install --add-to-path
```

Reload your shell (or `source ~/.zshrc`) and verify from any directory:

```sh
gary --version
```

> **Platforms:** Built and verified on macOS (`arm64`) and supported on Linux (`arm64`, `x86_64`). Windows is currently untested (the pre-commit hook uses POSIX `sh` and OSC 52 clipboard output opens `/dev/tty`).

---

## Step 2: Connect Your AI CLIs

Run `gary setup` once to register `gary mcp` and install the `gary-mastermind` and `gary-worker` skills across every AI coding CLI detected on your machine:

```sh
gary setup
```

`gary setup` edits JSONC and TOML files surgically (keeping comments and existing servers intact), creates a `.gary.bak` backup on first edit, and is safe to re-run anytime.

| CLI | Global MCP Config | Global Skills Path |
| :--- | :--- | :--- |
| **Claude Code** | `~/.claude.json` | `~/.claude/skills/gary-{mastermind,worker}/SKILL.md` |
| **Google Antigravity** | `~/.gemini/config/mcp_config.json` | `~/.gemini/config/skills/gary-{mastermind,worker}/SKILL.md` |
| **OpenCode** | `~/.config/opencode/opencode.json` | `~/.config/opencode/skills/gary-{mastermind,worker}/SKILL.md` |
| **Codex CLI** | `~/.codex/config.toml` | `~/.codex/skills/gary-{mastermind,worker}/SKILL.md` |

> **Important:** Antigravity requires global skills flat one level deep under `~/.gemini/config/skills/` (which `gary setup` handles automatically).

Useful options:

```sh
gary setup --dry-run                       # Preview changes before writing
gary setup --only claude,codex             # Configure only specific CLIs
gary setup --local                         # Write repo-local configs (.mcp.json, .agents/, etc.)
gary setup --global --remove               # Cleanly remove gary MCP entries & gary-* skills
```

**Restart any open AI CLIs** so they load the `gary` MCP server and skills.

---

## Step 3: Hands-On Tutorial — Your First Multi-Agent Session

### 3.1 Initialize Your Repository

```sh
cd /path/to/your/repo
gary init
```

- When run interactively, `gary init` walks you through a quick **Workflow Wizard** (storage mode, review mode: `human_triggered` vs `auto_watch`, max parallel workers, preferred LLM CLIs, and test command). Pass `--yes` to accept defaults non-interactively, or update preferences later via `gary config --edit`.
- **Global mode (default):** Stores `state.db` and isolated worker worktrees under your OS app data directory — **`git status` stays 100% clean**.
- **Local mode (`gary init --local`):** Stores state in `./.gary/` and adds `/.gary/` to `.gitignore` if you want to share task state with teammates.

### 3.2 Open `gary tui` in a Side Pane

Split your terminal (iTerm2, tmux, WezTerm, Ghostty, VS Code, etc.) so your AI CLIs run on the left and `gary tui` sits passively on the right:

```text
+--------------------------------------------+-------------------------------+
|  Pane 1: Mastermind (e.g. Claude / Codex)  |  Side Pane: `gary tui`        |
|  $ claude                                  |  _@_o G.A.R.Y. [global] repo  |
|  > Use the gary-mastermind skill to...     |  1 Pulse · 2 Board · 3 Radar  |
+--------------------------------------------+-------------------------------+
|  Pane 2: Worker 1 (e.g. OpenCode)          |  ⠋ [MASTERMIND] CODING        |
|  $ opencode                                |  ⠙ [WORKER]     CODING  T001  |
|  > Use the gary-worker skill to...         |  [=   ] [WORKER] TESTING T002 |
+--------------------------------------------+-------------------------------+
```

Launch the cockpit:

```sh
gary tui
```

### 3.3 Start One Mastermind Session

In Pane 1, start your preferred planning model (e.g., Claude Opus or Codex) and give it a prompt like:

```text
Use the gary-mastermind skill to analyze the codebase around <feature/module>,
break the work into independent tasks with clear acceptance criteria, lock shared
interfaces, and coordinate workers.
```

What happens automatically:
- `gary mcp` detects the CLI client & parent PID (`ppid`) on connect, so `[1] Pulse` shows it immediately.
- If workflow preferences or requirements aren't fully specified yet, the Mastermind runs an interactive discovery Q&A before planning.
- The Mastermind claims the **single-Mastermind lease**, queries `query_graph` (1–2 hop callers, callees, coupling), and calls `plan_tasks` to build a dependency DAG, lock shared interfaces, and group tasks into **Execution Waves** (`parallel` vs `serial`).
- Rather than spawning hidden sub-threads by default, G.A.R.Y. generates a ready-to-paste **Starter Prompt** for each task so you can launch each session in your preferred LLM CLI!

### 3.4 Launch Parallel or Serial Worker Sessions via Starter Prompts

Pick any unblocked task from Wave 1 (or grab its prompt from `[2] Board` with **`s`**, or run `gary ask "prompts"` / `gary ask "prompt T001" --copy`). Paste that Starter Prompt into Panes 2, 3, etc. (using Claude Code, Codex, OpenCode, Antigravity — mix and match models anytime!):

```sh
gary ask "waves"              # See which tasks can run in parallel vs serially
gary ask "prompt T001" --copy # Copy a ready-to-paste Starter Prompt for Wave 1
```

- **Human-in-the-Loop Validation (Default):** Workers notify you when their task enters `review`, and Mastermind validates only when you ask it to check (`sync_state` -> `submit_or_review`) or when you merge/reject in `[4] Gate`.
- **Optional Zero-Token Listener (`auto_watch`):** If you want Mastermind to wake automatically when workers submit/fail/orphan, configure `review_mode = "auto_watch"` (`gary config --review-mode auto_watch`) and Mastermind can run `gary watch --events review,failed,orphaned --json` between steps with zero LLM tokens spent polling.

What happens automatically:
- Each worker calls `claim_task()`, receives an **isolated linked git worktree** (`<state>/worktrees/<task_id>` on branch `gary/<task_id>`), the CodeGraph slice, active locks, and any prior failure/handoff history.
- Workers edit only inside their own worktree.
- If a worker tries to commit a change to a locked module, the installed git **pre-commit hook blocks the commit** (`GARY: <file> is locked`).
- When tests pass, the worker submits via `submit_or_review(action="submit")`, auto-committing to `gary/<task_id>` and moving the task to `review`.

### 3.5 Watch, Steer & Merge in `gary tui`

Switch between the 4 views with `1`–`4` or `Tab`:

1. **`[1] Pulse`:** Box-drawn **ATC Topology** (`TOWER -> WORKERS -> GATE` status cards), **Gary the Snail's interactive Terrarium** (evolves/celebrates on task completions; feed `f`, pat `P`, cycle unlocked hats `H`), session roster (`client · model`), workflow config summary, and orphan alerts.
2. **`[2] Board`:** Tasks tagged with Wave & parallelism (`W1∥` parallel vs `W2→` serial), grouped by `Ready`, `In Progress`, `Blocked / Orphaned`, `Review`, and `Done`. Inspector previews **Starter Prompts** (`s` to copy), specs, dependencies, and **Rejected Approaches / Error Logs**.
3. **`[3] Radar`:** Collapsible **Code Tree** (folders roll up locks `L`, active worker tasks `@T001`, and collisions `!`) paired with a box-drawn **Dependency Flow** (`CALLERS -> Selected Module -> CALLEES`) showing symbol-level coupling and collision alerts.
4. **`[4] Gate`:** Review queue with `syntect`-highlighted diffs against merge-base. Press **`M`** to merge a verified branch into `main` (`git merge --no-ff` + cleanup) or **`X`** to reject with feedback notes (3 rejections automatically mark a task `blocked`).

---

## Everyday Recipes

### Unstick a Stalled Agent & Switch Models (`rethink`)

If a worker is stuck in a loop or you want another model to take over cleanly:

- In `gary tui`, select the task and press **`r`** (confirms, captures the current diff + last error into `rejected_approach`, runs `git stash push -u`, and resets the task to `ready`).
- Or from the CLI:

```sh
gary rethink --task T002 --note "wrong mutex ordering" --yes
```

Start a fresh worker session (with any model) and tell it to `Use the gary-worker skill` — `claim_task()` hands it the exact `rejected_approach` and `error_log` so it won't repeat the dead end.

### Copy a Handoff Brief (`y` / `gary ask "brief ..."`)

Press **`y`** on any task in `gary tui` (or run `gary ask "brief T001" --copy`) to copy a structured Markdown brief (spec, acceptance criteria, worktree path, attempts, error logs, and CodeGraph context) via OSC 52 and your OS clipboard (`pbcopy`, `wl-copy`, `xclip`, `clip.exe`).

### Query the CodeGraph & Ledger with Zero Tokens (`gary ask`)

`gary ask` answers dependency and status questions deterministically without spending LLM tokens:

```sh
gary ask "callers of register_session"
gary ask "impact src/core/tasks.rs" --json
gary ask "locks"
gary ask "tasks"
gary ask "brief T001" --copy
```

| Query Pattern | Result |
| :--- | :--- |
| `callers of <X>` / `who calls <X>` | 1-hop callers of symbol or file `<X>` |
| `callees of <X>` / `what does <X> call` | 1-hop callees from `<X>` |
| `impact <X>` / `blast <X>` | 2-hop blast radius + coupling + locks |
| `deps <X>` / `imports <X>` | File imports and `imported_by` |
| `locks` / `locks on <X>` | Active module locks |
| `tasks` / `status` | All tasks and statuses |
| `task <ID>` / `brief <ID>` / `handoff <ID>` | Task summary or full Markdown handoff brief |
| `waves` / `prompts` / `prompt <ID>` | Topological parallel/serial execution waves and worker Starter Prompts |
| `<anything else>` | FTS5 prefix search across symbols and paths |

### Switch Repositories (`p`)

In `gary tui`, press **`p`** to open the Project Switcher across all repositories initialized on your machine.

### Recover from Crashed Agents & Check Health (`doctor`)

If an agent terminal crashes or closes abruptly, run `gary doctor` (or wait for `gary tui`'s 2-second liveness sweep) to mark dead PIDs `disconnected` and turn their active tasks into `orphaned` so another worker can reclaim them:

```sh
gary doctor
gary doctor --json
```

---

## TUI Keybindings Cheat Sheet

> **Mouse capture is OFF by default** so native terminal text selection and copy work normally. Press `m` to toggle mouse capture if needed.

| Key | Action |
| :--- | :--- |
| `1`–`4` / `Tab` / `Shift+Tab` / `<-` `->` | Switch between `Pulse`, `Board`, `Radar`, and `Gate` |
| `j` / `k` or `Up` / `Down` | Move list selection (or scroll focused inspector) |
| `g` / `G` or `Home` / `End` | Jump to top or bottom of list/inspector |
| `PgUp` / `PgDn` / `Ctrl+U` / `Ctrl+D` | Page or half-page scroll |
| `Enter` / `Esc` | Focus/drill into inspector drawer / step back (never quits at root) |
| `i` | Toggle inspector drawer (auto-splits `>= 80` cols, drill-down `< 80`) |
| `/` | Filter current list |
| `Ctrl+P` or `:` | Open fuzzy Command Palette (also toggles ASCII / motion / color mode) |
| `z` / `L` | Freeze/resume live polling / Open session Message Log |
| `p` | Open repository Project Switcher |
| `s` | Copy ready-to-paste Worker **Starter Prompt** for selected task (OSC 52) |
| `y` | Copy Markdown handoff brief for selected task |
| `f` / `P` / `H` | Feed Gary (+XP) / Pet Gary / Cycle Gary's unlocked hats |
| `r` | Rethink selected task (`y` confirms; `Enter`/`Esc` cancels safely) |
| `l` / `Space` / `h` | In `Radar`: Toggle human lock / fold folder / jump to parent directory |
| `R` | Refresh & re-index CodeGraph |
| `[` / `]` / `M` / `X` | In `Gate`: Jump diff hunks / Merge (`y` confirms) / Reject review task |
| `m` | Toggle mouse capture (OFF by default) |
| `?` / `q` / `Ctrl+C` | Toggle help / Quit |

---

## CLI Reference

Global flags: `--repo <PATH>` (works from repo subdirectories or linked worktrees) and `--credits` (`THIRD_PARTY_NOTICES`). Retro single-dash aliases `-init`, `-ask`, and `-rethink` are also supported.

| Command | Flags | Description |
| :--- | :--- | :--- |
| `gary init` | `--local`, `--global`, `--no-index`, `--yes`, `--interactive` | Initialize SQLite WAL store, hook, CodeGraph, and optional workflow wizard |
| `gary config` | `--edit`, `--json`, `--review-mode`, `--merge-policy`, `--max-workers`, `--llms`, `--test-cmd` | View or update human-in-the-loop / parallel / LLM workflow preferences |
| `gary watch` | `--events <LIST>`, `--timeout <SECS>`, `--interval-ms <MS>`, `--json` | Zero-token SQLite WAL listener that exits when review/failure/orphan events arrive |
| `gary setup` | `--local`, `--global`, `--remove`, `--only <LIST>`, `--dry-run` | Provision or remove MCP configs and `gary-*` skills across AI CLIs |
| `gary install` | `--dir <PATH>`, `--add-to-path`, `--uninstall` | Install `gary` onto your machine (default `~/.local/bin`) |
| `gary tui` | `--ascii`, `--reduced-motion`, `--no-color` | Launch the passive 4-tab side-pane cockpit |
| `gary ask <QUERY>...` | `--copy`, `--json` | Zero-token lookup against CodeGraph, locks, and task ledger |
| `gary rethink` | `--task <ID>`, `--note <TEXT>`, `-y` / `--yes` | Capture stalled diff/error into ledger, stash edits, reset task to `ready` |
| `gary index` | `--full` | Incrementally (or fully) re-index CodeGraph |
| `gary doctor` | `--json` | Verify `git`, SQLite WAL + `quick_check`, dead PID sweep, worktrees, hook, CLIs |
| `gary mcp` | — | Run the `stdio` JSON-RPC MCP server (invoked by AI CLIs) |

---

## How It Works

```mermaid
flowchart LR
    MM["Mastermind Agent"] -->|"stdio JSON-RPC"| MCP["gary mcp"]
    W1["Worker Agent 1"] -->|"stdio JSON-RPC"| MCP
    W2["Worker Agent 2"] -->|"stdio JSON-RPC"| MCP
    MCP -->|"WAL + FTS5"| DB[("SQLite state.db")]
    MCP -->|"AST + BLAKE3"| CG["CodeGraph Engine"]
    CG --> DB
    MCP -->|"git CLI"| WT["Worktrees & Pre-Commit Hook"]
    TUI["gary tui"] -->|"polling + Gate merge/reject"| DB
    TUI -->|"diff / merge"| WT
```

```mermaid
stateDiagram-v2
    [*] --> ready: "plan_tasks"
    ready --> in_progress: "claim_task (deps done)"
    in_progress --> review: "submit (auto-commit + hook)"
    in_progress --> orphaned: "session dies / sweep"
    in_progress --> ready: "gary rethink / abandoned"
    orphaned --> in_progress: "claim_task (reclaim)"
    orphaned --> ready: "gary rethink"
    review --> done: "approve (merge --no-ff)"
    review --> ready: "reject (count < 3)"
    review --> blocked: "reject (3rd rejection)"
    done --> [*]
```

### MCP Tools Exposed by `gary mcp`

| Tool | Role | Key Arguments | Purpose |
| :--- | :--- | :--- | :--- |
| `register_session` | Both | `role`, `model`, `force_takeover?`, `repo_path?`, `session_id?` | Returns a unique `session_id` per conversation, claims Mastermind lease or registers Worker, binds `repo_path` |
| `query_graph` | Both | `target`, `depth?` (`1` or `2`), `session_id?`, `repo_path?` | 1–2 hop callers, callees, imports, coupling, active locks |
| `sync_state` | Mastermind | `session_id?` | Delta of task changes, failures, orphans, review queue, dirty files, locks, waves, workflow config |
| `plan_tasks` | Mastermind | `tasks`, `locks?`, `session_id?` | Upserts acyclic task DAG, acquires module locks, returns execution waves + Starter Prompts |
| `claim_task` | Worker | `task_id?`, `session_id?` | Claims task, provisions worktree, returns spec + graph slice + `attempts` |
| `log_checkpoint` | Worker | `task_id`, `outcome`, `summary`, `error_log?`, `rejected_approach?`, `session_id?` | Logs `checkpoint`, `failed`, or `abandoned` (`abandoned` resets to `ready`) |
| `submit_or_review` | Role-split | `task_id`, `action`, `notes?`, `session_id?` | Worker: `submit`; Mastermind: `approve` or `reject` |

---

## Troubleshooting / FAQ

- **Something looks off?** Run `gary doctor` — it checks `git`, SQLite WAL health, `quick_check`, dead sessions, worktree consistency, hook paths, and CLI configs.
- **"not initialized — run `gary init`":** Run `gary init` inside the repo first (though `gary mcp` also auto-initializes git repos in global mode).
- **Commit blocked by `GARY: <file> is locked`:** A Mastermind, task, or human lock protects that path. Run `gary ask locks` or press `l` on `[3] Radar` to inspect/toggle human locks. Never use `--no-verify`.
- **Agent terminal closed mid-task:** `gary doctor` or `gary tui` marks the task `orphaned` and keeps its worktree intact so another worker can reclaim it via `claim_task`, or reset it with `gary rethink`.
- **Where are MCP logs?** `<GARY_DATA_DIR>/logs/mcp.log` (set `GARY_LOG=info` or `debug` for verbose logs; `stdout` stays strictly reserved for JSON-RPC 2.0).
- **Can't highlight text in `gary tui`?** Press `m` to ensure mouse capture is OFF.

---

<details>
<summary><strong>Advanced Configuration, Source Build &amp; Contributing</strong></summary>

### Environment Variables

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `GARY_DATA_DIR` | OS app data dir (`~/Library/Application Support/gary` on macOS, `~/.local/share/gary` on Linux) | Override central registry, global stores, provisioned record, and logs |
| `GARY_HOME_DIR` | OS home directory | Override home directory used by `gary setup`, `gary install`, and `gary doctor` |
| `GARY_LOG` | `warn` | `tracing` `EnvFilter`; when set during `gary mcp`, also logs to `stderr` (never `stdout`) |
| `NO_COLOR` | _(unset)_ | Disable color output in `gary tui` and rely on border weights / reverse video / symbols |
| `GARY_ASCII` | `0` | Force ASCII borders and progress bars (`1` / `true`, auto-enabled on non-UTF-8 locales) |
| `GARY_REDUCED_MOTION` | `0` | Disable idle animations and spinners in `gary tui` (`1` / `true`) |

### State Directory Layout

```text
<GARY_DATA_DIR>/
├── registry.json                 # Known repositories (local & global)
├── provisioned.json              # Provisioned AI CLI configs & skills
├── logs/
│   ├── mcp.log                   # MCP server logs
│   └── tui.log                   # TUI logs
└── projects/<16-char-blake3>/    # Global-mode state (or ./.gary/ in local mode)
    ├── state.db                  # SQLite WAL + FTS5 database
    └── worktrees/<task_id>/      # Linked git worktree on branch gary/<task_id>
```

### Building from Source & Running Tests

Requires **Rust 1.85+** (edition 2024) and a C compiler toolchain (Xcode CLT on macOS, `build-essential` on Linux):

```sh
git clone https://github.com/jasyohuang/gary.git
cd gary
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
./target/release/gary install --add-to-path
```

- **Codebase layout:** `src/{cli,core,graph,mcp,provision,store,tui,util,worktree}`, `assets/{hooks,skills}`, `scripts/install.sh`, `tests/{m1..m5,m7,m8,e2e}.rs`.
- **Stdout safety invariant:** `#![deny(clippy::print_stdout, clippy::print_stderr)]` is enforced across `core`, `store`, `graph`, `worktree`, and `mcp`.
- **Contributing:** Fork, branch (`git checkout -b feat/my-change`), keep `clippy -- -D warnings` clean, isolate filesystem tests with `GARY_DATA_DIR`/`GARY_HOME_DIR` temp dirs, and open a PR.

</details>

---

## Acknowledgements & License

CodeGraph AST indexing and dependency-query design was inspired by the MIT-licensed projects [`colbymchenry/codegraph`](https://github.com/colbymchenry/codegraph), [`sdsrss/code-graph-mcp`](https://github.com/sdsrss/code-graph-mcp), and [`websines/codegraph-mcp`](https://github.com/websines/codegraph-mcp), built on `tree-sitter`, SQLite, `ratatui`, and `rmcp`. Run `gary --credits` or read [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for full notices.

Licensed under the [MIT License](LICENSE).
