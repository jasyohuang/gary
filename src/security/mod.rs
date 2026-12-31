//! Security awareness: what the app must protect, the rules workers get, the offline check
//! of the code, and what stops a commit, a submission or a merge.
//!
//! Nothing here sends code, package names or findings anywhere.

#![deny(clippy::print_stdout, clippy::print_stderr)]

pub mod gate;
pub mod guidance;
pub mod overview;
pub mod rules;
pub mod scan;
pub mod store;
pub mod tools;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::util::git;
use crate::worktree;
use rules::Severity;
use scan::Hit;

/// Who found a problem.
pub const BUILT_IN: &str = "gary";
pub const AI_REVIEW: &str = "ai";
pub const OSV: &str = "osv-scanner";
pub const BETTERLEAKS: &str = "betterleaks";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Finding {
    /// Stays the same while the code stays the same, also when it moves within the file.
    pub finding_id: String,
    pub rule_id: String,
    /// [`BUILT_IN`], [`AI_REVIEW`] or the name of another scanner.
    pub source: String,
    pub severity: Severity,
    pub title: String,
    pub why: String,
    pub fix: String,
    /// OWASP Top 10:2025 category, such as "A05". Empty if unknown.
    pub owasp: String,
    pub file_path: String,
    pub line: Option<i64>,
    /// The line of code, with secrets hidden.
    pub snippet: String,
    /// The task that added it, if known.
    pub task_id: Option<String>,
    /// Was already there at the first check of the project.
    pub from_before: bool,
    /// Why a person chose to ignore it.
    pub ignored_reason: Option<String>,
    pub first_seen: i64,
}

impl Finding {
    /// Stops the work, unless a person ignored it.
    pub fn is_blocking(&self) -> bool {
        self.severity == Severity::MustFix && self.ignored_reason.is_none()
    }

    /// One line for an agent. Never contains a secret.
    pub fn for_agent(&self) -> String {
        let how = if self.fix.is_empty() { &self.why } else { &self.fix };
        format!("[{}] {}: {} in {}. {how}", self.finding_id, self.severity.label(), self.title, self.place())
    }

    pub fn place(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.file_path),
            None => self.file_path.clone(),
        }
    }

    fn from_hit(path: &str, nth: usize, hit: &Hit) -> Self {
        Self {
            finding_id: finding_id(&[path, &hit.content_key, &nth.to_string()]),
            rule_id: hit.rule.id.to_string(),
            source: BUILT_IN.to_string(),
            severity: hit.severity,
            title: hit.rule.title.to_string(),
            why: hit.rule.why.to_string(),
            fix: hit.rule.fix.to_string(),
            owasp: hit.rule.owasp.to_string(),
            file_path: path.to_string(),
            line: Some(hit.line as i64),
            snippet: hit.snippet.clone(),
            task_id: None,
            from_before: false,
            ignored_reason: None,
            first_seen: 0,
        }
    }
}

pub(crate) fn finding_id(parts: &[&str]) -> String {
    blake3::hash(parts.join("\0").as_bytes()).to_hex()[..12].to_string()
}

/// The findings of one file. Equal lines are told apart by their order.
fn findings_of(path: &str, hits: &[Hit]) -> Vec<Finding> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    hits.iter()
        .map(|h| {
            let nth = seen.entry(&h.content_key).or_default();
            *nth += 1;
            Finding::from_hit(path, *nth, h)
        })
        .collect()
}

/// Findings in `new` that were not in `old`. Code that only moved, within a file or to another
/// one, is not new.
fn added(old: &[(String, Vec<Hit>)], new: &[(String, Vec<Hit>)]) -> Vec<Finding> {
    let mut known: HashMap<(&str, Severity), usize> = HashMap::new();
    for hit in old.iter().flat_map(|(_, hits)| hits) {
        *known.entry((&hit.content_key, hit.severity)).or_default() += 1;
    }
    let mut out = Vec::new();
    for (path, hits) in new {
        for (finding, hit) in findings_of(path, hits).into_iter().zip(hits) {
            match known.get_mut(&(hit.content_key.as_str(), hit.severity)) {
                Some(left) if *left > 0 => *left -= 1,
                _ => out.push(finding),
            }
        }
    }
    out
}

