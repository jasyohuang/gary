# G.A.R.Y. TUI Cockpit (`gary tui`)

`gary tui` is a passive, read-mostly terminal cockpit built with `ratatui` and `crossterm`. It sits in a side pane next to your AI coding CLIs so you can see what needs you, who is working on what, possible conflicts, and finished changes without wrapping or hijacking any agent terminal.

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
| `--reduced-motion` | `GARY_REDUCED_MOTION=1` | Freeze idle animations, heartbeat waveform, and spinners (`tick = 0`) |
| `--no-color` | `NO_COLOR=1` / `GARY_NO_COLOR=1` | Force `Mono` color mode (rely on bold, dim, reverse video, and border weights) |

---

## The 6 Views (Tabs)

Switch tabs with `1`–`6`, `Tab` / `Shift+Tab`, `Left` / `Right`, or the Command Palette (`Ctrl+P` / `:`).

The first four views have the same names and keys in the Desktop App.

### `1 Home`

- **What needs you:** The tasks waiting for a review, the ones that are stuck, and the ones ready to start, with the key to press for each. Below it: workflow settings, the selected agent, takeover requests, and the mastermind's notes (current phase, next step, recent events).
- **Watchtower:** The mastermind, the workers and the review queue as a small diagram. It becomes a short summary on small terminals.
- **Agents:** Every connected session with its role (`MASTER` for the mastermind, `WORKER`, or `WAIT` before it registers), model, status and task. A worker that handed in its task shows `SUBMITTED` until the task is merged, then `DONE`.

### `2 Tasks`

Tasks are listed by what they need next:

| Label | Meaning |
| :--- | :--- |
| `REVIEW` | Finished. Check it in `4 Review` |
| `STUCK` | Its agent disconnected, or it was sent back three times |
| `WORKING` | An agent is on it |
| `READY` | Can start now |
| `WAITING` | Waits for another task to merge, or changes the same files as a running one |
| `DONE` | Merged |

- The badge in front is the step it belongs to: `W1∥` can run side by side with others in that step, `W2→` runs one at a time (`||` and `->` with `--ascii`).
- The details panel says why a task is waiting or stuck, and shows its files, starter prompt, what to build, when it counts as done, and earlier attempts.
- `s` copies the starter prompt, `y` copies a short summary, and `r` starts the task over. Starting over saves the current diff to the task's history, stashes unfinished edits, and asks first.

### `3 Files`

- The code as a folder tree. `Space` or `Enter` opens and closes a folder, and `h` goes to its parent. Closed folders still show the marks of what is inside.
- `(12)` after a folder is its number of files. `3/5` after a file means 3 files use it and it uses 5.
- `L` is a lock, `@T001` a task changing the file, `!!` a likely conflict between two tasks (same file, or files that use each other directly), and `!` a weaker one (two steps apart).
- The details panel draws what uses the selected file and what it uses.
- `l` locks or unlocks the selected file or folder for everyone (enforced by the git pre-commit hook). Unlocking something the Mastermind locked, or that is locked through its folder, first shows those locks and asks. `R` re-indexes the code.

### `4 Review`

- Lists finished tasks. The details panel shows when the task counts as done, the agent's notes, and the changes with syntax highlighting. `[` and `]` jump between changes.
- `M` merges with `git merge --no-ff` into the branch the task started from, or into the checked-out branch if none was recorded. Only `y` confirms. If another branch is checked out, the merge is refused and nothing changes.
- Security problems of the task are listed in the details panel. If a serious one is open, `M` asks for a reason instead of `y`.
- `X` sends the task back with your notes. After the third time it becomes `STUCK`.

### `5 Plan`

- Progress of the whole plan, its goal, and every task in the order of work with the agent and model on it.
- `[` and `]` switch between plans when there is more than one.

### `6 Security`

- Lists the security problems in the project and in tasks that are not merged yet, the serious ones first. The details panel shows the line of code, why it matters and how to fix it, then what was checked and what was not. See [Security](security.md).
- `c` checks the whole project now. `e` ignores the selected problem and asks for a reason, or stops ignoring it.

---

## Responsive Breakpoints

`gary tui` adapts cleanly from narrow IDE side panes to full-width terminals:

| Terminal Size | Behavior |
| :--- | :--- |
| `< 46x14` | Below `MIN_WIDTH = 46` or `MIN_HEIGHT = 14`: displays a centered `"Terminal too small (WxH): need 46x14"` notice (`q` still quits). |
| `< 64` columns | The header shows only the current view: `1 Home  (1/6)  Tab:next`. |
| `< 76` columns | Header omits the activity line and the `auto-watch` / `manual` label. |
| `< 80` columns | **Single-pane drill-down:** Shows only the primary list (`Home` also shows the Watchtower from 18 rows). Press `Enter` to drill into the full-area Inspector; press `Esc` to return to the list. |
| `>= 80` columns | **Split layout:** Side-by-side list and Inspector (`58/42` on `Home`, `60/40` elsewhere). Toggle Inspector visibility anytime with `i`. |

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
  - Every **1s**: Reloads `TuiSnapshot` from SQLite, and updates the diff and file graph caches if needed.
  - Every **2s**: Runs `liveness::sweep` (marks dead PIDs `disconnected`, orphans their `in_progress` tasks) and `liveness::infer_status` (`testing` vs `coding` vs `idle`).
  - Every **5s**: Recomputes dirty worktree files and 1-hop / 2-hop file collisions (`recompute_collisions`).
  - Every **60s**: Checks CodeGraph freshness (`graph::ensure_fresh`).
