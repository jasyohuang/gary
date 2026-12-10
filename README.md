# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**A passive side-pane air-traffic control tower, incremental CodeGraph engine, MCP state coordinator, and cross-CLI provisioner for running multiple AI coding agents on one repository.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.85+](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)

---

## What is G.A.R.Y.?

`gary` (`gary-helper`) is a single ~19 MB standalone Rust binary built around four tightly integrated pillars:

1. **Passive Side-Pane TUI (`gary tui`):** A clean 4-tab terminal cockpit (`Pulse`, `Board`, `Radar`, `Gate`) that sits beside your AI coding CLI panes without ever wrapping, spawning, or intercepting them.
2. **Incremental CodeGraph (`tree-sitter` + BLAKE3):** Offline AST indexing across 10 bundled languages (Rust, TypeScript, TSX, JavaScript, Python, Go, Java, C, C++, Bash) stored in SQLite with FTS5 for 1–2 hop blast-radius, coupling, and zero-token lookups (`gary ask`).
3. **MCP State Coordinator (`gary mcp`):** A `stdio` JSON-RPC MCP server enforcing a single-Mastermind lease, DAG task planning, module locks, isolated `git worktree` checkouts, a pre-commit lock guard hook, and a forensic handoff ledger (`attempts`).
4. **Cross-CLI Provisioner (`gary setup`):** Auto-detects Claude Code, Google Antigravity, OpenCode, and Codex CLI, surgically patching MCP configs (preserving JSONC and TOML comments) and installing embedded role skills.

---

## Why G.A.R.Y.?

Running multiple AI coding agents in parallel across terminal panes usually breaks down in three ways:

- **Silent file collisions:** Two workers edit the same module or coupled callers/callees at the same time and overwrite each other's changes.
- **Amnesia on handoffs and model switches:** When an agent stalls, hits a context limit, or crashes, the next agent repeats the same broken approach because dead ends and error logs were never captured.
- **No shared visibility:** You end up `cd`-ing between branches and diffing manually just to see who is coding, testing, idle, or ready for review.

**Core Design Principles:**

- **Strictly Passive Toward Agent Terminals:** Never wraps or hijacks your LLM CLIs (`claude`, `agy`, `opencode`, `codex`, etc.). Run your agents normally and keep `gary tui` open in an adjacent pane.
- **Single Static Binary:** Bundled SQLite (WAL + FTS5), all 10 `tree-sitter` grammars, role `SKILL.md` prompts, and the pre-commit hook script compile straight into `gary` with zero Python, Node, or `libsqlite3` runtime dependencies (only OS system libraries).
- **Zero-Footprint Global Mode (Default):** State lives centrally under OS application data (`~/Library/Application Support/gary/` on macOS, `~/.local/share/gary/` on Linux), keeping `git status` completely clean. Opt into `./.gary/` with `--local` when you want team-shared state.
- **Git via System CLI:** Shells out to your `git` binary so SSH keys, GPG signing, `core.hooksPath`, and repository hooks work identically.

---

## How It Works

### Architecture

```mermaid
flowchart LR
    MM["Mastermind Agent (e.g. Claude / Codex)"] -->|"stdio JSON-RPC"| MCP["gary mcp"]
    W1["Worker Agent 1"] -->|"stdio JSON-RPC"| MCP
    W2["Worker Agent 2"] -->|"stdio JSON-RPC"| MCP
    MCP -->|"WAL + FTS5"| DB[("SQLite state.db")]
    MCP -->|"AST + BLAKE3"| CG["CodeGraph Engine"]
    CG --> DB
    MCP -->|"git CLI"| WT["Isolated Worktrees & Pre-Commit Hook"]
    TUI["gary tui (Side-Pane Cockpit)"] -->|"read-only polling + Gate actions"| DB
    TUI -->|"merge / diff"| WT
```

### Mastermind & Worker Roles