/// Check what the branch of `task_id` adds, as it is committed now.
pub fn check_task(store: &Store, task_id: &str, branch: &str) -> anyhow::Result<Vec<Finding>> {
    let root = &store.paths.root;
    let recorded = store.get_meta(&worktree::base_branch_key(task_id))?;
    let tip = git::git(root, &["rev-parse", "--verify", &format!("{branch}^{{commit}}")])?;
    let base = worktree::merge_base(root, &tip, recorded.as_deref())?;

    let names = git::git_stdout_exact(root, &["diff", "--name-only", "--no-renames", "-z", &base, &tip])?;
    let paths: Vec<&str> = names.split('\0').filter(|p| !p.is_empty()).collect();
    let old = scan_blobs(root, &base, &paths, scan::scan_file)?;
    let new = scan_blobs(root, &tip, &paths, scan::scan_file)?;

    let mut findings = added(&old, &new);
    findings.extend(only_in_history(root, &base, &tip, &old, &new)?);
    for f in &mut findings {
        f.task_id = Some(task_id.to_string());
    }
    Ok(findings)
}

/// Secrets that one commit of the branch adds and a later one removes. Merging would still put
/// them into the history for good.
fn only_in_history(
    root: &Path,
    base: &str,
    tip: &str,
    old: &[(String, Vec<Hit>)],
    new: &[(String, Vec<Hit>)],
) -> anyhow::Result<Vec<Finding>> {
    let range = format!("{base}..{tip}");
    if git::git(root, &["rev-list", "--count", "--no-merges", &range])?.trim().parse::<usize>()? < 2 {
        return Ok(Vec::new());
    }
    let log = git::git_stdout_exact(
        root,
        &["-c", "core.quotePath=false", "log", "-p", "--no-merges", "--no-color", "--no-ext-diff", "--no-textconv",
          "--no-renames", "--unified=0", "--src-prefix=a/", "--dst-prefix=b/", "--format=%x00", &range],
    )?;
    let known: std::collections::HashSet<&str> =
        old.iter().chain(new).flat_map(|(_, hits)| hits).map(|h| h.content_key.as_str()).collect();
    let mut found: Vec<Finding> = Vec::new();
    for (path, text) in added_text(&log) {
        for hit in scan::scan_secrets(&path, text.as_bytes()) {
            if hit.severity != Severity::MustFix || known.contains(hit.content_key.as_str()) {
                continue;
            }
            let id = finding_id(&["history", &path, &hit.content_key]);
            if found.iter().any(|f| f.finding_id == id) {
                continue;
            }
            found.push(Finding {
                finding_id: id,
                line: None,
                title: format!("{}, in an earlier commit of this task", hit.rule.title),
                why: "It was removed later, but merging would keep it in the git history for good.".to_string(),
                fix: format!(
                    "Replace the task's commits with one clean commit: `git reset --soft {}`, then commit again. \
                     If the secret is real, change it.",
                    &base[..base.len().min(12)]
                ),
                ..Finding::from_hit(&path, 1, &hit)
            });
        }
    }
    Ok(found)
}

/// The lines each commit adds, joined per commit and file.
fn added_text(log: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_hunk = false;
    for line in log.lines() {
        if line.starts_with("diff --git ") || line.starts_with('\0') {
            in_hunk = false;
        } else if line.starts_with("@@ ") {
            in_hunk = true;
        } else if !in_hunk && let Some(path) = line.strip_prefix("+++ ") {
            let path = path.trim_end_matches('\t').trim_matches('"');
            out.push((path.strip_prefix("b/").unwrap_or(path).to_string(), String::new()));
        } else if in_hunk
            && let Some(text) = line.strip_prefix('+')
            && let Some((_, all)) = out.last_mut()
        {
            all.push_str(text);
            all.push('\n');
        }
    }
    out
}

/// Check the files `paths` as they are in `commit` ("" for what is staged).
fn scan_blobs(
    dir: &Path,
    commit: &str,
    paths: &[&str],
    check: fn(&str, &[u8]) -> Vec<Hit>,
) -> anyhow::Result<Vec<(String, Vec<Hit>)>> {
    // Names with a line break cannot be asked for in this way, and are left out.
    let paths: Vec<&str> = paths.iter().copied().filter(|p| !p.contains('\n')).collect();
    let specs: Vec<String> = paths.iter().map(|p| format!("{commit}:{p}")).collect();
    let mut out = Vec::new();
    for (path, content) in paths.iter().zip(read_blobs(dir, &specs)?) {
        if let Some(content) = content {
            let hits = check(path, &content);
            if !hits.is_empty() {
                out.push((path.to_string(), hits));
            }
        }
    }
    Ok(out)
}