- **Stable ID Selection Tracking:** Selections are tracked by stable identity (`session_id` in Home, `task_id` in Tasks, Review and Plan, tree key in Files) via `reconcile_selection`. If a background refresh inserts, removes, or reorders rows, your highlight follows the item you were inspecting instead of jumping to another row.
- **Freeze Mode (`z`):** Press `z` to pause all background polling and snapshot refreshes while inspecting a list or reviewing a long diff. The header displays `PAUSED(+N)` counting skipped 1-second update cycles. Press `z` again to resume and immediately recompute collisions and reload the snapshot.

---

## Sticky Error Notices & Session Message Log (`L`)

- **Auto-expiring vs. Sticky Footer Notices:**
  - `Info` and `Success` notices appear in the 1-line footer for **4 seconds**, then return to context-sensitive key hints.
  - `Warning` and `Error` notices are **sticky**—they stay pinned in the footer with `[Esc dismiss]` until you dismiss them with `Esc` (at root) or a newer notice replaces them.
- **Adaptive Footer Hints:** When no notice is active, the footer fits tab-specific key hints to the terminal width, dropping lower-priority hints first and always keeping `? help`.
- **Session Message Log (`L`):** Every notice emitted during the TUI session is stored in an in-memory 200-entry log with UTC timestamps (`HH:MM:SSZ`), newest first. Press `L` (or select `Open session message log` in the Command Palette) to inspect full untruncated error/status history; scroll with `j`/`k`/`Up`/`Down`/`PgUp`/`PgDn` and close with `Esc`, `L`, or `q`.

---

## Complete Keybinding Reference

### Global & Navigation

| Key | Action |
| :--- | :--- |
| `1` to `6` | Go to `Home`, `Tasks`, `Files`, `Review`, `Plan`, or `Security` |
| `Tab` / `Right` | Next tab |
| `Shift+Tab` / `Left` | Previous tab |
| `j` / `Down` | Move selection down (or scroll focused Inspector down) |
| `k` / `Up` | Move selection up (or scroll focused Inspector up) |
| `g` / `Home` | Jump to top of list (or top of focused Inspector) |
| `G` / `End` | Jump to bottom of list (or scroll focused Inspector down) |
| `Ctrl+U` / `Ctrl+D` | Scroll half-page (8 items/lines) up or down |
| `PageUp` / `PageDown` | Scroll Inspector 10 lines up or down |
| `Enter` | Toggle Inspector focus (in `3 Files`, toggles directory collapse first if a directory is selected) |
| `i` | Show / hide the Inspector drawer |
| `Esc` | Step back: close modal → cancel/clear filter → unfocus Inspector → dismiss sticky notice |
| `/` | Enter list filter mode (`Enter` keeps filter, `Esc` clears) |
| `Ctrl+P` or `:` | Open fuzzy Command Palette |
| `z` | Freeze / resume live background polling (`PAUSED(+N)`) |
| `L` | Open Session Message Log modal |
| `p` | Open Project Switcher across registered repositories |
| `m` | Toggle mouse capture (OFF by default for native text selection) |
| `?` | Show the keyboard shortcuts (scroll with `j`/`k` or the arrow keys) |
| `q` / `Ctrl+C` | Quit `gary tui` |

### Tasks, Files & Review

| Key | Scope | Action |
| :--- | :--- | :--- |
| `s` | Any task context (any view) | Copy Worker **Starter Prompt** for selected task (OSC 52 + OS clipboard) |
| `T` | Global | Copy **Mastermind Takeover Prompt** (OSC 52 + OS clipboard) for seamless Mastermind handoff |
| `O` | Global | Open / review pending **Mastermind Overtake Request** (`y` approve / `n` deny / `Esc` defer) |
| `y` | Any task context | Copy Markdown **Handoff Brief** for selected task |
| `r` | Any task context | Open `ConfirmRethink` modal (`y`/`Y` confirms; `Enter`/`n`/`N`/`Esc` cancels) |
| `Space` | `3 Files` (list) | Expand / collapse selected directory |
| `h` | `3 Files` (list) | Collapse expanded directory, or jump to parent directory |
| `l` | `3 Files` | Toggle `human` lock on selected file or folder prefix |
| `R` | Global | Refresh & incrementally re-index CodeGraph |
| `[` / `]` | `4 Review` | Jump to previous / next `@@` diff hunk |
| `M` | `4 Review` | Open merge question (`y`/`Y` runs `git merge --no-ff`; `Enter`/`n`/`N`/`Esc` cancels) |
| `X` | `4 Review` | Open notes field (type guidance notes, `Enter` sends it back, `Esc` cancels) |
| `c` | `6 Security` | Check the whole project now |
| `e` | `6 Security` | Ignore the selected problem (type a reason, `Enter` saves), or stop ignoring it |

### Command Palette Actions (`Ctrl+P` or `:`)

Type any subsequence (fuzzy-scored) to filter actions, navigate with `Up`/`Down` or `Ctrl+K`/`Ctrl+J`, and press `Enter` to run. Includes all view switches, Inspector/pause/mouse toggles, Starter Prompt/Brief copy, starting a task over, file lock/re-index, merge/send back, `L` Message Log, and runtime accessibility toggles (`Toggle reduced motion`, `Toggle ASCII borders & glyphs`, `Cycle color tier`).
