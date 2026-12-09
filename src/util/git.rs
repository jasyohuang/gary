use anyhow::{Context, bail};
use std::path::Path;
use std::process::{Command, Output};

/// Run `git` in `dir` with `args` and return trimmed stdout on success, or an
/// error containing stderr on failure.
pub fn git(dir: &Path, args: &[&str]) -> anyhow::Result<String> {
    let output = git_raw(dir, args)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        bail!(
            "git {} failed (exit {:?}) in {}: {}{}",
            args.join(" "),
            output.status.code(),
            dir.display(),
            stderr.trim(),
            if stderr.trim().is_empty() && !stdout.trim().is_empty() {
                stdout.trim()
            } else {
                ""
            }
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_string())
}

/// Run `git` in `dir` without trimming trailing newlines inside stdout (preserves
/// full diff content, only normalizes via lossy UTF-8).
pub fn git_stdout_exact(dir: &Path, args: &[&str]) -> anyhow::Result<String> {
    let output = git_raw(dir, args)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "git {} failed (exit {:?}) in {}: {}",
            args.join(" "),
            output.status.code(),
            dir.display(),
            stderr.trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Execute `git` in `dir` and return the raw `Output`.
pub fn git_raw(dir: &Path, args: &[&str]) -> anyhow::Result<Output> {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .with_context(|| format!("failed to execute git {} in {}", args.join(" "), dir.display()))
}

/// Check if `git` binary is available and return its version string.
pub fn git_version() -> anyhow::Result<String> {
    let out = Command::new("git")
        .arg("--version")
        .output()
        .context("git binary not found on PATH")?;
    if !out.status.success() {
        bail!("git --version exited with {:?}", out.status.code());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
