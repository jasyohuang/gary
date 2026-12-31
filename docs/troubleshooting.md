# Troubleshooting G.A.R.Y.

This guide covers diagnosing environment issues with `gary doctor`, resolving pre-commit lock hook blocks, managing shared IDE MCP server sessions, workspace resolution, recovering orphaned tasks and worktrees, mouse selection in `gary tui`, and reading logs.

---

## 1. Diagnosing Health Checks with `gary doctor`

Run `gary doctor` inside your repository (or pass `--repo <PATH>`) to verify every G.A.R.Y. subsystem. Use `--json` for machine-readable output:

```sh
gary doctor
gary doctor --repo /path/to/repo --json
```

`gary doctor` exits with code `0` when no check has status `fail`, and exits `1` if any check fails (`warn` alone still exits `0`).

| Check Name | What It Verifies | Common `Warn` / `Fail` Causes & Fixes |
| :--- | :--- | :--- |
| `git` | `git` binary is executable on `PATH` (`git --version`) | Install `git` and ensure it is on `PATH`. |
| `store` | Resolves repo root and opens `state.db` (`local` or `global`) | Run `gary init` inside the repo, or check `--repo` points inside a git repository. |
| `sqlite_wal` | `PRAGMA journal_mode` equals `wal` | Database is on a filesystem that rejects WAL or was opened read-only. Re-initialize or move `GARY_DATA_DIR` to a local disk. |
| `sqlite_quick_check` | `PRAGMA quick_check` returns `ok` | SQLite file corruption (e.g., interrupted disk write). Back up `state.db` and re-run `gary init`. |
| `liveness_sweep` | Sweeps dead session PIDs (`disconnected`) and orphans their `in_progress` tasks | If it warns, check `state.db` write permissions. |
| `worktrees` | Compares active DB `worktree_path` rows (`in_progress`, `review`, `orphaned`, `ready`, `blocked`) against `git worktree list --porcelain` | A worktree directory was deleted manually or unregistered. Run `git worktree prune`, then `gary rethink --task <ID> --yes` or have a worker re-run `claim_task`. |
| `pre_commit_hook` | Checks `<git-path hooks>/pre-commit` for `# gary-hook` and an executable `GARY_BIN=` target | Re-run `gary init` (or `gary setup`) to reinstall/update the hook pointing at your current `gary` binary. |
| `provider:<cli>` | Checks detected/provisioned configs (`claude`, `claude-desktop`, `antigravity`, `opencode`, `codex`) and verifies both the `gary` MCP command path and the embedded `gary-mastermind` / `gary-worker` `SKILL.md` files (`claude-desktop` is MCP-only, so only its command path is checked) | If config/skills are missing or outdated, or `command` points to an old `gary` binary path, re-run `gary setup` and restart your AI CLIs. |

---

## 2. Pre-Commit Lock Hook Rejections

When `gary init` or `gary setup` installs the hook (`assets/hooks/pre-commit.sh`), commits on `gary/<task_id>` branches invoke `gary hook pre-commit`:

- Existing non-G.A.R.Y. pre-commit hooks are preserved and chained as `pre-commit.gary-chained` in the same hooks directory.
- Commits on non-`gary/*` branches (such as `main`) are allowed through without G.A.R.Y. lock checks.
- On `gary/<task_id>`, `gary hook pre-commit` checks staged files (`git diff --cached --name-only`) against active `locks` in SQLite. A violation occurs when a lock matches the file (exact path or directory prefix) and either `locked_by == "human"`, `lock.task_id` is `NULL`, or `lock.task_id != task_id`.

Typical error output:

```text
GARY: src/core/tasks.rs is locked by mastermind (Lock shared interfaces during Wave 1)
```

> **Never bypass git hooks (`git commit --no-verify`).** Bypassing the hook defeats collision protection and violates the worker contract.

### How to Recover from a Lock Rejection

1. **Inspect active locks:**
   ```sh
   gary ask "locks"
   gary ask "locks on src/core/tasks.rs"
   ```
   Or open `3 Files` in `gary tui` (files/folders with `L` are locked).
2. **Unstage and revert the locked file inside the worker worktree:**
   ```sh
   git reset HEAD <locked-file>
   git checkout -- <locked-file>
   ```
