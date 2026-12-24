# G.A.R.Y. TUI Cockpit (`gary tui`)

`gary tui` is a passive, read-mostly terminal cockpit built with `ratatui` and `crossterm`. It sits in a side pane next to your AI coding CLIs so you can watch agent topology, waves, file collisions, and diffs without wrapping or hijacking any agent terminal.

```sh
gary tui
gary tui --ascii --reduced-motion --no-color
```

---

## Passive Side-Pane Philosophy

- **Never wraps your AI sessions:** Run Claude Code, Google Antigravity, OpenCode, or Codex CLI in their own panes or IDE tabs. `gary tui` reads shared SQLite WAL state (`state.db`) on a secondary connection and inspects linked git worktrees out-of-band.
- **Mouse capture is OFF by default:** `gary tui` intentionally leaves terminal mouse capture disabled at startup so native drag-to-select and copy (`Cmd+C` / middle-click / terminal selection) work normally. Press `m` (or toggle it from the Command Palette) if you ever want to enable/disable mouse capture.
- **`Esc` never quits at root:** Pressing `Esc` steps back cleanly—closing modals, exiting filter input, unfocusing the Inspector drawer, clearing an active filter, or dismissing a sticky warning/error notice. Quit explicitly with `q` or `Ctrl+C`.

---

## Launching & CLI Flags

Global flag `--repo <PATH>` (default `.`) resolves from any repository subdirectory or linked worktree. `gary tui` accepts:

| Flag | Environment Variable | Effect |
| :--- | :--- | :--- |
| `--ascii` | `GARY_ASCII=1` | Use plain ASCII borders (`+`, `-`, `|`) and glyphs (`>`, `OK`, `ERR`, `||`, `->`, `#`) instead of Unicode box drawing |
| `--reduced-motion` | `GARY_REDUCED_MOTION=1` | Freeze idle animations, snail wandering, heartbeat waveform, and spinners (`tick = 0`) |
| `--no-color` | `NO_COLOR=1` / `GARY_NO_COLOR=1` | Force `Mono` color mode (rely on bold, dim, reverse video, and border weights) |

---

## The 5 Views (Tabs)

Switch tabs with `1`–`5`, `Tab` / `Shift+Tab`, `Left` / `Right`, or the Command Palette (`Ctrl+P` / `:`).

### `[1] Pulse` — Air-Traffic Control & Gary's Terrarium

`[1] Pulse` shows real-time orchestration health, agent sessions, and Gary the Snail:

- **ATC Topology (`TOWER ──▶ WORKERS ──▶ GATE`):** Box-drawn airspace cards (no blurry Braille circles).
  - **TOWER:** Active Mastermind client name and state (`LIVE`, `OFFLINE`, or `STANDBY`).
  - **WORKERS:** Active and docked workers with per-session spinners (`coding`, `testing`, `idle`/`connected`, `disconnected`), current `@task_id`, model name, and collision indicator (`!`).
  - **GATE:** Counts of tasks currently in `review` and `done`.
  - On narrow/short topology areas (`< 58` columns or `< 6` rows inside the block), ATC Topology automatically collapses into a compact multi-line summary.
