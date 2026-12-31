# Changelog

All notable changes to **G.A.R.Y.** (*Get Agents Ready for You*) are documented in this file.

## [Unreleased]

## [3.0.1] - 2026-12-31

### Fixed
- **The Desktop App opens projects from 2.x again.** After the update to 3.0.0 it showed `no such table: security_findings`, because it read the project before adding the new tables. Your plan and tasks were not affected.
- Two parts of Gary that open an older project at the same moment no longer get in each other's way while it is upgraded.

## [3.0.0] - 2026-12-31

Gary now helps your AI tools build safe apps: it gives them security rules, checks what they wrote, and shows you the result. Everything runs on your computer.

After updating, run `gary setup` once so your AI assistants get the updated skills.

### Added
- **Security view.** `5` in the Desktop App and `6` in `gary tui` list the problems in your project with the line of code, why it matters and how to fix it. "What was checked" also names what was not. The Desktop App can copy a prompt that has your AI tool fix a problem.
- **Serious problems are stopped.** Leaked keys can't be committed by a worker, and leaked keys and serious flaws can't be submitted or merged. You can still merge with a reason, or ignore a false alarm. AI agents have no tool for that. Smaller problems, and those that were there before a task, only show a warning.
- **`gary security`** checks a project from the terminal, and with `--check` fails if something serious is open.
- **Security from the first idea on.** The brainstorm asks what the app must protect, each worker gets rules that fit its task, and the mastermind reviews every task for safety as a separate step.
- **Optional scanners.** If OSV-Scanner is installed, Gary also lists packages with known flaws, offline, with a list you download when you choose to. If Betterleaks is installed, Gary uses it to find more kinds of keys.
- **A setting for how strict Gary is:** *Security problems* in the Desktop App, or `gary config --security-policy`.

### Changed
- **Map moved from `5` to `6`** in the Desktop App.
- **The project database gets new tables** when 3.0 first opens it. Update the Desktop App and the `gary` command together.

## [2.2.0] - 2026-12-30

Gives the commands you run in a terminal color, menus and progress lines.

### Changed
- **`gary init` is easier to read and use.** In a terminal it now has color, a progress line while it reads your code, and a bar showing your project's programming languages. Questions are menus: arrow keys to move, Space to check, Enter to continue, Esc to go back. The AI tools found on your computer are already checked, and the test command and project rules can be edited or cleared in place. `gary config --edit` uses the same menus. Scripts, pipes and AI agents still get the plain text.
- **The other commands match.** `gary plan`, `ask`, `doctor`, `setup`, `config`, `index`, `map`, `update`, `install`, `unlock`, `watch` and `--help` now use the same colors, symbols and alignment. Plans show progress bars, `gary doctor` ends with a plain verdict, `gary setup` shows one entry per AI tool, and slow steps show that they are still running. `gary rethink` asks with a menu. Prompts made for pasting, `--json`, `--copy` and anything a script reads stay plain.

### Fixed
- **Running `gary init` again in a terminal keeps your project where it is stored.** It asked again, and picking the other place left you with an empty second copy.
- **Opening several projects at the same moment is safe.** Two Gary processes could overwrite each other's entry in the project list, and on Windows one of them could stop with "Access is denied".

## [2.1.0] - 2026-12-30

Fixes the Unlock button and what reviews show, and gives the AI assistants better ways to plan, test and review.

After updating, run `gary setup` once so your AI assistants get the updated skills.

### Fixed
- **Unlock now unlocks.** In Files, in the Desktop App and `gary tui`, unlocking a file that the mastermind had locked, or that was locked through its folder, added a second lock and still said "Unlocked". It now shows every lock that applies and releases them once you confirm. Your own lock on exactly that file still goes with one click.
- **Workers can resolve merge conflicts.** They were asked to, but their rules forbade it. A worker may now merge the branch its task started from, and only that one. The lock check allows approved changes to locked files in that merge when they are taken over unchanged.
- **Reviews show exactly the task's own changes,** whatever branch you have checked out. Before, with another branch checked out, a review could list other people's commits or come up empty. Gary now compares with the branch the task started from. For older tasks where it does not know that branch, it still uses the one you have checked out.
- **Gary says where work really merges.** The docs and the setup wizard said "into main"; it is the branch the task started from.

