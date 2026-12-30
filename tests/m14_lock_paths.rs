//! Lock enforcement and `changed_files` for renamed, moved and non-ASCII paths.
//!
//! Names are limited to what macOS, Windows and Linux can all create, except where a
//! test is gated. Accents use the precomposed (NFC) form, which git also stores on macOS.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::store::{Store, StoreMode};
use gary::worktree;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

const CAFE: &str = "src/caf\u{e9}.rs";
const JAPANESE: &str = "src/\u{65e5}\u{672c}\u{8a9e}.rs";
const SPACED: &str = "src/two words.rs";

/// Points Gary and git at temporary state, and restores the variables on drop so that one
/// failing test does not affect the others.
struct IsolatedEnv {
    previous: Vec<(&'static str, Option<OsString>)>,
    _dir: TempDir,
    _guard: MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("env tempdir");
        let gitconfig = dir.path().join("gitconfig");
        std::fs::write(&gitconfig, "").unwrap();
        let mut previous = Vec::new();
        for (key, value) in [
            ("GARY_DATA_DIR", dir.path().join("data")),
            ("GARY_HOME_DIR", dir.path().join("home")),
            // A global core.hooksPath would redirect the hook these tests install.
            ("GIT_CONFIG_GLOBAL", gitconfig),
        ] {
            previous.push((key, std::env::var_os(key)));
            // SAFETY: serialized by ENV_LOCK across tests in this binary.
            unsafe { std::env::set_var(key, value) };
        }
        Self {
            previous,
            _dir: dir,
            _guard: guard,
        }
    }
}