3. **Decide based on ownership:**
   - **Accidental edit:** Keep the locked file reverted and re-submit (`submit_or_review(action="submit")`).
   - **Human lock toggled in TUI:** If you intentionally locked a file with `l` in `3 Files` and want to release it, press `l` on that item again to unlock it. `l`, and **Unlock** in the Desktop App, also release Mastermind locks and a lock on a parent folder, after showing them.
   - **Locked file is genuinely required for the task:** Do not force the commit. Call `log_checkpoint(task_id="<ID>", outcome="failed", summary="blocked by module lock on <file>", rejected_approach="...")` and ask the Mastermind or user to update locks/task scope.

---

### Rejected Because of a Password or Key

`GARY: this commit was stopped because it contains passwords or keys` means the security check found one in the staged changes. Read the value from an environment variable instead. If it is a false alarm, ignore it in the Security view of the Desktop App or `gary tui`, or run `gary security ignore <ID> --reason "..."` with the ID from the message, then commit again. See [Security](security.md).

---

## 3. Shared IDE MCP Server: Session Isolation & Reloading

### Multiple Conversations Sharing One `gary mcp` Process

IDE integrations (such as Antigravity or editor extensions) often launch a **single** `gary mcp` stdio server process and share it across multiple chat tabs or subagents.

- When a conversation calls `register_session(role=..., model=..., repo_path=...)`, `gary mcp` allocates a **distinct `session_id`** (even if the default session for that server process is already registered) and binds `session_id -> repo_path` in memory.
- If a subsequent tool call (`claim_task`, `query_graph`, `sync_state`, `plan_tasks`, `log_checkpoint`, `submit_or_review`) omits `session_id` while multiple sessions share that server process, `gary mcp` will reject ambiguous calls with:
  ```text
  multiple sessions share this gary MCP server; pass session_id="<your-session-id>" returned by register_session
  ```
- **Fix:** Always save the `session_id` returned by `register_session` and pass `session_id` on every subsequent MCP call in that conversation.

### Mastermind Single-Lease Conflicts