### Changed
- **Work is tested together, not only apart.** Workers bring in the latest merged work and rerun the tests before submitting, and the mastermind tests the combined result after merging. `claim_task` returns the branch to bring in as `base_branch`.
- **Reviewers and workers get what they need first.** The review list now includes each task's full request and the branch it started from, so a mastermind that takes over can review properly. `claim_task` lists locks and project rules before the long code context, which some AI tools cut off.
- **Tasks start as soon as they can.** The mastermind no longer waits for a whole wave to merge before handing out a task whose own dependencies are done.
- **The mastermind plans tasks that each deliver something working** from start to finish, instead of one layer at a time. Changes that touch most of the code are planned as add, move over, remove. Both ideas come from Matt Pocock's [skills](https://github.com/mattpocock/skills), as do the four below.
- **Workers write the test first** when behavior changes, at a place the mastermind names in the task, and see it fail before writing the code.
- **Workers reproduce a bug before fixing it,** then check one possible cause at a time and leave a test behind.
- **Reviews have two separate parts:** whether the work does what was asked, and whether the code is good. Matters of taste are listed but do not send a task back.
- **`gary-brainstorm` asks better questions:** only what can be decided now, each with a recommended answer. The blueprint now also keeps the project's words and the ideas you rejected, with the reason.

## [2.0.1] - 2026-12-26

A small update that stops boxes and text from overlapping in the Desktop App.

### Fixed
- **Boxes and text no longer overlap in the Map.** In Features, the parts on the right each get their own space, however long their names are. In Blueprint, every box grows to fit its text instead of cutting it off.
- **Long names stay inside their boxes in the rest of the Desktop App.** Long file names, branches, project names and model names now wrap or end in "…" in Home, Tasks, Files, Review and the project list. In Files, a file that several tasks are changing shows the first task and how many more there are.

## [2.0.0] - 2026-12-25

Major release with a **simpler interface**, a **Grand Map** of your project, and **stronger protection around merges and locks**. It is 2.0 because the views were renamed and rearranged, and some commands and mastermind merges now need a person.

After updating, run `gary setup` once so your AI assistants get the updated skills.

### Added
- **Home shows what needs you now.** The Desktop App and `gary tui` open on a list of reviews, stuck tasks and tasks that can start, each with the button or key to act on it.
- **A first run you can follow.** The Desktop App explains what Gary does, opens a project with the system's folder dialog, and walks an empty project through its first three steps.
- **Grand Map (`gary map` and Map in the Desktop App):** See a project as a picture in plain words: how its parts connect, what it can do and how far along each feature is, and the design choices behind it. The words live in `docs/GRAND_MAP.md`, which your AI assistant writes from `gary map --prompt`. Until then, Gary draws a rough draft from the CodeGraph. The map points out where it no longer matches the code. The Desktop App's blueprint text moved from Plan to Map. The `gary-brainstorm` and `gary-mastermind` skills now know how to write and refresh the map; run `gary setup` again to update installed skills.
- **Claude Desktop as a `gary setup` Target:** `gary setup` (or `gary setup --only claude-desktop`) adds the `gary` MCP server to `claude_desktop_config.json` on macOS, Windows, and Linux, and `gary doctor` checks it. The target is global-only (`--local` skips it) and MCP-only (no skills are installed). Fully quit and reopen Claude Desktop after setup.
- **`gary unlock <path>`:** Releases the `mastermind` locks on one exact path, so the pre-commit hook stops blocking it. Human locks are refused and can still only be removed in `gary tui` or the Desktop App. It lists the locks and asks you to confirm first (see Changed).
- **`release_locks` on `sync_state`:** The mastermind can release its own locks by passing a list of paths. If any path has a human lock or no active `mastermind` lock, nothing is released and nothing else in the call is saved. The MCP server still has exactly 7 tools. The `gary-mastermind` skill now releases shared locks when a plan ends; run `gary setup` again to update installed skills.

