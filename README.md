# G.A.R.Y. — Get Agents Ready for You

```text
    .----.   @   @
   / .-"-.`.  \v/
   | | '\ \ \_/ )   G.A.R.Y. - Get Agents Ready for You
 ,-\ `-.' /.'  /    ("Gary the Helper")
'---`----'----'
```

**Coordinate AI coding agents from brainstorm -> blueprint -> parallel worktrees without file collisions, lost context, or tangled branches.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![GitHub Releases](https://img.shields.io/github/v/release/jasyohuang/gary?label=Download%20Release)](https://github.com/jasyohuang/gary/releases)
[![CI](https://github.com/jasyohuang/gary/actions/workflows/ci.yml/badge.svg)](https://github.com/jasyohuang/gary/actions/workflows/ci.yml)

G.A.R.Y. (`gary`) is a zero-dependency **CLI + terminal dashboard (`gary tui`)** paired with an optional **native Desktop App**. Keep using **Claude Code**, **Claude Desktop**, **Google Antigravity**, **OpenCode**, or **Codex CLI** normally — G.A.R.Y. coordinates them with isolated git worktrees, module locks, an offline 10-language CodeGraph, and clean handoffs. Only **`git`** is required (macOS, Linux, or Windows).

---

## Install & Setup

1. **Download from [GitHub Releases](https://github.com/jasyohuang/gary/releases):**
   - **CLI (`gary`):** Download the archive for your OS/CPU (`.tar.gz` for macOS/Linux, `.zip` for Windows), extract it, then install and wire up your AI CLIs:
     ```sh
     ./gary install --add-to-path   # Windows: .\gary.exe install --add-to-path
     gary setup                     # connects Claude Code, Claude Desktop, Antigravity, OpenCode & Codex
     ```
   - **Desktop App (optional):** Download and install the `.dmg` (macOS), `.AppImage`/`.deb` (Linux), or `.msi`/`-setup.exe` (Windows) from the same release page.

2. **Restart any open AI CLI or IDE** so it picks up `gary mcp` and the 3 skills (`gary-brainstorm`, `gary-mastermind`, `gary-worker`). Run `gary doctor` anytime to verify.

3. **Updating later:** Click **`Update to vX.Y.Z`** in the Desktop App (one-click signed update & restart, including the `gary` CLI & AI skills), or run `gary update` from the terminal.

<details>
<summary>First Launch Note (Unsigned Binaries on macOS &amp; Windows)</summary>

Pre-built release binaries are currently unsigned:
- **macOS:** Right-click `gary.app` -> **Open**, or run `xattr -cr /Applications/gary.app` (and `xattr -d com.apple.quarantine ~/.local/bin/gary` if needed).
- **Windows:** Click **More info** -> **Run anyway** in Windows SmartScreen.

</details>

---

## How It Works

```text
  1. gary-brainstorm          ──▶  2. gary-mastermind            ──▶  3. gary-worker
  Shape new ideas                  Plan Waves & lock modules           Isolated coding
  (optional for existing repos)    - Reads CodeGraph / BLUEPRINT.md    - Own git worktree
  - Saves docs/BLUEPRINT.md        - Splits parallel vs serial Waves   - Respects module locks
  - Prints Mastermind prompt       - Starter Prompts or Subagents      - Submits for review
