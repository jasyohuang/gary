# G.A.R.Y. CLI Reference

Verified against `src/cli/*.rs`, `src/logging.rs`, `src/store/paths.rs`, and `src/tui/theme.rs`.

## Synopsis

```text
gary [GLOBAL OPTIONS] [COMMAND]
```

Running `gary` with no subcommand prints CLI help and exits with code `0`.

---

## Global Options

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--repo <PATH>` | `PathBuf` | `.` | Path to target git repository (global flag; accepted before or after the subcommand). |
| `--credits` | `bool` | `false` | Print third-party attributions and license notices (`THIRD_PARTY_NOTICES`), then exit `0`. |
| `-h`, `--help` | — | — | Print help (short or long, including snail banner and environment overrides). |
| `-V`, `--version` | — | — | Print `gary` package version. |

---

## Retro Single-Dash Aliases

Before `clap` parses arguments, `rewrite_retro_args` rewrites `argv[1]` when it matches a legacy single-dash flag:

| Legacy Alias (`argv[1]`) | Rewritten Subcommand |
| :--- | :--- |
| `-init` | `init` |
| `-ask` | `ask` |
| `-rethink` | `rethink` |

Only `argv[1]` is rewritten; subsequent flags (for example `gary -ask --json "tasks"`) are passed through to the subcommand unchanged.

---

## Commands

### Color, Symbols and Plain Output

Commands print for the reader they have:

- **In a terminal**, reports use color, symbols and progress lines. When stdin is a terminal as well, `gary init`, `gary config --edit` and `gary rethink` ask with menus: arrow keys move, Space checks, Enter continues, Esc goes back, and Ctrl-C cancels.
- **Everywhere else** (pipes, scripts, agent shells, `TERM=dumb`, and `TERM` unset on macOS and Linux), you get plain text and numbered questions. `--json`, `--copy`, and the prompts and briefs from `gary ask` are plain everywhere.

`NO_COLOR=1` or `GARY_NO_COLOR=1` turns color off, `GARY_ASCII=1` uses only ASCII symbols, and `GARY_REDUCED_MOTION=1` stops the animation.

---

### `gary init`

Initialize G.A.R.Y. state (`state.db`), install the git pre-commit lock hook, build the initial CodeGraph index, and optionally run the interactive workflow onboarding wizard.

| Flag | Short | Type | Default | Conflicts With | Description |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `--local` | — | `bool` | `false` | `--global` | Store state locally in `./.gary/` (adds `/.gary/` to `.gitignore`). |
| `--global` | — | `bool` | `false` | `--local` | Store state centrally under OS app data (zero repo footprint; default in non-interactive mode). |
| `--no-index` | — | `bool` | `false` | — | Skip running the initial CodeGraph index (`index_repo(..., true)`). |
| `--yes` | `-y` | `bool` | `false` | `--interactive` | Skip interactive storage-mode and workflow onboarding prompts. |
| `--interactive` | — | `bool` | `false` | `--yes` | Force interactive storage-mode and workflow onboarding prompts even when stdin is not a TTY. |

**Interactive detection:** `interactive = args.interactive || (stdin.is_terminal() && !args.yes)`. When neither `--local` nor `--global` is passed and `interactive` is `true`, `gary init` asks where to store its data. In [menus](#color-symbols-and-plain-output), a project that is already set up keeps its storage mode and is not asked again; pass `--local` or `--global` to choose another.

**Merge policy:** Choosing `mastermind_approve` in the wizard asks for [confirmation by a person](#confirmation-by-a-person), including with `--interactive` and piped input. If it is not confirmed, `gary init` exits `1` and saves none of the workflow preferences, including the auto-detected test command. The state directory, hook, and index it already created stay in place.

---

### `gary index`

Build or refresh the tree-sitter CodeGraph index in `state.db`.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--full` | `bool` | `false` | Rebuild the entire CodeGraph from scratch instead of incremental refresh. |

---

### `gary ask`

Deterministic, zero-token lookup against CodeGraph and the task ledger. Automatically refreshes stale CodeGraph state (`ensure_fresh` with a `30_000` ms threshold) before routing the query.

```text
gary ask [OPTIONS] <QUERY>...
```

#### Arguments & Flags

