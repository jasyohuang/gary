#![deny(clippy::print_stdout, clippy::print_stderr)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use rusqlite::{Connection, OptionalExtension};
use tempfile::NamedTempFile;

use crate::store::{ProjectPaths, Store, paths};
use crate::util::git::{git, git_raw, git_stdout_exact};

const PRE_COMMIT_TEMPLATE: &str = include_str!("../../assets/hooks/pre-commit.sh");
const HOOK_MARKER: &str = "# gary-hook";

/// Validate a task ID: `^[A-Za-z0-9_-]{1,40}$`.
pub fn validate_task_id(task_id: &str) -> anyhow::Result<()> {
    if task_id.is_empty() || task_id.len() > 40 {
        bail!("invalid task_id '{task_id}': must be 1..=40 characters");
    }
    if !task_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        bail!("invalid task_id '{task_id}': only [A-Za-z0-9_-] allowed");
    }
    Ok(())
}

/// `meta` key holding the branch that was checked out when `gary/<task_id>` was created.
pub fn base_branch_key(task_id: &str) -> String {
    format!("base_branch:{task_id}")
}

/// Name of the branch checked out in `root`, or `None` if `HEAD` is detached. The full ref
/// is read because git's short names change when a tag has the same name.
pub fn checked_out_branch(root: &Path) -> anyhow::Result<Option<String>> {
    let out = git_raw(root, &["symbolic-ref", "--quiet", "HEAD"])?;
    match out.status.code() {
        Some(0) => {
            let full = String::from_utf8_lossy(&out.stdout);
            let full = full.trim_end_matches(['\r', '\n']);
            Ok(Some(full.strip_prefix("refs/heads/").unwrap_or(full).to_string()))
        }
        // With --quiet, exit code 1 means exactly "HEAD is not a symbolic ref".
        Some(1) => Ok(None),
        _ => bail!(
            "failed to read the branch checked out in {}: {}",
            root.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    }
}

/// Store `base` as the base branch of `task_id`; `None` removes a record left behind by an
/// earlier, since deleted, task branch.
fn record_base_branch(paths: &ProjectPaths, task_id: &str, base: Option<&str>) -> anyhow::Result<()> {
    let conn = Store::open_secondary_conn(paths)?;
    let key = base_branch_key(task_id);
    match base {
        Some(name) => conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key.as_str(), name],
        ),
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [key.as_str()]),
    }
    .with_context(|| format!("failed to record the base branch of task '{task_id}'"))?;
    Ok(())
}

/// Ensure a linked git worktree exists for `task_id` at `<worktrees_dir>/<task_id>`
/// on branch `gary/<task_id>`. Returns `(worktree_path, branch_name)`. When the task branch
/// is created, the branch checked out in the main checkout is recorded as its merge target.
pub fn ensure_worktree(paths: &ProjectPaths, task_id: &str) -> anyhow::Result<(PathBuf, String)> {
    validate_task_id(task_id)?;
    let branch = format!("gary/{task_id}");
    let wt_path = paths.worktrees_dir.join(task_id);
    fs::create_dir_all(&paths.worktrees_dir)?;

    if wt_path.exists() {
        let canon_wt = paths::canonicalize_clean(&wt_path).unwrap_or_else(|_| wt_path.clone());
        let registered = list_registered_worktrees(&paths.root)?;
        if registered.iter().any(|p| p == &canon_wt) {
            return Ok((wt_path, branch));
        }
    }

    let ref_name = format!("refs/heads/{branch}");
    let branch_exists = git_raw(&paths.root, &["show-ref", "--verify", "--quiet", &ref_name])?
        .status
        .success();

    let wt_str = wt_path.to_string_lossy().into_owned();
    if branch_exists {
        git(&paths.root, &["worktree", "add", &wt_str, &branch])?;
    } else {
        // Resolve the commit from the recorded branch, not from HEAD, so that a checkout
        // in between cannot start the task from another branch than the recorded one.
        let base = checked_out_branch(&paths.root)?;
        let start_ref = base
            .as_ref()
            .map_or_else(|| "HEAD".to_string(), |name| format!("refs/heads/{name}"));
        let start = git(&paths.root, &["rev-parse", "--verify", &format!("{start_ref}^{{commit}}")])?;
        // Recorded first: a task branch without a record could be merged anywhere, while a
        // record without a branch is replaced on the next attempt.
        record_base_branch(paths, task_id, base.as_deref())?;
        git(&paths.root, &["worktree", "add", "-b", &branch, &wt_str, &start])?;
    }

    Ok((wt_path, branch))
}