impl Drop for IsolatedEnv {
    fn drop(&mut self) {
        for (key, value) in self.previous.drain(..) {
            // SAFETY: ENV_LOCK is still held; fields drop after this body.
            unsafe {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn git_output(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_output(dir, args);
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, file: &str, content: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// A repository with a claimed task worktree on `gary/T001` and the real hook installed.
struct Fixture {
    root: PathBuf,
    wt: PathBuf,
    base: Option<String>,
    _repo: TempDir,
    _env: IsolatedEnv,
}

impl Fixture {
    fn new(files: &[&str], locks: &[&str]) -> Self {
        let env = IsolatedEnv::new();
        let repo = tempfile::tempdir().expect("repo tempdir");
        git(repo.path(), &["init"]);
        for (key, value) in [
            ("user.name", "Gary Test"),
            ("user.email", "gary@example.com"),
            ("commit.gpgsign", "false"),
            // Git's defaults, pinned: these are the settings that used to hide paths.
            ("diff.renames", "true"),
            ("core.quotePath", "true"),
        ] {
            git(repo.path(), &["config", key, value]);
        }
        for file in files {
            // Distinct content per file, so that rename detection pairs the right ones.
            write(repo.path(), file, &format!("// original content of {file}\n"));
        }
        git(repo.path(), &["add", "-A"]);
        git(repo.path(), &["commit", "-m", "init"]);

        let mut store = Store::init(repo.path(), StoreMode::Global).expect("init store");
        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w1", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        sessions::register(&mut store, "w1", Role::Worker, "sonnet", false).unwrap();
        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "paths".into(),
                ..Default::default()
            }],
            locks
                .iter()
                .map(|module| LockInput {
                    module_path: (*module).into(),
                    reason: "frozen".into(),
                    task_id: None,
                    expires_in_minutes: None,
                })
                .collect(),
        )
        .unwrap();
        let claimed = tasks::claim_task(&mut store, "w1", Some("T001")).unwrap();
        assert_eq!(claimed.branch, "gary/T001");
        assert_eq!(
            claimed.base_branch.as_deref(),
            Some(git(repo.path(), &["symbolic-ref", "--short", "HEAD"]).as_str())
        );
        // claim_task installs current_exe() (this test binary), so point the hook back at gary.
        worktree::install_hook_with_bin(&store.paths, Path::new(env!("CARGO_BIN_EXE_gary")))
            .expect("install hook");

        Self {
            root: store.paths.root.clone(),
            wt: PathBuf::from(claimed.worktree_path),
            base: claimed.base_branch,
            _repo: repo,
            _env: env,
        }
    }

    /// Commit what is staged and require the hook to reject it because of `locked_file`.
    /// Resets the worktree afterwards so that a test can try several changes.
    fn assert_blocked(&self, locked_file: &str) {
        let before = git(&self.wt, &["rev-parse", "HEAD"]);
        let out = git_output(&self.wt, &["commit", "-m", "touch locked"]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "commit touching locked {locked_file} was allowed"
        );
        assert!(
            stderr.contains(&format!("GARY: {locked_file} is locked")),
            "stderr={stderr}"
        );
        assert_eq!(before, git(&self.wt, &["rev-parse", "HEAD"]));
        git(&self.wt, &["reset", "--hard", "HEAD"]);
    }

    fn assert_commits(&self) {
        let before = git(&self.wt, &["rev-parse", "HEAD"]);
        git(&self.wt, &["commit", "-m", "touch unlocked"]);
        assert_ne!(before, git(&self.wt, &["rev-parse", "HEAD"]));
    }

    fn changed(&self) -> Vec<String> {
        worktree::changed_files(&self.wt, &self.root, "gary/T001", self.base.as_deref()).unwrap()
    }
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(ToString::to_string).collect();
    names.sort();
    names
}

#[test]
fn renaming_a_locked_file_is_blocked() {
    let f = Fixture::new(&["src/shared.rs", "src/a.rs"], &["src/shared.rs"]);
    git(&f.wt, &["mv", "src/shared.rs", "src/renamed.rs"]);
    f.assert_blocked("src/shared.rs");
}

#[test]
fn moving_a_file_out_of_a_locked_folder_is_blocked() {
    let f = Fixture::new(&["src/api/v1.rs", "src/a.rs"], &["src/api"]);
    git(&f.wt, &["mv", "src/api/v1.rs", "src/v1.rs"]);
    f.assert_blocked("src/api/v1.rs");
}

#[test]
fn moving_a_file_into_a_locked_folder_is_blocked() {
    let f = Fixture::new(&["src/api/v1.rs", "src/a.rs"], &["src/api"]);
    git(&f.wt, &["mv", "src/a.rs", "src/api/a.rs"]);
    f.assert_blocked("src/api/a.rs");
}

#[test]
fn deleting_a_locked_file_is_blocked() {
    let f = Fixture::new(&["src/shared.rs", CAFE], &["src/shared.rs", CAFE]);
    for file in ["src/shared.rs", CAFE] {
        git(&f.wt, &["rm", file]);
        f.assert_blocked(file);
    }
}

fn assert_locked_name_is_blocked(name: &str) {
    let f = Fixture::new(&[name, "src/a.rs"], &[name]);
    write(&f.wt, name, "// edited\n");
    git(&f.wt, &["add", "-A"]);
    f.assert_blocked(name);

    git(&f.wt, &["mv", name, "src/plain.rs"]);
    f.assert_blocked(name);
}

#[test]
fn locked_name_with_accents_is_blocked() {
    assert_locked_name_is_blocked(CAFE);
}

#[test]
fn locked_name_with_non_latin_characters_is_blocked() {
    assert_locked_name_is_blocked(JAPANESE);
}

#[test]
fn locked_name_with_inner_spaces_is_blocked() {
    assert_locked_name_is_blocked(SPACED);
}

#[test]
fn unlocked_files_still_commit() {
    let names = ["src/a.rs", CAFE, JAPANESE, SPACED];
    let f = Fixture::new(
        &[&names[..], &["src/shared.rs"]].concat(),
        &["src/shared.rs"],
    );
    for name in names {
        write(&f.wt, name, "// edited\n");
        git(&f.wt, &["add", "-A"]);
        f.assert_commits();
    }
    git(&f.wt, &["mv", CAFE, "src/th\u{e9}.rs"]);
    f.assert_commits();
    git(&f.wt, &["rm", JAPANESE]);
    f.assert_commits();
}

/// Staged through the index, because APFS and NTFS cannot hold a file with such a name.
/// Gated because Git for Windows does not promise to keep arbitrary bytes in paths.
#[cfg(unix)]
#[test]
fn non_utf8_name_in_a_locked_folder_is_blocked() {
    use std::io::Write;
    use std::process::Stdio;

    let f = Fixture::new(&["src/api/v1.rs"], &["src/api"]);
    let blob = git(&f.wt, &["rev-parse", "HEAD:src/api/v1.rs"]);
    let mut child = Command::new("git")
        .current_dir(&f.wt)
        .args(["update-index", "-z", "--index-info"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut record = format!("100644 {blob}\t").into_bytes();
    record.extend_from_slice(b"src/api/bad\xff.rs\0");
    child.stdin.take().unwrap().write_all(&record).unwrap();
    assert!(child.wait().unwrap().success());

    f.assert_blocked("src/api/bad\u{fffd}.rs");
}

#[test]
fn hook_fails_when_staged_files_cannot_be_listed() {
    let f = Fixture::new(&["src/a.rs"], &[]);
    let broken_index = f.root.join("broken-index");
    std::fs::write(&broken_index, "not a git index").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gary"))
        .current_dir(&f.wt)
        .env("GIT_INDEX_FILE", &broken_index)
        .args(["hook", "pre-commit"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr={stderr}");
    assert!(stderr.contains("GARY pre-commit hook error"), "stderr={stderr}");
}

#[test]
fn changed_files_reports_both_sides_of_committed_and_staged_renames() {
    let f = Fixture::new(&["src/old.rs", CAFE, SPACED], &[]);
    let expected = sorted(&["src/old.rs", "src/new.rs", CAFE, JAPANESE]);
    git(&f.wt, &["mv", "src/old.rs", "src/new.rs"]);
    git(&f.wt, &["mv", CAFE, JAPANESE]);
    assert_eq!(f.changed(), expected, "staged");
    f.assert_commits();
    assert_eq!(f.changed(), expected, "committed");
}

#[test]
fn changed_files_reports_exact_names_for_every_kind_of_change() {
    // A leading space is valid on all three systems; Windows drops trailing ones.
    let f = Fixture::new(&[" lead.rs", CAFE, SPACED, "src/a.rs"], &[]);

    // Unstaged. " lead.rs" sorts first, so it is the first status record.
    let names = [" lead.rs", CAFE, SPACED];
    for name in names {
        write(&f.wt, name, "// edited\n");
    }
    assert_eq!(f.changed(), sorted(&names), "unstaged");
    git(&f.wt, &["add", "-A"]);
    assert_eq!(f.changed(), sorted(&names), "staged");
    f.assert_commits();
    assert_eq!(f.changed(), sorted(&names), "committed");

    let untracked = [" new.rs", JAPANESE, "src/three small words.rs"];
    for name in untracked {
        write(&f.wt, name, "// new\n");
    }
    assert_eq!(
        f.changed(),
        sorted(&[&names[..], &untracked[..]].concat()),
        "untracked"
    );
}

/// Windows forbids these characters in file names.
#[cfg(unix)]
#[test]
fn changed_files_keeps_arrows_quotes_newlines_and_trailing_spaces() {
    let f = Fixture::new(&["src/a.rs"], &[]);
    let names = ["src/a -> b.rs", "src/\"q\".rs", "src/new\nline.rs", "src/trail "];
    for name in names {
        write(&f.wt, name, "// new\n");
    }
    assert_eq!(f.changed(), sorted(&names), "untracked");
    git(&f.wt, &["add", "-A"]);
    assert_eq!(f.changed(), sorted(&names), "staged");
    f.assert_commits();
    assert_eq!(f.changed(), sorted(&names), "committed");
}

/// Both sides change `src/a.rs`, and the main branch also changes the locked file, as an
/// approved task may once its lock allows it. Returns the name of the main branch.
fn diverge(f: &Fixture) -> String {
    write(&f.wt, "src/a.rs", "// from the task\n");
    git(&f.wt, &["add", "-A"]);
    f.assert_commits();
    write(&f.root, "src/a.rs", "// from main\n");
    write(&f.root, "src/shared.rs", "// approved change\n");
    git(&f.root, &["commit", "-am", "approved work"]);
    git(&f.root, &["symbolic-ref", "--short", "HEAD"])
}

fn start_conflicting_merge(f: &Fixture, branch: &str) {
    assert!(!git_output(&f.wt, &["merge", "--no-edit", branch]).status.success());
    write(&f.wt, "src/a.rs", "// both\n");
    git(&f.wt, &["add", "-A"]);
}

#[test]
fn bringing_in_approved_changes_to_a_locked_file_is_allowed() {
    let f = Fixture::new(&["src/shared.rs", "src/a.rs"], &["src/shared.rs"]);
    let main = diverge(&f);
    start_conflicting_merge(&f, &main);
    f.assert_commits();
    // Only the task's own change is left for review.
    assert_eq!(f.changed(), ["src/a.rs"]);
}

#[test]
fn a_merge_cannot_change_or_undo_a_locked_file() {
    let f = Fixture::new(&["src/shared.rs", "src/a.rs"], &["src/shared.rs"]);
    let main = diverge(&f);

    start_conflicting_merge(&f, &main);
    write(&f.wt, "src/shared.rs", "// sneaked in\n");
    git(&f.wt, &["add", "-A"]);
    f.assert_blocked("src/shared.rs");

    start_conflicting_merge(&f, &main);
    git(&f.wt, &["checkout", "HEAD", "--", "src/shared.rs"]);
    f.assert_blocked("src/shared.rs");
}

#[test]
fn merging_another_branch_does_not_get_around_locks() {
    let f = Fixture::new(&["src/shared.rs", "src/a.rs"], &["src/shared.rs"]);
    let main = diverge(&f);
    git(&f.root, &["branch", "side"]);
    git(&f.root, &["reset", "--hard", &format!("{main}~1")]);
    start_conflicting_merge(&f, "side");
    f.assert_blocked("src/shared.rs");
}
