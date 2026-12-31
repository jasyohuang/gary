# Multi-Agent Workflows Guide

G.A.R.Y. coordinates multiple AI coding sessions without taking over your terminal or locking you into a single vendor. This guide covers the 3-stage pipeline, coordination patterns, handoff mechanics, and recovery tools built into `gary`.

---

## 0. The 3-Stage Idea-to-Code Pipeline

```text
1. gary-brainstorm  ──▶  2. gary-mastermind          ──▶  3. gary-worker
   (Idea -> Spec)           (Spec -> Waves & Locks)          (Task -> Branch)
```

1. **`gary-brainstorm` (Product & Idea Shaping):** Use at the start of a new project or major feature when requirements are still open. Runs 3–5 focused discovery questions per round, compares 2–3 product/architecture approaches with tradeoffs, writes an approved **`docs/BLUEPRINT.md`**, and outputs a copy-paste **`gary-mastermind` Kickoff Prompt**. Never edits app code or calls mutating MCP tools.
2. **`gary-mastermind` (Technical Architect & Gatekeeper):** Reads `docs/BLUEPRINT.md` (if present, inheriting settled decisions into `mastermind_doc`), maps the CodeGraph (`query_graph`), freezes shared interfaces via module locks (`plan_tasks`), asks for **Starter Prompts** vs. **Direct Sub-threads**, groups tasks into Execution Waves, and validates submitted branches.
3. **`gary-worker` (Isolated Implementer):** Claims one task into an isolated git worktree (`gary/<task_id>`), checks prior `attempts` (`rejected_approach`/`error_log`) and active locks before editing, runs tests, and submits to `4 Review`.

---

## 1. Topological Execution Waves (`parallel` vs. `serial`)

When the Mastermind calls `plan_tasks`, G.A.R.Y. builds a validated acyclic dependency graph (`depends_on`) and groups every task into a 1-based **Execution Wave**:

- **Wave 1:** Tasks with no dependencies (`depends_on: []`).
- **Wave $N$:** Tasks whose deepest upstream dependency lives in Wave $N-1$.
- **Within a wave:** Tasks are ordered by `priority` (descending), then `created_at` (ascending), then `task_id` (ascending).

Whether a wave is marked `parallel` or `serial` depends on both the DAG and your `max_parallel_workers` setting (`gary config --max-workers <N>`):

- **`parallel`:** Wave has more than one non-`done` task, at least two of them change different files, **and** `max_parallel_workers > 1`. Safe to run concurrently in separate panes or subagents because Mastermind partitioned them along low-coupling boundaries (`query_graph(..., depth=2)`).
- **`serial`:** Wave has only one active task, all its tasks change the same files, depends on upstream merges from earlier waves, or `max_parallel_workers` is set to `1`.

Inspect waves anytime with zero LLM tokens:

```sh
gary ask "waves"
gary ask "waves" --json
```

### Tasks that change the same files

Two tasks in one wave can still list the same file, or a folder and a file inside it, in `modules`. Running them side by side ends in a merge conflict, so G.A.R.Y. keeps them apart:

- `gary ask "waves"`, starter prompts and both dashboards name the tasks that share files.
- `claim_task()` without a `task_id` skips a task while one that shares its files is in progress or in review. If only such tasks are left, it says so.
- `claim_task(task_id=...)` still works, and returns an `overlap_warning`.

Waves show the order, but nothing waits for a whole wave: a task can be claimed as soon as the tasks in its own `depends_on` are merged.

### Bringing work back together

- Before submitting, a worker merges the branch its task started from (`base_branch` in the `claim_task` response) into its task branch, resolves conflicts there and reruns the tests.
- The pre-commit hook lets that merge carry approved changes to locked files, as long as the worker takes them unchanged. Changing or undoing them is still blocked, and so is merging any other branch that touches locked files with conflicts to resolve.
- After a merge, the Mastermind runs the test command on the combined result before handing out more work.

