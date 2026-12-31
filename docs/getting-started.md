# Getting Started with G.A.R.Y.

G.A.R.Y. (**Get Agents Ready for You**) coordinates multiple AI coding agents on a single Git repository without file collisions, lost context, or tangled branches. It ships as a single standalone binary (`gary`) with SQLite (WAL + FTS5), 10 `tree-sitter` language grammars, embedded agent skills, and git hooks compiled in.

- **Only prerequisite:** `git` available on your `PATH`.
- **Supported platforms:** macOS (`arm64`, `x86_64`), Linux (`arm64`, `x86_64` CLI; `x86_64` desktop), and Windows (`x86_64`).

---

## 1. Install `gary`

### Option A: One-Line CLI Installer (macOS / Linux / Windows)

**macOS / Linux:**

Run [`scripts/install.sh`](../scripts/install.sh) to download the release archive for your OS/architecture (`darwin`/`linux`, `arm64`/`x86_64`), extract `gary`, and run `gary install --add-to-path`:

```sh
curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

To pin a specific release tag instead of `latest`:

```sh
GARY_VERSION=v1.0.0 curl -fsSL https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.sh | sh
```

*(Note: `scripts/install.sh` requires `tar` and either `curl` or `wget` on `PATH`.)*

**Windows (PowerShell):**

Run [`scripts/install.ps1`](../scripts/install.ps1) to download `gary-windows-x86_64.zip`, extract `gary.exe`, install it under `%USERPROFILE%\.local\bin`, and add it to your Windows User `PATH`:

```powershell
irm https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.ps1 | iex
```

To pin a specific version on Windows:

```powershell
$env:GARY_VERSION = 'v1.0.0'; irm https://raw.githubusercontent.com/jasyohuang/gary/main/scripts/install.ps1 | iex
```

### Option B: Desktop App (`gary` GUI)

Download the native desktop installer from [GitHub Releases](https://github.com/jasyohuang/gary/releases):

- **macOS (`arm64` / `x86_64`):** `gary_<version>_aarch64.dmg` or `gary_<version>_x64.dmg` — open the `.dmg` and drag `gary.app` into `/Applications`.
- **Linux (`x86_64`):** `.AppImage` (make executable and run directly) or `.deb` (`sudo dpkg -i gary_*.deb`).
- **Windows (`x86_64`):** `.msi` or `-setup.exe` installer.

> **First Launch Note (Unsigned Binaries):** Pre-built release binaries are unsigned.
> - On **macOS**, right-click `gary.app` -> **Open**, or run `xattr -cr /Applications/gary.app` if Gatekeeper prompts.
> - On **Windows**, click **More info** -> **Run anyway** if SmartScreen prompts.

### Option C: Manual CLI Download from GitHub Releases

1. Download `gary-<os>-<arch>.tar.gz` (macOS/Linux) or `gary-windows-x86_64.zip` (Windows) from [GitHub Releases](https://github.com/jasyohuang/gary/releases).
2. Extract the binary and install it to `~/.local/bin` (or pass `--dir <PATH>`):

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

What `gary install --add-to-path` does:
- Atomically copies `gary` (or `gary.exe`) into `~/.local/bin/` (or `<PATH>/` with `--dir <PATH>`).
- On macOS/Linux, detects your shell (`~/.zshrc`, `~/.bashrc`, `~/.config/fish/config.fish`, or `~/.profile`) and appends a marked `PATH` block (`# added by gary install`), creating a `<rc>.gary.bak` backup on first edit.
- On Windows, appends the install directory to your User `Path` environment variable if not already present.
- Checks whether any previously provisioned AI CLI configs point to an old binary path and reminds you to re-run `gary setup` if needed.

Reload your shell (for example, `source ~/.zshrc`) and verify:

```sh
gary --version
```

To remove the installed binary later:

```sh
gary install --uninstall
```

### Updating G.A.R.Y.

