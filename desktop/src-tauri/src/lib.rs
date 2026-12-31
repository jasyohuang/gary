pub mod commands;
pub mod state;
pub mod types;
pub mod watcher;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(state::DesktopState::new())
        .setup(|app| {
            watcher::spawn_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_projects,
            commands::select_project,
            commands::init_project,
            commands::pick_folder,
            commands::get_snapshot,
            commands::get_graph_slice,
            commands::get_project_map,
            commands::get_task_diff,
            commands::approve_task,
            commands::reject_task,
            commands::rethink_task,
            commands::toggle_human_lock,
            commands::release_locks,
            commands::reindex_graph,
            commands::check_security,
            commands::update_flaw_list,
            commands::ignore_finding,
            commands::unignore_finding,
            commands::feed_gary,
            commands::pat_gary,
            commands::cycle_gary_hat,
            commands::update_workflow_config,
            commands::get_starter_prompt,
            commands::approve_takeover,
            commands::deny_takeover,
            commands::check_for_updates,
            commands::install_desktop_update,
            commands::open_external_url,
            commands::update_gary_cli,
        ])
        .run(tauri::generate_context!())
        .expect("error while running G.A.R.Y. desktop application");
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    static ENV_LOCK: Mutex<()> = Mutex::new(());
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    pub struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        pub fn new(prefix: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let path = std::env::temp_dir().join(format!("gary_desktop_{prefix}_{pid}_{id}"));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        pub fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    pub fn with_isolated_data_dir<F: FnOnce(&Path)>(f: F) {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let data_dir = TempDir::new("data");
        let prev = std::env::var_os("GARY_DATA_DIR");
        // SAFETY: serialized by ENV_LOCK across all tests in this crate.
        unsafe {
            std::env::set_var("GARY_DATA_DIR", data_dir.path());
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(data_dir.path())));
        // SAFETY: serialized by ENV_LOCK across all tests in this crate.
        unsafe {
            if let Some(val) = prev {
                std::env::set_var("GARY_DATA_DIR", val);
            } else {
                std::env::remove_var("GARY_DATA_DIR");
            }
        }
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    pub fn run_git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub fn init_temp_git_repo() -> TempDir {
        let repo = TempDir::new("repo");
        run_git(repo.path(), &["init"]);
        run_git(repo.path(), &["config", "user.name", "Gary Desktop Test"]);
        run_git(repo.path(), &["config", "user.email", "gary-test@example.com"]);
        run_git(repo.path(), &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(repo.path().join("src")).expect("mkdir src");
        std::fs::write(
            repo.path().join("src/lib.rs"),
            "mod b;\npub fn entry() { b::helper(); }\n",
        )
        .expect("write src/lib.rs");
        std::fs::write(
            repo.path().join("src/b.rs"),
            "pub fn helper() {}\n",
        )
        .expect("write src/b.rs");
        run_git(repo.path(), &["add", "-A"]);
        run_git(repo.path(), &["commit", "-m", "init"]);
        repo
    }
}