### Changed
- **New view names, the same in the Desktop App and `gary tui`:** Home (was Pulse), Tasks (was Board), Files (was Radar) and Review (was Gate), on keys `1` to `4`. In the Desktop App, Plan moved into Tasks and `5` opens the Map. In `gary tui`, `5` is still Plan.
- **Tasks are shown by what they need next.** A task that waits for another one is now `WAITING` instead of `READY`, with the reason, and only counts as ready when it can start. Tasks sent back three times or whose agent disconnected are `STUCK`.
- **`gary watch --events` refuses unknown event names** instead of waiting forever for them.
- **Submitting a task without any changes now needs notes** that say why.
- **`gary unlock` and switching to `mastermind_approve` now need a person to type `yes` in a terminal.** This covers `gary config --merge-policy`, `gary config --edit`, and the `gary init` wizard. Scripts that run these commands without a terminal now fail with exit code 1 and change nothing (`gary init` still sets up the project, but saves no workflow preferences). No flag skips the question; the merge policy can also be changed in the Desktop App settings. This is a guardrail, not a security boundary: an agent that can drive a terminal or edit the database can still get around it.
- **Mastermind merges now fail under the default `tui_gate` policy.** `submit_or_review(action="approve")` is refused unless `merge_policy` is `mastermind_approve`; before, the policy was not enforced. Under `tui_gate`, approve tasks yourself in Review (`gary tui` or the Desktop App). To let the mastermind merge, run `gary config --merge-policy mastermind_approve` in a terminal.
- **Tasks merge only into the branch they started from.** Gary records the branch that is checked out when a task's branch is created. Approving is refused, and changes nothing, when a different branch or a detached `HEAD` is checked out. Tasks without a recorded branch, such as those created before this version, merge into the checked-out branch as before.
- `gary setup --only <targets>` now provisions the named targets even when they are not detected on the machine. Without `--only`, undetected targets are still skipped.

### Fixed
- **Tasks that change the same files are no longer called safe to run side by side.** Waves, starter prompts and both dashboards name them, `claim_task` without a task ID skips a task while one that shares its files is unmerged, and claiming it by ID returns an `overlap_warning`.
- Tasks held by a crashed worker are freed on the next claim or sync, even when no dashboard is running. If a task's worktree can't be created, the task is released instead of staying taken.
- `gary rethink` refuses tasks that are already merged. `gary ask T004` finds the task.
- The Desktop App no longer freezes while it indexes code or loads changes, and Files stays quick in large projects.
- Help in `gary tui` scrolls, so every key can be read in an 80x24 terminal.
- The pre-commit hook now checks both the old and the new path of a renamed or moved file, so moving a file out of a locked path is blocked.
- The pre-commit hook now recognizes locked files whose names contain non-English characters. The changed files Gary reports for a task are corrected in the same way.
- The Desktop App's update button now stays available when a project fails to load.
- Pressing Escape in the Desktop App while an update is installing no longer closes the update dialog.
- When an action fails in the Desktop App, such as a merge, the view now shows the actual reason instead of a generic message.

## [1.4.0] - 2026-12-22

Minor feature release focused on **Existing (Brownfield) Codebase Onboarding**, **Token Savings**, and **Multi-Model Routing**—still keeping the exact 7 MCP tools.

### Highlights
- **Zero-Token Repo Overview, 1-Line Symbol Signatures (Schema v5) & Auto-Detected Test Commands:**
  - Added pure-Rust `RepoOverview` (`query_graph(target="overview")`, `gary ask "overview"`, and auto-included on first `sync_state()` when `mastermind_doc` is empty) summarizing languages, top directories, manifests, existing docs (`README.md`, `AGENTS.md`, `CLAUDE.md`, `docs/BLUEPRINT.md`), entrypoints, detected test commands, and top-15 highest-`fan_in` coupling hubs.
  - Extracted compact 1-line symbol signatures during offline `tree-sitter` indexing (`graph_nodes.signature`) and surfaced them across `query_graph`, `claim_task()`, and `gary ask` so agents design specs and locks without opening whole source files. Existing v4 databases automatically backfill signatures on next refresh.
  - `gary init` now auto-detects and saves default `test_command` from `Cargo.toml`, `package.json` (`pnpm`/`yarn`/`bun`/`npm`), `pyproject.toml`, `go.mod`, `Makefile`, Maven, or Gradle.