| Argument / Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `<QUERY>...` | `Vec<String>` | **Required** | Query tokens joined with single spaces (e.g., `"callers of foo"`, `impact bar`, `brief T001`). |
| `--copy` | `bool` | `false` | Copy the formatted output (text or JSON) to the system clipboard (OSC 52 / OS clipboard). |
| `--json` | `bool` | `false` | Output pretty-printed JSON (`serde_json::to_string_pretty`) instead of human-readable text/Markdown. |

#### Query Patterns (`route_query`)

Prefix and keyword matching is case-insensitive (`to_ascii_lowercase()`); trailing targets are trimmed and must be non-empty for prefix routes (empty targets fall through to FTS5 search).

| Query Pattern | Route | Underlying Action | Default Text Output | `--json` Payload |
| :--- | :--- | :--- | :--- | :--- |
| `callers of <target>`<br>`who calls <target>` | `Callers` | `query_graph(target, depth=1)` | Matches, hop-1 `Callers`, and `Active Locks` | `GraphSlice` |
| `callees of <target>`<br>`what does <target>` (optional trailing ` call` or ` call?` stripped) | `Callees` | `query_graph(target, depth=1)` | Matches, hop-1 `Callees`, and `Active Locks` | `GraphSlice` |
| `impact <target>`<br>`blast <target>` | `Impact` | `query_graph(target, depth=2)` | Full 2-hop slice (`Matches`, hop-1 & hop-2 `Callers`/`Callees`/`Imported by`, `Imports`, `Active Locks`) | `GraphSlice` (with `hop2`) |
| `deps <target>`<br>`imports <target>` | `Deps` | `query_graph(target, depth=1)` | Matches, `Imports`, `Imported by`, and `Active Locks` | `GraphSlice` |
| `locks`<br>`locks on <path>`<br>`locks <path>` | `Locks` | `list_active_locks(filter)` | List of active locks (filtered by path/prefix when given) | `Vec<ActiveLockInfo>` |
| `tasks`<br>`status` | `Tasks` | `list_tasks` | `task_id [status] (p=priority) title` lines | `Vec<TaskRecord>` |
| `waves` | `Waves` | `compute_execution_waves` | Topological waves labeled `[PARALLEL]` or `[SERIAL]` with dependencies | `Vec<ExecutionWave>` |
| `plan`<br>`roadmap`<br>`progress`<br>`dev plan`<br>`development plan` | `Plan` | `plan::build_development_plan` | Project goal, overall & per-wave progress bar, active workers, and wave-by-wave task + worker attribution | `DevelopmentPlan` |
| `prompts` | `Prompts` | `build_all_starter_prompts` | All non-done tasks' Starter Prompts ordered by `(wave, !can_start_now)` | `Vec<StarterPrompt>` |
| `prompt <ID>` | `Prompt` | `build_starter_prompt(ID)` | Copy-paste-ready Worker Starter Prompt text for `<ID>` | `StarterPrompt` |
| `takeover`<br>`mastermind`<br>`mastermind brief`<br>`mastermind prompt`<br>`mastermind takeover`<br>`handoff mastermind` | `MastermindTakeover` | `mastermind::build_takeover_brief` | Self-contained Mastermind Takeover Prompt (bootstrap call, living `mastermind_doc`, waves, tasks, locks, failures, `mastermind_log`) | `MastermindTakeoverBrief` |
| `mastermind log`<br>`mastermind history`<br>`handoff log`<br>`takeover log` | `MastermindLog` | `load_doc` + `list_log(50)` | Living `MastermindDoc` revision/phase summary + newest-first `mastermind_log` audit entries | `{ "mastermind_doc": MastermindDoc, "mastermind_log": Vec<MastermindLogEntry> }` |
| `task <ID>` | `Task` | `get_task(ID)` + `list_attempts(ID)` | Single task summary (status, priority, attempt count, modules, deps, spec) | `{ "task": TaskRecord, "attempts": Vec<AttemptRecord> }` |
| `brief <ID>`<br>`handoff <ID>` | `Brief` | `handoff_brief(ID)` | Full `HandoffBrief` Markdown (spec, criteria, locks, attempts ledger, CodeGraph context) | `HandoffBrief` |
| Any other query | `Fts` (fallback) | `fts_search(query, 50)` | Up to 50 matching symbols (`[kind] symbol (file:start-end)`) | `Vec<SymbolMatch>` |

> **Target resolution in `query_graph`:** Targets are resolved in order: (1) exact `file_path`, (2) path suffix `%/<target>`, (3) exact `symbol_name`, (4) FTS5 prefix match (capped at 50 matches).