- **Mastermind (1 live session per repo):** Calls `register_session(role="mastermind", ...)`, queries `query_graph` to split work along low-coupling boundaries, locks shared interfaces and defines a dependency DAG via `plan_tasks`, monitors progress via `sync_state`, and gates merges with `submit_or_review(action="approve"|"reject")`. Only one live Mastermind PID holds the lease at a time unless `force_takeover=true` is passed.
- **Workers (1+ parallel sessions):** Call `register_session(role="worker", ...)` and `claim_task()`, receive an isolated linked worktree (`<state>/worktrees/<task_id>` on branch `gary/<task_id>`) plus the relevant CodeGraph slice and full `attempts` ledger, checkpoint failures via `log_checkpoint`, and submit via `submit_or_review(action="submit")` (which auto-commits dirty edits, triggering the pre-commit module lock hook).

### Task Lifecycle

```mermaid
stateDiagram-v2
    [*] --> ready: "plan_tasks"
    ready --> in_progress: "claim_task (deps done)"
    in_progress --> review: "submit (auto-commit + hook)"
    in_progress --> orphaned: "worker session dies / sweep"
    in_progress --> ready: "gary rethink / abandoned"
    orphaned --> in_progress: "claim_task (reclaim)"
    orphaned --> ready: "gary rethink"
    review --> done: "approve (merge --no-ff + cleanup)"
    review --> ready: "reject (attempts < 3)"
    review --> blocked: "reject (3rd rejection)"
    done --> [*]
```

---

## Installation

### Prerequisites

- **`git`** available on `PATH` (no Python, Node, or external SQLite runtime required — everything is bundled into the single `gary` binary).

### Quick Install (from GitHub Releases)