- **CodeGraph Resolver Accuracy for Mature Repos:**
  - Multi-crate Rust workspaces now resolve `crate::` relative to each file's enclosing crate `src/` directory instead of hardcoded root `src/`.
  - TypeScript/JavaScript indexing now parses `tsconfig.json` / `jsconfig.json` (including JSONC comments, `baseUrl`, and `paths`) across root and sub-packages so `@/*` and `~/*` aliases resolve cleanly.
  - Eliminated noisy blind `cands.first()` global call-edge false positives (no bogus cross-file edges on generic names like `new`, `get`, `run`, `render`) and deduplicated duplicate call edges during indexing.
- **Token-Lean Multi-Model Handoffs & Routing:**
  - Added optional `complexity` (`"low" | "medium" | "high"`) and `recommended_model` fields on `plan_tasks`, displayed in Starter Prompts, `gary plan`, TUI (`[2] Board`, `[5] Plan`), and the Desktop App (`Board`, `Plan`) so teams can route leaf tasks to fast/cheap models and complex tasks to strong reasoning models.
  - Slimmed Starter Prompts to concise non-duplicating pointers (~10 lines + 240-char summary) while `claim_task()` delivers full spec, capped `graph_slices` (`cap=20`) with signatures, locks, attempts, and a new **`repo_context`** block (`architecture_overview`, `conventions`, `risks_and_constraints`, `test_command`, `project_notes`).
  - Repeat MCP `sync_state()` calls now delta-omit unchanged `mastermind_doc` and previously seen `mastermind_log` entries (`mastermind_doc_unchanged: true`, `mastermind_doc_revision`), with `full_doc: true` available anytime.
- **Brownfield-Aware Skills (`gary-mastermind`, `gary-brainstorm`, `gary-worker`):**
  - Updated all 3 embedded skills so Mastermind learns existing repos from `repo_overview` + existing docs/manifests before asking questions (never asking greenfield stack questions), Brainstorm offers explicit **Brownfield Mode** (**As-Built Baseline** vs. **Feature Delta Blueprint**), and Workers follow injected `repo_context` and signatures without scanning unrelated files.

## [1.3.0] - 2026-12-21

Minor feature release adding **One-Click Signed Auto-Updates** for the G.A.R.Y. Desktop App (unified with `gary` CLI & AI skills updating) and signed multi-platform `latest.json` manifests on GitHub Releases.

### Highlights
- **One-Click Desktop + CLI Auto-Update (`tauri-plugin-updater` v2):**
  - Integrated Tauri v2's `tauri-plugin-updater` (`rustls-tls`, zero `aws-lc`/`openssl-sys`) with an embedded minisign public key pointing to `https://github.com/jasyohuang/gary/releases/latest/download/latest.json` and Windows `"installMode": "passive"`.
  - Clicking **`Update & Restart (vX.Y.Z)`** in the Update dialog optionally upgrades your `gary` CLI & AI skills too, downloads & cryptographically verifies the signed update bundle with a live progress bar (`gary://update-progress`), installs it in-place, and restarts G.A.R.Y. automatically.
  - Header update pill shows **`Update to vX.Y.Z`** when a signed update manifest is available, and falls back gracefully to direct installer download on unsigned releases.
- **Signed Multi-Platform Release Manifest (`latest.json`):**
  - Added `scripts/generate_updater_manifest.py` and updated `.github/workflows/release.yml` to build signed updater bundles (`.app.tar.gz`, `.AppImage`, `.deb`, `.msi`, `-setup.exe` + `.sig` files) and publish `latest.json` alongside `SHA256SUMS.txt`.
  - Added `desktop/src-tauri/tauri.updater.conf.json` so dev and CI builds remain green without requiring signing secrets.

## [1.2.0] - 2026-12-21

Minor feature release adding **Multi-Plan Management**, **Automatic Mastermind Handover Popups** across both GUI and TUI, **Completed Worker Session Indicators**, and **All-Platform Release Reliability Fixes**.