---

### `gary map`

Draw the project's [grand map](grand-map.md) as one self-contained HTML page and open it in the browser. The words come from `docs/GRAND_MAP.md`; without that file, Gary draws a rough draft from the CodeGraph. The browser only opens when the command runs in an interactive terminal.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--out <FILE>` | `Option<PathBuf>` | `grand-map.html` in the project's state directory | Save the page somewhere else, for example to share it. |
| `--no-open` | `bool` | `false` | Save the page without opening it. |
| `--prompt` | `bool` | `false` | Print the prompt that asks an AI assistant to write or refresh the map. |
| `--json` | `bool` | `false` | Print the map as JSON. |
| `--copy` | `bool` | `false` | Copy the `--prompt` or `--json` output to clipboard. |

---

### `gary plan`

Inspect the full project development plan: Mastermind goal & architecture summary, overall completion bar, active workers ("who is building what right now"), and wave-by-wave tasks with assigned/last contributor attribution.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--json` | `bool` | `false` | Output `DevelopmentPlan` JSON instead of formatted terminal text. |
| `--wave <N>` | `Option<usize>` | `None` | Filter output to a specific execution wave number. |
| `--status <STATUS>` | `Option<String>` | `None` | Filter tasks by status (`ready`, `in_progress`, `review`, `done`, `blocked`, `orphaned`). |
| `--copy` | `bool` | `false` | Copy formatted output to clipboard (OSC 52 / OS clipboard). |

---

### `gary rethink`

Freeze a stalled task attempt: capture the worktree diff and last failed `error_log` into the `attempts` ledger (`outcome = 'abandoned'`), stash dirty edits cleanly (`git stash`), and reset the task status to `'ready'`.

| Flag | Short | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `--task <ID>` | — | `Option<String>` | `None` | Task ID to rethink. When omitted, selects the single active (`in_progress` or `orphaned`) task; errors if 0 or multiple active tasks exist. |
| `--note <TEXT>` | — | `Option<String>` | `"stalled approach reset via gary rethink"` | Reason or note describing why this approach is being abandoned (recorded in `summary` and `rejected_approach`). |
| `--yes` | `-y` | `bool` | `false` | Skip interactive `[y/N]` confirmation prompt on stderr. |

---

### `gary unlock`

Release the active `mastermind` locks on one exact path, both shared locks and locks tied to a task, so the pre-commit hook stops blocking it. Lists the locks and asks for [confirmation by a person](#confirmation-by-a-person) first, then prints each released lock with its task (or `shared`) and reason.

```text
gary unlock <PATH>
```

| Argument | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `<PATH>` | `String` | **Required** | Locked file or folder, relative to the repository root, as listed by `gary ask locks`. A leading `./`, a trailing `/`, and `\` separators are normalized. |

- **Exact match only:** Locks on parent or child paths stay in place, and a remaining lock on a parent folder still blocks commits under it.
- **Human locks are refused:** If a `human` lock is active on the path, nothing is released (including `mastermind` locks on the same path). Remove it in `gary tui` (`3 Files`, select the path, press `l`) or with **Unlock** in the Desktop App's Files view.
- **Only what you confirmed:** If the locks on the path change while the question is open, nothing is released. Run the command again to see the current locks.
- **Errors:** Exits `1` when the path has a `human` lock or no active `mastermind` lock (checked before asking), or when the release is not confirmed. Expired locks do not count as active.

---

### `gary security`

Check the project for leaked passwords and keys, dangerous code and risky settings, and list what is open. Works offline. See [Security](security.md) for what the check covers and what it stops.

| Command or flag | Description |
| :--- | :--- |
| `gary security` | Check the whole project now and list the open problems, each with its ID. |
| `--task <TASK_ID>` | Check only what one unmerged task has committed so far. |
| `--check` | Exit with `1` if a serious problem is open and not ignored. |
| `--json` | Machine-readable output. |
| `gary security ignore <ID> --reason <TEXT>` | Ignore one finding. Asks for [confirmation by a person](#confirmation-by-a-person). It stays listed with your reason. |
| `gary security unignore <ID>` | Stop ignoring it. |
| `gary security update-list` | Download the list of known flaws in packages. Needs OSV-Scanner, and is the only part that uses the internet. |

---

### `gary config`

View or edit project workflow preferences (`workflow_config` in `state.db` `meta` table).

| Flag | Type | Default | Allowed / Notes |
| :--- | :--- | :--- | :--- |
| `--json` | `bool` | `false` | Output current `WorkflowConfig` as pretty-printed JSON. |
| `--edit` | `bool` | `false` | Run the 6-question interactive workflow wizard (`run_interactive_wizard`). |
| `--review-mode <MODE>` | `Option<String>` | `human_triggered` | `"human_triggered"` or `"auto_watch"`. |
| `--merge-policy <POLICY>` | `Option<String>` | `tui_gate` | `"tui_gate"` or `"mastermind_approve"` (switching to it asks for confirmation). |
| `--max-workers <N>` | `Option<usize>` | `2` | Max parallel worker sessions; clamped to `>= 1` (`1` = strictly serial). |
| `--llms <LIST>` | `Option<Vec<String>>` | `[]` (`(any)`) | Comma-separated preferred LLM coder CLIs/models (e.g., `"Claude Code,Codex,OpenCode"`). |
| `--security-policy <POLICY>` | `Option<String>` | `block` | `"block"` stops serious security problems from being submitted or merged. `"warn"` only shows them (switching to it asks for confirmation). |
| `--test-cmd <CMD>` | `Option<String>` | `""` (`(none)`) | Default verification command workers should run inside their worktree. |
| `--notes <TEXT>` | `Option<String>` | `""` | Extra project rules/notes injected into Starter Prompts and `sync_state()`. |

- **Switching to `mastermind_approve`** with `--merge-policy` or `--edit`, **or to `--security-policy warn`,** asks for [confirmation by a person](#confirmation-by-a-person). If it is not confirmed, the command exits `1` and saves nothing, including other flags given with it. Switching to `tui_gate` or `block`, or setting the value it already has, does not ask.
- **Concurrent changes:** If the settings are changed elsewhere while the command is running, it exits `1` and saves nothing.

---

### Confirmation by a Person

`gary unlock`, `gary security ignore`, and `gary config` or `gary init` when they switch `merge_policy` to `mastermind_approve` or `security_policy` to `warn`, show what will change and continue only if you type `yes`. Any other answer, including `y` or just Enter, cancels.

Both stdin and stdout must be a terminal. Otherwise, for example in a script, in CI, or from an agent's shell, the command fails with exit code `1` without making the change. No flag or environment variable skips the question. You can also change these settings in the Desktop App settings.

This is a guardrail, not a security boundary: an agent that can drive a terminal or edit the database can still get around it.

---

### `gary setup`

Provision G.A.R.Y. MCP server entries and embedded skills (`gary-mastermind` and `gary-worker`) across supported AI coding CLIs and apps (`claude`, `claude-desktop`, `antigravity`, `opencode`, `codex`), plus install the git pre-commit hook when local repo context is available.

| Flag | Type | Default | Conflicts With | Description |
| :--- | :--- | :--- | :--- | :--- |
| `--local` | `bool` | `false` | `--global` | Provision project-local configs and skills inside the repository. |
| `--global` | `bool` | `true` (effective default) | `--local` | Provision user-global configs and skills. Skips CLIs not detected on the machine unless `--only` or `--remove` overrides detection behavior (in global mode, undetected CLIs are skipped when installing). |
| `--remove` | `bool` | `false` | — | Remove G.A.R.Y. MCP entries and `gary-*` skill directories. |
| `--only <TARGETS>` | `Vec<String>` | `[]` (all 5 targets) | — | Comma-separated list of targets: `claude`, `claude-desktop`, `antigravity` (alias `agy`), `opencode`, `codex`. Named targets are provisioned even when they are not detected. |
| `--dry-run` | `bool` | `false` | — | Show planned actions without modifying any files. |

#### Provisioned Targets & Paths

| CLI Target | Global Config Path | Local Config Path | Global Skills Dir | Local Skills Dir | Config Key Path |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `claude` | `$HOME/.claude.json` | `<repo>/.mcp.json` | `$HOME/.claude/skills` | `<repo>/.claude/skills` | `mcpServers.gary` |
| `claude-desktop` | See below | — (global-only; `--local` skips it) | — (MCP-only) | — | `mcpServers.gary` |
| `antigravity` | `$HOME/.gemini/config/mcp_config.json` | `<repo>/.agents/mcp_config.json` | `$HOME/.gemini/config/skills` | `<repo>/.agents/skills` | `mcpServers.gary` |
| `opencode` | `$HOME/.config/opencode/opencode.json` | `<repo>/.opencode/opencode.json` | `$HOME/.config/opencode/skills` | `<repo>/.opencode/skills` | `mcp.gary` |
| `codex` | `$HOME/.codex/config.toml` | `<repo>/.codex/config.toml` | `$HOME/.codex/skills` | `<repo>/.codex/skills` | TOML (`codex`) |

`claude-desktop` uses `claude_desktop_config.json` in the Claude Desktop config directory:

- **macOS:** `$HOME/Library/Application Support/Claude/`
- **Windows:** `%APPDATA%\Claude\`
- **Linux:** `$XDG_CONFIG_HOME/Claude/` when `XDG_CONFIG_HOME` is set, otherwise `$HOME/.config/Claude/`

`$HOME` above respects `GARY_HOME_DIR` when set. Setting `GARY_HOME_DIR` also makes `claude-desktop` ignore `APPDATA` and `XDG_CONFIG_HOME`.

---

### `gary install`

Install (atomically copy) the running `gary` executable onto the machine so it can be invoked from anywhere, or uninstall it.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--dir <PATH>` | `Option<PathBuf>` | `$HOME/.local/bin` | Target directory for `gary` (or `gary.exe` on Windows). |
| `--add-to-path` | `bool` | `false` | Append the install directory to the detected shell profile (`~/.zshrc`, `~/.bashrc`, `~/.config/fish/config.fish`, or `~/.profile`) marked with `# added by gary install`, if not already present or on `PATH`. |
| `--uninstall` | `bool` | `false` | Remove the installed `gary` binary from `--dir` (or `$HOME/.local/bin`). |

