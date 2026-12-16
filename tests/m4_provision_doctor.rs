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

    // Pre-seed all 4 CLI configs with comments and existing servers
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
    assert!(h.join(".gemini/config/mcp_config.json.gary.bak").exists());
    assert!(h.join(".config/opencode/opencode.json.gary.bak").exists());
    assert!(h.join(".codex/config.toml.gary.bak").exists());

    // Check comments + existing servers survived + gary added
    let claude_after = std::fs::read_to_string(h.join(".claude.json")).unwrap();
    assert!(claude_after.contains("// existing claude comment"));
    assert!(claude_after.contains("\"other\""));
    assert!(claude_after.contains("\"gary\""));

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
    assert_eq!(std::fs::read_to_string(h.join(".codex/config.toml")).unwrap(), codex_after);

    // 3. `gary doctor --json` -> healthy, zero fails, all 4 providers pass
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
        "provider:antigravity",
        "provider:opencode",
        "provider:codex",
    ] {
        let found = checks.iter().find(|c| c["name"] == p).unwrap();
        assert_eq!(found["status"], "pass", "check {p}: {found}");
    }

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
