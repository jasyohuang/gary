# Contributing to G.A.R.Y.

Thanks for contributing to **G.A.R.Y.** (`gary-helper`, binary `gary`)! This guide covers build prerequisites, repository structure, core architectural invariants (especially `stdout` safety for MCP), the test suite, and the PR checklist.

---

## Prerequisites

- **Rust 1.85+ (Edition 2024):** Required by `edition = "2024"` in `Cargo.toml`.
- **C / C++ compiler toolchain:** Required by `cc` when compiling:
  - Bundled SQLite (`rusqlite` with `features = ["bundled"]`).
  - The 10 embedded `tree-sitter` language grammars (`rust`, `typescript`, `tsx`, `javascript`, `python`, `go`, `java`, `c`, `cpp`, `bash`).
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`).
  - **Linux:** `build-essential` (`gcc`, `g++`, `make`) or `clang`.
- **`git` on `PATH`:** Required by runtime operations and integration tests (`init`, `worktree`, `hook`, `doctor`, `tui`).

---

## Codebase Layout

```text
.
├── Cargo.toml                         # Package `gary-helper` (edition 2024), lib `gary`, bin `gary`
├── THIRD_PARTY_NOTICES                # Embedded into binary via include_str! (`gary --credits`)
├── assets/
│   ├── hooks/
│   │   └── pre-commit.sh              # Template installed as git pre-commit lock guard
│   └── skills/
│       ├── gary-mastermind/SKILL.md   # Embedded Mastermind playbook provisioned by `gary setup`
│       └── gary-worker/SKILL.md       # Embedded Worker playbook provisioned by `gary setup`
├── scripts/
│   └── install.sh                     # Release tarball installer for macOS/Linux
├── src/
│   ├── main.rs                        # Thin binary entrypoint calling `gary::cli::run()`
│   ├── lib.rs                         # Library root + `THIRD_PARTY_NOTICES`
│   ├── logging.rs                     # `tracing` subscriber setup (`Mcp`, `Tui`, `Cli`)
│   ├── cli/                           # `clap` commands: init, index, ask, rethink, setup, install, doctor, config, watch, tui, mcp, hook
│   ├── core/                          # Task DAG, waves, Starter Prompts, briefs, locks, sessions, liveness, config, pet state
│   ├── graph/                         # `tree-sitter` AST indexer, 10 language queries, symbol resolution, 1–2 hop queries
│   ├── mcp/                           # `rmcp` stdio JSON-RPC 2.0 server & session-isolated tool router
│   ├── provision/                     # JSONC/TOML surgical config editors, CLI detection, `gary doctor` checks
│   ├── store/                         # SQLite WAL + FTS5 schema/migrations, `ProjectPaths`, `registry.json`
│   ├── tui/                           # `ratatui`/`crossterm` cockpit, `syntect` diff, animations, theme, responsive views
│   ├── util/                          # Git CLI wrapper, OSC 52 / OS clipboard helper, timestamps
│   └── worktree/                      # Linked git worktree lifecycle, diff/merge, pre-commit hook installation
└── tests/
    ├── m1_foundation.rs
    ├── m2_codegraph.rs
    ├── m3_mcp_worktree.rs
    ├── m4_provision_doctor.rs
    ├── m5_tui.rs
    ├── m7_install_skills.rs
    ├── m8_waves_watch_pet.rs
    └── e2e.rs
```

---

## Critical Invariant: `stdout` / `stderr` Safety

Because `gary mcp` communicates over **stdio JSON-RPC 2.0**, any unguarded `println!`, `print!`, or `eprintln!` inside core library or MCP modules risks corrupting protocol frames.

The following modules enforce:

```rust
#![deny(clippy::print_stdout, clippy::print_stderr)]
```

- `src/core/mod.rs`
- `src/store/mod.rs`
- `src/graph/mod.rs`
- `src/worktree/mod.rs`
- `src/mcp/mod.rs`

**Rules for contributors:**
- Never bypass or remove `#![deny(clippy::print_stdout, clippy::print_stderr)]`.
- Use `tracing::{debug, info, warn, error}` for diagnostics instead of `eprintln!` / `println!`.
- Only `src/cli/*`, `src/tui/*` (alternate screen), and `src/util/clipboard.rs` (when writing OSC 52 sequences) should touch terminal output.

---

## Test Suite & Environment Isolation

### Integration Test Overview