---

### `gary update`

Check GitHub Releases for a newer version of G.A.R.Y., verify `SHA256SUMS.txt`, extract and atomically replace the running `gary` binary, and run `gary setup` to keep AI CLI skills synchronized.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--check` | `bool` | `false` | Query GitHub Releases and report version availability without downloading or modifying any files. |
| `--version <TAG>` | `Option<String>` | `None` (latest) | Install or pin a specific release tag (e.g., `v1.1.0` or `1.1.0`). |
| `--force` | `bool` | `false` | Re-download and reinstall even if already on the target version. |
| `--no-setup` | `bool` | `false` | Skip running `gary setup` after replacing the binary. |
| `--json` | `bool` | `false` | Emit machine-readable JSON output for checks and updates. |
| `--repo-slug <OWNER/REPO>` | `Option<String>` | `jasyohuang/gary` | Override the GitHub repository slug (`GARY_UPDATE_REPO` env var also supported). |

Environment overrides: `GARY_UPDATE_REPO` overrides the GitHub repo slug and `GITHUB_TOKEN` attaches Bearer auth to raise GitHub API rate limits.

---

### `gary watch`

Zero-token polling listener waiting for worker submissions, failures, orphaned tasks, or completions. Runs a liveness sweep (`liveness::sweep`) every 2 seconds while polling.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--events <LIST>` | `Vec<String>` | `review,failed,orphaned` | Comma-separated event kinds to wait for: `review`, `failed`, `orphaned`, `done`. (`failed` triggers on new `attempts` rows with outcome `failed`, `abandoned`, or `rejected`.) |
| `--timeout <SECS>` | `Option<u64>` | `None` (wait indefinitely) | Optional timeout in seconds. Exits with code `2` if no matching events occur before elapsed time reaches `SECS`. |
| `--interval-ms <MS>` | `u64` | `500` | Polling interval in milliseconds (clamped to a minimum of `100` ms). |
| `--json` | `bool` | `false` | Output a pretty-printed `WatchReport` JSON object (`events`, `review_queue`, `orphaned`, `recent_failures`). On timeout, prints an empty `WatchReport` JSON object to stdout before exiting with code `2`. |