```sh
# Installs the latest release binary into ~/.local/bin and adds it to your shell PATH
curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh

# Or pin a specific release version:
GARY_VERSION=v0.1.0 curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

### Manual Release Download

1. Download the archive for your OS/architecture (`gary-<os>-<arch>.tar.gz`) from [GitHub Releases](https://github.com/jasyohuang/gary/releases).
2. Extract it and run the built-in installer:

```sh
tar -xzf gary-*.tar.gz
./gary install --add-to-path
```

Verify the installation from any directory:

```sh
gary --version
gary --help
```

### Platform Support

- **macOS (arm64):** Primary development and test platform; fully verified.
- **Linux:** Supported via standard POSIX paths (`directories`, POSIX `sh` hook, `/dev/tty` OSC 52, `wl-copy`/`xclip`).
- **Windows:** Untested. Note that the pre-commit hook template is a POSIX `sh` script and TUI OSC 52 clipboard output opens `/dev/tty`.

---

## Quick Start (5 Minutes)

Split your terminal into main panes on the left for your AI CLIs and a side pane on the right for `gary tui`:

```text
+--------------------------------------+-----------------------------+
|  Pane 1: Mastermind CLI              |  Side Pane: `gary tui`      |
|  $ claude                            |  @/ G.A.R.Y. [global] repo  |
|  > Use the gary-mastermind skill...  |  1 Pulse · 2 Board · ...    |
+--------------------------------------+                             |
|  Pane 2: Worker CLI                  |  [MASTERMIND] CONNECTED     |
|  $ opencode                          |  [WORKER]     CODING  T001  |
|  > Use the gary-worker skill...      |  [WORKER]     TESTING T002  |
+--------------------------------------+-----------------------------+
```

1. **Initialize the repository** (global zero-footprint mode is the default):

   ```sh
   cd /path/to/your/repo
   gary init
   ```

2. **Provision MCP configs and role skills** for your installed AI CLIs:

   ```sh
   gary setup
   ```

3. **Restart your AI CLIs** so they pick up the newly registered `gary` MCP server and `gary-mastermind` / `gary-worker` skills.

4. **Open the side-pane cockpit** in an adjacent terminal pane:

   ```sh
   gary tui
   ```

5. **Kick off the agents:**
   - In your planner pane, prompt: `Use the gary-mastermind skill to analyze this feature, plan tasks, and coordinate workers.`
   - In one or more worker panes, prompt: `Use the gary-worker skill to claim and implement the next task.`

6. **Monitor and merge:** Watch live sessions in `[1] Pulse`, task specs and forensic failures in `[2] Board`, coupling/locks/collisions in `[3] Radar`, and syntax-highlighted review diffs in `[4] Gate` (`M` to merge, `X` to reject).

---

## Usage

### Global Flags & Retro Aliases

- `--repo <PATH>` — Target git repository path (defaults to `.`). Works from inside subdirectories or linked worktrees.
- `--credits` — Print third-party attributions (`THIRD_PARTY_NOTICES`) and exit.
- Retro single-dash aliases are rewritten automatically at `argv[1]`: `-init`, `-ask`, `-rethink`.

### State Resolution: Local vs. Global Mode

- **Global Mode (`gary init --global`, default):** Stores `state.db` and `worktrees/` under `<data_dir>/projects/<repo-hash>/` (see [Configuration](#configuration)) and registers the repo in `<data_dir>/registry.json`. Leaves **zero untracked files** in your repository.
- **Local Mode (`gary init --local`):** Stores `state.db` and `worktrees/` in `./.gary/` and automatically appends `/.gary/` to `.gitignore`. Useful when sharing backlog/ledger state across machines.
- **Resolution Order:** `gary` checks `<repo_root>/.gary/state.db` first; if absent, it looks up the canonical repo hash in `<data_dir>/registry.json`. Linked worktrees automatically resolve back to the main repository root via `git rev-parse --path-format=absolute --git-common-dir`.

### Commands

#### `gary init [--local|--global] [--no-index]`

Initializes the SQLite WAL store, installs the pre-commit module lock hook (chaining any existing `pre-commit` hook to `pre-commit.gary-chained`), and builds the initial CodeGraph unless `--no-index` is passed.

```sh
gary init                  # global mode (zero repo footprint) + full index
gary init --local          # ./.gary/ mode + updates .gitignore
gary init --no-index       # skip initial tree-sitter index
```

#### `gary index [--full]`

Incrementally indexes changed files using BLAKE3 file hashes, or rebuilds the entire CodeGraph from scratch with `--full`.

```sh
gary index                 # incremental update
gary index --full          # drop and rebuild all graph nodes/edges
```

#### `gary ask <QUERY>... [--copy] [--json]`

Runs deterministic, zero-token queries against the CodeGraph and SQLite task/lock ledger. Pass `--json` for machine-readable output or `--copy` to copy via OSC 52 (`/dev/tty`) and OS clipboard tools (`pbcopy`, `wl-copy`, `xclip`, `clip.exe`).

| Query Form | What It Returns |
| --- | --- |
| `callers of <X>` / `who calls <X>` | 1-hop callers of symbol or file `<X>` |
| `callees of <X>` / `what does <X> call` | 1-hop callees from `<X>` |
| `impact <X>` / `blast <X>` | 2-hop blast radius (callers, callees, `imported_by`, locks, coupling) |
| `deps <X>` / `imports <X>` | Imports and `imported_by` relationships for `<X>` |
| `locks` / `locks on <X>` | Active module locks (optionally filtered by path `<X>`) |
| `tasks` / `status` | All planned tasks with status and priority |
| `task <ID>` | Single task spec, status, and attempt count |
| `brief <ID>` / `handoff <ID>` | Full Markdown handoff brief (spec, attempts, `rejected_approach`, `error_log`, graph slice) |
| `<anything else>` | FTS5 prefix search across indexed symbols and file paths |

```sh
gary ask "callers of register_session"
gary ask "impact src/core/tasks.rs" --json
gary ask "brief T001" --copy
```

#### `gary rethink [--task <ID>] [--note <TEXT>] [-y|--yes]`

Freezes a stalled task: captures the current worktree diff (up to 8,000 chars) into `rejected_approach` and the latest failed `error_log`, records an `abandoned` attempt in the ledger, stashes dirty edits cleanly via `git stash push -u`, and resets the task to `ready` for pickup by another model. If `--task` is omitted and multiple tasks are active, lists them and asks you to choose.

```sh
gary rethink --task T002 --note "deadlock in mutex order" --yes
gary rethink -y
```

#### `gary setup [--local|--global] [--remove] [--only claude,antigravity,opencode,codex] [--dry-run]`

Detects installed AI CLIs (or writes all requested targets in `--local` mode), points them to the running `gary` executable path (`mcp`), and installs `gary-mastermind` and `gary-worker` skills.

```sh
gary setup --dry-run                       # preview changes
gary setup --global --only claude,codex    # provision specific CLIs globally
gary setup --local                         # write repo-local configs & skills
gary setup --global --remove               # cleanly remove gary entries and skills
```

#### `gary install [--dir <PATH>] [--add-to-path] [--uninstall]`

Installs the `gary` executable onto your machine (default `~/.local/bin/gary`) so you can run `gary` from any directory. With `--add-to-path`, idempotently appends a `# added by gary install` entry to your detected shell profile (`~/.zshrc`, `~/.bashrc`, `~/.config/fish/config.fish`, or `~/.profile`, saving a `.gary.bak` backup).

