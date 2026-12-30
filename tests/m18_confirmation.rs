//! `gary unlock` and a switch to `mastermind_approve` need a person to type "yes" in a terminal.
//!
//! Everything here runs the real `gary` binary. The last section runs it on a pseudo-terminal
//! through python3's `pty` module, and is skipped where that is not available.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use gary::core::config::{
    WORKFLOW_CONFIG_META_KEY, WorkflowConfig, load_workflow_config, save_workflow_config,
};
use gary::core::locks::{self, LockRecord};
use gary::store::{ProjectPaths, Store};
use tempfile::TempDir;

/// Wizard answers that only change the merge policy (question 4), and ones that change
/// other settings too.
const WIZARD_POLICY: &str = "\n\n\n2\n\n\n";
const WIZARD_ALL: &str = "Codex\n5\n2\n2\npytest\nsome notes\n";

/// A temporary repo with isolated Gary state. The variables are only set on child processes,
/// so tests can run in parallel; this process opens the database by its path instead.
struct Fixture {
    repo: TempDir,
    state: TempDir,
}

impl Fixture {
    fn uninitialized() -> Self {
        let fx = Self {
            repo: tempfile::tempdir().expect("repo tempdir"),
            state: tempfile::tempdir().expect("state tempdir"),
        };
        // Makes `gary init` detect a test command.
        std::fs::write(fx.repo.path().join("go.mod"), "module example.com/x\n").unwrap();
        for args in [
            &["init"][..],
            &["config", "user.name", "Gary Test"],
            &["config", "user.email", "gary@example.com"],
            &["config", "commit.gpgsign", "false"],
            &["add", "-A"],
            &["commit", "-m", "init"],
        ] {
            let out = fx.command("git").current_dir(fx.repo.path()).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?} failed: {}", stderr(&out));
        }
        fx
    }

    fn new() -> Self {
        let fx = Self::uninitialized();
        let out = fx.gary(&["init", "--local", "--yes", "--no-index"], "");
        assert!(out.status.success(), "gary init failed: {}", stderr(&out));
        fx
    }

    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("GARY_HOME_DIR", self.state.path().join("home"))
            .env("GARY_DATA_DIR", self.state.path().join("data"))
            // Plain questions on a pseudo-terminal, whatever terminal runs the tests.
            .env("TERM", "dumb");
        cmd
    }

    /// Run `gary` with piped stdin, stdout and stderr.
    fn gary(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_gary"))
            .arg("--repo")
            .arg(self.repo.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run gary");
        // A command that refuses without reading may close the pipe first.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().expect("wait for gary")
    }

    fn store(&self) -> Store {
        let dir = self.repo.path().join(".gary");
        let paths = ProjectPaths {
            mode: gary::store::StoreMode::Local,
            root: self.repo.path().to_path_buf(),
            repo_hash: String::new(),
            db_path: dir.join("state.db"),
            worktrees_dir: dir.join("worktrees"),
            logs_dir: dir.join("logs"),
            state_dir: dir,
        };
        assert!(paths.db_path.exists(), "no database at {}", paths.db_path.display());
        let conn = Store::open_secondary_conn(&paths).expect("open database");
        Store { paths, conn }
    }

    fn lock(&self, path: &str, task_id: Option<&str>, locked_by: &str, reason: &str) {
        self.store()
            .tx(|tx| locks::insert_lock_tx(tx, path, None, task_id, locked_by, reason, None))
            .expect("insert lock");
    }

    fn locks(&self) -> Vec<LockRecord> {
        locks::list_all_active_locks(&self.store().conn).expect("list locks")
    }

    fn config(&self) -> WorkflowConfig {
        load_workflow_config(&self.store().conn)
    }

    /// The stored settings exactly as saved, or `None` if they were never saved.
    fn raw_config(&self) -> Option<String> {
        self.store().get_meta(WORKFLOW_CONFIG_META_KEY).expect("read settings")
    }

    fn set_policy(&self, policy: &str) {
        let cfg = WorkflowConfig { merge_policy: policy.into(), ..self.config() };
        save_workflow_config(&self.store(), &cfg).expect("save settings");
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn assert_needs_a_person(out: &Output, what: &str) {
    let err = stderr(out);
    assert_eq!(out.status.code(), Some(1), "{what}: stderr={err}");
    assert!(err.contains("Ask a person to run it in a terminal"), "{what}: stderr={err}");
}

#[test]
fn unlock_without_a_terminal_is_refused_and_keeps_the_locks() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", "shared");
    fx.lock("src/api", Some("T001"), "mastermind", "task");
    let before = fx.locks();

    for stdin in ["", "yes\n"] {
        let out = fx.gary(&["unlock", "src/api"], stdin);
        assert_needs_a_person(&out, "unlock");
        assert!(stderr(&out).contains("nothing was released"), "stderr={}", stderr(&out));
        assert_eq!(fx.locks(), before);
    }
}

#[test]
fn unlock_reports_unknown_paths_and_human_locks_as_before() {
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", "shared");
    fx.lock("src/human", None, "human", "mine");
    let before = fx.locks();

    let out = fx.gary(&["unlock", "src/nope"], "");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim(),
        "error: no active mastermind lock on src/nope (run `gary ask locks` to list active locks)"
    );

    let out = fx.gary(&["unlock", "src/human"], "");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim(),
        "error: src/human has a human lock, so nothing was released. Only a person can remove it: \
         in `gary tui`, open 3 Files, select src/human and press `l`; \
         or in the G.A.R.Y. Desktop App, open Files and click Unlock on src/human"
    );
    assert_eq!(fx.locks(), before);
}