---

### `gary tui`

Launch the passive side-pane Ratatui TUI cockpit.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--ascii` | `bool` | `false` | Use plain ASCII borders and symbols instead of Unicode box drawing (overrides locale/env). |
| `--reduced-motion` | `bool` | `false` | Disable idle animations and spinners (equivalent to `GARY_REDUCED_MOTION=1`). |
| `--no-color` | `bool` | `false` | Disable colors and use `ColorMode::Mono` (equivalent to `NO_COLOR=1`). |

---

### `gary doctor`

Verify git, store resolution, SQLite WAL mode, `PRAGMA quick_check`, liveness sweep, worktrees, pre-commit hook, and provisioned AI CLI configs/skills.

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--json` | `bool` | `false` | Output machine-readable `DoctorReport` JSON (`{ "healthy": bool, "checks": [...] }`). |

Exits `0` if `report.healthy == true`, or `1` otherwise.

---

### `gary mcp`

Run the stdio JSON-RPC MCP server until EOF, then cleanly disconnect all owned sessions. Accepts no subcommand-specific flags (uses global `--repo <PATH>` as its initial repository candidate).

---

### `gary hook` (Hidden Internal Command)

Internal git hook entrypoint (`#[command(hide = true)]`), invoked by `.git/hooks/pre-commit` inside `gary/*` worktrees.