```sh
gary install --add-to-path                 # install to ~/.local/bin and configure PATH
gary install --dir /usr/local/bin          # install to a custom directory
gary install --uninstall                   # remove the installed binary
```

#### `gary doctor [--json]`

Runs diagnostic checks across `git`, store resolution, SQLite `journal_mode=wal`, `PRAGMA quick_check`, dead-PID liveness sweep (marking crashed sessions `disconnected` and their active tasks `orphaned`), worktree consistency vs. `git worktree list`, pre-commit hook health, and provisioned CLI configs/skills. Exits with code `1` if any check fails (`✗`).

```sh
gary doctor
gary doctor --json
```

#### `gary tui`

Launches the passive side-pane TUI cockpit for the current repository (with multi-repo switching via `p`).

#### `gary mcp`

Starts the `stdio` JSON-RPC MCP server. Captures `clientInfo` and parent PID (`ppid`) on `initialize`, auto-initializes uninitialized git repos in global mode, and cleans up the session on stdin EOF.

---

## MCP Tools Reference

`gary mcp` exposes **7 role-scoped tools** over `stdio`:

| Tool | Role | Key Arguments | Purpose |
| --- | --- | --- | --- |
| `register_session` | Both | `role`, `model`, `force_takeover?` | Claims `mastermind` (single live lease) or `worker` and records model name |
| `query_graph` | Both | `target`, `depth?` (`1` or `2`) | Returns 1–2 hop callers, callees, imports, coupling, and active locks |
| `sync_state` | Mastermind | _(none)_ | Compressed delta since last sync: task changes, failures, orphans, review queue, dirty modules, locks |
| `plan_tasks` | Mastermind | `tasks`, `locks?` | Upserts DAG tasks (validating acyclic deps) and acquires Mastermind module locks |
| `claim_task` | Worker | `task_id?` | Claims requested or highest-priority unblocked `ready`/`orphaned` task, provisions worktree, returns spec + graph slice + `attempts` |
| `log_checkpoint` | Worker | `task_id`, `outcome`, `summary`, `error_log?`, `rejected_approach?` | Logs `checkpoint`, `failed`, or `abandoned` (resets task to `ready`, keeps worktree) |
| `submit_or_review` | Role-split | `task_id`, `action`, `notes?` | Worker calls `submit` (auto-commits + hook -> `review`); Mastermind calls `approve` (`git merge --no-ff` -> `done`) or `reject` (3× -> `blocked`) |

