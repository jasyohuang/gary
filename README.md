# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**Run multiple AI coding agents on one repository without file collisions, lost context, or tangled branches.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![GitHub Releases](https://img.shields.io/github/v/release/jasyohuang/gary?label=Download%20Release)](https://github.com/jasyohuang/gary/releases)

G.A.R.Y. (`gary`) unites a **single standalone CLI + TUI binary** (`gary tui`), a **native Tauri v2 Desktop App** (`gary`), an offline 10-language `tree-sitter` CodeGraph (`gary ask`), an MCP air-traffic controller (`gary mcp`), and a cross-CLI config provisioner (`gary setup`). It never wraps or hijacks your AI terminals — run **Claude Code**, **Google Antigravity**, **OpenCode**, and **Codex CLI** side by side while `gary` isolates linked git worktrees, enforces module locks, and tracks forensic handoffs in SQLite WAL.

---

## 3-Step Quickstart

Only **`git`** is required on your `PATH` (**macOS, Linux, and Windows**). SQLite (WAL + FTS5), all 10 `tree-sitter` grammars, agent skills, and git hooks are compiled directly into `gary`.

### 1. Install `gary`

**CLI — macOS / Linux:**

```sh
curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

**CLI — Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.ps1 | iex
```

**Desktop App (`gary`):**

