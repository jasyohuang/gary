use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context;
use clap::Args;
use tempfile::NamedTempFile;

use crate::provision;
use crate::store::paths;

#[cfg(not(windows))]
const PATH_MARKER: &str = "# added by gary install";

#[derive(Debug, Args)]
pub struct InstallArgs {
    /// Target directory for the `gary` binary (defaults to ~/.local/bin)
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,

    /// Append the install directory to your shell profile if not already on PATH
    #[arg(long)]
    pub add_to_path: bool,

    /// Remove the installed `gary` binary from the target directory
    #[arg(long)]
    pub uninstall: bool,
}

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellKind {
    Posix,
    Fish,
}

pub fn run(args: InstallArgs) -> ExitCode {
    match run_inner(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn bin_filename() -> &'static str {
    if cfg!(windows) { "gary.exe" } else { "gary" }
}

fn run_inner(args: InstallArgs) -> anyhow::Result<()> {
    let home = paths::gary_home_dir()?;
    let target_dir = match args.dir {
        Some(d) => d,
        None => home.join(".local/bin"),
    };

    if args.uninstall {
        let dest = target_dir.join(bin_filename());
        if dest.exists() {
            fs::remove_file(&dest)
                .with_context(|| format!("failed to remove {}", dest.display()))?;
            println!("Removed {}", dest.display());
        } else {
            println!("Nothing to remove at {}", dest.display());
        }
        return Ok(());
    }

    fs::create_dir_all(&target_dir)
        .with_context(|| format!("failed to create install dir {}", target_dir.display()))?;
    let canon_dir = strip_windows_verbatim_prefix(
        &target_dir
            .canonicalize()
            .unwrap_or_else(|_| target_dir.clone()),
    );
    let dest = canon_dir.join(bin_filename());

    let src = strip_windows_verbatim_prefix(
        &std::env::current_exe()
            .context("failed to determine current executable path")?
            .canonicalize()
            .context("failed to canonicalize current executable path")?,
    );

    if src == dest {
        println!("gary is already installed at {}", dest.display());
    } else {
        atomic_copy_executable(&src, &dest)?;
        println!("Installed gary -> {}", dest.display());
    }

    let on_path = is_dir_on_path(&canon_dir);
    if on_path {
        println!("  PATH: {} is already on PATH (run `gary` from anywhere)", canon_dir.display());
    } else {
        #[cfg(not(windows))]
        if args.add_to_path {
            let (rc_path, kind) = detect_shell_rc(&home);
            let changed = ensure_rc_contains_path(&rc_path, &canon_dir, kind)?;
            if changed {
                println!("  PATH: added {} to {}", canon_dir.display(), rc_path.display());
                println!("  note: restart your shell or run `source {}` to reload PATH", rc_path.display());
            } else {
                println!("  PATH: {} already configured in {}", canon_dir.display(), rc_path.display());
            }
        } else {
            let (rc_path, kind) = detect_shell_rc(&home);
            let snippet = format_path_snippet(&canon_dir, kind);
            println!("  PATH: {} is not on PATH yet.", canon_dir.display());
            println!("  Run `gary install --add-to-path` or add this to {}:", rc_path.display());
            println!("    {snippet}");
        }

        #[cfg(windows)]
        if args.add_to_path {
            let changed = add_dir_to_windows_user_path(&canon_dir)?;
            if changed {
                println!("  PATH: added {} to your Windows User PATH", canon_dir.display());
                println!("  note: open a new PowerShell/Terminal window to pick up the updated PATH");
            } else {
                println!("  PATH: {} is already in your Windows User PATH", canon_dir.display());
            }
        } else {
            println!("  PATH: {} is not on PATH yet.", canon_dir.display());
            println!("  Run `gary install --add-to-path` or run this in PowerShell:");
            println!(
                "    [Environment]::SetEnvironmentVariable(\"Path\", \"$env:Path;{}\", \"User\")",
                canon_dir.display()
            );
        }
    }

    if let Ok(data_dir) = paths::gary_data_dir()
        && let Ok(records) = provision::load_provisioned(&data_dir)
    {
        let stale = records
            .iter()
            .any(|r| r.exe_path.canonicalize().ok().as_ref() != Some(&dest));
        if stale {
            println!(
                "  note: provisioned AI CLI configs point to another binary path; run `gary setup` to update them"
            );
        }
    }

    Ok(())
}

fn atomic_copy_executable(src: &Path, dest: &Path) -> anyhow::Result<()> {
    let parent = dest.parent().context("destination has no parent directory")?;
    let mut reader = fs::File::open(src)
        .with_context(|| format!("failed to open source binary {}", src.display()))?;
    let mut tmp = NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temp file in {}", parent.display()))?;
    io::copy(&mut reader, &mut tmp)?;
    use std::io::Write;
    tmp.flush()?;

    let persisted = tmp
        .persist(dest)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to install binary to {}", dest.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = persisted.metadata()?.permissions();
        perms.set_mode(0o755);
        persisted.set_permissions(perms)?;
    }
    let _ = persisted;
    Ok(())
}