---

## TUI Guide

Run `gary tui` in a side pane alongside your agent terminals. The layout automatically splits **60/40 horizontally** at terminal widths `>= 80` columns and **stacks vertically** below 80 columns. **Mouse capture is OFF by default** so native terminal text selection and copy continue to work undisturbed.

### Tabs

1. **`[1] Pulse`:** Live MCP sessions (`client · model`), `MASTERMIND` / `WORKER` badges, inferred live status pills (`CODING` green when worktree files changed within 60s, `TESTING` blue when a test runner child process is detected under `ppid`, `IDLE` gray, `DISCONNECTED` dim red), active task, owned module locks, orphan alerts, and `p` multi-repo switcher.
2. **`[2] Board`:** Tasks grouped into `Ready`, `In Progress`, `Blocked / Orphaned`, `Review`, and `Done`. The inspector displays spec, acceptance criteria, dependencies, modules, branch/worktree, and the **Attempts & Rejected Approaches / Error Logs** history.
3. **`[3] Radar`:** Indexed CodeGraph modules sorted by active worker touch count and coupling (`fan_in + fan_out`), `[L]` lock indicators (`l` toggles a human lock), and flashing amber (`2-hop`) / red (`1-hop` or direct overlap) collision alerts across active tasks.
4. **`[4] Gate`:** Tasks awaiting review with submitted/Mastermind notes, test-status summary, and a `syntect`-highlighted diff preview against merge-base. Press `M` to merge to main (`git merge --no-ff`) or `X` to reject with guidance notes.

### Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `1`–`4` / `Tab` / `Shift+Tab` / `<-` `->` | Switch between `Pulse`, `Board`, `Radar`, and `Gate` tabs |
| `j` / `k` or `Up` / `Down` | Move list selection (or scroll inspector when focused) |
| `PgUp` / `PgDn` | Scroll inspector or `Gate` diff preview |
| `Enter` / `Esc` | Focus inspector drawer / close modal, filter, or focus |
| `i` | Toggle inspector drawer |
| `/` | Filter current list |
| `Ctrl+P` or `:` | Open fuzzy Command Palette |
| `p` | Open repository Project Switcher |
| `y` | Copy Markdown handoff brief for selected task (OSC 52 + OS clipboard) |
| `r` | Rethink selected task (with confirmation modal) |
| `l` | Toggle human module lock in `Radar` |
| `R` | Refresh & re-index CodeGraph |
| `M` / `X` | In `Gate`: Merge to main / Reject review task |
| `m` | Toggle mouse capture (OFF by default) |
| `?` / `q` / `Ctrl+C` | Toggle help modal / Quit |

---

## Supported AI CLIs

`gary setup` patches JSONC via `jsonc-parser` CST and TOML via `toml_edit` so existing comments, formatting, and other MCP servers remain intact. On the first edit to an existing config file, a `<file>.gary.bak` backup is saved automatically, and all writes are atomic (`NamedTempFile` + `persist`). Re-running `gary setup` is idempotent.

