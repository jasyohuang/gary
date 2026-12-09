# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**G.A.R.Y.** (`gary`) is a self-contained, single-binary Rust tool combining a **passive side-pane TUI cockpit**, an **incremental `tree-sitter` + BLAKE3 CodeGraph engine**, an **MCP stdio air-traffic controller**, and a **cross-CLI provisioner** for AI coding agents.

## Design Principles

- **Strictly Passive Toward Agent Terminals:** G.A.R.Y. never wraps, spawns, or intercepts your LLM CLI sessions (`claude`, `agy`, `opencode`, `codex`, etc.). Run your agents in main terminal panes and keep `gary tui` in a side pane.
- **Single Static Binary Portability:** Zero external runtime dependencies (no Python, no Node, no external `libsqlite3`). SQLite (WAL + FTS5), all 10 `tree-sitter` grammars (Rust, TypeScript/TSX, JavaScript, Python, Go, Java, C, C++, Bash), `SKILL.md` prompts, and git hooks are compiled directly into `gary`.
- **Zero-Footprint Global Mode (Default):** State lives in OS app data (`~/.local/share/gary/projects/<hash>/` on Linux, `~/Library/Application Support/gary/projects/<hash>/` on macOS), leaving `git status` clean. Use `gary init --local` to store state in `./.gary/` for team sharing.
- **Git via System CLI:** Shells out to your system `git` binary so SSH keys, GPG signing, and repo hooks work identically.

## Build

```sh
cargo build --release
# Binary is at target/release/gary
```

## Side-Pane Workflow

1. **Initialize a repository** (global mode by default):
   ```sh
   gary init
   # or store state locally in ./.gary/:
   gary init --local
   ```
2. **Provision your AI CLIs** (MCP config + `gary-mastermind` / `gary-worker` skills, preserving JSONC/TOML comments):
   ```sh
   gary setup --global
   # or project-local:
   gary setup --local
   ```
3. **Open the passive side-pane cockpit**:
   ```sh
   gary tui
   ```
   - `[1] Pulse` — Live MCP sessions (`client · model`), `MASTERMIND`/`WORKER` badges, inferred status (`CODING`/`TESTING`/`IDLE`/`DISCONNECTED`), orphan alerts, `p` multi-repo switcher.
   - `[2] Board` — Tasks grouped by `Ready`, `In Progress`, `Blocked/Orphaned`, `Review`, `Done`, plus spec and forensic **Rejected Approaches / Error Logs**.
   - `[3] Radar` — CodeGraph coupling table (`fan_in`, `fan_out`), `[L]` locks (`l` toggles human lock), and flashing amber/red 1–2 hop collision alerts.
   - `[4] Gate` — `review` branches with `syntect`-highlighted diffs (`M` merge to main, `X` reject with notes).
   - `Ctrl+P` / `:` command palette, `/` filter, `y` OSC 52 handoff brief copy, `r` rethink stalled task, `m` toggle mouse capture (OFF by default so native terminal text selection works), `?` help.

## Provisioned CLI Targets

| CLI | Global Config | Local Config | Global Skills |
| --- | --- | --- | --- |
| Claude Code | `~/.claude.json` | `.mcp.json` | `~/.claude/skills/gary-{mastermind,worker}/SKILL.md` |
| Google Antigravity | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` | `~/.gemini/config/skills/gary-{mastermind,worker}/SKILL.md` |
| OpenCode | `~/.config/opencode/opencode.json` | `.opencode/opencode.json` | `~/.config/opencode/skills/gary-{mastermind,worker}/SKILL.md` |
| Codex CLI | `~/.codex/config.toml` | `.codex/config.toml` | `~/.codex/skills/gary-{mastermind,worker}/SKILL.md` |

## CLI Reference

- `gary init [--local|--global] [--no-index]` — Initialize store, pre-commit lock hook, and CodeGraph index.
- `gary index [--full]` — Incrementally (or fully) re-index CodeGraph.
- `gary ask "<query>" [--copy] [--json]` — Zero-token lookup (`callers of X`, `callees of X`, `impact X`, `deps X`, `locks`, `tasks`, `task <ID>`, `brief <ID>`, or FTS symbol search).
- `gary rethink [--task <ID>] [--note <TEXT>] [--yes]` — Capture stalled worktree diff + error into forensic ledger (`abandoned`), stash dirty edits, and reset task to `ready`.
- `gary setup [--local|--global] [--remove] [--only ...] [--dry-run]` — Provision or remove MCP configs and skills.
- `gary doctor [--json]` — Verify `git`, SQLite WAL, `quick_check`, dead PID orphan sweep, worktrees, hook, and provisioned CLIs.
- `gary tui` — Launch the passive side-pane cockpit.
- `gary mcp` — Run the stdio JSON-RPC MCP server (all logs routed to file / stderr).
- `gary --credits` — Print third-party attributions (`THIRD_PARTY_NOTICES`).

## Environment Overrides

- `GARY_DATA_DIR` — Override central G.A.R.Y. data directory (registry, global project stores, logs).
- `GARY_HOME_DIR` — Override home directory used by `gary setup` and `gary doctor`.
- `GARY_LOG` — `tracing` filter (defaults to `warn`; when set during `gary mcp`, also mirrors logs to `stderr`, never `stdout`).
