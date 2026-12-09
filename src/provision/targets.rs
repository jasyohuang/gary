use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::bail;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CliTarget {
    Claude,
    Antigravity,
    OpenCode,
    Codex,
}

impl CliTarget {
    pub const ALL: &'static [CliTarget] = &[
        CliTarget::Claude,
        CliTarget::Antigravity,
        CliTarget::OpenCode,
        CliTarget::Codex,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            CliTarget::Claude => "claude",
            CliTarget::Antigravity => "antigravity",
            CliTarget::OpenCode => "opencode",
            CliTarget::Codex => "codex",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CliTarget::Claude => "Claude Code",
            CliTarget::Antigravity => "Google Antigravity",
            CliTarget::OpenCode => "OpenCode",
            CliTarget::Codex => "Codex CLI",
        }
    }

    pub fn is_detected(&self, home: &Path) -> bool {
        match self {
            CliTarget::Claude => {
                home.join(".claude.json").exists()
                    || home.join(".claude").exists()
                    || on_path("claude")
            }
            CliTarget::Antigravity => {
                home.join(".gemini").exists() || on_path("agy") || on_path("antigravity")
            }
            CliTarget::OpenCode => {
                home.join(".config/opencode").exists() || on_path("opencode")
            }
            CliTarget::Codex => home.join(".codex").exists() || on_path("codex"),
        }
    }

    pub fn config_path(&self, home: &Path, local_root: Option<&Path>) -> PathBuf {
        match (self, local_root) {
            (CliTarget::Claude, None) => home.join(".claude.json"),
            (CliTarget::Claude, Some(r)) => r.join(".mcp.json"),
            (CliTarget::Antigravity, None) => home.join(".gemini/config/mcp_config.json"),
            (CliTarget::Antigravity, Some(r)) => r.join(".agents/mcp_config.json"),
            (CliTarget::OpenCode, None) => home.join(".config/opencode/opencode.json"),
            (CliTarget::OpenCode, Some(r)) => r.join(".opencode/opencode.json"),
            (CliTarget::Codex, None) => home.join(".codex/config.toml"),
            (CliTarget::Codex, Some(r)) => r.join(".codex/config.toml"),
        }
    }

    pub fn skills_dir(&self, home: &Path, local_root: Option<&Path>) -> PathBuf {
        match (self, local_root) {
            (CliTarget::Claude, None) => home.join(".claude/skills"),
            (CliTarget::Claude, Some(r)) => r.join(".claude/skills"),
            // Antigravity skills MUST be placed flat 1-level deep under ~/.gemini/config/skills/
            (CliTarget::Antigravity, None) => home.join(".gemini/config/skills"),
            (CliTarget::Antigravity, Some(r)) => r.join(".agents/skills"),
            (CliTarget::OpenCode, None) => home.join(".config/opencode/skills"),
            (CliTarget::OpenCode, Some(r)) => r.join(".opencode/skills"),
            (CliTarget::Codex, None) => home.join(".codex/skills"),
            (CliTarget::Codex, Some(r)) => r.join(".codex/skills"),
        }
    }

    pub fn json_key_path(&self) -> &'static [&'static str] {
        match self {
            CliTarget::Claude | CliTarget::Antigravity => &["mcpServers", "gary"],
            CliTarget::OpenCode => &["mcp", "gary"],
            CliTarget::Codex => &[],
        }
    }
}

impl FromStr for CliTarget {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" => Ok(CliTarget::Claude),
            "antigravity" | "agy" => Ok(CliTarget::Antigravity),
            "opencode" => Ok(CliTarget::OpenCode),
            "codex" => Ok(CliTarget::Codex),
            other => bail!("unknown CLI target '{other}': expected claude, antigravity, opencode, or codex"),
        }
    }
}

/// Check if `bin_name` exists as an executable file on `PATH`.
pub fn on_path(bin_name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(bin_name);
        if is_executable_file(&cand) {
            return true;
        }
        #[cfg(windows)]
        {
            let exe_cand = dir.join(format!("{bin_name}.exe"));
            if exe_cand.is_file() {
                return true;
            }
        }
    }
    false
}

pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
