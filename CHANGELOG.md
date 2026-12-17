# Changelog

All notable changes to **G.A.R.Y.** (*Get Agents Ready for You*) are documented in this file.

## [Unreleased]

### Added
- **CLI Release Self-Updater (`gary update`):**
  - Queries published GitHub Releases (`--check`, `--version <TAG>`, `--force`, `--no-setup`, `--json`, `--repo-slug`), downloads platform archives, verifies integrity against `SHA256SUMS.txt`, atomically swaps the installed binary on Unix and Windows, and runs `gary setup` so AI CLI skills stay synchronized.
- **Desktop App Update Checker & Modal:**
  - Silently checks GitHub Releases on startup, surfaces a header `vX.Y.Z available` pill and Command Palette **Check for Updates** action, and opens an Update Modal with release notes, direct Desktop installer download links, and one-click `gary` CLI & skills updates.

## [1.0.0] - 2026-12-16

First major release introducing the complete **3-Stage Idea-to-Code Pipeline** (`gary-brainstorm` -> `gary-mastermind` -> `gary-worker`), cross-platform Windows/macOS/Linux support, and newcomer-focused release tutorials.

### Highlights
- **New `gary-brainstorm` Skill & Blueprint Handoff:**
  - Guides projects from vague ideas to validated technical specs through 3–5 focused discovery questions per round and 2–3 option/tradeoff comparisons—without writing app code or mutating `state.db`.
  - Saves an approved **`docs/BLUEPRINT.md`** and prints a self-contained copy-paste **`gary-mastermind` Kickoff Prompt**.
  - `gary-mastermind` now automatically detects and reads `docs/BLUEPRINT.md` to seed `mastermind_doc` without re-asking settled product questions, and recommends `gary-brainstorm` when starting from an open-ended idea.
- **Full 3-Skill Provisioning (`gary setup` & `gary doctor`):**
  - Embeds and provisions `gary-brainstorm`, `gary-mastermind`, and `gary-worker` cleanly across Claude Code, Google Antigravity, OpenCode, and Codex CLI (`--remove` cleans up all three safely).
- **Windows Support & Clean Path Canonicalization:**
  - Fixed Windows `\\?\` verbatim path handling across git worktrees, `gary install --add-to-path` (PowerShell User `PATH`), pre-commit hooks, and `file://` MCP workspace URIs, plus `scripts/install.ps1` and LF line-ending rules.
- **Newcomer Release Docs & Tutorials:**
  - Refreshed `README.md`, `docs/getting-started.md`, `docs/workflows.md`, and `docs/mcp-and-skills.md` around pre-built GitHub Release binaries/installers and the 3-stage workflow.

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