- **Live Sessions Roster:** Lists all recorded sessions with role badge (`TOWER` for `mastermind`, `WORKER`, `WAIT` for `unassigned`), status spinner, `client · model`, status pill, and `@task_id`. When no sessions are connected yet, displays a 4-line animated ASCII snail prompt.
- **Session Inspector:** Displays project workflow configuration (`review_mode`, `max_parallel_workers`, `merge_policy`, `preferred_llms`), the selected session's `session_id`, `client_name` / `client_version`, `PID / PPID`, active task, any `orphaned` task alerts, and the **Mastermind Continuity** summary (`rev #N`, last updating model, `current_phase`, `next_steps`, and latest `mastermind_log` handoff/takeover events). Press **`T`** anytime to copy a complete Mastermind Takeover Prompt via OSC 52.
- **Gary the Snail Pet Terrarium:** An interactive miniature terrarium persisted in SQLite (`meta` key `gary_pet_state`):
  - **XP & Leveling:** Every newly completed (`done`) task awards `+25 XP` and `+10%` happiness, triggering a 5-second `party!` celebration mood. Each level requires `level * 50` XP (`[▏▎▍▌▋▊▉█]` sub-cell progress bar, or `#` in `--ascii` mode).
  - **Interactions:**
    - `f` — Feed Gary (`+25%` fullness, `+10%` happiness, `+5 XP`).
    - `P` — Pat Gary's shell (`+15%` happiness, `+5 XP`).
    - `H` — Cycle Gary's unlocked hats.
  - **Hats:** `none`, `leaf` (`🌿`, unlocked at Lv.1 by default), `cap` (`🧢`, Lv.2), `goggles` (`🥽`, Lv.3), `wizard` (`🧙`, Lv.4), `crown` (`👑`, Lv.5+). Each level unlocks one additional hat (`(level + 1).clamp(2, 6)`). In `--ascii` mode, hat names are rendered as text instead of emoji.
  - **Moods:** Derived dynamically from active workers, review queue, hunger, happiness, and celebration timer:
    - `party!` (`Celebrating`) — within 5s of a task completion or 4s of a feed/pat level-up.
    - `hungry` (`Hungry`) — `hunger < 30%`.
    - `hyped!` (`Hyped`) — `2+` workers actively `coding` or `testing`.
    - `cheerful` (`Cheerful`) — `1` active worker or at least `1` task in `review`.
    - `chill` (`Chill`) — `happiness >= 75%`.
    - `sleepy` (`Sleepy`) — otherwise.
  - On narrow terminals (`< 80` columns), the main Pulse view shows a compact 1-line Gary strip at the top (plus the ATC Topology if height `>= 24`), and drilling in with `Enter` opens the full Terrarium + Session Inspector.

### `[2] Board` — Waves, Tasks & Starter Prompts

`[2] Board` organizes the task DAG for human supervision and worker dispatch:

- **Section Ordering & Priority:** Tasks are sorted by status section (`READY`, `ACTIVE` for `in_progress`, `BLOCKED`, `ORPHAN` for `orphaned`, `REVIEW`, `DONE`), then descending priority, then creation time.
- **Wave & Parallelism Badges:** Each row shows its topological execution wave and mode:
  - `W<n>∥` (mint, ASCII `W<n>||`) — `parallel` wave.
  - `W<n>→` (amber, ASCII `W<n>->`) — `serial` wave.
- **Task Inspector:** Shows task status, wave & mode, priority, owner session ID, dependencies (`depends_on`), target modules, **Starter Prompt** preview (first 6 lines + `READY TO LAUNCH` or `waiting on deps`), full **Spec**, **Acceptance Criteria**, and forensic **Attempts & Rejected Approaches / Error Logs**.
- **Quick Dispatch & Handoff:**
  - `s` — Copy the ready-to-paste Worker **Starter Prompt** for the selected task (uses OSC 52 + OS clipboard).
  - `y` — Copy a compact Markdown **Handoff Brief**.
  - `r` — Rethink the selected task (`ConfirmRethink` modal; captures diff/error into `attempts`, stashes dirty worktree edits, and resets to `ready`).

### `[3] Radar` — Code Tree & Dependency Flow

`[3] Radar` pairs your `tree-sitter` CodeGraph with live worktree diffs and module locks:

