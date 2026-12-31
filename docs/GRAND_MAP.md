# Gary

Gary lets several AI coding assistants work on the same project at once without getting in each other's way. One assistant plans the work, others build it, and you decide what goes in. Everything runs on your own computer.

## How it works

1. **Shape the idea**: You talk your idea through with an AI assistant. It asks questions, compares options and writes down what you agreed on.
2. **Split the work**: A planning assistant, called the mastermind, breaks the idea into small tasks and works out which ones can run at the same time.
3. **Build side by side**: Each worker assistant takes one task and builds it in its own separate copy of the project.
4. **Review**: You see exactly what changed, then accept it or send it back with a note.
5. **Merge**: Accepted work joins the main project, and the tasks that were waiting for it can start.

## Blueprint

### Command line

What you type in a terminal to use Gary, such as `gary init` or `gary plan`. It passes each request to the part that does the work.

- Files: src/cli, src/main.rs, src/lib.rs, src/logging.rs
- Connects to: Task desk (plans, tasks and locks), Setup helper (connects your AI tools), Code reader (answers questions about the code)

### Watchtower

A live dashboard inside the terminal. It shows who is working on what, what is waiting for review and where two workers might collide.

- Files: src/tui
- Connects to: Task desk (shows tasks and passes on your decisions), Code reader (shows which files affect each other)

### Desktop app

The same overview as the Watchtower, in a regular app window. You can review and accept work with the mouse.

- Files: desktop
- Connects to: Task desk (shows tasks and passes on your decisions), Code reader (draws the code map)

### Assistant line

The connection AI assistants use to talk to Gary. It offers them seven tools, for things like picking up a task or handing in finished work.

- Files: src/mcp
- Connects to: Task desk (every request ends up here), Code reader (lets assistants look things up instead of reading every file)

### Playbooks

Written instructions that teach an AI assistant its role: idea partner, planner or worker.

- Files: assets/skills
- Connects to: Assistant line (tells assistants which tools to use and when)

### Setup helper

Connects Gary to the AI tools you already have, installs the playbooks and checks that everything still works.

- Files: src/provision, scripts
- Connects to: Playbooks (installs them), Notebook (remembers what it set up)

### Task desk

The heart of Gary. It keeps the plan, hands out tasks, enforces locks, notices when an assistant has gone quiet and controls what may be merged.

- Files: src/core, assets/map
- Connects to: Notebook (saves every change), Workbenches (gives each task its own copy), Security guard (checks work before it is submitted or merged), Code reader (finds the code a task touches)

### Code reader

Reads the project's source code and remembers what is defined where and what uses what. It understands ten programming languages and works without internet.

- Files: src/graph
- Connects to: Notebook (stores what it learned)

### Workbenches

Gives every task its own copy of the project, using a Git feature called worktrees. It also shows what changed, merges accepted work and blocks saves to locked files.

- Files: src/worktree, src/util, assets/hooks
- Connects to: Notebook (looks up the locks and where the copies live)

### Security guard

Looks for leaked passwords and keys, dangerous code and risky settings, without internet. It gives every worker safety rules for its task and stops serious problems before they are submitted or merged.

- Files: src/security
- Connects to: Notebook (remembers what it found), Workbenches (looks only at what a task changed)

### Notebook

Gary's memory: a small database file on your computer that holds plans, tasks, locks, history and what the Code reader learned.

- Files: src/store

## Features

### Shape an idea into a blueprint

Talk a rough idea through with an AI assistant and end up with a written blueprint that the planner can use straight away.

- Status: working
- Uses: Playbooks

### Plan work in waves

Big goals become small tasks, grouped into waves. Tasks in the same wave can be built at the same time, and later waves wait for the ones they need.

- Status: working
- Uses: Task desk, Assistant line, Playbooks

### Many assistants, no collisions

Every worker builds in its own copy of the project, so unfinished work never mixes. Claude Code, Codex, OpenCode and Antigravity can all work side by side.

- Status: working
- Uses: Workbenches, Task desk, Assistant line

### Lock files that must not change

Lock a file or folder that others depend on. Gary then stops workers from saving changes to it until the lock is released.

- Status: working
- Uses: Task desk, Workbenches

### You approve what gets merged

Read the changes side by side, then accept them or send them back. By default only a person can merge. You can choose to let the planner do it.

- Status: working
- Uses: Watchtower, Desktop app, Task desk

### Keep the app safe

Gary checks what each worker wrote for common security mistakes. Leaked keys and serious flaws can't be submitted or merged, unless you decide to and say why. The Security view shows every problem and also what was not checked.

- Status: working
- Uses: Security guard, Task desk, Desktop app, Watchtower

### See what a change could affect

Ask what uses a piece of code before touching it. The answer comes from Gary's own code reader, so it is instant and costs nothing in AI usage.

- Status: working
- Uses: Code reader, Command line

### Recover from a stuck assistant

When a worker gets stuck, Gary saves what it tried and why it failed, then opens the task for another assistant to pick up.

- Status: working
- Uses: Task desk, Workbenches

### Hand the plan to another assistant

If the planner runs out of room or has to stop, another assistant can take over with the full plan, the decisions so far and the next steps.

- Status: working
- Uses: Task desk, Assistant line

### Grand map

See any project as a picture with plain words: how it is put together, what it can do and why it was built that way. You are looking at it.

- Status: working
- Uses: Task desk, Code reader, Command line, Desktop app, Playbooks

### Connect your AI tools in one step

One command finds the AI coding tools on your computer and connects them to Gary. Another checks that it all still works.

- Status: working
- Uses: Setup helper, Command line

### Update itself

Gary checks for new versions and installs them for you, from the app or the terminal, after verifying the download.

- Status: working
- Uses: Desktop app, Command line, Task desk

### Installs without security warnings

macOS and Windows still warn when you first open Gary, because the downloads are not yet signed with a recognized certificate.

- Status: planned
- Uses: Desktop app

## Design

### Everything stays on your computer

There is no Gary server and no account. Plans, history and code knowledge live in one local file, so your code is not sent anywhere by Gary.

- Instead of: a shared online service
- Trade-off: the live plan is on one computer and does not follow you to another

### Gary coordinates, your AI tools do the coding

You keep using the assistants you already like, in the way you already use them. Gary only organizes the work between them.

- Instead of: building yet another coding assistant
- Trade-off: Gary depends on each tool following its playbook

### Every task gets its own copy

Half-finished work can never break someone else's, and rejecting a task leaves the main project untouched.

- Instead of: all assistants editing the same folder
- Trade-off: more disk space, and changes only meet when they are merged

### One planner at a time

A single assistant holds the plan, so tasks never contradict each other. Another one can take over, but only after you confirm.

- Instead of: several planners sharing control
- Trade-off: a handover is needed when the planner stops

### People have the last word

By default nothing is merged until a person accepts it, and a lock set by a person can only be removed by a person.

- Instead of: letting assistants merge on their own
- Trade-off: work waits for you, unless you choose to let the planner merge

### Your project folder stays clean

Gary keeps its own files outside your project unless you ask otherwise, so you can try it on an existing project and leave no trace.

- Instead of: adding a settings folder to every project
- Trade-off: teammates do not see your Gary plans