| Subcommand | Description |
| :--- | :--- |
| `gary hook pre-commit` | Checks `git diff --cached --name-only` when on a `gary/<task_id>` branch against active locks in `state.db`. Exits `0` if clean or not on a `gary/*` branch; prints `GARY: <file> is locked by <locked_by> (<reason>)` to stderr and exits `1` on lock violations. Also stops a commit that contains passwords or keys, unless `security_policy` is `warn`. |

---

## Exit Codes

| Exit Code | Meaning |
| :--- | :--- |
| `0` | Command succeeded (`ExitCode::SUCCESS`); `--credits` printed; no subcommand given (help printed); `gary watch` detected a matching event; `gary doctor` reported `healthy: true`; `gary hook pre-commit` found no lock violations. |
| `1` | Runtime/validation error (`anyhow::Error` printed as `error: ...` on stderr); `gary doctor` reported `healthy: false`; `gary hook pre-commit` detected a module lock violation or hook error. |
| `2` | `gary watch --timeout <SECS>` expired with no matching events (`ExitCode::from(2)`). Also returned by `clap` for invalid CLI syntax/unknown flags. |

---

## Environment Variables

| Variable | Component | Behavior & Values |
| :--- | :--- | :--- |
| `GARY_DATA_DIR` | Store / Logging / Provision | Overrides the central G.A.R.Y. data directory (holds `registry.json`, `projects/<repo_hash>/`, `logs/`, and `provisioned.json`). Ignored if unset or empty; otherwise falls back to OS app data via `directories::ProjectDirs::from("", "", "gary")`. |
| `GARY_HOME_DIR` | `setup` / `install` / `doctor` | Overrides the user home directory used when resolving global AI CLI config/skill paths, default `~/.local/bin`, and shell RC files. Ignored if unset or empty; otherwise falls back to `directories::BaseDirs`. |
| `GARY_LOG` | Logging (`tracing`) | `EnvFilter` directive (defaults to `warn`). Modes: `Cli` logs to `stderr`; `Tui` logs only to `<logs_dir>/tui.log`; `Mcp` always logs to `<logs_dir>/mcp.log` and adds `stderr` logging **only** when `GARY_LOG` is set (never writes to `stdout`). |
| `NO_COLOR` | all commands a person reads | Any non-empty value sets `ColorMode::Mono`, disabling colors. |
| `GARY_NO_COLOR` | all commands a person reads | G.A.R.Y.-specific alias for `NO_COLOR`; any non-empty value sets `ColorMode::Mono`. |
| `GARY_ASCII` | all commands a person reads | `"1"`, `"true"`, or `"yes"` (trimmed) forces plain ASCII borders and symbols. ASCII mode is also enabled automatically if the first non-empty var of `LC_ALL`, `LC_CTYPE`, `LANG` does not contain `"utf-8"` or `"utf8"`. |
| `GARY_REDUCED_MOTION` | all commands a person reads | `"1"`, `"true"`, or `"yes"` (trimmed) disables idle animations and spinners. |
| `COLORTERM` / `TERM` | `tui` | Used when neither `NO_COLOR` nor `GARY_NO_COLOR` is set: `TERM=dumb` -> `Mono`; `COLORTERM` containing `truecolor` or `24bit` -> `TrueColor`; otherwise `Ansi16`. |
| `SHELL` | `install` | Selects the shell profile for `--add-to-path`: `zsh` -> `.zshrc`, `bash` -> `.bashrc`, `fish` -> `.config/fish/config.fish`, anything else -> `.profile`. |
| `PATH` | `setup` / `install` / `doctor` | Inspected to detect installed CLI binaries (`claude`, `agy`/`antigravity`, `opencode`, `codex`) and whether `--dir` is already on `PATH`. |