In `gary tui` `2 Tasks`, tasks display wave and parallelism badges directly: `W1∥` for parallel tasks and `W2→` for serial dependencies. Downstream tasks cannot be claimed (`claim_task` rejects with `"blocked by unfinished dependency"`) until all upstream `depends_on` tasks are merged and marked `done`.

---

## 2. Mastermind Dispatch Choice: Starter Prompts vs. Direct Subagents

The `gary-mastermind` skill enforces a strict rule before any worker runs: **always ask the user how they want to dispatch workers** (unless already specified in the prompt). Choose between two modes per run—or even switch between waves:

### Option A: Individual Starter Prompts (Mixed LLM CLIs)

Use **Individual Starter Prompts** when you want to run separate interactive terminal sessions across different models or tools (for example: Claude Opus as Mastermind, Codex CLI on backend Wave 1, OpenCode on tests, and Google Antigravity on docs).

Each generated Starter Prompt includes everything a cold worker session needs:
1. Exact `register_session(role="worker", model=..., repo_path=...)` and `claim_task(task_id=...)` calls.
2. Wave schedule (`Wave 1 (PARALLEL — safe to run concurrently alongside ...)` or `Wave 2 (SERIAL — depends on ...)`).
3. Target modules, full `spec`, and `acceptance_criteria`.
4. Project `test_command` and `project_notes` from `gary config`.
5. Active `Locked Modules (DO NOT MODIFY)` belonging to humans or other tasks.
6. Any `Prior Dead Ends / Errors (DO NOT REPEAT)` from earlier failed/abandoned attempts.
7. Exact `submit_or_review(action="submit")` completion instruction.

Grab Starter Prompts from Mastermind's output, press **`s`** in `gary tui` `2 Tasks`, or run:

```sh
gary ask "prompts"             # Print all open task Starter Prompts by wave
gary ask "prompt T001" --copy  # Copy T001 Starter Prompt to clipboard
```

### Option B: Direct Sub-Threads / Subagents

Use **direct sub-threads / subagents** when your primary AI client supports spawning isolated worker subagents itself (such as Antigravity or Claude Code subagents) and you prefer a single-window flow.

- Mastermind spawns up to `max_parallel_workers` worker subagents for the active wave, passing each its exact Starter Prompt.
- Because concurrent conversations inside one IDE/CLI share one `gary mcp` process, **every** subagent must call `register_session(role="worker", ...)` to obtain its own unique `session_id` and pass that `session_id` on every `claim_task`, `query_graph`, `log_checkpoint`, and `submit_or_review` call.
- Each subagent still edits **only** inside its own `worktree_path` (`<state_dir>/worktrees/<task_id>`).

---

## 3. Validation Cadence & Merge Policy

Two workflow settings (`gary config`) control how finished work is reviewed and merged:

| Setting | Default | Alternative |
| :--- | :--- | :--- |
| `review_mode` | `human_triggered` | `auto_watch` |
| `merge_policy` | `tui_gate` | `mastermind_approve` |

### Default: Human-in-the-Loop (`human_triggered` + `tui_gate`)

- After outputting Starter Prompts for a wave, the Mastermind **stops and waits**—it never polls `sync_state()` in a loop, so zero tokens are wasted waiting for workers.
- When workers submit (`status = 'review'`), you inspect their diffs in `gary tui` `4 Review`:
  - Press **`[`** / **`]`** to jump between diff hunks.
  - Press **`M`** (then `y` to confirm) to run `git merge --no-ff` into the branch the task started from, remove the worktree, release task-owned locks, and mark the task `done`.
  - Press **`X`** to reject with feedback notes, returning the task to `ready` (preserving the worktree).
- If you also want Mastermind to audit acceptance criteria before you press `M`, tell Mastermind to check—it calls `sync_state()`, reads `git diff <base_branch>...gary/<task_id>`, and summarizes findings for you.

### Security in Review

A task with a serious security problem can't be submitted, and can't be merged by the mastermind. You can send it back, ignore a false alarm, or merge anyway with a reason. See [Security](security.md).

### Optional: Zero-Token Background Listener (`auto_watch`)

If you want Mastermind to wake automatically when workers submit, fail, or disconnect—without burning LLM tokens polling—enable `auto_watch`:

