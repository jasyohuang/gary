use std::process::Command;
use std::sync::Mutex;

use gary::provision::{BRAINSTORM_SKILL_MD, MASTERMIND_SKILL_MD, WORKER_SKILL_MD};

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn gary_install_add_to_path_and_uninstall() {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let home = tempfile::tempdir().expect("home tempdir");
    let data = tempfile::tempdir().expect("data tempdir");
    let bin_dir = home.path().join("custom_bin");
    let gary_bin = env!("CARGO_BIN_EXE_gary");

    // Pre-create a .zshrc with existing user config on Unix; on Windows omit --add-to-path
    // so tests never mutate the runner's real User PATH registry.
    #[cfg(not(windows))]
    std::fs::write(home.path().join(".zshrc"), "# existing zsh config\n").unwrap();

    // 1. Install into custom dir
    let install_args: &[&str] = if cfg!(windows) {
        &["install", "--dir", bin_dir.to_str().unwrap()]
    } else {
        &["install", "--dir", bin_dir.to_str().unwrap(), "--add-to-path"]
    };
    let out1 = Command::new(gary_bin)
        .env("GARY_HOME_DIR", home.path())
        .env("GARY_DATA_DIR", data.path())
        .env("SHELL", "/bin/zsh")
        .args(install_args)
        .output()
        .expect("gary install");
    assert!(
        out1.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );

    let installed = bin_dir.join(if cfg!(windows) { "gary.exe" } else { "gary" });
    assert!(installed.exists(), "installed binary missing at {}", installed.display());

    // Run installed binary from a neutral directory
    let ver = Command::new(&installed)
        .current_dir(home.path())
        .arg("--version")
        .output()
        .expect("run installed gary --version");
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("gary"));

    #[cfg(not(windows))]
    {
        // Verify .zshrc backup & PATH marker
        assert!(home.path().join(".zshrc.gary.bak").exists());
        let zshrc1 = std::fs::read_to_string(home.path().join(".zshrc")).unwrap();
        assert!(zshrc1.contains("# existing zsh config"));
        assert!(zshrc1.contains("# added by gary install"));
        assert!(zshrc1.contains(&bin_dir.canonicalize().unwrap().display().to_string()));

        // 2. Run install --add-to-path again -> idempotent (no duplicate block)
        let out2 = Command::new(gary_bin)
            .env("GARY_HOME_DIR", home.path())
            .env("GARY_DATA_DIR", data.path())
            .env("SHELL", "/bin/zsh")
            .args([
                "install",
                "--dir",
                bin_dir.to_str().unwrap(),
                "--add-to-path",
            ])
            .output()
            .expect("gary install 2");
        assert!(out2.status.success());
        let zshrc2 = std::fs::read_to_string(home.path().join(".zshrc")).unwrap();
        assert_eq!(zshrc1, zshrc2, "second install should not duplicate PATH lines");
    }

    // 3. Uninstall removes the binary
    let un = Command::new(gary_bin)
        .env("GARY_HOME_DIR", home.path())
        .env("GARY_DATA_DIR", data.path())
        .args(["install", "--dir", bin_dir.to_str().unwrap(), "--uninstall"])
        .output()
        .expect("gary install --uninstall");
    assert!(un.status.success());
    assert!(!installed.exists());
}

#[test]
fn embedded_skills_have_complete_contracts_and_guardrails() {
    let bs_norm = BRAINSTORM_SKILL_MD.replace("\r\n", "\n");
    assert!(bs_norm.starts_with("---\nname: gary-brainstorm\n"));
    for required in [
        "NEVER write implementation source code",
        "NEVER call G.A.R.Y. mutating MCP tools",
        "NEVER install, download, build, or compile `gary` itself",
        "docs/BLUEPRINT.md",
        "gary-mastermind",
        "register_session",
        "plan_tasks",
        "Individual Starter Prompts",
        "overview",
        "Brownfield Mode",
        "Rejected ideas",
        "Project words",
    ] {
        assert!(
            BRAINSTORM_SKILL_MD.contains(required),
            "brainstorm skill missing '{required}'"
        );
    }

    let mm_norm = MASTERMIND_SKILL_MD.replace("\r\n", "\n");
    assert!(mm_norm.starts_with("---\nname: gary-mastermind\n"));
    for required in [
        "register_session",
        "query_graph",
        "plan_tasks",
        "sync_state",
        "submit_or_review",
        "force_takeover",
        "NEVER edit or write implementation source files directly",
        "NEVER install, download, build, or compile `gary` itself",
        "NEVER dispatch workers without asking the user first",
        "Individual Starter Prompts",
        "Create sub-threads / subagents directly",
        "^[A-Za-z0-9_-]{1,40}$",
        "mastermind_doc",
        "mastermind_log",
        "handoff",
        "gary ask \"takeover\"",
        "takeover_notes",
        "pending_tui_confirmation",
        "pending_takeover",
        "string[]",
        "REPLACES",
        "gary-brainstorm",
        "docs/BLUEPRINT.md",
        "gary tui",
        "overview",
        "complexity",
        "recommended_model",
        "Rejected ideas",
        "Project words",
        "three separate parts",
        "where to test",
        "git diff <base_branch>...gary/<task_id>",
        "check in `sync_state` that the task is `done`",
        "repo_context",
    ] {
        assert!(
            MASTERMIND_SKILL_MD.contains(required),
            "mastermind skill missing '{required}'"
        );
    }

    let wk_norm = WORKER_SKILL_MD.replace("\r\n", "\n");
    assert!(wk_norm.starts_with("---\nname: gary-worker\n"));
    for required in [
        "register_session",
        "claim_task",
        "query_graph",
        "log_checkpoint",
        "submit_or_review",
        "rejected_approach",
        "error_log",
        "worktree_path",
        "branch",
        "\"checkpoint\"",
        "\"failed\"",
        "\"abandoned\"",
        "NEVER bypass git hooks",
        "Test first when behavior changes",
        "Follow Section 5",
        "## 5. Fixing Bugs",
        "git log --oneline HEAD..<base_branch>",
        "NEVER invent or fabricate tasks",
        "NEVER install, download, build, or compile `gary` itself",
        "repo_context",
        "overview",
    ] {
        assert!(
            WORKER_SKILL_MD.contains(required),
            "worker skill missing '{required}'"
        );
    }
}