/// The content behind each `<commit>:<path>`; `None` where there is no such file.
fn read_blobs(dir: &Path, specs: &[String]) -> anyhow::Result<Vec<Option<Vec<u8>>>> {
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to run git cat-file")?;
    let mut stdin = child.stdin.take().context("no input for git cat-file")?;
    let request = specs.join("\n") + "\n";
    // Written from another thread, because git answers while it is still being asked.
    let writer = std::thread::spawn(move || stdin.write_all(request.as_bytes()));
    let mut all = Vec::new();
    child.stdout.take().context("no output from git cat-file")?.read_to_end(&mut all)?;
    let _ = writer.join();
    if !child.wait()?.success() {
        bail!("git cat-file failed in {}", dir.display());
    }

    let mut out = Vec::with_capacity(specs.len());
    let mut at = 0;
    for _ in specs {
        let Some(end) = all[at..].iter().position(|b| *b == b'\n').map(|i| at + i) else {
            bail!("git cat-file answered less than it was asked");
        };
        let header = String::from_utf8_lossy(&all[at..end]).into_owned();
        at = end + 1;
        let mut words = header.rsplitn(3, ' ');
        let size = words.next().and_then(|s| s.parse::<usize>().ok());
        let kind = words.next().unwrap_or("");
        match size {
            Some(size) if matches!(kind, "blob" | "tree" | "commit" | "tag") => {
                let content = all.get(at..at + size).context("git cat-file answer was cut off")?;
                out.push((kind == "blob").then(|| content.to_vec()));
                at += size + 1;
            }
            _ => out.push(None),
        }
    }
    Ok(out)
}

/// Passwords and keys that the staged version of `files` adds.
pub fn check_staged(dir: &Path, files: &[String]) -> anyhow::Result<Vec<Finding>> {
    let paths: Vec<&str> = files.iter().map(String::as_str).collect();
    let new = scan_blobs(dir, "", &paths, scan::scan_secrets)?;
    if new.is_empty() {
        return Ok(Vec::new());
    }
    let old = scan_blobs(dir, "HEAD", &paths, scan::scan_secrets)?;
    Ok(added(&old, &new))
}

#[derive(Default)]
pub struct ProjectCheck {
    pub findings: Vec<Finding>,
    pub files: usize,
    pub languages: Vec<String>,
    /// Languages in the project that the check cannot read.
    pub unread: Vec<String>,
}

/// Check every file that git tracks or would track, as it is on disk.
pub fn check_project(root: &Path) -> anyhow::Result<ProjectCheck> {
    let list = |args: &[&str]| -> anyhow::Result<Vec<String>> {
        let out = git::git_stdout_exact(root, args)?;
        Ok(out.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
    };
    let tracked = list(&["ls-files", "-z"])?;
    let untracked = list(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut paths: Vec<(String, bool)> = tracked.into_iter().map(|p| (p, true)).collect();
    paths.extend(untracked.into_iter().map(|p| (p, false)));
    paths.dedup();

    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    let chunk = paths.len().div_ceil(threads).max(1);
    let results: Vec<ProjectCheck> = std::thread::scope(|s| {
        let workers: Vec<_> = paths
            .chunks(chunk)
            .map(|part| s.spawn(move || check_files(root, part)))
            .collect();
        workers.into_iter().filter_map(|w| w.join().ok()).collect()
    });

    let mut all = ProjectCheck::default();
    for part in results {
        all.findings.extend(part.findings);
        all.files += part.files;
        all.languages.extend(part.languages);
        all.unread.extend(part.unread);
    }
    for names in [&mut all.languages, &mut all.unread] {
        names.sort();
        names.dedup();
    }
    Ok(all)
}

/// Common languages that the check cannot read, by file ending.
fn unread_language(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1 {
        "php" => "PHP",
        "rb" => "Ruby",
        "cs" => "C#",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "dart" => "Dart",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "scala" => "Scala",
        "ex" | "exs" => "Elixir",
        "sol" => "Solidity",
        _ => return None,
    })
}

fn check_files(root: &Path, paths: &[(String, bool)]) -> ProjectCheck {
    let mut out = ProjectCheck::default();
    for (path, tracked) in paths {
        let full = root.join(path);
        let readable = std::fs::symlink_metadata(&full)
            .is_ok_and(|m| m.is_file() && m.len() <= scan::MAX_FILE_BYTES as u64);
        let Some(content) = readable.then(|| std::fs::read(&full).ok()).flatten() else { continue };
        out.files += 1;
        if let Some(lang) = crate::graph::languages::detect_language(Path::new(path)) {
            out.languages.push(lang.as_str().to_string());
        }
        out.unread.extend(unread_language(path).map(String::from));
        let mut hits = scan::scan_file(path, &content);
        if !tracked {
            for h in hits.iter_mut().filter(|h| h.rule.id == rules::ENV_FILE.id) {
                h.rule = &rules::ENV_NOT_IGNORED;
                h.severity = rules::ENV_NOT_IGNORED.severity;
            }
        }
        out.findings.extend(findings_of(path, &hits));
    }
    out
}

#[cfg(test)]
mod tests;
