# Changelog

All notable changes to **G.A.R.Y.** (*Get Agents Ready for You*) are documented in this file.

## [0.1.0] - 2026-12-14

First public release of **G.A.R.Y.** — the passive multi-agent orchestrator, offline `tree-sitter` CodeGraph, MCP air-traffic controller, terminal TUI cockpit, and native Tauri v2 desktop application.

### Highlights
- **Single-Binary CLI (`gary`) & Cross-Platform Installers:**
  - Bundles SQLite (WAL + FTS5), 10 offline `tree-sitter` language grammars (Rust, TypeScript, TSX, JavaScript, Python, Go, Java, C, C++, Bash), pre-commit lock hooks, and `SKILL.md` templates.
  - Added `gary setup` for Claude Code, Google Antigravity, OpenCode, and Codex CLI, plus `gary doctor`, `gary init`, `gary config`, `gary watch`, `gary install --add-to-path`, and `scripts/install.sh` / `scripts/install.ps1`.
- **MCP Server (`gary mcp`) & Single-Mastermind Gate:**
  - Exposes 7 role-scoped JSON-RPC tools (`register_session`, `query_graph`, `sync_state`, `plan_tasks`, `claim_task`, `log_checkpoint`, `submit_or_review`) with `stdout` isolation (`#![deny(clippy::print_stdout, clippy::print_stderr)]`).
  - Unique per-registration `session_id` multiplexing so parallel workers and subagents can share a single IDE MCP server process safely.
  - Persistent **Mastermind Continuity Docs** (`mastermind_doc` + `mastermind_log`) and a **TUI-Confirmed Mastermind Takeover Gate** (`mastermind_takeovers`) requiring explicit user confirmation before transferring the single active Mastermind lease.
- **Development Plan & Execution Waves (`gary plan`):**
  - Topological execution waves (`W1∥` parallel vs. `W2→` serial), dispatch mode choice (Starter Prompts vs. direct subagents), and `gary plan [--wave N] [--status S] [--json] [--copy]` for inspecting progress and worker attribution.
- **5-Tab Passive Terminal TUI (`gary tui`):**
  - `[1] Pulse` (ATC topology, Gary the Snail terrarium, continuity & takeover modal), `[2] Board` (wave-grouped Kanban + Starter Prompt copy), `[3] Radar` (collapsible Code Tree, locks, 1–2 hop collision warnings), `[4] Gate` (`syntect` diffs + safe merge/reject), and `[5] Plan` (roadmap progress bars & worker attribution).
- **Native Desktop App (`gary` via Tauri v2):**
  - Native macOS (`.dmg`), Linux (`.AppImage`, `.deb`), and Windows (`.msi`, `-setup.exe`) desktop cockpit featuring all 5 views (`Pulse`, `Board`, `Radar`, `Gate`, `Plan`), interactive CodeGraph explorer, live file watcher snapshots, project switcher, and takeover approval controls.