Download the native installer for your OS from [GitHub Releases](https://github.com/jasyohuang/gary/releases):
- **macOS (Apple Silicon / Intel):** `gary_<version>_aarch64.dmg` or `gary_<version>_x64.dmg`
- **Linux (`x86_64`):** `.AppImage` or `.deb`
- **Windows (`x86_64`):** `.msi` or `-setup.exe`

*(You can also extract any CLI release archive and run `./gary install --add-to-path`.)*

<details>
<summary>First Launch Note (Unsigned Binaries on macOS &amp; Windows)</summary>

Pre-built `v0.1.0` binaries are unsigned. If your OS shows a warning on first launch:
- **macOS:** Right-click `gary.app` -> **Open**, or run `xattr -cr /Applications/gary.app` after dragging it to Applications.
- **Windows:** Click **More info** -> **Run anyway** in the SmartScreen prompt.

</details>

### 2. Provision Your AI CLIs

```sh
gary setup
```

`gary setup` surgically registers `gary mcp` and installs the `gary-mastermind` and `gary-worker` skills across detected CLIs (**Claude Code**, **Google Antigravity**, **OpenCode**, and **Codex CLI**), creating `.gary.bak` backups on first edit. Restart open AI CLIs afterward.

### 3. Initialize & Launch the Side-Pane Cockpit

```sh
cd /path/to/your/repo
gary init
gary tui
```

`gary init` defaults to **Global mode** (storing `state.db` and linked worktrees in OS app data so `git status` stays 100% clean; pass `--local` for `./.gary/`), installs the pre-commit lock hook, indexes the CodeGraph, and runs an optional Workflow Wizard.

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

---

## Visual Feature Highlights

- **Offline 10-Language CodeGraph (`tree-sitter` + BLAKE3 + FTS5):** Incrementally parses Rust, TypeScript/TSX, JavaScript, Python, Go, Java, C, C++, and Bash with zero network calls or token spend. Mastermind partitions work along low-coupling boundaries (`query_graph`), while `gary ask "impact <target>"` gives you instant 2-hop blast-radius answers.
- **Execution Waves & Dispatch Choice:** `plan_tasks` builds an acyclic DAG grouped into topological waves (`W1∥` parallel vs. `W2→` serial) and **always asks** how you want to dispatch workers:
  - **Individual Starter Prompts:** Self-contained prompts (`s` in TUI or `gary ask "prompt T001" --copy`) to paste across mixed LLM CLI panes.
  - **Direct Sub-Threads / Subagents:** Spawn isolated worker subagents inside your primary IDE/CLI over a shared `gary mcp` process via unique `session_id` isolation.
- **`[1] Pulse` — ATC Topology, Continuity & Gary the Snail:** Box-drawn `TOWER -> WORKERS -> GATE` status cards, live session roster with OS PID/PPID activity inference (`CODING`, `TESTING`, `IDLE`), Mastermind continuity handoff logs with **TUI-confirmed takeover approval**, and Gary's interactive terrarium (`f` feed, `P` pat, `H` hats; celebrates with `+25 XP` on merged tasks).
- **`[3] Radar` — Code Tree & Dependency Flow:** Collapsible repository tree rolling up locks (`L`), active workers (`@T001`), 1-hop (`!!`) and 2-hop (`!`) collisions, paired with a box-drawn `CALLERS -> Module -> CALLEES` inspector and one-key human locking (`l`).
- **`[4] Gate` — Safe Diff Review & Merge:** `syntect`-highlighted diffs against merge-base, hunk navigation (`[` / `]`), `[y/N]` `git merge --no-ff` approval (`M`), and guided rejections (`X`, auto-blocking after 3 strikes).
- **`[5] Plan` & `gary plan` — Roadmap, Progress & Worker Attribution:** Track overall completion percentage, wave-by-wave progress bars, and which session/model owns every task across both the CLI (`gary plan`), the 5-tab TUI (`[5] Plan`), and the native **Tauri v2 Desktop Cockpit** (`Pulse`, `Board`, `Radar`, `Gate`, `Plan`).
- **Forensic Handoffs & Crash Safety:** Stalled workers freeze cleanly with `gary rethink` (or `r` in TUI), capturing diffs and `error_log`s into the `attempts` ledger so the next model avoids repeating dead ends. Dead terminals auto-orphan tasks while preserving worktrees and branches.

---

## Documentation Map

Full guides, flag references, MCP schemas, and troubleshooting live in [`docs/`](docs/README.md):

| Document | Contents |
| :--- | :--- |
| [**Documentation Index**](docs/README.md) | Sitemap and reading paths across all guides |
| [**Getting Started**](docs/getting-started.md) | CLI & Desktop installation (macOS, Linux, Windows), `gary setup` CLI paths, `gary init` & `gary config` wizard, and first session walkthrough |
| [**Multi-Agent Workflows**](docs/workflows.md) | Execution waves, Starter Prompts vs. subagents, `human_triggered` vs. `auto_watch`, `gary rethink` handoffs, module locks, and crash recovery |
| [**TUI Cockpit (`gary tui`)**](docs/tui-cockpit.md) | Detailed tour of `Pulse`, `Board`, `Radar`, `Gate`, and `Plan`, Gary's pet system, responsive breakpoints, accessibility, and full keybindings |
| [**CLI Reference**](docs/cli-reference.md) | Every `gary` subcommand (`gary plan`, `gary ask`, etc.), flags, query patterns, exit codes, and environment variables |
| [**MCP Server & Skills**](docs/mcp-and-skills.md) | Complete specification of the 7 `gary mcp` tools, `session_id` multiplexing, Mastermind lease & takeover rules, and `SKILL.md` contracts |
| [**System Architecture**](docs/architecture.md) | Static binary internals, storage modes, SQLite WAL + FTS5 schema, CodeGraph resolution, worktrees, and liveness detection |
| [**Troubleshooting**](docs/troubleshooting.md) | `gary doctor` check matrix, pre-commit hook rejections, shared MCP session errors, orphan recovery, mouse capture, and logs |
| [**Changelog**](CHANGELOG.md) | Release history and feature highlights (`v0.1.0`) |
| [**Contributing Guide**](CONTRIBUTING.md) | Rust 1.85+ prerequisites, codebase layout, `stdout` safety lints, isolated tests, and PR checklist |
| [**Third-Party Notices**](THIRD_PARTY_NOTICES) | Open-source inspirations and bundled dependency attributions (`gary --credits`) |
| [**License**](LICENSE) | MIT License |

---

## Acknowledgements & License

CodeGraph AST indexing and dependency-query design was inspired by the MIT-licensed projects [`colbymchenry/codegraph`](https://github.com/colbymchenry/codegraph), [`sdsrss/code-graph-mcp`](https://github.com/sdsrss/code-graph-mcp), and [`websines/codegraph-mcp`](https://github.com/websines/codegraph-mcp), built on `tree-sitter`, SQLite, `ratatui`, and `rmcp`. Run `gary --credits` or read [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for full notices.

Licensed under the [MIT License](LICENSE).