| CLI | Global Config | Local Config | Global Skills |
| --- | --- | --- | --- |
| **Claude Code** | `~/.claude.json` | `.mcp.json` | `~/.claude/skills/gary-{mastermind,worker}/SKILL.md` |
| **Google Antigravity** | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` | `~/.gemini/config/skills/gary-{mastermind,worker}/SKILL.md` |
| **OpenCode** | `~/.config/opencode/opencode.json` | `.opencode/opencode.json` | `~/.config/opencode/skills/gary-{mastermind,worker}/SKILL.md` |
| **Codex CLI** | `~/.codex/config.toml` | `.codex/config.toml` | `~/.codex/skills/gary-{mastermind,worker}/SKILL.md` |

> **Important for Google Antigravity:** Global skills are intentionally placed **flat 1-level deep** at `~/.gemini/config/skills/gary-mastermind/SKILL.md` and `~/.gemini/config/skills/gary-worker/SKILL.md` (local mode uses `.agents/skills/...`).

Running `gary setup --remove` deletes the `gary` MCP entry and removes `gary-mastermind` / `gary-worker` skill directories only after verifying `name: gary-` in their `SKILL.md` YAML frontmatter so unrelated skills are never touched.

---

## Configuration

### Environment Variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `GARY_DATA_DIR` | OS data dir (`~/Library/Application Support/gary` on macOS, `~/.local/share/gary` on Linux) | Override central G.A.R.Y. directory (`registry.json`, `provisioned.json`, `projects/`, `logs/`) |
| `GARY_HOME_DIR` | OS home directory | Override home directory used by `gary setup` and `gary doctor` |
| `GARY_LOG` | `warn` | `tracing` `EnvFilter` level; when set in `gary mcp`, also mirrors logs to `stderr` (never `stdout`) |

### State Directory Layout

```text
<GARY_DATA_DIR>/
├── registry.json                 # Known local & global repositories
├── provisioned.json              # Provisioned CLI config & skill records
├── logs/
│   ├── mcp.log                   # MCP server tracing logs
│   └── tui.log                   # TUI tracing logs
└── projects/
    └── <16-char-blake3-hash>/    # Global-mode per-repo state (or ./.gary/ in local mode)
        ├── state.db              # SQLite WAL + FTS5 database
        └── worktrees/
            └── <task_id>/        # Isolated git worktree on branch gary/<task_id>