#[test]
fn loosening_the_policy_without_a_terminal_is_refused_and_saves_nothing() {
    let fx = Fixture::new();
    let before = fx.raw_config();
    let cases: [(&[&str], &str); 6] = [
        (&["config", "--merge-policy", "mastermind_approve"], ""),
        (&["config", "--merge-policy", "mastermind_approve"], "yes\n"),
        (
            &[
                "config", "--merge-policy", "mastermind_approve", "--max-workers", "7",
                "--review-mode", "auto_watch", "--llms", "Codex", "--test-cmd", "x",
                "--notes", "n", "--json",
            ],
            "",
        ),
        (&["config", "--edit"], WIZARD_POLICY),
        (&["config", "--edit"], WIZARD_ALL),
        (&["config", "--edit", "--max-workers", "7"], WIZARD_POLICY),
    ];
    for (args, stdin) in cases {
        let out = fx.gary(args, stdin);
        assert_needs_a_person(&out, &format!("{args:?}"));
        assert!(stderr(&out).contains("Desktop App settings"), "stderr={}", stderr(&out));
        assert_eq!(fx.raw_config(), before, "{args:?} saved something");
    }
}

#[test]
fn init_wizard_without_a_terminal_cannot_loosen_the_policy() {
    // A new project: not even the detected test command may be saved.
    let fx = Fixture::uninitialized();
    let args = ["init", "--local", "--no-index", "--interactive"];
    let out = fx.gary(&args, WIZARD_ALL);
    assert_needs_a_person(&out, "init");
    assert!(stdout(&out).contains("(auto-detected)"), "stdout={}", stdout(&out));
    assert!(
        stderr(&out).contains("the workflow preferences were not saved"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(fx.raw_config(), None);

    // An existing project keeps its settings.
    let saved = WorkflowConfig { project_notes: "keep".into(), ..Default::default() };
    save_workflow_config(&fx.store(), &saved).unwrap();
    assert_needs_a_person(&fx.gary(&args, WIZARD_ALL), "init again");
    assert_eq!(fx.config(), saved);
}

#[test]
fn changes_that_do_not_loosen_the_policy_need_no_terminal() {
    let fx = Fixture::uninitialized();
    let ok = |args: &[&str], stdin: &str| {
        let out = fx.gary(args, stdin);
        assert!(out.status.success(), "{args:?} failed: {}", stderr(&out));
        out
    };

    let init = ["init", "--local", "--no-index", "--interactive"];
    let out = ok(&init, "Codex\n5\n2\n1\n\nnotes\n");
    let shown = stdout(&out);
    let question = shown.lines().find(|line| line.contains("4. ")).unwrap_or_default();
    assert!(question.ends_with("into the branch each task started from?"), "{shown}");
    let cfg = fx.config();
    assert_eq!(cfg.preferred_llms, ["Codex"]);
    assert_eq!((cfg.max_parallel_workers, cfg.merge_policy.as_str()), (5, "tui_gate"));
    assert!(!cfg.test_command.is_empty(), "the detected test command was not saved");

    ok(&["config", "--merge-policy", "tui_gate"], "");

    // Keeping mastermind_approve is not a change, by flag or in either wizard.
    fx.set_policy("mastermind_approve");
    let out = ok(&["config", "--merge-policy", "mastermind_approve", "--max-workers", "4", "--json"], "");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("only JSON on stdout");
    assert_eq!(json["max_parallel_workers"], 4);
    ok(&["config", "--edit"], "\n3\n\n2\n\n\n");
    ok(&init, "\n\n\n\n\nnew notes\n");
    let cfg = fx.config();
    assert_eq!((cfg.max_parallel_workers, cfg.merge_policy.as_str()), (3, "mastermind_approve"));
    assert_eq!(cfg.project_notes, "new notes");

    ok(&["config", "--merge-policy", "tui_gate"], "");
    assert_eq!(fx.config().merge_policy, "tui_gate");
}

// ---------------------------------------------------------------------------
// Pseudo-terminal
// ---------------------------------------------------------------------------

/// argv: JSON list of [text to wait for, answer to type] pairs, then the command.
/// Prints everything the terminal showed and exits with the command's exit code, or 124 if
/// it did not finish in time. SIGALRM is a second limit in case a call here blocks.
const PTY_DRIVER: &str = r#"
import json, os, pty, select, signal, sys, time
steps = json.loads(sys.argv[1])
signal.alarm(90)
pid, fd = pty.fork()
if pid == 0:
    try:
        os.execv(sys.argv[2], sys.argv[2:])
    finally:
        os._exit(127)
seen, start, deadline, code = b"", 0, time.monotonic() + 60, None
while True:
    left = deadline - time.monotonic()
    if left <= 0 or not select.select([fd], [], [], left)[0]:
        os.kill(pid, signal.SIGKILL)
        code = 124
        break
    try:
        data = os.read(fd, 65536)
    except OSError:
        data = b""
    if not data:
        break
    seen += data
    while steps and (at := seen.find(steps[0][0].encode(), start)) >= 0:
        start = at + len(steps[0][0].encode())
        os.write(fd, steps.pop(0)[1].encode())
status = os.waitpid(pid, 0)[1]
if code is None:
    code = os.WEXITSTATUS(status) if os.WIFEXITED(status) else 125
sys.stdout.buffer.write(seen)
sys.stdout.flush()
sys.exit(code)
"#;

const QUESTION: &str = "Anything else cancels [default: no]: ";

fn pty_available() -> bool {
    let available = cfg!(unix)
        && Command::new("python3")
            .args(["-I", "-c", "import os, pty; [os.close(f) for f in pty.openpty()]"])
            .output()
            .is_ok_and(|out| out.status.success());
    if !available {
        eprintln!("skipped: python3 with a working pty module is not available");
    }
    available
}

impl Fixture {
    /// Run a program on a pseudo-terminal. Returns its exit code and what the terminal showed.
    fn on_terminal(&self, program: &str, args: &[&str], steps: &[(&str, &str)]) -> (i32, String) {
        self.on_terminal_type("dumb", program, args, steps)
    }

    fn on_terminal_type(
        &self,
        term: &str,
        program: &str,
        args: &[&str],
        steps: &[(&str, &str)],
    ) -> (i32, String) {
        let out = self
            .command("python3")
            .env("TERM", term)
            .env("LC_ALL", "C.UTF-8")
            .env_remove("NO_COLOR")
            .env_remove("GARY_NO_COLOR")
            .env_remove("GARY_ASCII")
            .args(["-I", "-c", PTY_DRIVER])
            .arg(serde_json::to_string(steps).unwrap())
            .arg(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run python3");
        let shown = stdout(&out);
        let code = out.status.code().unwrap_or(-1);
        assert_ne!(code, 124, "timed out; terminal showed: {shown}");
        assert!(stderr(&out).is_empty(), "driver failed: {}", stderr(&out));
        (code, shown)
    }

    fn gary_on_terminal(&self, args: &[&str], steps: &[(&str, &str)]) -> (i32, String) {
        let mut all = vec!["--repo", path_str(self.repo.path())];
        all.extend(args);
        self.on_terminal(env!("CARGO_BIN_EXE_gary"), &all, steps)
    }
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("UTF-8 path")
}

#[test]
fn terminal_unlock_releases_only_after_yes() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", "shared api");
    fx.lock("src/api", Some("T001"), "mastermind", "evil\x1b[2J\r\nreason");
    fx.lock("src/other", None, "mastermind", "other");
    let before = fx.locks();

    // "\x04" is Ctrl-D, end of input.
    for answer in ["\n", "y\n", "no\n", "\x04"] {
        let (code, shown) = fx.gary_on_terminal(&["unlock", "src/api"], &[(QUESTION, answer)]);
        assert_eq!(code, 1, "{answer:?}: {shown}");
        assert!(shown.contains("nothing was released"), "{answer:?}: {shown}");
        assert_eq!(fx.locks(), before, "{answer:?}");
    }

    let (code, shown) = fx.gary_on_terminal(&["unlock", "src/api"], &[(QUESTION, "yes\n")]);
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains(r#"shared, reason: "shared api""#), "{shown}");
    assert!(shown.contains(r#"task "T001", reason: "evil\u{1b}[2J\r\nreason""#), "{shown}");
    assert!(!shown.contains('\x1b'), "an escape sequence reached the terminal: {shown:?}");
    assert!(shown.contains("Released mastermind lock on \"src/api\""), "{shown}");
    let left: Vec<_> = fx.locks().into_iter().map(|l| l.module_path).collect();
    assert_eq!(left, ["src/other"]);
}

#[test]
fn terminal_policy_change_saves_only_after_yes() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::new();
    let before = fx.raw_config();
    let args = ["config", "--merge-policy", "mastermind_approve", "--max-workers", "7"];

    let (code, shown) = fx.gary_on_terminal(&args, &[(QUESTION, "y\n")]);
    assert_eq!(code, 1, "{shown}");
    assert!(shown.contains("no workflow settings were saved"), "{shown}");
    assert_eq!(fx.raw_config(), before);

    let (code, shown) = fx.gary_on_terminal(&args, &[(QUESTION, "yes\n")]);
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains(r#"merge_policy: "tui_gate" -> "mastermind_approve""#), "{shown}");
    assert!(shown.contains("max_parallel_workers: 2 -> 7"), "{shown}");
    let cfg = fx.config();
    assert_eq!((cfg.max_parallel_workers, cfg.merge_policy.as_str()), (7, "mastermind_approve"));
}

#[test]
fn terminal_init_wizard_confirms_the_policy() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::uninitialized();
    let args = ["init", "--local", "--no-index"];
    let steps = |answer| {
        [
            ("coders will you use?", "\n"),
            ("Max parallel worker", "\n"),
            ("Choice [", "\n"),
            ("Choice [", "2\n"),
            ("Default test command", "\n"),
            ("rules/notes", "\n"),
            (QUESTION, answer),
        ]
    };

    let (code, shown) = fx.gary_on_terminal(&args, &steps("no\n"));
    assert_eq!(code, 1, "{shown}");
    assert!(shown.contains("the workflow preferences were not saved"), "{shown}");
    assert_eq!(fx.raw_config(), None);

    let (code, shown) = fx.gary_on_terminal(&args, &steps("yes\n"));
    assert_eq!(code, 0, "{shown}");
    assert_eq!(fx.config().merge_policy, "mastermind_approve");
}

const DOWN: &str = "\x1b[B";
const ENTER: &str = "\r";

impl Fixture {
    /// Run `gary` on a pseudo-terminal that can show colors and move the cursor.
    fn gary_on_color_terminal(&self, args: &[&str], steps: &[(&str, &str)]) -> (i32, String) {
        let mut all = vec!["--repo", path_str(self.repo.path())];
        all.extend(args);
        let (code, shown) =
            self.on_terminal_type("xterm-256color", env!("CARGO_BIN_EXE_gary"), &all, steps);
        assert!(shown.contains("\x1b[36m"), "no color: {shown}");
        assert_eq!(
            shown.matches("\x1b[?25l").count(),
            shown.matches("\x1b[?25h").count(),
            "the cursor is still hidden: {shown:?}"
        );
        (code, shown)
    }
}

#[test]
fn menus_set_up_a_project_and_keep_where_it_is_stored() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::uninitialized();
    std::fs::write(fx.repo.path().join("main.rs"), "fn main() {}\n").unwrap();

    // Ctrl-C at the first question leaves nothing behind.
    let init = ["init"];
    let (code, shown) =
        fx.gary_on_color_terminal(&init, &[("Enter choose", "\x03")]);
    assert_eq!(code, 1, "{shown}");
    assert!(shown.contains("nothing was set up"), "{shown}");
    assert!(!fx.repo.path().join(".gary").exists());
    assert!(!fx.state.path().join("data").join("projects").exists());

    let down_enter = format!("{DOWN}{ENTER}");
    let (code, shown) = fx.gary_on_color_terminal(
        &init,
        &[
            ("Enter choose", &down_enter), // inside the project
            ("(1 of 6)", ENTER),
            ("(2 of 6)", "\x1b[C\x1b[C\r"),
            ("(3 of 6)", &down_enter),
            ("(4 of 6)", "\x1b"), // back to 3
            ("(3 of 6)", ENTER),
            ("(4 of 6)", ENTER),
            ("(5 of 6)", "\x15make check\r"),
            ("(6 of 6)", "be kind\r"),
        ],
    );
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains("Next steps") && shown.contains("Rust 100%"), "{shown}");
    let cfg = fx.config(); // Reads the database inside the project.
    assert_eq!((cfg.max_parallel_workers, cfg.review_mode.as_str()), (4, "auto_watch"));
    assert_eq!((cfg.merge_policy.as_str(), cfg.test_command.as_str()), ("tui_gate", "make check"));
    assert_eq!(cfg.project_notes, "be kind");

    // Running it again does not ask where to store data, and Ctrl-C keeps the settings.
    let (code, shown) =
        fx.gary_on_color_terminal(&init, &[("(1 of 6)", ENTER), ("(2 of 6)", "9\x03")]);
    assert_eq!(code, 1, "{shown}");
    assert!(shown.contains("Already set up"), "{shown}");
    assert!(shown.contains("the workflow preferences were not saved"), "{shown}");
    assert_eq!(fx.config(), cfg);
}

#[test]
fn menus_still_need_a_typed_yes_for_the_merge_policy() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::new();
    let before = fx.raw_config();
    let pick_mastermind = format!("{DOWN}{ENTER}");
    for (answer, exit, policy) in
        [("y\n", 1, "tui_gate"), ("yes\n", 0, "mastermind_approve")]
    {
        let (code, shown) = fx.gary_on_color_terminal(
            &["config", "--edit"],
            &[
                ("(1 of 6)", ENTER),
                ("(2 of 6)", ENTER),
                ("(3 of 6)", ENTER),
                ("(4 of 6)", &pick_mastermind),
                ("(5 of 6)", ENTER),
                ("(6 of 6)", ENTER),
                (QUESTION, answer),
            ],
        );
        assert_eq!(code, exit, "{answer:?}: {shown}");
        assert_eq!(fx.config().merge_policy, policy);
        if exit == 1 {
            assert_eq!(fx.raw_config(), before);
        }
    }
}

/// A person sees colors. Scripts and agents, which read a pipe, never do.
#[test]
fn reports_have_colors_only_in_a_terminal() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", "evil\x1b[2Jreason");
    let reports: [(&[&str], &str, &str); 9] = [
        (&["index"], "Indexed ", "Code index"),
        (&["plan"], "Overall Progress:", "0 of 0 done"),
        (&["ask", "tasks"], "No tasks recorded.", "No tasks recorded."),
        (&["ask", "locks"], "Active Locks:", "locked by mastermind"),
        (&["ask", "overview"], "Repo Overview:", "0 symbols"),
        (&["config"], "merge_policy:", "Only me"),
        (&["doctor"], "sqlite_quick_check", "Database check"),
        (&["setup", "--dry-run"], "Dry run (no files modified):", "Preview, nothing was changed"),
        (&["map", "--no-open"], "Grand map of ", "design choices"),
    ];
    for (args, plain, rich) in reports {
        let out = fx.gary(args, "");
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        assert!(stdout(&out).contains(plain), "{args:?}: {}", stdout(&out));
        assert!(!stdout(&out).contains("\x1b[0m"), "{args:?}: {:?}", stdout(&out));

        let mut all = vec!["--repo", path_str(fx.repo.path())];
        all.extend(args);
        let (code, shown) =
            fx.on_terminal_type("xterm-256color", env!("CARGO_BIN_EXE_gary"), &all, &[]);
        assert_eq!(code, 0, "{args:?}: {shown}");
        assert!(shown.contains("\x1b[") && shown.contains(rich), "{args:?}: {shown}");
        assert!(!shown.contains("\x1b[2J"), "{args:?} passed on an escape sequence: {shown:?}");
    }
}

/// Redirecting only one of stdin and stdout is refused as well.
#[test]
fn half_a_terminal_is_not_enough() {
    if !pty_available() {
        return;
    }
    let fx = Fixture::new();
    fx.lock("src/api", None, "mastermind", "shared");
    for redirect in ["</dev/null", ">/dev/null"] {
        let script = format!(r#""$0" "$@" {redirect}"#);
        let (gary, repo) = (env!("CARGO_BIN_EXE_gary"), path_str(fx.repo.path()));
        let args = ["-c", &script, gary, "--repo", repo, "unlock", "src/api"];
        let (code, shown) = fx.on_terminal("/bin/sh", &args, &[]);
        assert_eq!(code, 1, "{redirect}: {shown}");
        assert!(shown.contains("Ask a person to run it in a terminal"), "{redirect}: {shown}");
        assert_eq!(fx.locks().len(), 1, "{redirect}");
    }
}