pub fn is_dir_on_path(dir: &Path) -> bool {
    let target = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|entry| {
        let canon = entry.canonicalize().unwrap_or(entry);
        canon == target
    })
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

#[cfg(windows)]
fn add_dir_to_windows_user_path(dir: &Path) -> anyhow::Result<bool> {
    let script = r#"
$dir = $env:GARY_INSTALL_DIR.TrimEnd('\')
$current = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($null -eq $current) { $current = '' }
$entries = @($current -split ';' | Where-Object { $_ -ne '' })
$exists = $entries | Where-Object { $_.TrimEnd('\').Equals($dir, [StringComparison]::OrdinalIgnoreCase) }
if ($exists) {
    Write-Output 'UNCHANGED'
    exit 0
}
$updated = if ($entries.Count -eq 0) { $dir } else { ($entries + $dir) -join ';' }
[Environment]::SetEnvironmentVariable('Path', $updated, 'User')
Write-Output 'ADDED'
"#;
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("GARY_INSTALL_DIR", dir)
        .output()
        .context("failed to run powershell to update User PATH")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("powershell User PATH update failed: {}", stderr.trim());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().any(|l| l.trim() == "ADDED"))
}

#[cfg(not(windows))]
fn detect_shell_rc(home: &Path) -> (PathBuf, ShellKind) {
    let shell = std::env::var("SHELL").unwrap_or_default();
    let name = Path::new(&shell)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    match name {
        "zsh" => (home.join(".zshrc"), ShellKind::Posix),
        "bash" => (home.join(".bashrc"), ShellKind::Posix),
        "fish" => (home.join(".config/fish/config.fish"), ShellKind::Fish),
        _ => (home.join(".profile"), ShellKind::Posix),
    }
}

#[cfg(not(windows))]
fn format_path_snippet(dir: &Path, kind: ShellKind) -> String {
    let d = dir.display();
    match kind {
        ShellKind::Posix => format!("export PATH=\"{d}:$PATH\""),
        ShellKind::Fish => format!("fish_add_path \"{d}\""),
    }
}

#[cfg(not(windows))]
fn ensure_rc_contains_path(rc_path: &Path, dir: &Path, kind: ShellKind) -> anyhow::Result<bool> {
    let existing = if rc_path.exists() {
        fs::read_to_string(rc_path)
            .with_context(|| format!("failed to read {}", rc_path.display()))?
    } else {
        String::new()
    };

    let dir_str = dir.to_string_lossy();
    if existing.contains(PATH_MARKER) && existing.contains(dir_str.as_ref()) {
        return Ok(false);
    }
    let snippet = format_path_snippet(dir, kind);
    if existing.lines().any(|l| l.trim() == snippet) {
        return Ok(false);
    }

    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!("\n{PATH_MARKER}\n{snippet}\n"));
    provision::atomic_write(rc_path, updated.as_bytes(), true)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::strip_windows_verbatim_prefix;
    use std::path::Path;

    #[test]
    fn strip_verbatim_handles_drive_unc_and_unix_paths() {
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new("/Users/dev/.local/bin")),
            Path::new("/Users/dev/.local/bin")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(r"\\?\C:\Users\dev\.local\bin")),
            Path::new(r"C:\Users\dev\.local\bin")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\bin")),
            Path::new(r"\\server\share\bin")
        );
    }
}