```

---

## Onboarding an Existing Project (Zero Migration Needed)

You do **not** need to restructure your repository or add config files to use G.A.R.Y. on an existing codebase:

1. **Initialize with zero repo footprint:**
   ```sh
   cd /path/to/your/existing-repo
   gary init
   gary tui   # or open the Desktop App
   ```
   `gary init` defaults to **Global mode** — it stores SQLite state, the CodeGraph index, and worker worktrees in your OS app data directory so `git status` stays **100% clean** (pass `--local` if you prefer `./.gary/` inside the repo). It automatically parses your existing code across 10 languages with offline `tree-sitter`.

2. **Jump straight to `gary-mastermind`** (skip `gary-brainstorm` for features, refactors, or bugfixes):
   ```text
   Use the gary-mastermind skill to inspect the existing codebase and plan <feature / refactor / bugfix>.
   ```
   Mastermind queries your existing CodeGraph (`query_graph`), locks shared/sensitive interfaces, splits work into parallel (`W1∥`) vs. serial (`W2→`) Waves, and asks whether you want **Individual Starter Prompts** (to run across Claude Code, Codex, OpenCode, or Antigravity) or **Direct Subagents**.

3. **Team-friendly safeguards:**
   - **Lock sensitive files upfront:** Toggle locks in `3 Files` (`l` key or Desktop toggle) — G.A.R.Y.'s pre-commit hook blocks workers from committing locked paths.
   - **Sync after teammate pulls:** Run `gary index` after pulling major upstream commits so the CodeGraph stays fresh.
   - **Reversible anytime:** All worker changes stay isolated on `gary/<task_id>` branches until you explicitly approve and merge in Review; `gary setup --remove` cleanly removes MCP entries and skills.

---

## Starting a New Project (Idea -> Blueprint -> Code)

1. Create a repo and initialize G.A.R.Y.:
   ```sh
   git init && git commit --allow-empty -m "init"
   gary init
   ```
2. Shape the idea with **`gary-brainstorm`**:
   ```text
   Use the gary-brainstorm skill to help me design: <describe your idea>.
   ```
   It asks 3–5 focused questions per round, compares 2–3 options, saves **`docs/BLUEPRINT.md`**, and prints a ready-to-paste **`gary-mastermind` Kickoff Prompt**.
3. Paste that Kickoff Prompt into **`gary-mastermind`** to create the task Waves, lock shared interfaces, and launch workers.

---

## Following the Work, Merging & Recovery

The **Desktop App** and **`gary tui`** show the same views (switch with `1`–`6`):

![The Desktop App's Home view: what needs you now, progress and connected agents](docs/images/desktop-home.png)

| View | What it is for |
| :--- | :--- |
| **1 Home** | What needs you now (reviews, stuck tasks, tasks ready to start), progress, and who is working on what |
| **2 Tasks** | Every task by what it needs next. Copy the prompt that starts a task. The Desktop App also has the plan and the dependencies here |
| **3 Files** | Your code, with locks, the tasks changing each file, and possible conflicts |
| **4 Review** | Finished work: read the changes, then merge them or send them back with notes |
| **Security** | Problems found in the code, what was checked and what was not. `5` in the Desktop App, `6` in `gary tui` |
| **Map** or **Plan** | **Map** is `6` in the Desktop App, **Plan** is `5` in `gary tui` (also `gary plan`) |

Merging runs `git merge --no-ff` into the branch the task started from, and always asks first.

**Build it safely:** Workers get security rules that fit their task, and Gary checks what they wrote. Leaked keys and serious flaws can't be submitted or merged, unless you decide to and say why. Everything runs offline. See [Security](docs/security.md).

![The Desktop App's Security view: problems to fix, and what was checked](docs/images/desktop-security.png)

**See the whole project at a glance:** `gary map`, or **Map** in the Desktop App, draws how the project is put together, what it can do and why it was built that way. It is written for people, in everyday words. See the [Grand Map guide](docs/grand-map.md).

**When an agent gets stuck or runs low on context:**
- **Reset a stalled worker:** Press `r` in `gary tui` or run `gary rethink --task T001` to save the diff/error into the forensic ledger, stash edits cleanly, and reopen the task for another model.
- **Hand off Mastermind cleanly:** Run `gary ask "takeover" --copy` (or press `T` in `1 Home`) and paste into a new session; G.A.R.Y. asks for confirmation in the dashboard so only one Mastermind stays active.

---

## Everyday Commands

| Command | What it does |
| :--- | :--- |
| `gary setup` | Register `gary mcp` and install all 3 skills across detected AI CLIs |
| `gary init` | Initialize G.A.R.Y. in the current repo (`--global` default, or `--local`) |
| `gary tui` | Open the 6-view terminal dashboard alongside your AI terminals |
| `gary index` | Refresh the offline CodeGraph index (useful after pulling upstream changes) |
| `gary map` | Open the [grand map](docs/grand-map.md): the project's blueprint, features and design as a picture in plain words |
| `gary plan` | Print roadmap progress, execution waves, and worker assignments |
| `gary security` | Check the project for leaked keys, dangerous code and risky settings, offline |
| `gary ask "<query>"` | Zero-token lookup (`"overview"`, `"impact <X>"`, `"waves"`, `"prompt T001" --copy`, `"takeover" --copy`) |
| `gary rethink --task <id>` | Freeze a stalled worker attempt and reset the task for another model |
| `gary update` | Update `gary` and AI CLI skills from GitHub Releases (`--check` to preview) |
| `gary doctor` | Verify `git`, SQLite health, provisioned AI CLI configs/skills, and clean dead sessions |

---

## Documentation & License

| Document | Contents |
| :--- | :--- |
| [**Documentation Index**](docs/README.md) | Sitemap across all guides |
| [**Getting Started**](docs/getting-started.md) | Release installation, `gary setup` config paths, `gary init`, and updates |
| [**Multi-Agent Workflows**](docs/workflows.md) | 3-stage pipeline, Waves, `gary watch`, `gary rethink`, and takeover |
| [**TUI Cockpit (`gary tui`)**](docs/tui-cockpit.md) | Guide for `Home`, `Tasks`, `Files`, `Review`, `Plan`, `Security`, and keybindings |
| [**Grand Map**](docs/grand-map.md) | A visual, plain-language map of your project, and how to get one written |
| [**Security**](docs/security.md) | What Gary checks, what stops a merge, how to decide otherwise, and optional scanners |
| [**CLI Reference**](docs/cli-reference.md) | Full subcommand flags, `gary ask` queries, exit codes, and env vars |
| [**MCP Server & Skills**](docs/mcp-and-skills.md) | All 7 `gary mcp` tools, shared-process isolation, and all 3 skill contracts |
| [**System Architecture**](docs/architecture.md) | Storage modes, SQLite WAL + FTS5 schema, CodeGraph, worktrees, and liveness |
| [**Troubleshooting**](docs/troubleshooting.md) | `gary doctor` diagnostics, lock hook rejections, orphan recovery, and logs |
| [**Changelog**](CHANGELOG.md) | Release notes (`v3.0.1`, `v3.0.0`, `v2.2.0`, `v2.1.0`, `v2.0.1`, `v2.0.0`, `v1.4.0`, `v1.3.0`, `v1.2.0`, `v1.1.0`, `v1.0.0`, `v0.1.0`) |
| [**Contributing Guide**](CONTRIBUTING.md) | Building from source, architecture notes, and PR checklist |
| [**Third-Party Notices**](THIRD_PARTY_NOTICES) | Credits and dependency notices (`gary --credits`) |

CodeGraph AST design was inspired by [`colbymchenry/codegraph`](https://github.com/colbymchenry/codegraph), [`sdsrss/code-graph-mcp`](https://github.com/sdsrss/code-graph-mcp), and [`websines/codegraph-mcp`](https://github.com/websines/codegraph-mcp). Licensed under the [MIT License](LICENSE).
