use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn init_temp_repo() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.path().join("README.md"), "# Test\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);
    dir
}

fn claude_desktop_dir(home: &Path) -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/Claude")
    }
    #[cfg(target_os = "windows")]
    {
        home.join("AppData").join("Roaming").join("Claude")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home.join(".config/Claude")
    }
}

#[test]
fn setup_preserves_comments_idempotent_remove_and_doctor() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let home = tempfile::tempdir().expect("home tempdir");
    let data = tempfile::tempdir().expect("data tempdir");
    let repo = init_temp_repo();

    let h = home.path();
    let d = data.path();
    let gary_bin = env!("CARGO_BIN_EXE_gary");

    // Init repo in global mode
    let init_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "init", "--global"])
        .output()
        .expect("gary init");
    assert!(
        init_out.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    // Pre-seed all 5 provider configs with comments and existing servers
    std::fs::write(
        h.join(".claude.json"),
        r#"{
  // existing claude comment
  "mcpServers": {
    "other": { "command": "/bin/echo" }
  }
}
"#,
    )
    .unwrap();

    let cd_dir = claude_desktop_dir(h);
    let cd_cfg = cd_dir.join("claude_desktop_config.json");
    let cd_bak = cd_dir.join("claude_desktop_config.json.gary.bak");
    std::fs::create_dir_all(&cd_dir).unwrap();
    std::fs::write(
        &cd_cfg,
        r#"{
  "mcpServers": {
    "existing-desktop": { "command": "/bin/echo", "args": ["desktop"] }
  }
}
"#,
    )
    .unwrap();

    std::fs::create_dir_all(h.join(".gemini/config")).unwrap();
    std::fs::write(
        h.join(".gemini/config/mcp_config.json"),
        r#"{
  // existing antigravity comment
  "mcpServers": {
    "existing-agy": { "command": "/bin/true" }
  }
}
"#,
    )
    .unwrap();

    std::fs::create_dir_all(h.join(".config/opencode")).unwrap();
    std::fs::write(
        h.join(".config/opencode/opencode.json"),
        r#"{
  // existing opencode comment
  "mcp": {
    "other-oc": { "type": "local", "command": ["/bin/true"] }
  }
}
"#,
    )
    .unwrap();

    std::fs::create_dir_all(h.join(".codex")).unwrap();
    std::fs::write(
        h.join(".codex/config.toml"),
        r#"# existing codex comment
[mcp_servers.other_codex]
command = "/bin/echo"
args = ["hi"]
"#,
    )
    .unwrap();

    // Also add an unrelated skill to ensure --remove never deletes non-gary skills
    std::fs::create_dir_all(h.join(".claude/skills/custom-skill")).unwrap();
    std::fs::write(
        h.join(".claude/skills/custom-skill/SKILL.md"),
        "---\nname: custom-skill\n---\nKeep me\n",
    )
    .unwrap();

    // 1. Run `gary setup --global`
    let setup1 = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "setup", "--global"])
        .output()
        .expect("gary setup 1");
    assert!(
        setup1.status.success(),
        "setup1 failed: {}",
        String::from_utf8_lossy(&setup1.stderr)
    );

    // Check backups exist
    assert!(h.join(".claude.json.gary.bak").exists());
    assert!(cd_bak.exists());
    assert!(h.join(".gemini/config/mcp_config.json.gary.bak").exists());
    assert!(h.join(".config/opencode/opencode.json.gary.bak").exists());
    assert!(h.join(".codex/config.toml.gary.bak").exists());

    // Check comments + existing servers survived + gary added
    let claude_after = std::fs::read_to_string(h.join(".claude.json")).unwrap();
    assert!(claude_after.contains("// existing claude comment"));
    assert!(claude_after.contains("\"other\""));
    assert!(claude_after.contains("\"gary\""));

    let cd_after = std::fs::read_to_string(&cd_cfg).unwrap();
    let cd_json: serde_json::Value = serde_json::from_str(&cd_after).unwrap();
    assert!(cd_json["mcpServers"]["existing-desktop"].is_object());
    assert_eq!(cd_json["mcpServers"]["gary"]["args"], serde_json::json!(["mcp"]));
    assert!(cd_json["mcpServers"]["gary"]["command"].is_string());
    assert!(cd_json["mcpServers"]["gary"].get("type").is_none());
    assert!(!cd_dir.join("skills").exists());

    let agy_after = std::fs::read_to_string(h.join(".gemini/config/mcp_config.json")).unwrap();
    assert!(agy_after.contains("// existing antigravity comment"));
    assert!(agy_after.contains("\"existing-agy\""));
    assert!(agy_after.contains("\"gary\""));

    let oc_after = std::fs::read_to_string(h.join(".config/opencode/opencode.json")).unwrap();
    assert!(oc_after.contains("// existing opencode comment"));
    assert!(oc_after.contains("\"other-oc\""));
    assert!(oc_after.contains("\"gary\""));
    assert!(oc_after.contains("\"local\""));

    let codex_after = std::fs::read_to_string(h.join(".codex/config.toml")).unwrap();
    assert!(codex_after.contains("# existing codex comment"));
    assert!(codex_after.contains("other_codex"));
    assert!(codex_after.contains("[mcp_servers.gary]"));

    // Check exact Antigravity 1-level deep skill path & others
    assert!(h.join(".gemini/config/skills/gary-brainstorm/SKILL.md").exists());
    assert!(h.join(".gemini/config/skills/gary-mastermind/SKILL.md").exists());
    assert!(h.join(".gemini/config/skills/gary-worker/SKILL.md").exists());
    assert!(h.join(".claude/skills/gary-brainstorm/SKILL.md").exists());
    assert!(h.join(".claude/skills/gary-worker/SKILL.md").exists());
    assert!(h.join(".config/opencode/skills/gary-brainstorm/SKILL.md").exists());
    assert!(h.join(".config/opencode/skills/gary-worker/SKILL.md").exists());
    assert!(h.join(".codex/skills/gary-brainstorm/SKILL.md").exists());
    assert!(h.join(".codex/skills/gary-worker/SKILL.md").exists());

    // 2. Run `gary setup --global` again -> idempotent
    let setup2 = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "setup", "--global"])
        .output()
        .expect("gary setup 2");
    assert!(setup2.status.success());
    let setup2_out = String::from_utf8_lossy(&setup2.stdout);
    assert!(setup2_out.contains("unchanged"), "setup2_out={setup2_out}");
    assert_eq!(std::fs::read_to_string(h.join(".claude.json")).unwrap(), claude_after);
    assert_eq!(std::fs::read_to_string(&cd_cfg).unwrap(), cd_after);
    assert_eq!(std::fs::read_to_string(h.join(".codex/config.toml")).unwrap(), codex_after);

    // 3. `gary doctor --json` -> healthy, zero fails, all 5 providers pass
    let doc_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "doctor", "--json"])
        .output()
        .expect("gary doctor");
    assert!(
        doc_out.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&doc_out.stderr)
    );
    let doc_json: serde_json::Value = serde_json::from_slice(&doc_out.stdout).unwrap();
    assert_eq!(doc_json["healthy"], true, "doc={doc_json}");
    let checks = doc_json["checks"].as_array().unwrap();
    assert!(
        !checks.iter().any(|c| c["status"] == "fail"),
        "checks={checks:?}"
    );
    for p in [
        "provider:claude",
        "provider:claude-desktop",
        "provider:antigravity",
        "provider:opencode",
        "provider:codex",
    ] {
        let found = checks.iter().find(|c| c["name"] == p).unwrap();
        assert_eq!(found["status"], "pass", "check {p}: {found}");
        if p == "provider:claude-desktop" {
            assert!(
                found["detail"].as_str().unwrap_or("").contains("MCP only"),
                "expected MCP only detail, got: {found}"
            );
        }
    }

    // 3b. `gary setup --local` skips claude-desktop as global-only without touching global config
    let local_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args(["--repo", repo.path().to_str().unwrap(), "setup", "--local"])
        .output()
        .expect("gary setup --local");
    assert!(
        local_out.status.success(),
        "local setup failed: {}",
        String::from_utf8_lossy(&local_out.stderr)
    );
    let local_stdout = String::from_utf8_lossy(&local_out.stdout);
    assert!(
        local_stdout.contains("claude-desktop") && local_stdout.contains("global-only app"),
        "local_stdout={local_stdout}"
    );
    assert_eq!(std::fs::read_to_string(&cd_cfg).unwrap(), cd_after);

    // 4. `gary setup --global --remove`
    let rm_out = Command::new(gary_bin)
        .env("GARY_DATA_DIR", d)
        .env("GARY_HOME_DIR", h)
        .args([
            "--repo",
            repo.path().to_str().unwrap(),
            "setup",
            "--global",
            "--remove",
        ])
        .output()
        .expect("gary setup --remove");
    assert!(
        rm_out.status.success(),
        "remove failed: {}",
        String::from_utf8_lossy(&rm_out.stderr)
    );

    let claude_rm = std::fs::read_to_string(h.join(".claude.json")).unwrap();
    assert!(claude_rm.contains("// existing claude comment"));
    assert!(claude_rm.contains("\"other\""));
    assert!(!claude_rm.contains("\"gary\""));

    let cd_rm = std::fs::read_to_string(&cd_cfg).unwrap();
    let cd_rm_json: serde_json::Value = serde_json::from_str(&cd_rm).unwrap();
    assert!(cd_rm_json["mcpServers"]["existing-desktop"].is_object());
    assert!(cd_rm_json["mcpServers"].get("gary").is_none());

    let codex_rm = std::fs::read_to_string(h.join(".codex/config.toml")).unwrap();
    assert!(codex_rm.contains("# existing codex comment"));
    assert!(codex_rm.contains("other_codex"));
    assert!(!codex_rm.contains("mcp_servers.gary"));

    assert!(!h.join(".gemini/config/skills/gary-brainstorm").exists());
    assert!(!h.join(".gemini/config/skills/gary-worker").exists());
    assert!(!h.join(".claude/skills/gary-brainstorm").exists());
    assert!(!h.join(".claude/skills/gary-worker").exists());
    assert!(Path::new(&h.join(".claude/skills/custom-skill/SKILL.md")).exists());
}

