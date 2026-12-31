# Security in G.A.R.Y.

Gary helps your AI tools build an app to a secure standard, checks what they wrote, and shows you the result. Everything runs on your computer. Your code, package names and findings are never sent anywhere.

![The Security view of the Desktop App: problems on the left, what was checked on the right](images/desktop-security.png)

---

## What happens, step by step

1. **Plan.** `gary-brainstorm` asks what the app must protect: who signs in, what it stores, who may see what. The answers go into the blueprint as `## 9. Security needs`. The mastermind adds these needs to the tasks they concern.
2. **Build.** Each worker gets a short list of rules that fit its task, for example how to store passwords when the task is about signing in.
3. **Check.** When a worker commits, Gary looks for passwords and keys. When it submits, Gary checks everything the task changed. The mastermind also reviews the change for what a tool can't see, such as missing permission checks.
4. **Merge.** Gary checks once more. If a serious problem is open, only you can merge the task, and only with a reason.

The checks look at what a task **adds**. Problems that were already in your project are listed, but they never hold up new work.

---

## What stops the work

| | What it means | Examples | What happens |
| :--- | :--- | :--- | :--- |
| **Must fix** | Someone could use it to get in or take data | Leaked key, a value placed straight into a database query, passwords stored with a fast hash | Can't be submitted or merged. Leaked keys can't be committed either |
| **Should fix** | Weakens the app | Debug mode switched on, every website may call the API | Shown as a warning |

You can always decide otherwise:

- **Merge anyway:** choose it in Review and say why. It covers exactly the problems you were shown. If the check finds another one, nothing is merged.
- **Ignore a finding:** for false alarms and risks you accept. It needs a reason, stays visible with that reason, and you can undo it.
- **Only warn:** set *Security problems* to **Only warn** in the Desktop App's settings, or run `gary config --security-policy warn`. Then nothing is stopped.

There is no tool that lets an agent do any of this. In a terminal, `gary security ignore` and switching to `warn` ask you to type `yes`. This is a guardrail, not a security boundary: an agent that can drive a terminal or edit the database can still get around it.

---

## Where to see it

- **Desktop App:** `5 Security` lists the problems and what was checked. Review shows the problems of each task, and Home tells you when something serious needs you.
- **`gary tui`:** `6 Security`. `c` checks now, and `e` ignores a problem or takes that back.
- **Terminal:** `gary security` (see the [CLI Reference](cli-reference.md#gary-security)). `gary security --check` exits with `1` if something serious is open, so you can use it in scripts.

**Copy fix prompt** in the Desktop App gives you a text to paste into your AI tool, so that the fix goes through Gary like any other task.

---

## What is checked, and what is not

| Check | What it covers |
| :--- | :--- |
| Passwords and keys | Well-known key formats, private key files, passwords in code and settings |
| Dangerous code | Common mistakes in the ten languages Gary reads |
| Risky settings | Databases open to everyone, sharing with every website, debug mode |
| Known flaws in packages | Only with OSV-Scanner, see below |
| Review by AI | What the mastermind found while reviewing tasks |
| **The running app** | **Not checked** |

"No open problems" means that these checks found nothing. It does not prove that the app is safe. Before you store sensitive data or take payments, have an expert test the running app. The needs Gary writes down follow the topics of the [OWASP Top 10:2025](https://owasp.org/Top10/), but Gary does not certify anything.

---

## Optional scanners

Gary uses these if they are installed and on your `PATH`. It never installs them.

- **[OSV-Scanner](https://google.github.io/osv-scanner/installation/)** finds packages with known flaws. It needs a list of known flaws on your computer. **Update list** in the Security view, or `gary security update-list`, downloads it. This is the only step that uses the internet, it happens only when you ask, and no package names are sent. Lists older than 30 days are marked as old.
- **[Betterleaks](https://github.com/betterleaks/betterleaks)** knows more kinds of keys. Gary hides the keys it finds, and turns off its option to test keys online.

They run with a full check of the project, not on every commit, so a slow scanner never holds up a worker.

---

## If a key was leaked

Removing it from the code is not enough once it was committed or shared. Create a new key at the service it belongs to, switch the old one off, and read the new one from an environment variable.