```

---

## Troubleshooting / FAQ

- **Start with `gary doctor`:** Checks `git`, SQLite WAL + `quick_check`, dead session cleanup, worktree registration, hook binary path, and provisioned CLI configs/skills.
- **"not initialized — run `gary init`":** Run `gary init` (global) or `gary init --local` inside the repository first. (`gary mcp` also auto-initializes uninitialized git repos in global mode.)
- **My commit in a worktree was rejected with `GARY: <file> is locked`:** Another task, the Mastermind, or a human lock guards that module. Inspect active locks with `gary ask locks` or press `l` in `[3] Radar` to toggle a human lock.
- **An agent crashed or its terminal closed mid-task:** The background liveness sweep (or `gary doctor`) marks the session `disconnected` and moves its `in_progress` task to `orphaned` while preserving the worktree. Another worker can reclaim it via `claim_task`, or you can reset it cleanly with `gary rethink`.
- **Where are MCP server logs?** Under `<GARY_DATA_DIR>/logs/mcp.log`. Set `GARY_LOG=info` (or `debug`) for verbose logging.
- **Why can't I select text with my mouse in `gary tui`?** Mouse capture defaults to OFF so native selection works; if you toggled it ON with `m`, press `m` again to restore native selection.
- **Why must nothing write to `stdout` in `gary mcp`?** MCP `stdio` transport uses `stdout` exclusively for newline-delimited JSON-RPC 2.0 messages. All diagnostics go to `mcp.log` or `stderr`.

---

## Project Structure

```text
├── assets/
│   ├── hooks/pre-commit.sh       # POSIX pre-commit module lock hook template (chained)
│   └── skills/                   # Embedded gary-mastermind & gary-worker SKILL.md files
├── src/
│   ├── cli/                      # clap CLI definitions, retro aliases, and subcommand handlers
│   ├── core/                     # Single business-logic layer (sessions, tasks, locks, brief, liveness)
│   ├── graph/                    # tree-sitter + BLAKE3 incremental indexer, resolver, and 1–2 hop queries
│   ├── mcp/                      # rmcp stdio JSON-RPC server and 7 role-scoped tools
│   ├── provision/                # Comment-preserving JSONC/TOML config patcher and `doctor`
│   ├── store/                    # --local/--global path resolution, registry, and SQLite WAL schema
│   ├── tui/                      # ratatui 4-tab cockpit, syntect diff viewer, fuzzy palette, modals
│   ├── util/                     # System git CLI wrapper, OSC 52 / OS clipboard, timestamps
│   ├── lib.rs                    # Library exports & THIRD_PARTY_NOTICES embed
│   ├── logging.rs                # Mode-specific tracing setup (file / stderr)
│   └── main.rs                   # Binary entrypoint
└── tests/                        # Unit & integration suites (m1..m5 + full E2E)
```

---

## Development

### Building from Source

Contributors modifying G.A.R.Y. itself need **Rust 1.85+** (edition 2024) and a C toolchain (Xcode Command Line Tools on macOS, `build-essential` on Linux) for bundled SQLite and `tree-sitter` grammars:

```sh
git clone https://github.com/jasyohuang/gary.git
cd gary
cargo build --release
./target/release/gary install --add-to-path
```

### Verification Suite

Run the full check, lint, and test suite:

```sh
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test
```

Test suites:

- `src/lib.rs` (`graph::languages::tests`): verifies all 10 `tree-sitter` language/import/tag queries compile cleanly.
- `tests/m1_foundation.rs`: `--local` vs `--global` path resolution, idempotent migrations, WAL mode, retro aliases, FTS5 + grammar smoke check.
- `tests/m2_codegraph.rs`: incremental BLAKE3 indexing, 10-language parsing, 2-hop callers, `gary ask --json`.
- `tests/m3_mcp_worktree.rs`: Mastermind lease & `force_takeover`, DAG cycle rejection, 3× rejection -> `blocked`, pre-commit lock hook in worktrees, `rethink` stash/handoff, `gary mcp` JSON-RPC stdout purity.
- `tests/m4_provision_doctor.rs`: JSONC/TOML comment preservation, backups, idempotent setup, `--remove`, Antigravity flat skill paths, `gary doctor --json`.
- `tests/m5_tui.rs`: layout breakpoints, fuzzy scorer, collision detection, `syntect` diff spans, and `TestBackend` renders at `120x40` and `70x30`.
- `tests/e2e.rs`: full end-to-end multi-agent lifecycle (global zero-footprint init, competing Mastermind takeover, parallel worker worktrees, hook block/pass, `rethink`, merge, crash orphan sweep, and local init).

> **Contributor invariant:** `#![deny(clippy::print_stdout, clippy::print_stderr)]` is enforced on `core`, `store`, `graph`, `worktree`, and `mcp`. Never print to `stdout` or `stderr` outside `cli` and `tui`.

---

## Contributing

1. Fork the repository and create a feature branch (`git checkout -b feat/my-change`).
2. Keep `cargo clippy --all-targets -- -D warnings` completely clean.
3. Add unit or integration tests covering your change (always isolate filesystem tests with `GARY_DATA_DIR` / `GARY_HOME_DIR` temp dirs).
4. Open a pull request describing the motivation and test results.

---

## Roadmap

- Prebuilt release binaries via GitHub Releases (macOS arm64/x86_64 and Linux).
- First-class Windows support (PowerShell/hook and native clipboard testing).
- Additional `tree-sitter` language grammars (e.g., Ruby, Kotlin, Swift, C#).
- Event-driven filesystem watcher option alongside polling in `gary tui`.

---

## Acknowledgements & License

The incremental CodeGraph AST indexing and dependency-query design was inspired by the MIT-licensed projects [`colbymchenry/codegraph`](https://github.com/colbymchenry/codegraph), [`sdsrss/code-graph-mcp`](https://github.com/sdsrss/code-graph-mcp), and [`websines/codegraph-mcp`](https://github.com/websines/codegraph-mcp), alongside `tree-sitter`, SQLite, `ratatui`, and `rmcp`. Run `gary --credits` or inspect [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for full attributions.

Licensed under the [MIT License](LICENSE).