| Test File | Coverage |
| :--- | :--- |
| `tests/m1_foundation.rs` | Local vs. global `ProjectPaths` resolution, idempotent SQLite migrations & WAL mode, retro `-init`/`-ask`/`-rethink` alias rewriting, grammar & FTS5 smoke tests |
| `tests/m2_codegraph.rs` | Incremental CodeGraph indexing, depth-2 blast radius & `gary ask` CLI, parsing/indexing all 10 supported languages |
| `tests/m3_mcp_worktree.rs` | Mastermind lease & `force_takeover`, DAG cycle detection & 3x-rejection `blocked` rule, pre-commit lock hook & `rethink` stashing, `gary mcp` stdio zero-stdout pollution, `repo_path` binding, shared-process session isolation, lazy git init |
| `tests/m4_provision_doctor.rs` | JSONC/TOML comment-preserving `gary setup` across all 5 targets (including global-only, MCP-only Claude Desktop), `.gary.bak` backups, `--only` for undetected targets, `--remove` safety, and `gary doctor` checks |
| `tests/m5_tui.rs` | Wide/narrow layout breakpoints, fuzzy command-palette scorer, 1-hop/2-hop collision detection, `syntect` RGB diff highlighting, `TestBackend` rendering across all 5 views, `46x14` floor, accessibility modes (`--ascii`, `--reduced-motion`, `--no-color`), stable ID selection across refreshes, `[y/N]` modal defaults, sticky errors & Message Log, Files folder tree fold/rollup |
| `tests/m7_install_skills.rs` | `gary install --dir ... --add-to-path` / `--uninstall` idempotency and `.zshrc.gary.bak` backup, plus completeness assertions on embedded `gary-mastermind` and `gary-worker` `SKILL.md` files |
| `tests/m8_waves_watch_pet.rs` | Topological execution waves & Starter Prompts, Gary the Snail pet XP/feed/pat/hat persistence, `gary config` roundtrip, `gary watch` wakeup & timeout |
| `tests/m19_grand_map.rs` | `gary map`: written and draft maps, live task progress, mismatch notes, worktree copies, safe embedding of text in the page, and that Gary's own `docs/GRAND_MAP.md` matches its code |
| `tests/e2e.rs` | Full multi-agent lifecycle in global zero-footprint mode and local `.gary/` initialization |

### Test Isolation (`GARY_DATA_DIR` & `GARY_HOME_DIR`)

Tests **must never** touch the developer's real `~/.claude.json`, `~/.gemini/`, `~/.codex/`, or central `state.db`:

- Use `tempfile::TempDir` for temporary git repositories, home directories, and data directories.
- Pass `GARY_DATA_DIR` and `GARY_HOME_DIR` to subprocesses (`Command::env(...)`) or wrap in-process environment overrides with a `static ENV_LOCK: Mutex<()>` guard so parallel test threads do not race.
- Note that `tests/m7_install_skills.rs` validates exact required phrases inside `assets/skills/gary-mastermind/SKILL.md` and `assets/skills/gary-worker/SKILL.md`—run it whenever editing embedded skills.

### Running Checks Locally

```sh
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test
```

Desktop frontend (from `desktop/`, after `npm ci`) and release script tests:

```sh
npm test                                      # desktop/src/**/*.test.ts(x), against a fake Tauri backend
python3 -m unittest discover -s scripts/tests # run from the repository root
```

`desktop/src-tauri/tests/updater.rs` drives the self-updater against a local release server. Tests marked `it.fails` describe known bugs: when you fix one, change it to `it`.

Run a single integration test file (for example, skill/install verification):

```sh
cargo test --test m7_install_skills
```

---

## Pull Request & Release Checklist

Before opening a PR or cutting a release:

1. **Code & Lints:**
   - `cargo check --all-targets` passes cleanly.
   - `cargo clippy --all-targets -- -D warnings` passes with zero warnings (including `#![deny(clippy::print_stdout, clippy::print_stderr)]` in core/store/graph/worktree/mcp).
2. **Tests:**
   - `cargo test` passes across all 8 integration suites (`m1`–`m5`, `m7`, `m8`, `e2e`) without relying on real user `$HOME` or data directories.
   - New TUI features include `ratatui::backend::TestBackend` coverage (wide `80+`, narrow `< 80`, `--ascii`, `--no-color`).
   - Any changes to `assets/skills/*/SKILL.md` pass `cargo test --test m7_install_skills`.
3. **Docs & Attributions:**
   - Update CLI/TUI docs (`README.md`, `docs/tui-cockpit.md`, `docs/troubleshooting.md`) if flags, keybindings, or MCP contracts changed.
   - If adding new dependencies or third-party notices, update `THIRD_PARTY_NOTICES` (verified via `gary --credits`).
4. **Release Build Verification:**
   - `cargo build --release` succeeds (`[profile.release]` uses `lto = "thin"`, `codegen-units = 1`, `strip = true`).
   - `git status` is clean of untracked artifacts and `.gary/` state.