### Highlights
- **Multiple Development Plans (`plans` table, schema v4):**
  - Automatically rolls over completed plans (`P001`) into new plans (`P002`, `P003`, ...) when requesting new features from the same Mastermind session, with scoped per-plan execution waves and starter prompts.
  - Added optional `plan_id`, `plan_title`, `plan_goal`, and `new_plan` parameters to `plan_tasks`, `gary plan --plan <ID|all>`, `[`/`]` plan switching in the TUI `[5] Plan` view, and a clickable Multi-Plan Selector Bar in the Desktop App.
  - Backfills existing v3 task databases to `P001` cleanly on startup.
- **Automatic Mastermind Handover Popups (GUI & TUI):**
  - Detects when the current Mastermind session is done (latest `mastermind_log` event is `handoff` or all tasks are `done`) and automatically opens a takeover approval request even without `force_takeover = true`—while still protecting active mid-flight Masterminds.
  - Added an interactive **`TakeoverModal`** approval popup in the Desktop App and updated the TUI `ConfirmTakeover` modal to clearly confirm handovers across different LLM apps/sessions.
- **Completed Worker Indicators & Updated Skills:**
  - Tracks `last_completed_task_id` and `completed_tasks_count` on worker sessions, displaying green `DONE` / `Completed` badges in TUI `[1] Pulse` and the Desktop Watchtower view.
  - Updated `gary-worker/SKILL.md` Phase 5 (**Submit & Finish**) so workers finish cleanly after submitting instead of waiting or polling on `claim_task`.
  - Updated `gary-mastermind/SKILL.md` with multi-plan rollover and automatic handover approval guidance.
- **All-Platform Release Workflow Fix & Linux arm64 Desktop:**
  - Consolidated all 4 macOS release artifacts (`gary-darwin-arm64.tar.gz`, `gary-darwin-x86_64.tar.gz`, arm64 `.dmg`, x64 `.dmg`) into a single `macos-latest` runner job to prevent GitHub runner queue timeouts that starved previous macOS release jobs.
  - Added Linux `aarch64` Desktop `.deb` builds on `ubuntu-24.04-arm` and updated `select_desktop_asset` in `gary update` to match Linux `x86_64` vs. `aarch64` bundles accurately.

## [1.1.0] - 2026-12-17

Minor feature release adding **GitHub Releases Self-Updating (`gary update`)**, the **Watchtower UI/UX Overhaul** across both the Desktop App and Terminal TUI, and direct project initialization from the GUI.

### Highlights
- **Release-Based Self-Updater (`gary update`) & Desktop Update Modal:**
  - Added `gary update` (`--check`, `--version <TAG>`, `--force`, `--no-setup`, `--json`, `--repo-slug`) to check published GitHub Releases, download platform archives, verify digests against `SHA256SUMS.txt`, atomically swap the installed binary on Unix and Windows, and run `gary setup` so AI CLI skills stay synchronized.
  - Added automatic startup update checks in the Tauri Desktop App with a `vX.Y.Z available` header pill, **Check for Updates** Command Palette action, release notes viewer, direct Desktop installer download links, and one-click `gary` CLI & skills updates.
- **Watchtower UI/UX Overhaul (Desktop & TUI):**
  - Rebranded **Live ATC** / **Agent Cockpit** -> **Watchtower** across the Desktop App and TUI, and removed the cramped Pet/Terrarium UI so both interfaces stay focused on monitoring sessions, skills, and integrations.
  - Added the **Skills & Integrations** card (`gary-brainstorm`, `gary-mastermind`, `gary-worker`, supported MCP clients, and one-click Brainstorm/Takeover prompt copy) above **Mastermind Continuity**.
  - Added automatic `docs/BLUEPRINT.md` detection & collapsible Blueprint preview drawer in `[5] Plan`, a 4-segment Plan progress bar (`Done`, `In Review`, `In Progress`, `Remaining`), inline `Open / Initialize Repo…` (`init_project`), global **Mastermind Takeover** banner across all tabs, cross-view task/file deep-links, clean vector SVG icons, and plain-language `manual` / `auto-watch` TUI labels.
  - Configured `.github/workflows/release.yml` to publish tagged releases directly (`draft: false`) so `gary update` and one-line installers resolve `/releases/latest` immediately.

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
