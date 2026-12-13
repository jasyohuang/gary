use std::path::PathBuf;
use std::time::{Duration, Instant};

use gary::core::liveness;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{
    DesktopState, build_empty_snapshot, build_snapshot_for_repo, fast_repo_fingerprint,
    open_lightweight_store, snapshot_signature,
};
use crate::types::DesktopSnapshot;

pub const SNAPSHOT_EVENT: &str = "gary://snapshot";

const POLL_INTERVAL: Duration = Duration::from_millis(1000);
const LIVENESS_INTERVAL: Duration = Duration::from_millis(2000);

/// Emit `gary://snapshot` immediately for the active project (or empty fallback)
/// and record its signature so the background watcher avoids redundant emits.
pub fn emit_current_snapshot(app: &AppHandle, state: &DesktopState) {
    let snapshot = match state.active_repo() {
        Some(repo_root) => match build_snapshot_for_repo(&repo_root) {
            Ok(snap) => snap,
            Err(_) => return,
        },
        None => build_empty_snapshot(),
    };
    let sig = snapshot_signature(&snapshot);
    state.set_signature(sig);
    let _ = app.emit(SNAPSHOT_EVENT, snapshot);
}

/// Emit `gary://snapshot` for an already-built `DesktopSnapshot` and record its signature.
pub fn emit_snapshot(app: &AppHandle, state: &DesktopState, snapshot: &DesktopSnapshot) {
    state.set_signature(snapshot_signature(snapshot));
    let _ = app.emit(SNAPSHOT_EVENT, snapshot);
}

/// Spawn the cross-platform background polling loop that sweeps OS PID liveness
/// every ~2s and emits `"gary://snapshot"` every ~1s when `state.db` or active
/// worktrees change.
pub fn spawn_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_liveness = Instant::now() - LIVENESS_INTERVAL;
        let mut last_fingerprint: Option<(Option<PathBuf>, String)> = None;

        loop {
            tokio::time::sleep(POLL_INTERVAL).await;

            let run_liveness = last_liveness.elapsed() >= LIVENESS_INTERVAL;
            if run_liveness {
                last_liveness = Instant::now();
            }

            let app_handle = app.clone();
            let prev_fp = last_fingerprint.clone();

            let next_fp = tauri::async_runtime::spawn_blocking(move || {
                let state = app_handle.state::<DesktopState>();
                let active_repo = state.active_repo();

                if let Some(repo_root) = active_repo.as_ref() {
                    if run_liveness
                        && let Ok(mut store) = open_lightweight_store(repo_root)
                    {
                        let _ = liveness::sweep(&mut store);
                        let _ = liveness::infer_status(&mut store);
                    }

                    let fp = fast_repo_fingerprint(repo_root).unwrap_or_default();
                    let unchanged = prev_fp
                        .as_ref()
                        .is_some_and(|(prev_repo, prev_sig)| {
                            prev_repo.as_ref() == Some(repo_root) && prev_sig == &fp
                        });

                    if !unchanged
                        && let Ok(snapshot) = build_snapshot_for_repo(repo_root)
                    {
                        let sig = snapshot_signature(&snapshot);
                        if state.check_and_update_signature(&sig) {
                            let _ = app_handle.emit(SNAPSHOT_EVENT, snapshot);
                        }
                    }

                    return Some((Some(repo_root.clone()), fp));
                }

                // No active repo selected; emit empty snapshot only if project registry changed.
                let empty_snap = build_empty_snapshot();
                let sig = snapshot_signature(&empty_snap);
                if state.check_and_update_signature(&sig) {
                    let _ = app_handle.emit(SNAPSHOT_EVENT, empty_snap);
                }
                Some((None, sig))
            })
            .await
            .ok()
            .flatten();

            if next_fp.is_some() {
                last_fingerprint = next_fp;
            }
        }
    });
}