Only one live `mastermind` session may hold the Tower lease per repository at a time. If another Mastermind session is still live (or a previous session hasn't disconnected yet):

- If the old Mastermind terminal is dead, run `gary doctor` (or wait 2 seconds in `gary tui`) to sweep dead PIDs.
- To intentionally replace an active Mastermind session, pass `force_takeover: true` to `register_session(role="mastermind", ...)`.

### Reloading MCP Configs and Skills After `gary setup` or Upgrades

AI coding CLIs load MCP server definitions and skills at startup. After running `gary setup` or upgrading `gary` via `gary install`:

1. **Restart your AI CLIs / reload IDE MCP servers** so they pick up the new binary path and updated `SKILL.md` instructions. Claude Desktop must be fully quit and reopened; closing its window is not enough.
2. Run `gary doctor` and verify every `provider:<cli>` check reports `Pass` (`... + skills ok`, or `... ok (MCP only)` for `claude-desktop`). If it warns `"configured command '...' differs from current exe '...'"`, re-run `gary setup` and restart that CLI.

### Claude Desktop on Windows Does Not Load `gary`

`gary setup` writes to `%APPDATA%\Claude\claude_desktop_config.json`. Some users report that packaged (MSIX) installs of Claude Desktop read their config from a different folder, such as `%LOCALAPPDATA%\Packages\Claude_<id>\LocalCache\Roaming\Claude\`. This is user-reported and unconfirmed, and `gary setup` and `gary doctor` do not check that folder, so `provider:claude-desktop` can report `Pass` while the app does not load `gary`.

If `gary` is missing after you fully quit and reopen Claude Desktop, check whether that folder has its own `claude_desktop_config.json`. If it does, copy the `mcpServers.gary` entry into it and reopen the app.

---

## 4. Workspace Resolution (`--repo` vs `repo_path`)

### CLI Commands (`--repo <PATH>`)

- Every CLI subcommand accepts `--repo <PATH>` (defaulting to `.`).
- `resolve_repo_root` runs `git rev-parse --show-toplevel` and `git rev-parse --path-format=absolute --git-common-dir`, mapping any subdirectory or linked worktree (`worktrees/<task_id>`) back to the canonical main repository root.
- Store resolution order (`ProjectPaths::resolve`):
  1. `<root>/.gary/state.db` exists → **Local** mode.
  2. Repository's 16-char BLAKE3 hash is in `<GARY_DATA_DIR>/registry.json` and `<GARY_DATA_DIR>/projects/<hash>/` exists → **Global** mode.
  3. Otherwise → fails with `not initialized — run 'gary init'`.

### MCP Server (`repo_path`)

- If an IDE spawns `gary mcp` from `/` or a non-git working directory without MCP roots matching your project, tool calls fail with:
  ```text
  no project resolved; pass repo_path="/absolute/path/to/repo" to register_session, or start gary mcp inside a git repository
  ```
- **Fix:** Pass `repo_path="/absolute/path/to/your/repo"` to `register_session` (or `query_graph`). `gary mcp` resolves the git common root from `repo_path` and will automatically initialize Global mode (`state.db` + initial CodeGraph index) if that git repo has not had `gary init` run yet.
- If `repo_path` itself is not inside a git repository, run `git init` in that directory first.

---

## 5. Orphaned Tasks & Worktrees Recovery

### Why Tasks Become `orphaned`

Every session records its OS `pid` and `proc_start_time` (to guard against OS PID reuse). During:
- `gary doctor`,
- `gary tui`'s 2-second `liveness::sweep`, or
- Mastermind's `sync_state`,

any non-disconnected session whose OS process is no longer alive is marked `disconnected`, and its `in_progress` tasks transition to `orphaned` **while preserving their linked git worktree and `gary/<task_id>` branch**.

### How to Recover

- **Option A — Reclaim with a new worker:** Start a new worker session (same or different model) and call `claim_task(task_id="<ID>", session_id="...")` (or omit `task_id` to claim the highest-priority unblocked `ready`/`orphaned` task). The worker reuses the existing worktree and branch and receives the full `attempts` ledger.
- **Option B — Reset cleanly with `rethink`:** Press `r` on the task in `gary tui` (confirm with `y`) or run:
  ```sh
  gary rethink --task <ID> --note "worker terminal closed; resetting" --yes
  ```
  `rethink` records the current worktree diff summary into `attempts`, stashes dirty/untracked files (`git stash push -u`), and resets the task to `ready`.
- **Worktree mismatch in `gary doctor`:** If a worktree directory under `<state_dir>/worktrees/<task_id>` was manually deleted while the task is still active, run `git worktree prune` in the main repository, then reclaim the task (`claim_task` re-attaches/recreates the worktree) or reset it with `gary rethink`.

---

## 6. Mouse Text Selection in `gary tui` (`m`)

`gary tui` starts with **mouse capture OFF** (`mouse_enabled = false`) so dragging with your mouse highlights terminal text normally.

- If clicking or dragging prints escape sequences (`[<0;...M`) or fails to select text, you likely toggled mouse capture ON—press **`m`** to turn mouse capture back **OFF** (the footer toast confirms `"Mouse capture OFF"`).
- In some terminal emulators (`iTerm2`, `tmux`, `WezTerm`), holding `Shift` while dragging also forces native text selection regardless of mouse mode.

---

## 7. Log Files & Verbose Diagnostics

G.A.R.Y. writes log files under `<GARY_DATA_DIR>/logs/`:

| Platform | Default `<GARY_DATA_DIR>` |
| :--- | :--- |
| macOS | `~/Library/Application Support/gary` |
| Linux | `~/.local/share/gary` (or `$XDG_DATA_HOME/gary`) |

- **MCP server log:** `<GARY_DATA_DIR>/logs/mcp.log` (plain text, no ANSI escapes).
- **TUI log:** `<GARY_DATA_DIR>/logs/tui.log` (plain text, no ANSI escapes).
- **CLI subcommands:** Write tracing logs to `stderr`.

### Increasing Log Verbosity (`GARY_LOG`)

The default tracing filter is `warn`. Set `GARY_LOG` (standard `tracing_subscriber::EnvFilter` syntax) to capture more detail:

```sh
GARY_LOG=info gary tui
GARY_LOG=gary=debug gary mcp
```

- When `GARY_LOG` is set during `gary mcp`, logs are written to **both** `<GARY_DATA_DIR>/logs/mcp.log` and `stderr`—`stdout` remains strictly reserved for JSON-RPC 2.0 frames.
- If `gary tui` is terminated abruptly (e.g. `SIGKILL`) and leaves your terminal in raw mode, run `reset` or `stty sane` in that shell. (Normal quits and Rust panics restore raw mode, bracketed paste, mouse capture, and alternate screen automatically.)
