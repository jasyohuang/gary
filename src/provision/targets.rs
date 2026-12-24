use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::bail;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CliTarget {
    Claude,
    #[serde(rename = "claude-desktop")]
    ClaudeDesktop,
    Antigravity,
    OpenCode,
    Codex,
}

impl CliTarget {
    pub const ALL: &'static [CliTarget] = &[
        CliTarget::Claude,
        CliTarget::ClaudeDesktop,
        CliTarget::Antigravity,
        CliTarget::OpenCode,
        CliTarget::Codex,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            CliTarget::Claude => "claude",
            CliTarget::ClaudeDesktop => "claude-desktop",
            CliTarget::Antigravity => "antigravity",
            CliTarget::OpenCode => "opencode",
            CliTarget::Codex => "codex",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CliTarget::Claude => "Claude Code",
            CliTarget::ClaudeDesktop => "Claude Desktop",
            CliTarget::Antigravity => "Google Antigravity",
            CliTarget::OpenCode => "OpenCode",
            CliTarget::Codex => "Codex CLI",
        }
    }

    pub fn supports_local(&self) -> bool {
        !matches!(self, CliTarget::ClaudeDesktop)
    }

    pub fn is_detected(&self, home: &Path) -> bool {
        match self {
            CliTarget::Claude => {
                home.join(".claude.json").exists()
                    || home.join(".claude").exists()
                    || on_path("claude")
            }
            CliTarget::ClaudeDesktop => claude_desktop_dir(home).exists(),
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
            (CliTarget::ClaudeDesktop, _) => {
                claude_desktop_dir(home).join("claude_desktop_config.json")
            }
            (CliTarget::Antigravity, None) => home.join(".gemini/config/mcp_config.json"),
            (CliTarget::Antigravity, Some(r)) => r.join(".agents/mcp_config.json"),
            (CliTarget::OpenCode, None) => home.join(".config/opencode/opencode.json"),
            (CliTarget::OpenCode, Some(r)) => r.join(".opencode/opencode.json"),
            (CliTarget::Codex, None) => home.join(".codex/config.toml"),
            (CliTarget::Codex, Some(r)) => r.join(".codex/config.toml"),
        }
    }

    pub fn skills_dir(&self, home: &Path, local_root: Option<&Path>) -> Option<PathBuf> {
        match (self, local_root) {
            (CliTarget::Claude, None) => Some(home.join(".claude/skills")),
            (CliTarget::Claude, Some(r)) => Some(r.join(".claude/skills")),
            (CliTarget::ClaudeDesktop, _) => None,
            // Antigravity skills MUST be placed flat 1-level deep under ~/.gemini/config/skills/
            (CliTarget::Antigravity, None) => Some(home.join(".gemini/config/skills")),
            (CliTarget::Antigravity, Some(r)) => Some(r.join(".agents/skills")),
            (CliTarget::OpenCode, None) => Some(home.join(".config/opencode/skills")),
            (CliTarget::OpenCode, Some(r)) => Some(r.join(".opencode/skills")),
            (CliTarget::Codex, None) => Some(home.join(".codex/skills")),
            (CliTarget::Codex, Some(r)) => Some(r.join(".codex/skills")),
        }
    }

    pub fn json_key_path(&self) -> &'static [&'static str] {
        match self {
            CliTarget::Claude | CliTarget::ClaudeDesktop | CliTarget::Antigravity => {
                &["mcpServers", "gary"]
            }
            CliTarget::OpenCode => &["mcp", "gary"],
            CliTarget::Codex => &[],
        }
    }
}

/// Resolve the Claude Desktop configuration directory while respecting
/// `GARY_HOME_DIR` for isolated testing across all operating systems.
pub fn claude_desktop_dir(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/Claude")
    }
    #[cfg(target_os = "windows")]
    {
        let has_home_override = std::env::var_os("GARY_HOME_DIR")
            .is_some_and(|v| !v.is_empty());
        if has_home_override {
            return home.join("AppData").join("Roaming").join("Claude");
        }
        if let Some(appdata) = std::env::var_os("APPDATA")
            && !appdata.is_empty()
        {
            return PathBuf::from(appdata).join("Claude");
        }
        home.join("AppData").join("Roaming").join("Claude")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let has_home_override = std::env::var_os("GARY_HOME_DIR")
            .is_some_and(|v| !v.is_empty());
        if has_home_override {
            return home.join(".config/Claude");
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg).join("Claude");
        }
        home.join(".config/Claude")
    }
}

impl FromStr for CliTarget {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" => Ok(CliTarget::Claude),
            "claude-desktop" | "claudedesktop" | "claude-app" | "claudeapp" => {
                Ok(CliTarget::ClaudeDesktop)
            }
            "antigravity" | "agy" => Ok(CliTarget::Antigravity),
            "opencode" => Ok(CliTarget::OpenCode),
            "codex" => Ok(CliTarget::Codex),
            other => bail!(
                "unknown CLI target '{other}': expected claude, claude-desktop, antigravity, opencode, or codex"
            ),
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_desktop_aliases_serde_and_capabilities() {
        for alias in ["claude-desktop", "claudedesktop", "claude-app", "claudeapp"] {
            assert_eq!(
                alias.parse::<CliTarget>().unwrap(),
                CliTarget::ClaudeDesktop,
                "alias={alias}"
            );
        }
        let json = serde_json::to_string(&CliTarget::ClaudeDesktop).unwrap();
        assert_eq!(json, "\"claude-desktop\"");
        let parsed: CliTarget = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, CliTarget::ClaudeDesktop);

        assert!(!CliTarget::ClaudeDesktop.supports_local());
        assert!(CliTarget::Claude.supports_local());
        assert!(CliTarget::Antigravity.supports_local());
        assert!(CliTarget::OpenCode.supports_local());
        assert!(CliTarget::Codex.supports_local());

        let home = Path::new("/tmp/fake-home");
        assert_eq!(CliTarget::ClaudeDesktop.skills_dir(home, None), None);
        assert_eq!(CliTarget::ClaudeDesktop.skills_dir(home, Some(home)), None);
        assert_eq!(CliTarget::ClaudeDesktop.json_key_path(), &["mcpServers", "gary"]);
    }
}