- **Collapsible Code Tree:** Hierarchical folder/file tree with tree guides (`├─`, `└─`, `│`; ASCII `|-`, `` `- ``, `|`).
  - `Space` or `Enter` (on a directory) expands/collapses the folder.
  - `h` collapses an expanded folder, or jumps selection up to its enclosing parent directory.
  - Typing `/` to filter temporarily auto-expands matching branches so matches are immediately visible.
  - **Badges & Rollups:** Folders roll up descendant states so collapsed trees still surface risks:
    - `(<count>)` on directories = total indexed files underneath; `<fan_in>/<fan_out>` on files = CodeGraph coupling counts.
    - `L` — file is locked (or folder contains at least one locked descendant).
    - `!!` (Red) — direct file overlap or 1-hop dependency collision between two `in_progress` tasks.
    - `!` (Amber) — 2-hop dependency collision between two `in_progress` tasks.
    - `@T001,...` — `in_progress` task(s) currently touching that file or folder.
- **Box-Drawn Dependency Flow (Inspector):**
  - For a selected **file**, renders `CALLERS / IMPORTED BY` → a bordered Hero Box (`┏━━━┓` / `+===+`) with `[LOCKED]`, `[COLLISION!!]`, `[HOP WARN!]`, `@task` badges, and `in`/`out` coupling → `CALLEES / IMPORTS` (with symbol names and collision/lock markers), plus an `ACTIVE COLLISIONS` summary if any exist.
  - For a selected **directory**, renders a folder Hero Box (`[CONTAINS LOCK]`, indexed file count, active workers) and lists the first 20 files inside it with coupling counts and lock flags.
- **Locking & Re-indexing:**
  - `l` — Toggle a `human` lock on the selected file or directory prefix (enforced by the git pre-commit hook).
  - `R` — Trigger an incremental CodeGraph re-index and recompute collisions.

### `[4] Gate` — Syntax-Highlighted Diffs & Safe Merge/Reject

`[4] Gate` is the human approval queue for tasks in `review` status:

- **Gate Review Queue:** Lists tasks awaiting review alongside their branch (`gary/<task_id>`).
- **Diff & Approval Gate (Inspector):** Renders the unified diff between the branch and its `merge-base` with `HEAD`, syntax-highlighted with `syntect` (`base16-ocean.dark` theme, truecolor RGB spans) and cached by branch commit SHA. Displays any `review_note:<task_id>` if present.
- **Hunk Navigation:** Press `[` or `]` to jump to the previous or next `@@` diff hunk (wraps around; works both from the queue and while the Inspector is focused).
- **Safe `[y/N]` Merge (`M`):** Opens the **Gate Merge** modal (`Merge <task_id> (<branch>) into <target>? [y/N]`). `<target>` is the branch the task started from, or the branch checked out in the main repo if none was recorded. Only `y` or `Y` executes `git merge --no-ff` in the main repo and marks the task `done`; if the main repo is not on the recorded branch, the merge is refused and nothing changes. `Enter`, `n`, `N`, and `Esc` all cancel safely.
- **Reject with Guidance (`X`):** Opens the **Gate Reject** modal with a text prompt for guidance notes. Press `Enter` to reject (returns the task to `ready` with notes recorded, or automatically marks it `blocked` on the 3rd rejection), or `Esc` to cancel.

### `[5] Plan` — Development Roadmap, Progress & Worker Attribution

`[5] Plan` gives a milestone-first overview of what is being built, how far along it is, and who is doing each task:

- **Overall Build Progress Banner:** Shows a visual progress bar (`[########..........] done/total (X%)`), active/review/ready/blocked counts, busy worker count, and `mastermind_doc.project_goal`.
- **Wave Roadmap List:** Tasks sorted by Wave (`W1`, `W2`, ...), status pill, priority, and live **worker attribution** (spinner + assigned model when active, `by:<last_model>` when completed/reviewed, or `unassigned`).
- **Plan Item & Worker Inspector:** Displays assigned/last worker details (`client · model · status`), branch, dependencies, target modules, full spec & acceptance criteria, plus `mastermind_doc` architecture overview and next steps.

---

## Responsive Breakpoints

`gary tui` adapts cleanly from narrow IDE side panes to full-width terminals:

| Terminal Size | Behavior |
| :--- | :--- |
| `< 46x14` | Below `MIN_WIDTH = 46` or `MIN_HEIGHT = 14`: displays a centered `"Terminal too small (WxH): need 46x14"` notice (`q` still quits). |
| `< 64` columns | Header collapses the 4-tab bar into a compact pill: `‹ 1 Pulse › (1/4)  Tab:next`. |
| `< 76` columns | Header omits the heartbeat waveform and `WATCH` / `HIL` workflow mode badge. |
| `< 80` columns | **Single-pane drill-down:** Shows only the primary list (`Pulse` shows a 1-line Gary strip + optional ATC Topology if `height >= 24`). Press `Enter` to drill into the full-area Inspector; press `Esc` to return to the list. |
| `>= 80` columns | **Split layout:** Side-by-side list and Inspector (`58/42` on `Pulse` with Terrarium stacked above Session Inspector; `60/40` via `split_main_layout` on `Board`, `Radar`, and `Gate`). Toggle Inspector visibility anytime with `i`. |
| `>= 96` columns | Header also displays `Gary Lv.<level>`. |

Note: The helper `split_main_layout` splits horizontally `60/40` at `width >= 80` and vertically `55/45` below `80` when invoked directly, while the tab renderers switch `< 80` terminals into single-pane drill-down mode so side panes remain uncluttered.

---

## Accessibility & Color Tiers

`gary tui` is designed to stay readable over SSH, `tmux`, monochrome terminals, and screen-friendly setups:

- **Color Tier Detection (`ColorMode`):**
  1. If `--no-color`, `NO_COLOR` (non-empty), `GARY_NO_COLOR` (non-empty), or `TERM=dumb` is set → **`Mono`**.
  2. Else if `COLORTERM` contains `truecolor` or `24bit` → **`TrueColor`**.
  3. Otherwise → **`Ansi16`**.
- **Runtime Cycling:** Open the Command Palette (`Ctrl+P` or `:`) and run:
  - `Cycle color tier (truecolor/ansi16/mono)` — cycles `TrueColor` → `Ansi16` → `Mono`.
  - `Toggle ASCII borders & glyphs` — switches between Unicode (`╭─╮`, `▸`, `✓`, `✗`, `∥`, `→`) and plain ASCII (`+-+`, `>`, `OK`, `ERR`, `||`, `->`).
  - `Toggle reduced motion (static mode)` — disables tick-driven motion.
- **Locale Auto-Fallback:** If `LC_ALL`, `LC_CTYPE`, or `LANG` is set to a non-UTF-8 locale, `--ascii` mode is automatically enabled.
- **Non-Color Visual Affordances:** Focused panes always use a `Thick` border (vs `Rounded`) plus a `▸ ` (`> ` in ASCII) title prefix, and selected items use `REVERSED | BOLD` styling so focus and selection remain unmistakable even in `Mono` mode.

---

## Live-Data Stability & Polling

- **Background Cadence (`on_tick`, 100ms tick):**
  - Every **1s**: Reloads `TuiSnapshot` from SQLite, syncs Gary's celebrated `done` task count, and updates Gate diff / Radar graph caches if needed.
  - Every **2s**: Runs `liveness::sweep` (marks dead PIDs `disconnected`, orphans their `in_progress` tasks) and `liveness::infer_status` (`testing` vs `coding` vs `idle`).
  - Every **5s**: Recomputes dirty worktree files and 1-hop / 2-hop file collisions (`recompute_collisions`).
  - Every **60s**: Checks CodeGraph freshness (`graph::ensure_fresh`).
- **Stable ID Selection Tracking:** Selections are tracked by stable identity (`session_id` in Pulse, `task_id` in Board and Gate, tree key in Radar) via `reconcile_selection`. If a background refresh inserts, removes, or reorders rows, your highlight follows the item you were inspecting instead of jumping to another row.
- **Freeze Mode (`z`):** Press `z` to pause all background polling and snapshot refreshes while inspecting a list or reviewing a long diff. The header displays `PAUSED(+N)` counting skipped 1-second update cycles. Press `z` again to resume and immediately recompute collisions and reload the snapshot.

---

## Sticky Error Notices & Session Message Log (`L`)

- **Auto-expiring vs. Sticky Footer Notices:**
  - `Info` and `Success` notices appear in the 1-line footer for **4 seconds**, then return to context-sensitive key hints.
  - `Warning` and `Error` notices are **sticky**—they stay pinned in the footer with `[Esc dismiss]` until you dismiss them with `Esc` (at root) or a newer notice replaces them.
- **Adaptive Footer Hints:** When no notice is active, the footer fits tab-specific key hints to the terminal width, dropping lower-priority middle hints from the right while always preserving `q quit` on the left and `? help` on the right.
- **Session Message Log (`L`):** Every notice emitted during the TUI session is stored in an in-memory 200-entry log with UTC timestamps (`HH:MM:SSZ`), newest first. Press `L` (or select `Open session message log` in the Command Palette) to inspect full untruncated error/status history; scroll with `j`/`k`/`Up`/`Down`/`PgUp`/`PgDn` and close with `Esc`, `L`, or `q`.

---

## Complete Keybinding Reference

### Global & Navigation

| Key | Action |
| :--- | :--- |
| `1`, `2`, `3`, `4`, `5` | Jump directly to `Pulse`, `Board`, `Radar`, `Gate`, or `Plan` |
| `Tab` / `Right` | Next tab |
| `Shift+Tab` / `Left` | Previous tab |
| `j` / `Down` | Move selection down (or scroll focused Inspector down) |
| `k` / `Up` | Move selection up (or scroll focused Inspector up) |
| `g` / `Home` | Jump to top of list (or top of focused Inspector) |
| `G` / `End` | Jump to bottom of list (or scroll focused Inspector down) |
| `Ctrl+U` / `Ctrl+D` | Scroll half-page (8 items/lines) up or down |
| `PageUp` / `PageDown` | Scroll Inspector 10 lines up or down |
| `Enter` | Toggle Inspector focus (in `Radar`, toggles directory collapse first if a directory is selected) |
| `i` | Show / hide the Inspector drawer |
| `Esc` | Step back: close modal → cancel/clear filter → unfocus Inspector → dismiss sticky notice |
| `/` | Enter list filter mode (`Enter` keeps filter, `Esc` clears) |
| `Ctrl+P` or `:` | Open fuzzy Command Palette |
| `z` | Freeze / resume live background polling (`PAUSED(+N)`) |
| `L` | Open Session Message Log modal |
| `p` | Open Project Switcher across registered repositories |
| `m` | Toggle mouse capture (OFF by default for native text selection) |
| `?` | Open Keyboard Shortcuts help modal |
| `q` / `Ctrl+C` | Quit `gary tui` |

### Orchestration, Radar, Gate & Pet Actions

| Key | Scope | Action |
| :--- | :--- | :--- |
| `s` | Any task context (`Pulse`/`Board`/`Radar`/`Gate`) | Copy Worker **Starter Prompt** for selected task (OSC 52 + OS clipboard) |
| `T` | Global | Copy **Mastermind Takeover Prompt** (OSC 52 + OS clipboard) for seamless Mastermind handoff |
| `O` | Global | Open / review pending **Mastermind Overtake Request** (`y` approve / `n` deny / `Esc` defer) |
| `y` | Any task context | Copy Markdown **Handoff Brief** for selected task |
| `r` | Any task context | Open `ConfirmRethink` modal (`y`/`Y` confirms; `Enter`/`n`/`N`/`Esc` cancels) |
| `Space` | `[3] Radar` (list) | Expand / collapse selected directory |
| `h` | `[3] Radar` (list) | Collapse expanded directory, or jump to parent directory |
| `l` | `[3] Radar` | Toggle `human` lock on selected file or folder prefix |
| `R` | Global | Refresh & incrementally re-index CodeGraph |
| `[` / `]` | `[4] Gate` | Jump to previous / next `@@` diff hunk |
| `M` | `[4] Gate` | Open **Gate Merge** modal (`y`/`Y` runs `git merge --no-ff`; `Enter`/`n`/`N`/`Esc` cancels) |
| `X` | `[4] Gate` | Open **Gate Reject** modal (type guidance notes, `Enter` rejects, `Esc` cancels) |
| `f` | Global | Feed Gary the Snail (`+25%` fullness, `+10%` happiness, `+5 XP`) |
| `P` | Global | Pat Gary the Snail (`+15%` happiness, `+5 XP`) |
| `H` | Global | Cycle Gary's unlocked hats |

### Command Palette Actions (`Ctrl+P` or `:`)

Type any subsequence (fuzzy-scored) to filter actions, navigate with `Up`/`Down` or `Ctrl+K`/`Ctrl+J`, and press `Enter` to run. Includes all view switches, Inspector/pause/mouse toggles, Starter Prompt/Brief copy, Rethink, Radar lock/re-index, Gate merge/reject, Gary pet actions, `L` Message Log, and runtime accessibility toggles (`Toggle reduced motion`, `Toggle ASCII borders & glyphs`, `Cycle color tier`).