#[test]
fn setup_only_provisions_undetected_target() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let home = tempfile::tempdir().expect("home tempdir");
    let data = tempfile::tempdir().expect("data tempdir");
    let repo = init_temp_repo();
    let cd_dir = claude_desktop_dir(home.path());
    let cd_cfg = cd_dir.join("claude_desktop_config.json");

    let run_setup = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_gary"))
            .env("GARY_DATA_DIR", data.path())
            .env("GARY_HOME_DIR", home.path())
            .args(["--repo", repo.path().to_str().unwrap(), "setup", "--global"])
            .args(extra)
            .output()
            .expect("gary setup");
        assert!(
            out.status.success(),
            "setup {extra:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    // Without `--only`, an undetected target is skipped and nothing is created
    let default_out = run_setup(&[]);
    assert!(
        default_out
            .lines()
            .any(|l| l.contains("claude-desktop") && l.contains("not detected")),
        "default_out={default_out}"
    );
    assert!(!cd_dir.exists());

    // Naming it with `--only` provisions it anyway
    let only_out = run_setup(&["--only", "claude-desktop"]);
    assert!(
        only_out.contains("created MCP config"),
        "only_out={only_out}"
    );
    let cfg: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cd_cfg).unwrap()).unwrap();
    assert_eq!(
        cfg["mcpServers"]["gary"]["args"],
        serde_json::json!(["mcp"])
    );
}