```sh
gary config --review-mode auto_watch
```

In `auto_watch` mode, Mastermind launches `gary watch` in the background between waves:

```sh
gary watch --events review,failed,orphaned --json
```

How `gary watch` works:
- Polls SQLite WAL cheaply every `--interval-ms <MS>` (default `500`, minimum `100`) and runs a dead-PID `liveness::sweep` every 2 seconds.
- Watches `--events` (comma-separated: `review`, `failed`, `orphaned`, `done`; defaults to `review,failed,orphaned`).
- Exits immediately with exit code `0` as soon as a matching state transition or failure/abandoned/rejected attempt arrives, printing either human-readable lines or a structured `--json` `WatchReport` (`events`, `review_queue`, `orphaned`, `recent_failures`).
- Supports `--timeout <SECS>` (exits with code `2` and empty JSON arrays on timeout).

Pair `auto_watch` with `--merge-policy mastermind_approve` (`gary config --merge-policy mastermind_approve`) when you want Mastermind to both validate and merge approved branches via `submit_or_review(action="approve")` (or fall back to rejecting conflicting branches so a worker resolves them inside its worktree).

Run that command yourself in a terminal: it asks you to type `yes`, and fails when an agent or script runs it without a terminal. This is a guardrail, not a security boundary: an agent that can drive a terminal or edit the database can still get around it.

---

## 4. Cross-Model Handoffs (`gary rethink` & Forensic Ledger)

When an agent loops on a compiler error, picks a bad design, or gets rejected in review, G.A.R.Y. preserves the diagnostic trail in the `attempts` table (**Forensic Handoff Ledger**) so the next model starts with full context instead of repeating the same mistake.

### What Gets Recorded in `attempts`

Every attempt row stores `attempt_id`, `task_id`, `session_id`, `model`, `outcome` (`checkpoint`, `failed`, `abandoned`, `submitted`, `rejected`), `summary`, `error_log`, `rejected_approach`, `diff_summary`, and `created_at`.

- **Worker checkpoints (`log_checkpoint`):**
  - `checkpoint`: durable milestone note.
  - `failed`: captures exact stderr/test errors in `error_log` and what failed in `rejected_approach` while continuing work.
  - `abandoned`: captures the dead end, clears `assigned_session_id`, and resets the task to `ready` (preserving the worktree) for another model.
- **Review rejections (`submit_or_review(action="reject")` or `X` in Review):**
  - Logs `outcome = 'rejected'` with `rejected_approach = notes` and resets the task to `ready` while keeping the worktree intact.
  - **3-strike safeguard:** On the **3rd rejection**, G.A.R.Y. automatically transitions the task to `blocked` instead of `ready` so Mastermind or the human can re-scope or split the task before retrying.

### Freezing a Stalled Worker with `gary rethink`

To interrupt a stalled `in_progress` or `orphaned` task and hand it cleanly to another model:

- **In `gary tui`:** Select the task and press **`r`** (confirm with `y`).
- **From the CLI:**

```sh
gary rethink --task T002 --note "wrong mutex ordering; deadlocks on Windows lock test" --yes
```

*(If `--task` is omitted and exactly one `in_progress` or `orphaned` task exists, `gary rethink` selects it automatically; otherwise it lists active candidates and asks for `--task <ID>`.)*

What `gary rethink` executes atomically:
1. Captures `git diff` of the worktree against merge-base (truncated to 8,000 chars) and combines it with your `--note` into `rejected_approach`.
2. Pulls the most recent `error_log` from any prior `failed` attempt on that task.
3. If the worktree has uncommitted or untracked changes, stashes them cleanly (`git stash push -u -m "gary rethink <task_id>"`) so the next worker starts from a clean working tree on branch `gary/<task_id>` (with stashes still inspectable via `git stash list` inside `worktree_path`).
4. Inserts an `outcome = 'abandoned'` record in `attempts`, clears `assigned_session_id`, and resets the task to `ready`.

### Handing Off to the Next Model