Once installed, you can upgrade `gary` in-place directly from [GitHub Releases](https://github.com/jasyohuang/gary/releases):

```sh
# Check for a newer release without making changes
gary update --check

# Download the matching archive, verify SHA256SUMS.txt, replace `gary`, and run `gary setup`
gary update

# Install or roll back to a specific tag
gary update --version v1.1.0
```

- After updating, **restart any open AI CLI or IDE** so it reloads the updated `gary mcp` binary.
- In the **Desktop App**, G.A.R.Y. silently checks GitHub Releases on launch and displays an **`Update to vX.Y.Z`** pill in the header when a signed update is available (or use `⌘K` / `Ctrl+K` → **Check for Updates**). Clicking **Update & Restart** verifies the minisign signature via `latest.json`, optionally upgrades your `gary` CLI & AI skills too, installs the new app in-place, and restarts automatically. For unsigned releases, the modal falls back cleanly to downloading the platform installer and upgrading the CLI in-place.

*(Contributors who want to compile from source can see the developer setup in [CONTRIBUTING.md](../CONTRIBUTING.md).)*

---

## 2. Connect Your AI Coding CLIs (`gary setup`)

Run `gary setup` once to register the `gary mcp` server and install all three skills (**`gary-brainstorm`**, **`gary-mastermind`**, and **`gary-worker`**) across every AI CLI detected on your machine:

```sh
gary setup
```

`gary setup` edits JSONC and TOML configuration files surgically—preserving comments and existing MCP servers—creates a `<config>.gary.bak` backup on first edit, and is idempotent if you re-run it after upgrading `gary`.

### Exact Config & Skill Paths

`gary setup` supports **Claude Code**, **Claude Desktop**, **Google Antigravity**, **OpenCode**, and **Codex CLI**:

| CLI (`--only` name) | Scope | MCP Config Path | Skills Directory |
| :--- | :--- | :--- | :--- |
| **Claude Code** (`claude`) | Global | `~/.claude.json` | `~/.claude/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **Claude Code** (`claude`) | Local | `<repo>/.mcp.json` | `<repo>/.claude/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **Claude Desktop** (`claude-desktop`) | Global only | macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`<br>Windows: `%APPDATA%\Claude\claude_desktop_config.json`<br>Linux: `~/.config/Claude/claude_desktop_config.json` | *(MCP only — pass `repo_path` in `register_session` when using Claude Desktop Chat)* |
| **Google Antigravity** (`antigravity` / `agy`) | Global | `~/.gemini/config/mcp_config.json` | `~/.gemini/config/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **Google Antigravity** (`antigravity` / `agy`) | Local | `<repo>/.agents/mcp_config.json` | `<repo>/.agents/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **OpenCode** (`opencode`) | Global | `~/.config/opencode/opencode.json` | `~/.config/opencode/skills/gary-{brainstorm,worker}/SKILL.md` & `gary-mastermind/SKILL.md` |
| **OpenCode** (`opencode`) | Local | `<repo>/.opencode/opencode.json` | `<repo>/.opencode/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **Codex CLI** (`codex`) | Global | `~/.codex/config.toml` | `~/.codex/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |
| **Codex CLI** (`codex`) | Local | `<repo>/.codex/config.toml` | `<repo>/.codex/skills/gary-{brainstorm,mastermind,worker}/SKILL.md` |

> **Important (Google Antigravity):** Antigravity requires global skills to live **flat, one level deep** directly under `~/.gemini/config/skills/` (i.e. `~/.gemini/config/skills/gary-brainstorm/SKILL.md`, `gary-mastermind/SKILL.md`, and `gary-worker/SKILL.md`, not nested inside a subdirectory). `gary setup` writes them in this exact flat layout automatically.

#### What `gary setup` Writes into Each Config

- **Claude Code:** `mcpServers.gary` with `{"type": "stdio", "command": "<gary-exe>", "args": ["mcp"]}`
- **Claude Desktop:** `mcpServers.gary` with `{"command": "<gary-exe>", "args": ["mcp"]}`
- **Google Antigravity:** `mcpServers.gary` with `{"command": "<gary-exe>", "args": ["mcp"]}`
- **OpenCode:** `mcp.gary` with `{"type": "local", "command": ["<gary-exe>", "mcp"], "enabled": true}`
- **Codex CLI:** `[mcp_servers.gary]` table with `command = "<gary-exe>"` and `args = ["mcp"]`

### Useful `gary setup` Flags

```sh
# Preview every file that would be created, updated, or skipped
gary setup --dry-run

# Configure only specific CLIs (comma-separated: claude, claude-desktop, antigravity/agy, opencode, codex)
gary setup --only claude,codex

# Write project-local configs & skills inside the current git repository instead of global
gary setup --local

# Remove G.A.R.Y. MCP entries and gary-* skills (only deletes skills with `name: gary-*`)
gary setup --global --remove
gary setup --local --remove --only opencode
```

**Restart any open AI CLIs** after running `gary setup` so they reload the `gary` MCP server and new skills. **Claude Desktop** must be fully quit and reopened; closing its window is not enough.

### Verify Your Environment with `gary doctor`

```sh
gary doctor
```

`gary doctor` verifies `git`, SQLite WAL + `PRAGMA quick_check` (inside an initialized repo), dead-session liveness sweep, worktree consistency, pre-commit hook path, and that every detected/provisioned CLI config points to the current `gary` executable with up-to-date skills.

---

## 3. Initialize Your Repository & Workflow (`gary init` & `gary config`)

Navigate to your git repository (if it is brand new with no commits yet, create an initial commit first—for example `git init && git commit --allow-empty -m "init"`—so linked git worktrees have a `HEAD`):

```sh
cd /path/to/your/repo
gary init
```

In a terminal, `gary init` shows its progress in color and asks its questions as menus: move with the arrow keys, check boxes with Space, continue with Enter, and go back with Esc. Pressing Enter all the way through keeps what is shown. To change the look, see [Color, symbols and plain output](cli-reference.md#color-symbols-and-plain-output).

### Storage Mode: Global vs. Local

When run interactively in a new project, `gary init` first asks where to store `state.db` and isolated worker worktrees:

- **Global mode (default / `--global`):** Stores state under your OS app data directory (`~/Library/Application Support/gary/projects/<16-char-blake3>/` on macOS, `~/.local/share/gary/projects/<16-char-blake3>/` on Linux). Your repository's `git status` stays **100% clean**.
- **Local mode (`--local`):** Stores state inside `./.gary/` and automatically appends `/.gary/` to `.gitignore`. Useful when you want repository-local state or want to inspect `./.gary/` directly alongside the repo.

`gary init` also installs the G.A.R.Y. `pre-commit` hook (chaining any existing hook to `pre-commit.gary-chained`) and builds the initial `tree-sitter` CodeGraph index (skip indexing with `--no-index`).

### The Interactive Workflow Wizard

In an interactive terminal (or with `--interactive`), `gary init` runs the 6-question **Workflow Wizard** (pass `--yes` / `-y` to accept defaults non-interactively):

1. **Preferred LLM coders** (e.g., Claude Code, Codex, OpenCode). In a terminal this is a checklist, with the tools found on your computer already checked the first time.
2. **Max parallel worker sessions** (`1` = strictly serial, default `2`)
3. **Validation cadence (`review_mode`)**:
   - `human_triggered` *(default)* — Mastermind checks submissions only when you ask.
   - `auto_watch` — Mastermind runs `gary watch` in the background to wake automatically on worker submissions, failures, or orphans.
4. **Merge policy (`merge_policy`)**:
   - `tui_gate` *(default)* — You inspect diffs and press `M` in `gary tui` Review to merge.
   - `mastermind_approve` — Mastermind verifies and merges branches via MCP `submit_or_review(action="approve")`. The wizard asks you to type `yes` in a terminal before it saves this choice; otherwise it saves none of your answers.
5. **Default test command** (optional, e.g., `cargo test` or `pytest`) — included in generated worker Starter Prompts.
6. **Project rules / notes** (optional) — extra conventions surfaced to Mastermind and Workers.

### Viewing and Updating Preferences Later (`gary config`)

Inspect or adjust workflow settings at any time without re-initializing:

```sh
# Print current workflow configuration
gary config
gary config --json

# Re-run the interactive 6-question wizard
gary config --edit

# Update individual fields via flags
gary config --review-mode auto_watch
gary config --merge-policy mastermind_approve
gary config --max-workers 3
gary config --llms "Claude Code,Codex,Antigravity"
gary config --test-cmd "cargo test"
gary config --notes "Keep public API backwards-compatible"
```

Switching to `mastermind_approve` needs a person to type `yes` in a terminal, so it fails in scripts and agent shells. You can also change it in the Desktop App settings. This is a guardrail, not a security boundary: an agent that can drive a terminal or edit the database can still get around it. See [Confirmation by a Person](cli-reference.md#confirmation-by-a-person).

---

## 4. Walkthrough: Your First Multi-Agent Session

### Step 1: Open `gary tui` in a Side Pane

Split your terminal (tmux, iTerm2, Ghostty, WezTerm, VS Code) so your AI CLIs run on the left and the passive cockpit sits on the right:

```text
+--------------------------------------------+-------------------------------+
|  Pane 1: Mastermind (e.g. Claude / Codex)  |  Side Pane: `gary tui`        |
|  $ claude                                  |  _@_o G.A.R.Y. [global] repo  |
|  > Use the gary-mastermind skill to...     |  1 Home · 2 Tasks · 3 Files  |
+--------------------------------------------+-------------------------------+
|  Pane 2: Worker 1 (e.g. OpenCode)          |  ⠋ [MASTERMIND] CODING        |
|  $ opencode                                |  ⠙ [WORKER]     CODING  T001  |
|  > Use the gary-worker skill to...         |  [=   ] [WORKER] TESTING T002 |
+--------------------------------------------+-------------------------------+
```

Start the cockpit:

```sh
gary tui
```

Switch views with `1`–`6` or `Tab`:
- **`1 Home`:** What needs you now, connected agents, the mastermind's notes, and takeover requests.
- **`2 Tasks`:** Every task by what it needs next: `REVIEW`, `STUCK`, `WORKING`, `READY`, `WAITING`, `DONE`. Tasks that wait say why.
- **`3 Files`:** Your code as a tree, with locks (`L`), the tasks changing each file (`@T001`), and possible conflicts (`!`).
- **`4 Review`:** Finished tasks with their changes (`M` merges, `X` sends back with notes).
- **`5 Plan`:** The order of work, progress, and who is on each task (also `gary plan`).
- **`6 Security`:** Problems found in the code, and what was checked (`c` checks now). See [Security](security.md).

The Desktop App has the same first four views. Its Tasks view includes the plan, `5` opens Security, and `6` opens the [grand map](grand-map.md).

*(Mouse capture is OFF by default in `gary tui` so terminal copy/paste works normally; press `m` if you want to toggle mouse capture.)*

### Step 2: Optional — Brainstorm Your Idea (`gary-brainstorm`)

Starting from a rough concept rather than a settled technical spec? Open Pane 1 and start with **`gary-brainstorm`** before running `gary-mastermind` (this even works before `git init` or `gary init`):

```text
Use the gary-brainstorm skill to help me shape and design: <describe your rough idea>.
```

`gary-brainstorm` interviews you in 3–5 focused questions per round, compares 2–3 concrete product/architecture options, writes an approved **`docs/BLUEPRINT.md`**, and prints a copy-paste **`gary-mastermind` Kickoff Prompt**.

*(Already have a settled spec? Skip straight to Step 2B.)*

### Step 2B: Launch Your Mastermind Session

In Pane 1, paste the Kickoff Prompt from `gary-brainstorm`, or prompt your planning agent (Claude Code, Codex, Antigravity, or OpenCode) directly:

```text
Use the gary-mastermind skill to analyze docs/BLUEPRINT.md (or the codebase around <feature-or-module>),
break the work into independent tasks with clear acceptance criteria, lock any shared
interfaces, and coordinate workers.
```

Behind the scenes, the Mastermind:
1. Reads `docs/BLUEPRINT.md` (if present) and seeds `mastermind_doc` without re-asking settled product questions.
2. Calls `register_session(role="mastermind", model=..., repo_path=...)` to claim the single-Mastermind lease and `sync_state()` to inspect existing tasks and `workflow_config`.
3. **Asks how you want to dispatch workers:** either **Individual Starter Prompts** (paste into separate CLI panes) or **direct sub-threads/subagents** (spawned inside the Mastermind's own client), and confirms any missing scope/test constraints.
4. Queries `query_graph(target=..., depth=2)` to find low-coupling boundaries (`fan_in`/`fan_out`, callers, callees).
5. Calls `plan_tasks` to create the acyclic task DAG, acquire module locks, and compute topological **Execution Waves** (`parallel` vs `serial`).

### Step 3: Launch Workers from Wave 1 Starter Prompts

If you chose **Individual Starter Prompts**, grab the ready-to-paste prompt for each unblocked Wave 1 task in any of three ways:
- Copy directly from the Mastermind's reply.
- Select the task in `gary tui` `2 Tasks` and press **`s`** (copies via OSC 52 / OS clipboard).
- Use the zero-token CLI:

```sh
gary ask "waves"               # Check which tasks are parallel in Wave 1 vs serial in Wave 2+
gary ask "prompts"             # Print Starter Prompts for all non-done tasks
gary ask "prompt T001" --copy  # Copy the Starter Prompt for T001 to clipboard
```

Open Pane 2 (and Pane 3 for parallel Wave 1 tasks—mix and match Claude Code, Codex, OpenCode, or Antigravity freely) and paste each Starter Prompt.

Each worker automatically:
1. Calls `register_session(role="worker", ...)` and `claim_task(task_id="T001")`.
2. Receives an isolated linked git worktree at `<state_dir>/worktrees/T001` on branch `gary/T001`, along with its CodeGraph slice, active locks, and any prior attempt history.
3. Works **only** inside its `worktree_path`. If it attempts to commit a locked path, the git pre-commit hook blocks the commit (`GARY: <file> is locked by ...`).
4. Runs tests inside `worktree_path` and calls `submit_or_review(task_id="T001", action="submit", notes="...")`, which auto-commits changes to `gary/T001` and moves `T001` to `review`.

### Step 4: Inspect, Merge, and Advance to Wave 2

When workers move tasks into `review`:
- In **`tui_gate` mode (default):** Open `4 Review` in `gary tui`, inspect the highlighted diff (use `[` / `]` to jump diff hunks), and press **`M`** (then `y`) to run `git merge --no-ff` into the branch the task started from, remove the temporary worktree, release task locks, and mark the task `done`—or press **`X`** to reject with feedback.
- In **`human_triggered` / `mastermind_approve` mode:** Tell the Mastermind `"Check review_queue and validate finished tasks"` (or let `gary watch` wake it in `auto_watch` mode). The Mastermind inspects `git diff <base_branch>...gary/<task_id>` and approves or rejects.

Once Wave 1 tasks merge to `done`, Wave 2 tasks become unblocked. Generate or paste the next Wave's Starter Prompts (or have Mastermind dispatch the next wave) until all tasks are complete.

---

## Next Steps

- Read the **[Multi-Agent Workflows Guide](workflows.md)** for deep dives into Execution Waves, Starter Prompts vs. subagents, zero-token `gary watch`, `gary rethink` cross-model handoffs, module locking, and crash recovery.
- Run `gary --help` or `gary ask "<query>"` to explore zero-token CodeGraph queries (`callers of <X>`, `impact <X>`, `locks`, `brief <ID>`).
