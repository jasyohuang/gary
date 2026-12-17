# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**Take a rough idea from brainstorm -> architecture blueprint -> parallel multi-agent code without file collisions, lost context, or tangled branches.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![GitHub Releases](https://img.shields.io/github/v/release/jasyohuang/gary?label=Download%20Release)](https://github.com/jasyohuang/gary/releases)
[![CI](https://github.com/jasyohuang/gary/actions/workflows/ci.yml/badge.svg)](https://github.com/jasyohuang/gary/actions/workflows/ci.yml)

G.A.R.Y. (`gary`) is a zero-dependency **CLI + terminal cockpit (`gary tui`)** paired with an optional **native Desktop App** (`gary`). Keep using **Claude Code**, **Google Antigravity**, **OpenCode**, and **Codex CLI** normally in your favorite terminals or IDEs — G.A.R.Y. guides projects through a clean 3-stage workflow (`gary-brainstorm` -> `gary-mastermind` -> `gary-worker`) backed by isolated git worktrees, module locks, an offline 10-language CodeGraph, and forensic handoffs.

Only **`git`** is required on your machine (macOS, Linux, or Windows). No Python, Node.js, or database server is needed.

---

## Install from GitHub Releases

### 1. Install the `gary` CLI (Recommended One-Liner)

The installer downloads the pre-built binary for your OS/CPU from [GitHub Releases](https://github.com/jasyohuang/gary/releases), installs it, and adds `gary` to your `PATH`.

**macOS & Linux:**

```sh
curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.ps1 | iex
```

Restart your terminal (or run `source ~/.zshrc` / `source ~/.bashrc`) and verify:

```sh
gary --version
```

### 2. Or Download Release Archives & Desktop Installers Manually

Every release on the [**GitHub Releases page**](https://github.com/jasyohuang/gary/releases) ships pre-built **CLI binaries** and **Desktop App** installers (with `SHA256SUMS.txt`):

| Platform | CLI Archive (`gary`) | Desktop App Installer (`gary` GUI, optional) |
| :--- | :--- | :--- |
| **macOS (Apple Silicon)** | `gary-darwin-arm64.tar.gz` | `gary_<version>_aarch64.dmg` |
| **macOS (Intel)** | `gary-darwin-x86_64.tar.gz` | `gary_<version>_x64.dmg` |
| **Linux (`x86_64`)** | `gary-linux-x86_64.tar.gz` | `.AppImage` or `.deb` |
| **Linux (`arm64`)** | `gary-linux-arm64.tar.gz` | — |
| **Windows (`x86_64`)** | `gary-windows-x86_64.zip` | `.msi` or `-setup.exe` |

**Manual CLI install after extracting an archive:**

```sh
# macOS / Linux
tar -xzf gary-*.tar.gz
./gary install --add-to-path
```

```powershell
# Windows (PowerShell)
Expand-Archive .\gary-windows-x86_64.zip -DestinationPath .\gary-tmp
.\gary-tmp\gary.exe install --add-to-path
```

<details>
<summary>First Launch Note (Unsigned Binaries on macOS &amp; Windows)</summary>

Pre-built release binaries are currently unsigned. If your OS shows a security prompt on first launch:
- **macOS:** Right-click `gary.app` -> **Open**, or run `xattr -cr /Applications/gary.app` (and `xattr -d com.apple.quarantine ~/.local/bin/gary` if needed).
- **Windows:** Click **More info** -> **Run anyway** in Windows SmartScreen.

</details>

### 3. Updating G.A.R.Y.

Keep your CLI, AI skills, and Desktop App up to date from [GitHub Releases](https://github.com/jasyohuang/gary/releases):

```sh
# Check if a newer release is available without modifying anything
gary update --check

# Download the latest release, verify SHA256SUMS.txt, swap the binary, and refresh skills
gary update

# Install or pin a specific release tag
gary update --version v1.1.0
```

In the **Desktop App**, G.A.R.Y. checks GitHub Releases automatically on launch:
- When a newer version is published, a **`vX.Y.Z available`** pill appears in the top header (or press `⌘K` / `Ctrl+K` → **Check for Updates** anytime).
- From the update modal you can **download the latest Desktop installer** (`.dmg`, `.AppImage`/`.deb`, `.msi`/`-setup.exe`) or **upgrade your installed `gary` CLI & AI skills in one click**.

---

## How G.A.R.Y. Works: The 3-Stage Idea-to-Code Pipeline

```text
  1. gary-brainstorm          ──▶  2. gary-mastermind            ──▶  3. gary-worker
  Shape the idea                   Technical plan & locks              Isolated coding
  - 3-5 focused questions          - Reads docs/BLUEPRINT.md           - Own git worktree
  - Compare 2-3 approaches         - Maps CodeGraph & freezes locks    - Respects locks
  - Saves docs/BLUEPRINT.md        - Splits parallel/serial Waves      - Runs tests
  - Prints Mastermind prompt       - Asks Starter Prompts vs Subagents - Submits to Gate
```

---

## User Tutorial (Start a Project in Minutes)

### Step 1: Connect Your AI Coding CLIs (Once)

Run `gary setup` so G.A.R.Y. automatically registers its MCP server (`gary mcp`) and installs all 3 skills (**`gary-brainstorm`**, **`gary-mastermind`**, **`gary-worker`**) into every AI CLI found on your system (**Claude Code**, **Google Antigravity**, **OpenCode**, **Codex CLI**):

```sh
gary setup
```

> **Important:** Restart any AI CLI or IDE that is already open so it loads `gary mcp` and the 3 skills. Run `gary doctor` anytime to verify everything is wired up cleanly.

---

### Step 2: Initialize Your Repository & Open the Cockpit

Move into your project directory (or create a new repo with `git init && git commit --allow-empty -m "init"`), initialize G.A.R.Y., and open either the terminal cockpit (`gary tui`) or the Desktop App:

```sh
cd /path/to/your/project
gary init
gary tui
```

- By default, `gary init` uses **Global mode**: all G.A.R.Y. state and worker worktrees live in your OS app data directory so `git status` in your repository stays **100% clean** (pass `--local` if you prefer `./.gary/` inside the repo).
- `gary init` indexes your codebase (10 languages via offline `tree-sitter`), installs the pre-commit module lock hook, and lets you configure workflow defaults (`review_mode`, `merge_policy`, `max_parallel_workers`).

```text
+--------------------------------------------+-------------------------------+
|  Pane 1: Brainstorm / Mastermind           |  Side Pane: `gary tui`        |
|  $ claude                                  |  _@_o G.A.R.Y. [global] app   |
|  > Use the gary-brainstorm skill to...     |  1 Pulse · 2 Board · 3 Radar  |
+--------------------------------------------+-------------------------------+
|  Pane 2: Worker 1 (e.g. OpenCode)          |  ⠋ [MASTERMIND] CODING        |
|  $ opencode                                |  ⠙ [WORKER]     CODING  T001  |
|  > Use the gary-worker skill to...         |  [=   ] [WORKER] TESTING T002 |
+--------------------------------------------+-------------------------------+
```

---

### Step 3A (Starting from an Idea): Brainstorm a Blueprint (`gary-brainstorm`)

If you are starting a brand-new project or exploring a major feature, start with **`gary-brainstorm`** before creating tasks (you can even run it before `gary init`!):

```text
Use the gary-brainstorm skill to help me shape and design: <describe your rough idea>.
```

What `gary-brainstorm` does with you:
1. Asks **3–5 crisp questions** per round (problem, users, MVP vs. non-goals, platform/UX, constraints) instead of jumping straight into code.
2. Compares **2–3 architecture/product options** with pros, cons, and a clear recommendation.
3. Once you approve the design, saves **`docs/BLUEPRINT.md`** and prints a ready-to-paste **`gary-mastermind` Kickoff Prompt**.

*(Already have a detailed spec or issue? Skip straight to Step 3B.)*

---

### Step 3B: Turn the Blueprint into Tasks & Locks (`gary-mastermind`)

Paste the **Kickoff Prompt** from `gary-brainstorm` (or prompt your planning agent directly) in a **`gary-mastermind`** session:

```text
Use the gary-mastermind skill to plan and coordinate <feature or docs/BLUEPRINT.md>.
```

What `gary-mastermind` does automatically:
1. Reads `docs/BLUEPRINT.md` (if present) and seeds `mastermind_doc` without re-asking settled product questions.
2. Inspects your codebase's call & import graph (`query_graph`) and freezes shared interfaces (`plan_tasks` locks).
3. Organizes work into **Execution Waves** — showing which tasks can run **in parallel** (`W1∥`) vs. which must wait and run **serially** (`W2→`).
4. **Asks how you want to dispatch workers:**
   - **Individual Starter Prompts:** Self-contained prompts you paste into separate AI sessions (mix Claude Code, Codex, OpenCode, or Antigravity freely).
   - **Direct Sub-threads / Subagents:** Spawn isolated workers directly inside the same IDE/CLI.

---

### Step 4: Run Workers, Watch Live Progress & Merge Safely

If you chose **Individual Starter Prompts**, open a terminal or chat per Wave 1 task and paste each prompt (you can also copy any task's prompt with `s` in `gary tui` `[2] Board`, or `gary ask "prompt T001" --copy`).

Every **`gary-worker`** session automatically:
- Claims one task and gets its own isolated linked git worktree on branch `gary/<task_id>` (never colliding with other workers or your `main` branch).
- Respects module locks enforced by G.A.R.Y.'s pre-commit hook.
- Runs tests inside its worktree and submits finished work to the **Gate** (`review`).

Monitor and steer everything in **`gary tui`** (switch tabs with `1`–`5` or `Tab`) or the **Desktop App**:
1. **`[1] Pulse`** — Air-traffic control overview (`TOWER -> WORKERS -> GATE`), live agent status (`CODING`, `TESTING`, `IDLE`), Mastermind takeover alerts, and Gary the Snail's terrarium (`f` feed, `P` pat, `H` hats).
2. **`[2] Board`** — Tasks grouped by status and Execution Wave; press `s` to copy any task's Starter Prompt.
3. **`[3] Radar`** — Collapsible repository tree highlighting locked modules (`L`), active workers (`@T001`), and 1–2 hop collision warnings (`!`/`!!`); press `l` to lock/unlock a file.
4. **`[4] Gate`** — Review submitted diffs with syntax highlighting and press **`M`** (then `y`) to safely `git merge --no-ff` into `main` and clean up the worktree, or **`X`** to reject with feedback.
5. **`[5] Plan`** — Overall completion percentage, wave progress bars, and which worker/model owns each task (also on CLI via `gary plan`).

---

### Step 5: Recover Cleanly When an Agent Gets Stuck or Runs Out of Tokens

- **Worker stuck or using the wrong approach?**
  Press `r` in `gary tui` (or run `gary rethink --task T001`) to freeze the attempt, save the diff + error context into the forensic ledger, stash broken edits cleanly, and reset the task so another model can take over without repeating the same mistake.
- **Mastermind approaching its token/context limit?**
  Mastermind continuously logs decisions and next steps inside G.A.R.Y. Run `gary ask "takeover" --copy` (or press `T` in `[1] Pulse`) and paste the generated takeover prompt into a fresh AI session. G.A.R.Y. asks for confirmation in `gary tui` / Desktop (`y` approve / `n` deny) so only one Mastermind is active at a time.

---

## Everyday Commands Cheatsheet

| Command | What it does |
| :--- | :--- |
| `gary setup` | Register `gary mcp` and install `gary-brainstorm`, `gary-mastermind`, and `gary-worker` across CLIs |
| `gary init` | Initialize G.A.R.Y. in the current git repo (`--global` default, or `--local` for `./.gary/`) |
| `gary tui` | Open the 5-tab passive terminal cockpit alongside your AI terminals |
| `gary plan` | Print roadmap progress, execution waves, and worker assignments (`--wave`, `--json`, `--copy`) |
| `gary ask "<query>"` | Zero-token lookup against CodeGraph and tasks (`"impact <X>"`, `"waves"`, `"prompt T001" --copy`, `"takeover" --copy`) |
| `gary rethink --task <id>` | Freeze a stalled worker attempt with forensic notes so another model can pick it up |
| `gary doctor` | Check `git`, SQLite health, provisioned AI CLI configs/skills, and clean up dead sessions |
| `gary install --uninstall` | Remove the installed `gary` CLI binary from `~/.local/bin` |

---

## Documentation & Project Info

| Document | Contents |
| :--- | :--- |
| [**Documentation Index**](docs/README.md) | Sitemap across all user guides |
| [**Getting Started**](docs/getting-started.md) | Release installers, `gary setup` config paths, `gary init`, and first-run tutorial |
| [**Multi-Agent Workflows**](docs/workflows.md) | 3-stage pipeline (`gary-brainstorm` -> `gary-mastermind` -> `gary-worker`), Waves, `gary watch`, `gary rethink`, and takeover |
| [**TUI Cockpit (`gary tui`)**](docs/tui-cockpit.md) | Detailed guide for `Pulse`, `Board`, `Radar`, `Gate`, `Plan`, Gary's pet system, and keybindings |
| [**CLI Reference**](docs/cli-reference.md) | Full subcommand flags, `gary ask` queries, exit codes, and environment variables |
| [**MCP Server & Skills**](docs/mcp-and-skills.md) | All 7 `gary mcp` tools, shared-process `session_id` isolation, and all 3 skill contracts |
| [**System Architecture**](docs/architecture.md) | Storage modes, SQLite WAL + FTS5 schema, CodeGraph engine, worktrees, and liveness checks |
| [**Troubleshooting**](docs/troubleshooting.md) | `gary doctor` diagnostics, lock hook rejections, orphan recovery, and logs |
| [**Changelog**](CHANGELOG.md) | Release notes (`v1.0.0`, `v0.1.0`) |
| [**Contributing Guide**](CONTRIBUTING.md) | Developer setup, building from source, architecture notes, and PR checklist |
| [**Third-Party Notices**](THIRD_PARTY_NOTICES) | Open-source inspirations and bundled dependency attributions (`gary --credits`) |
| [**License**](LICENSE) | MIT License |

---

## Acknowledgements & License

CodeGraph AST indexing and dependency-query design was inspired by the MIT-licensed projects [`colbymchenry/codegraph`](https://github.com/colbymchenry/codegraph), [`sdsrss/code-graph-mcp`](https://github.com/sdsrss/code-graph-mcp), and [`websines/codegraph-mcp`](https://github.com/websines/codegraph-mcp), built on `tree-sitter`, SQLite, `ratatui`, `rmcp`, and Tauri. Run `gary --credits` or read [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for full notices.

Licensed under the [MIT License](LICENSE).