fn list_registered_worktrees(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let out = git(root, &["worktree", "list", "--porcelain"])?;
    let mut paths = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("worktree ") {
            let p = PathBuf::from(rest.trim());
            paths.push(paths::canonicalize_clean(&p).unwrap_or(p));
        }
    }
    Ok(paths)
}

/// Compute the commit that a task's changes are compared with: the merge-base of `branch` and
/// the `recorded` base branch. Without a record, or if that branch no longer exists, the
/// `HEAD` of the main checkout takes its place.
pub fn merge_base(root: &Path, branch: &str, recorded: Option<&str>) -> anyhow::Result<String> {
    if let Some(name) = recorded
        // The full ref, because a tag can have the same name as the branch.
        && let Ok(mb) = git(root, &["merge-base", &format!("refs/heads/{name}"), branch])
        && !mb.trim().is_empty()
    {
        return Ok(mb.trim().to_string());
    }
    if let Ok(mb) = git(root, &["merge-base", "HEAD", branch])
        && !mb.trim().is_empty()
    {
        return Ok(mb.trim().to_string());
    }
    git(root, &["rev-parse", "HEAD"])
}

/// Run a git command that was given `-z` and split its output on NUL. Without `-z`, git
/// quotes and escapes non-ASCII names, so they would match neither locks nor real files.
/// Records are never trimmed, because spaces and newlines are legal in file names.
///
/// Names that are not valid UTF-8 are kept, with each invalid sequence replaced by U+FFFD.
/// Locks are stored as UTF-8 text, so a lock cannot spell such a name exactly, but locks on
/// its parent folders still match. Dropping the name would let it bypass those locks, and
/// failing would block every commit that contains one.
fn git_records_z(dir: &Path, args: &[&str]) -> anyhow::Result<Vec<String>> {
    Ok(git_stdout_exact(dir, args)?
        .split('\0')
        .filter(|record| !record.is_empty())
        .map(ToString::to_string)
        .collect())
}

/// Return the exact paths staged in `wt`. A rename is listed as both its old and new path,
/// so that moving a file away from a lock is visible.
pub fn staged_files(wt: &Path) -> anyhow::Result<Vec<String>> {
    git_records_z(wt, &["diff", "--cached", "--name-only", "--no-renames", "-z"])
}

/// The staged files in `wt` that are the task's own changes. While `task_id` is merging in
/// the branch it started from, files taken over unchanged from that branch are left out:
/// they were approved there already, so a lock on them must not block the merge.
/// A merge of any other branch gets no such exception.
pub fn staged_own_files(wt: &Path, conn: &Connection, task_id: &str) -> anyhow::Result<Vec<String>> {
    let staged = staged_files(wt)?;
    let merging = git_raw(wt, &["rev-parse", "--quiet", "--verify", "MERGE_HEAD^{commit}"])?;
    if !merging.status.success() {
        return Ok(staged);
    }
    let base: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [base_branch_key(task_id)], |r| r.get(0))
        .optional()?;
    let Some(base) = base else {
        return Ok(staged);
    };
    let base_ref = format!("refs/heads/{base}");
    let from_base = git_raw(wt, &["merge-base", "--is-ancestor", "MERGE_HEAD", &base_ref])?;
    if !from_base.status.success() {
        return Ok(staged);
    }
    let merge_base = git(wt, &["merge-base", "HEAD", "MERGE_HEAD"])?;
    let names = ["diff", "--name-only", "--no-renames", "-z"];
    let theirs = git_records_z(wt, &[&names[..], &[&merge_base, "MERGE_HEAD"]].concat())?;
    // A file the other side changed counts when the result is not theirs, even if it is not
    // staged: keeping the task's old copy would silently undo an approved change.
    let candidates: BTreeSet<String> = staged.into_iter().chain(theirs).collect();
    let differs = git_records_z(wt, &[&names[..], &["--cached", "MERGE_HEAD"]].concat())?;
    Ok(differs.into_iter().filter(|f| candidates.contains(f)).collect())
}

