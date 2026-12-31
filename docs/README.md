# G.A.R.Y. Documentation Index

Welcome to the documentation for **G.A.R.Y.** (*Get Agents Ready for You*) — the single-binary multi-agent orchestrator, offline `tree-sitter` CodeGraph, MCP air-traffic controller, passive side-pane TUI cockpit, and native Desktop App.

---

## Documentation Sitemap

| Guide | Summary |
| :--- | :--- |
| [**Getting Started**](getting-started.md) | Install `gary` from releases, provision AI CLIs with `gary setup`, initialize a repository, and follow the 3-stage tutorial. |
| [**Multi-Agent Workflows**](workflows.md) | Learn the `gary-brainstorm` -> `gary-mastermind` -> `gary-worker` pipeline, execution waves, Starter Prompts vs. subagents, `gary watch`, `gary rethink` handoffs, and module locks. |
| [**TUI Cockpit (`gary tui`)**](tui-cockpit.md) | Explore the 6 passive side-pane views (`Home`, `Tasks`, `Files`, `Review`, `Plan`, `Security`), what needs you now, takeover approval, responsive breakpoints, accessibility modes, and all keybindings. |
| [**Grand Map**](grand-map.md) | See a project as a picture in plain words with `gary map` or the Desktop App, and have your AI assistant write it. |
| [**Security**](security.md) | What Gary checks and what it doesn't, what stops a merge, how to decide otherwise, and optional scanners. |
| [**CLI Reference**](cli-reference.md) | Complete flag, query-pattern, exit-code, and environment-variable reference for every `gary` subcommand and retro alias. |
| [**MCP Server & Skills**](mcp-and-skills.md) | Reference for `gary mcp`'s 7 JSON-RPC tools, shared-process `session_id` isolation, Mastermind lease rules, and `gary-brainstorm` / `gary-mastermind` / `gary-worker` contracts. |
| [**System Architecture**](architecture.md) | Deep dive into the static binary layout, Global vs. Local storage, SQLite WAL + FTS5 schema, CodeGraph engine, linked worktrees, and PID/PPID liveness. |
| [**Troubleshooting**](troubleshooting.md) | Diagnose issues with `gary doctor`, resolve pre-commit lock hook blocks, manage shared MCP sessions, recover orphaned tasks, and inspect logs. |
| [**Contributing Guide**](../CONTRIBUTING.md) | Build prerequisites, codebase layout, `stdout` JSON-RPC safety invariants, isolated integration testing, and PR/release checklist. |

---

## Recommended Reading Paths

- **New to G.A.R.Y.:** Start with [Getting Started](getting-started.md), then skim [TUI Cockpit](tui-cockpit.md) and [Multi-Agent Workflows](workflows.md).
- **Running Complex Parallel Tasks:** Read [Multi-Agent Workflows](workflows.md) for wave planning, module locks, and cross-model `gary rethink` handoffs.
- **Building Integrations or Auditing MCP Behavior:** See [MCP Server & Skills](mcp-and-skills.md) and [System Architecture](architecture.md).
- **Fixing an Error or Hook Rejection:** Check [Troubleshooting](troubleshooting.md) and [CLI Reference](cli-reference.md).
- **Contributing Code or Docs:** Follow [Contributing Guide](../CONTRIBUTING.md).

---

## Project Root Files

- [Project README](../README.md) — Landing page, release installation, and user tutorial
- [Changelog](../CHANGELOG.md) — Version history and release notes
- [Third-Party Notices](../THIRD_PARTY_NOTICES) — Open-source inspirations and bundled dependency attributions (`gary --credits`)
- [MIT License](../LICENSE) — Project license