Open a new worker session (with a different model or CLI) and either:
- Paste its refreshed Starter Prompt (`gary ask "prompt T002" --copy` or `s` in TUI)—it automatically injects a `### Prior Dead Ends / Errors (DO NOT REPEAT)` section; or
- Copy the full Markdown handoff brief (`gary ask "brief T002" --copy` or `y` in TUI), which includes spec, acceptance criteria, worktree/branch, locks, all `attempts`, and CodeGraph coupling.

When the new worker calls `claim_task(task_id="T002")`, G.A.R.Y. also returns the full `attempts` array directly in the MCP payload.

---

## 5. Module Locking Strategies

Module locks prevent concurrent agents from editing shared interfaces or frozen files. G.A.R.Y. enforces locks at **commit time** via an installed git `pre-commit` hook (`gary hook pre-commit`) on every `gary/<task_id>` branch.

### File vs. Directory Prefix Matching

Paths are normalized (`./` stripped, `\` converted to `/`, trailing `/` removed). A lock on `module_path` matches a staged file `file_path` whenever:
- **Exact file match:** `file_path == module_path` (e.g., `src/core/config.rs`), OR
- **Directory prefix match:** `file_path` starts with `module_path/` (e.g., locking `src/core` protects `src/core/locks.rs`, `src/core/tasks.rs`, and nested subdirectories).

### Mastermind Locks vs. Human Locks

| Lock Type | Created By | `task_id` | Release Behavior |
| :--- | :--- | :--- | :--- |
| **Shared-interface freeze** | Mastermind (`plan_tasks` `locks`) | `null` | Blocks **all** workers until expired (`expires_in_minutes`) or cleared |
| **Task-exclusive lock** | Mastermind (`plan_tasks` `locks`) | `"T001"` | Only `T001` may commit matching paths; auto-released when `T001` is approved/merged |
| **Human lock** | Human (`l` in `gary tui` `3 Files`) | `null` | Blocks **every** task unconditionally (even tasks holding a task-exclusive lock on a subpath) until toggled off with `l` |

Inspect active locks anytime:

```sh
gary ask "locks"
gary ask "locks on src/core"
```

### What Happens on a Lock Violation

If a worker stages a locked file and attempts to commit (either manually or during `submit_or_review(action="submit")`), the pre-commit hook rejects the commit with:

```text
GARY: <file_path> is locked by <locked_by> (<reason>)
```

Workers must **never** bypass hooks with `--no-verify`. Instead:
- If the edit was accidental, unstage and restore the file (`git reset HEAD <file> && git checkout -- <file>`) and resubmit.
- If the task cannot satisfy its acceptance criteria without modifying the locked path, call `log_checkpoint(outcome="failed", summary="blocked by module lock on <file>", rejected_approach=...)` so Mastermind or the human can lift the lock or adjust the plan.

---

## 6. Crash & Orphan Recovery

If a worker terminal crashes, closes abruptly, or loses its process mid-task, G.A.R.Y. never loses the worktree or branch:

### Automatic Dead-PID Liveness Sweeps

Every MCP session records its OS `pid`, parent `ppid`, and `proc_start_time` (preventing false positives from OS PID reuse). `liveness::sweep` runs automatically:
- Every **2 seconds** while `gary tui` is open.
- Every **2 seconds** while `gary watch` is running.
- On demand when running `gary doctor` (or `gary doctor --json`).
- Whenever a new Mastermind calls `register_session(role="mastermind")`.

*(While alive, `liveness::infer_status` also inspects descendant processes under `ppid` for test runners like `cargo test`, `pytest`, `jest`, `vitest`, `go test`, `npm test`, etc., and recent worktree mtimes within 60s to display `TESTING`, `CODING`, or `IDLE` in `gary tui`.)*

When a session's PID + `proc_start_time` is no longer alive:
1. The session is marked `disconnected`.
2. Any `in_progress` task assigned to it transitions to **`orphaned`** (with `assigned_session_id` cleared).
3. Its linked worktree (`<state_dir>/worktrees/<task_id>`) and branch (`gary/<task_id>`) remain **intact**.

### Recovering Orphaned Tasks & Crashed Masterminds

- **Reclaim in place:** Start a fresh worker and call `claim_task(task_id="<ID>")` (or `claim_task()` with no ID, which picks the highest-priority unblocked `ready` or `orphaned` task). The worker reuses the existing worktree and branch `gary/<task_id>` seamlessly—it should run `git status` and `git diff` inside `worktree_path` first to see what the crashed worker already wrote.
- **Reset a broken worktree:** If the crashed worker left uncompilable half-edits you want set aside, run `gary rethink --task <ID> --note "crashed mid-refactor" --yes` (or press `r` in TUI) to capture the diff into `attempts`, stash dirty changes, and reset to `ready`.
- **Mastermind crash / takeover:** If a Mastermind terminal crashed, a new Mastermind session calling `register_session(role="mastermind")` automatically disconnects the dead prior Mastermind, acquires the lease, and logs a `"takeover"` event in `mastermind_log`. If an older Mastermind session is still alive and holding the lease, `register_session` refuses and identifies the active `session_id`, client, and PID—only pass `force_takeover=true` if the user explicitly confirms taking over the lease.
- **Verify repo & worktree health:** Run `gary doctor` to sweep dead sessions, verify SQLite WAL + `quick_check`, and confirm every active DB worktree matches `git worktree list`.

---

## 7. Mastermind Continuity & Token-Limit Takeover

Just as Workers log dead ends in `attempts`, **Masterminds maintain living continuity documentation in G.A.R.Y.** (`mastermind_doc` + `mastermind_log`) so when a Mastermind session runs out of tokens/context—or when you want to switch models mid-project—another agent can step into the Mastermind role immediately without re-discovering the architecture or re-asking settled questions.

### How Mastermind Continuity Works

1. **Initial plan & architecture capture:** When calling `plan_tasks`, the Mastermind persists `mastermind_doc` (`project_goal`, `architecture_overview`, `decisions`, `conventions`, `dispatch_mode`, `current_phase`, `next_steps`, `risks_and_constraints`).
2. **Ongoing checkpoints:** At wave boundaries, reviews, and key decisions, Mastermind calls `sync_state(checkpoint={...}, checkpoint_summary="...")`. Each patch merges cleanly (`None` fields preserve prior sections), increments `doc.revision`, and writes an immutable snapshot to `mastermind_log`.
3. **Pre-limit handoff:** Before running out of tokens or ending a long session, Mastermind calls `sync_state(handoff=true, checkpoint={..., takeover_notes: "..."}, checkpoint_summary="...")`, logging an explicit `"handoff"` entry in `mastermind_log`.
4. **Zero-token takeover prompt export:** Generate a complete, ready-to-paste **Mastermind Takeover Prompt** anytime without burning LLM tokens:
   - **From `gary tui` (`1 Home` or any view):** Press **`T`** (copies via OSC 52 / OS clipboard) and inspect the Continuity summary + recent `mastermind_log` entries in the details panel.
   - **From the CLI:**
     ```sh
     gary ask "takeover" --copy
     gary ask "mastermind log"
     ```
5. **TUI-confirmed takeover (`[y/N]` in `gary tui`):** Paste the prompt into a new agent session (any model/CLI). It calls `register_session(role="mastermind", model=..., repo_path=..., force_takeover=true, reason="Mastermind takeover")`:
   - If the old Mastermind session already disconnected or exited, the new session acquires the lease immediately.
   - If the old Mastermind session is **still live**, G.A.R.Y. holds the challenger `unassigned` (preserving strict single-active-Mastermind enforcement via SQLite `idx_single_active_mastermind`) and **pops up an overtake confirmation modal in `gary tui`** showing both clients/models and the reason. Press **`y`** to approve (atomically demoting the old Mastermind, promoting the new one, and logging `"takeover"` in `mastermind_log`), **`n`** to deny, or **`Esc`/`Enter`** to defer (reopen anytime with **`O`**).
   - Once confirmed, the new Mastermind calls `sync_state()` to receive the full `mastermind_doc`, `mastermind_log`, `waves`, `review_queue`, `failures`, and `active_locks`.