/// Return the deduplicated, sorted list of changed files in `wt` (committed on the
/// branch since [`merge_base`], staged/unstaged, and untracked). Names are exact, and a rename
/// is listed as both its old and new path.
pub fn changed_files(
    wt: &Path,
    root: &Path,
    branch: &str,
    recorded: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    if !wt.exists() {
        return Ok(Vec::new());
    }
    let mut files = BTreeSet::new();
    let base = merge_base(root, branch, recorded)?;

    let range = format!("{base}..HEAD");
    if let Ok(committed) = git_records_z(wt, &["diff", "--name-only", "--no-renames", "-z", &range]) {
        files.extend(committed);
    }

    if let Ok(status) = git_records_z(wt, &["status", "--porcelain", "--no-renames", "-z"]) {
        // Each record is "XY <path>"; --no-renames rules out the extra old-path record.
        files.extend(
            status
                .iter()
                .filter_map(|record| record.get(3..))
                .map(ToString::to_string),
        );
    }

    if let Ok(untracked) = git_records_z(wt, &["ls-files", "--others", "--exclude-standard", "-z"]) {
        files.extend(untracked);
    }

    Ok(files.into_iter().collect())
}

/// Extract full diff text of `wt` against its [`merge_base`].
pub fn diff_text(
    wt: &Path,
    root: &Path,
    branch: &str,
    recorded: Option<&str>,
) -> anyhow::Result<String> {
    if !wt.exists() {
        return Ok(String::new());
    }
    let base = merge_base(root, branch, recorded)?;
    git_stdout_exact(wt, &["diff", &base])
}

/// Extract `git diff --stat` of `wt` against its [`merge_base`].
pub fn diff_stat(
    wt: &Path,
    root: &Path,
    branch: &str,
    recorded: Option<&str>,
) -> anyhow::Result<String> {
    if !wt.exists() {
        return Ok(String::new());
    }
    let base = merge_base(root, branch, recorded)?;
    git(wt, &["diff", "--stat", &base])
}

/// Return `true` if `wt` has any staged, unstaged, or untracked changes.
pub fn is_dirty(wt: &Path) -> anyhow::Result<bool> {
    if !wt.exists() {
        return Ok(false);
    }
    let status = git(wt, &["status", "--porcelain"])?;
    Ok(!status.trim().is_empty())
}

/// Stage all changes in `wt` and commit them (triggers the pre-commit hook).
pub fn commit_all(wt: &Path, msg: &str) -> anyhow::Result<()> {
    git(wt, &["add", "-A"])?;
    git(wt, &["commit", "-m", msg])?;
    Ok(())
}

/// Stash all dirty/untracked edits in `wt` cleanly.
pub fn stash(wt: &Path, msg: &str) -> anyhow::Result<()> {
    if is_dirty(wt)? {
        git(wt, &["stash", "push", "-u", "-m", msg])?;
    }
    Ok(())
}

/// Merge `branch` into the branch checked out in the main checkout using `--no-ff`.
/// Refuses, changing nothing, if that is not the `recorded` base branch or if tracked files
/// are dirty, and aborts on conflict. Without a record it merges into whatever is checked out.
pub fn merge_task_branch(
    paths: &ProjectPaths,
    branch: &str,
    recorded: Option<&str>,
) -> anyhow::Result<()> {
    let current = checked_out_branch(&paths.root)?;
    let target = current
        .as_ref()
        .map_or_else(|| "a detached HEAD".to_string(), |name| format!("'{name}'"));
    if let Some(expected) = recorded
        && current.as_deref() != Some(expected)
    {
        bail!(
            "{branch} was started from branch '{expected}', but {} is on {target}; \
             nothing was merged. Check out '{expected}' there, then approve again",
            paths.root.display()
        );
    }

    let dirty = git(&paths.root, &["status", "--porcelain", "--untracked-files=no"])?;
    if !dirty.trim().is_empty() {
        bail!(
            "the main checkout (on {target}) has uncommitted tracked changes; \
             commit or stash before merging"
        );
    }

    let out = git_raw(&paths.root, &["merge", "--no-ff", "--no-edit", branch])?;
    if !out.status.success() {
        let conflicts = git(&paths.root, &["diff", "--name-only", "--diff-filter=U"])
            .unwrap_or_default();
        let _ = git(&paths.root, &["merge", "--abort"]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if conflicts.trim().is_empty() {
            bail!("git merge --no-ff {branch} into {target} failed: {}", stderr.trim());
        } else {
            bail!(
                "merge conflict on {branch} into {target}; aborted. Conflicting files:\n{}",
                conflicts.trim()
            );
        }
    }
    Ok(())
}

/// Remove the worktree checkout at `wt_path` while preserving the git branch.
pub fn remove_worktree(paths: &ProjectPaths, wt_path: &Path) -> anyhow::Result<()> {
    if wt_path.exists() {
        let wt_str = wt_path.to_string_lossy().into_owned();
        git(&paths.root, &["worktree", "remove", "--force", &wt_str])?;
    }
    Ok(())
}

/// Return the absolute path to the repository's hooks directory (`core.hooksPath` aware).
pub fn hooks_dir(root: &Path) -> anyhow::Result<PathBuf> {
    let s = git(root, &["rev-parse", "--path-format=absolute", "--git-path", "hooks"])?;
    Ok(PathBuf::from(s))
}

/// Install the G.A.R.Y. pre-commit hook pointing at the current executable.
pub fn install_hook(paths: &ProjectPaths) -> anyhow::Result<PathBuf> {
    let exe_raw = std::env::current_exe().context("failed to determine current executable path")?;
    let exe = paths::canonicalize_clean(&exe_raw)
        .context("failed to canonicalize current executable path")?;
    install_hook_with_bin(paths, &exe)
}

/// Install the G.A.R.Y. pre-commit hook pointing at `bin_path` (idempotent; chains any
/// pre-existing non-G.A.R.Y. hook to `pre-commit.gary-chained`).
pub fn install_hook_with_bin(paths: &ProjectPaths, bin_path: &Path) -> anyhow::Result<PathBuf> {
    let dir = hooks_dir(&paths.root)?;
    fs::create_dir_all(&dir)?;
    let hook_path = dir.join("pre-commit");

    if hook_path.exists() {
        let existing = fs::read_to_string(&hook_path).unwrap_or_default();
        if !existing.contains(HOOK_MARKER) {
            let chained = dir.join("pre-commit.gary-chained");
            if !chained.exists() {
                fs::rename(&hook_path, &chained).with_context(|| {
                    format!(
                        "failed to chain existing pre-commit hook to {}",
                        chained.display()
                    )
                })?;
            }
        }
    }

    let bin_posix = format_hook_bin_path(bin_path);
    let rendered = PRE_COMMIT_TEMPLATE
        .replace("\r\n", "\n")
        .replace("__GARY_BIN__", &bin_posix);
    if hook_path.exists()
        && let Ok(cur) = fs::read_to_string(&hook_path)
        && cur == rendered
    {
        return Ok(hook_path);
    }

    let mut tmp = NamedTempFile::new_in(&dir)?;
    use std::io::Write;
    tmp.write_all(rendered.as_bytes())?;
    tmp.flush()?;
    let persisted = tmp.persist(&hook_path).map_err(|e| e.error)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = persisted.metadata()?.permissions();
        perms.set_mode(0o755);
        persisted.set_permissions(perms)?;
    }
    let _ = persisted;

    Ok(hook_path)
}

fn format_hook_bin_path(path: &Path) -> String {
    paths::strip_windows_verbatim(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::format_hook_bin_path;
    use std::path::Path;

    #[test]
    fn hook_bin_path_normalizes_windows_verbatim_and_backslashes() {
        assert_eq!(
            format_hook_bin_path(Path::new("/usr/local/bin/gary")),
            "/usr/local/bin/gary"
        );
        assert_eq!(
            format_hook_bin_path(Path::new(r"\\?\C:\Users\dev\.local\bin\gary.exe")),
            "C:/Users/dev/.local/bin/gary.exe"
        );
        assert_eq!(
            format_hook_bin_path(Path::new(r"\\?\UNC\server\share\gary.exe")),
            "//server/share/gary.exe"
        );
    }
}
