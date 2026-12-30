use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::graph::indexer::index_repo;
use gary::store::{Store, StoreMode};
use gary::tui::anim;
use gary::tui::app::{
    AppState, CollisionSeverity, Modal, Tab, compute_collisions, fuzzy_score, split_main_layout,
};
use gary::tui::diff::highlight_diff;
use gary::tui::handle_key;
use gary::tui::theme::{ColorMode, TuiConfig};
use gary::tui::ui;
use gary::tui::ui::footer::{fit_footer_line, footer_pairs};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::Color;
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
        assert!(out.status.success());
    };
    run(&["init"]);
    run(&["config", "user.name", "Gary Test"]);
    run(&["config", "user.email", "gary@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "pub fn entry() { helper(); }\npub fn helper() {}\n").unwrap();
    run(&["add", "-A"]);
    run(&["commit", "-m", "init"]);
    dir
}

fn with_data_dir<F: FnOnce(&Path)>(f: F) {
    let _guard = ENV_LOCK.lock().expect("env lock");
    let data_dir = tempfile::tempdir().expect("data tempdir");
    let prev = std::env::var_os("GARY_DATA_DIR");
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        std::env::set_var("GARY_DATA_DIR", data_dir.path());
    }
    f(data_dir.path());
    // SAFETY: serialized by ENV_LOCK across tests in this binary.
    unsafe {
        if let Some(p) = prev {
            std::env::set_var("GARY_DATA_DIR", p);
        } else {
            std::env::remove_var("GARY_DATA_DIR");
        }
    }
}

#[test]
fn layout_breakpoint_wide_and_narrow() {
    let wide = Rect::new(0, 0, 120, 40);
    let (l, r) = split_main_layout(wide, true);
    let insp = r.expect("inspector present");
    assert_eq!(l.y, insp.y);
    assert!(l.width > insp.width);

    let narrow = Rect::new(0, 0, 70, 30);
    let (top, bot) = split_main_layout(narrow, true);
    let insp_n = bot.expect("inspector present");
    assert_eq!(top.x, insp_n.x);
    assert!(insp_n.y > top.y);

    let (_, hidden) = split_main_layout(wide, false);
    assert!(hidden.is_none());
}

#[test]
fn fuzzy_scorer_ranks_consecutive_higher_and_filters_misses() {
    assert!(fuzzy_score("gate", "Switch to Gate tab").is_some());
    assert!(fuzzy_score("xyz", "Switch to Gate tab").is_none());
    let s1 = fuzzy_score("pulse", "Switch to Pulse tab").unwrap();
    let s2 = fuzzy_score("pulse", "Project Updt Lock SEarch").unwrap();
    assert!(s1 > s2, "s1={s1}, s2={s2}");
}

#[test]
fn collision_computation_direct_1hop_and_2hop() {
    let in_progress = vec![
        ("T001".into(), vec!["src/a.rs".into(), "src/c.rs".into()]),
        ("T002".into(), vec!["src/b.rs".into(), "src/d.rs".into()]),
    ];
    let mut adj1 = HashMap::new();
    adj1.insert("src/a.rs".into(), HashSet::from(["src/b.rs".into()]));
    let mut adj2 = HashMap::new();
    adj2.insert("src/c.rs".into(), HashSet::from(["src/d.rs".into()]));

    let cols = compute_collisions(&in_progress, &adj1, &adj2);
    assert_eq!(cols.len(), 2);
    assert!(cols.iter().any(|c| c.file == "src/a.rs" && c.severity == CollisionSeverity::Red));
    assert!(cols.iter().any(|c| c.file == "src/c.rs" && c.severity == CollisionSeverity::Amber));
}

#[test]
fn syntect_diff_produces_rgb_spans() {
    let sample = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1 +1,2 @@
-pub fn old() {}
+pub fn new_fn() {}
";
    let lines = highlight_diff(sample);
    assert!(lines.len() >= 5);
    let has_rgb = lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .any(|sp| matches!(sp.style.fg, Some(Color::Rgb(_, _, _))));
    assert!(has_rgb, "expected syntect RGB spans");
}

#[test]
fn test_backend_renders_all_views_at_wide_and_narrow() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();

        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::create_session(&mut store, "w1", "opencode", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        sessions::register(&mut store, "w1", Role::Worker, "sonnet", false).unwrap();

        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Implement feature".into(),
                spec: "Details".into(),
                acceptance_criteria: "Tests pass".into(),
                depends_on: vec![],
                modules: vec!["src/lib.rs".into()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![LockInput {
                module_path: "src/lib.rs".into(),
                reason: "core API".into(),
                task_id: Some("T001".into()),
                expires_in_minutes: None,
            }],
        )
        .unwrap();

        let mut app = AppState::new(store).unwrap();

        for (w, h) in [(120u16, 40u16), (100u16, 32u16), (70u16, 28u16)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();

            for tab in [Tab::Pulse, Tab::Board, Tab::Radar, Tab::Gate, Tab::Plan] {
                app.tab = tab;
                if tab == Tab::Radar {
                    app.ensure_selected_radar_graph();
                }
                app.modal = Modal::None;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
            }

            app.tab = Tab::Pulse;
            app.modal = Modal::None;
            terminal.draw(|f| ui::draw(f, &app)).unwrap();

            app.modal = Modal::Palette {
                query: "gate".into(),
                selected: 0,
            };
            terminal.draw(|f| ui::draw(f, &app)).unwrap();

            app.modal = Modal::Help { scroll: 0 };
            terminal.draw(|f| ui::draw(f, &app)).unwrap();

            // Render empty Pulse snail animation across multiple ticks
            app.snapshot.sessions.clear();
            app.tab = Tab::Pulse;
            app.modal = Modal::None;
            for tick in [0u64, 5, 10, 15] {
                app.tick_count = tick;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
            }
        }
    });
}

#[test]
fn animations_cycle_cleanly_across_ticks() {
    for tick in 0..64u64 {
        assert!(!anim::snail_header_frame(tick, false, false).is_empty());
        assert!(!anim::snail_header_frame(tick, true, false).is_empty());
        assert!(!anim::snail_header_frame(tick, true, true).is_empty());
        assert_eq!(anim::empty_pulse_snail(tick).len(), 4);
        for st in ["coding", "testing", "idle", "connected", "disconnected"] {
            assert!(!anim::status_spinner(st, tick).is_empty());
        }
        assert_eq!(anim::heartbeat_wave(tick, 0).chars().count(), 8);
        assert_eq!(anim::heartbeat_wave(tick, 2).chars().count(), 8);
        assert!(!anim::radar_sweep(tick).is_empty());
        assert!(!anim::toast_sparkle(tick).is_empty());
        assert!(!anim::gate_chevron(tick).is_empty());
    }
    assert_eq!(anim::coupling_bar(0), "░░░░░");
    assert_eq!(anim::coupling_bar(20), "▓▓▓▓▓");

    let pet = gary::core::pet::PetState::default();
    for (active, rev, cel) in [(0usize, 0usize, false), (1, 0, false), (2, 1, false), (0, 0, true)] {
        let mood = anim::derive_pet_mood(&pet, active, rev, cel);
        for tick in [0u64, 5, 10, 20] {
            let lines = anim::pet_terrarium_lines(&pet, mood, tick);
            assert!(lines.len() >= 7);
        }
    }
}

#[test]
fn too_small_terminal_shows_helpful_floor_message() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let app = AppState::new(store).unwrap();

        let backend = TestBackend::new(38, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();

        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(text.contains("Terminal too small"), "buf:\n{text}");
        assert!(text.contains("46x14"), "buf:\n{text}");
    });
}

#[test]
fn breakpoint_and_accessibility_modes_render_cleanly() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();

        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Verify floor and accessibility modes".into(),
                spec: "Details".into(),
                acceptance_criteria: "Tests".into(),
                depends_on: vec![],
                modules: vec!["src/lib.rs".into()],
                priority: Some(100),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();

        let cfg = TuiConfig {
            color_mode: ColorMode::Mono,
            ascii: true,
            reduced_motion: true,
        };
        let mut app = AppState::new_with_config(store, cfg).unwrap();
        app.notify_error("sample persistent error");

        for (w, h) in [(130u16, 40u16), (80u16, 24u16), (60u16, 24u16)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();

            for tab in [Tab::Pulse, Tab::Board, Tab::Radar, Tab::Gate, Tab::Plan] {
                app.tab = tab;
                if tab == Tab::Radar {
                    app.ensure_selected_radar_graph();
                }
                app.inspector_focused = false;
                app.modal = Modal::None;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();

                // Exercise narrow drill-in on < 80 cols
                app.inspector_focused = true;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
            }

            for modal in [
                Modal::Messages { scroll: 0 },
                Modal::ConfirmRethink { task_id: "T001".into() },
                Modal::ConfirmMerge {
                    task_id: "T001".into(),
                    branch: "gary/T001".into(),
                },
                Modal::RejectNotes {
                    task_id: "T001".into(),
                    input: "needs unit test".into(),
                },
            ] {
                app.modal = modal;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
            }
        }
    });
}

#[test]
fn stable_id_selection_survives_live_refresh() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();

        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![
                TaskInput {
                    task_id: Some("T001".into()),
                    title: "Medium".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec![],
                    modules: vec![],
                    priority: Some(100),
                    ..Default::default()
                },
                TaskInput {
                    task_id: Some("T002".into()),
                    title: "Lower".into(),
                    spec: "".into(),
                    acceptance_criteria: "".into(),
                    depends_on: vec![],
                    modules: vec![],
                    priority: Some(50),
                    ..Default::default()
                },
            ],
            vec![],
        )
        .unwrap();

        let mut app = AppState::new(store).unwrap();
        app.tab = Tab::Board;
        app.move_selection(1);
        assert_eq!(app.selected_task_id().as_deref(), Some("T002"));

        // Insert a higher-priority task T000 that shifts T002 from index 1 -> index 2
        tasks::plan_tasks(
            &mut app.store,
            "mm",
            vec![TaskInput {
                task_id: Some("T000".into()),
                title: "Urgent".into(),
                spec: "".into(),
                acceptance_criteria: "".into(),
                depends_on: vec![],
                modules: vec![],
                priority: Some(500),
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();

        app.refresh_snapshot().unwrap();
        assert_eq!(app.selected_board, 2);
        assert_eq!(app.selected_task_id().as_deref(), Some("T002"));
    });
}

#[test]
fn confirm_modal_defaults_to_no_and_sticky_errors_log() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();
        tasks::plan_tasks(
            &mut store,
            "mm",
            vec![TaskInput {
                task_id: Some("T001".into()),
                title: "Confirm test".into(),
                spec: "".into(),
                acceptance_criteria: "".into(),
                depends_on: vec![],
                modules: vec![],
                priority: None,
                    ..Default::default()
            }],
            vec![],
        )
        .unwrap();

        let mut app = AppState::new(store).unwrap();
        app.tab = Tab::Board;

        // Sticky error stays until Esc and is stored in message_log
        app.notify_error("boom");
        assert!(app.active_notice_display().is_some());
        assert_eq!(app.message_log.last().unwrap().text, "boom");

        handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.active_notice_display().is_none());
        assert!(!app.should_quit);
        assert_eq!(app.message_log.last().unwrap().text, "boom");

        // Pressing Enter on ConfirmRethink cancels instead of rethinking (safe default = No)
        app.modal = Modal::ConfirmRethink {
            task_id: "T001".into(),
        };
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(app.modal, Modal::None));
        assert!(
            app.active_toast()
                .unwrap_or("")
                .contains("Cancelled rethink")
        );

        // Footer keeps `? help` and fits within every target terminal width
        for tab in [Tab::Pulse, Tab::Board, Tab::Radar, Tab::Gate, Tab::Plan] {
            app.tab = tab;
            let pairs = footer_pairs(&app);
            for max_w in [46usize, 60, 65, 80, 120] {
                let line = fit_footer_line(&pairs, max_w, &app.config);
                assert!(line.width() <= max_w, "tab={tab:?} max_w={max_w} w={}", line.width());
                let flat: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
                assert!(flat.contains("help"), "missing help in footer: {flat:?}");
            }
        }
    });
}

#[test]
fn radar_file_tree_expand_collapse_and_rollup() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        std::fs::create_dir_all(repo.path().join("src/core")).unwrap();
        std::fs::create_dir_all(repo.path().join("src/cli")).unwrap();
        std::fs::write(
            repo.path().join("src/core/locks.rs"),
            "pub fn check_lock() {}\n",
        )
        .unwrap();
        std::fs::write(
            repo.path().join("src/core/tasks.rs"),
            "use super::locks::check_lock;\npub fn run() { check_lock(); }\n",
        )
        .unwrap();
        std::fs::write(
            repo.path().join("src/cli/main.rs"),
            "pub fn main() {}\n",
        )
        .unwrap();
        let add = Command::new("git")
            .current_dir(repo.path())
            .args(["add", "-A"])
            .output()
            .unwrap();
        assert!(add.status.success());
        let com = Command::new("git")
            .current_dir(repo.path())
            .args(["commit", "-m", "nested files"])
            .output()
            .unwrap();
        assert!(com.status.success());

        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();
        gary::core::locks::toggle_human_lock(&mut store, "src/core/locks.rs", "test lock").unwrap();

        let mut app = AppState::new(store).unwrap();
        app.tab = Tab::Radar;

        let entries = app.radar_tree_entries();
        // Top level has `src/` dir, and nested `core/` rolls up lock + 2 files
        let core_pos = entries
            .iter()
            .position(|e| e.key == "dir:src/core")
            .expect("dir:src/core present");
        let core_dir = &entries[core_pos];
        assert!(core_dir.is_dir);
        assert!(core_dir.has_lock, "expected lock rollup on dir:src/core");
        assert_eq!(core_dir.file_count, 2);

        // Select child file under `dir:src/core` and press `h` -> moves up to `dir:src/core`
        let child_pos = entries
            .iter()
            .position(|e| e.key == "src/core/locks.rs")
            .expect("locks.rs present");
        app.selected_radar = child_pos;
        app.sync_tracked_selections();
        app.ensure_selected_radar_graph();
        handle_key(&mut app, KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE));
        assert_eq!(app.radar_selected_entry().unwrap().key, "dir:src/core");

        // Render wide Radar with file tree + Dependency Flow
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        app.selected_radar = child_pos;
        app.ensure_selected_radar_graph();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();

        // Collapse `dir:src/core` -> hides `locks.rs` & `tasks.rs`
        app.selected_radar = core_pos;
        app.sync_tracked_selections();
        handle_key(&mut app, KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        let collapsed = app.radar_tree_entries();
        assert!(!collapsed.iter().any(|e| e.key == "src/core/locks.rs"));

        // Filtering auto-expands ancestors of matches
        app.filter_text = "locks".into();
        let filtered = app.radar_tree_entries();
        assert!(filtered.iter().any(|e| e.key == "src/core/locks.rs"));

        // Clearing filter restores collapsed state; toggling again expands
        app.filter_text.clear();
        let pos_after = app
            .radar_tree_entries()
            .iter()
            .position(|e| e.key == "dir:src/core")
            .unwrap();
        app.selected_radar = pos_after;
        app.sync_tracked_selections();
        handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.radar_tree_entries().iter().any(|e| e.key == "src/core/locks.rs"));
    });
}

/// `l` on something locked by the mastermind or through its folder used to add a human lock.
#[test]
fn unlocking_in_files_removes_every_lock_after_asking() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        std::fs::create_dir_all(repo.path().join("src")).unwrap();
        std::fs::write(repo.path().join("src/a.rs"), "pub fn a() {}\n").unwrap();
        for args in [&["add", "-A"][..], &["commit", "-m", "file"]] {
            assert!(Command::new("git").current_dir(repo.path()).args(args).status().unwrap().success());
        }
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        index_repo(&mut store, true).unwrap();
        store
            .tx(|tx| {
                for path in ["src", "src/a.rs"] {
                    gary::core::locks::insert_lock_tx(tx, path, None, None, "mastermind", "frozen", None)?;
                }
                Ok(())
            })
            .unwrap();
        let mut app = AppState::new(store).unwrap();
        app.tab = Tab::Radar;
        app.selected_radar =
            app.radar_tree_entries().iter().position(|e| e.key == "src/a.rs").unwrap();
        app.sync_tracked_selections();
        let press = |app: &mut AppState, c| {
            handle_key(app, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            gary::core::locks::list_all_active_locks(&app.store.conn).unwrap()
        };

        assert_eq!(press(&mut app, 'l').len(), 2);
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Unlock src/a.rs?"), "{text}");
        assert!(text.contains("src (whole folder), locked by mastermind: frozen"), "{text}");
        assert_eq!(press(&mut app, 'n').len(), 2);
        press(&mut app, 'l');
        assert_eq!(press(&mut app, 'y').len(), 0);

        // Your own lock still goes on and off with one key.
        assert_eq!(press(&mut app, 'l')[0].locked_by, "human");
        assert_eq!(press(&mut app, 'l').len(), 0);
    });
}

fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
    let buf = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            text.push_str(buf[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

#[test]
fn header_shows_plain_language_watch_labels() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let mut app = AppState::new(store).unwrap();

        // Default review mode ("hil") renders "manual", never "HIL"
        app.snapshot.workflow_config.review_mode = "hil".into();
        let mut wide = Terminal::new(TestBackend::new(100, 24)).unwrap();
        wide.draw(|f| ui::draw(f, &app)).unwrap();
        let wide_manual = buffer_text(&wide);
        assert!(wide_manual.contains("manual"), "expected manual:\n{wide_manual}");
        assert!(!wide_manual.contains("HIL"), "unexpected HIL:\n{wide_manual}");

        // auto_watch renders "auto-watch" at >= 90 cols and "watch" at < 90 cols
        app.snapshot.workflow_config.review_mode = "auto_watch".into();
        wide.draw(|f| ui::draw(f, &app)).unwrap();
        let wide_auto = buffer_text(&wide);
        assert!(wide_auto.contains("auto-watch"), "expected auto-watch:\n{wide_auto}");
        assert!(!wide_auto.contains("WATCH"), "unexpected WATCH:\n{wide_auto}");

        let mut mid = Terminal::new(TestBackend::new(82, 24)).unwrap();
        mid.draw(|f| ui::draw(f, &app)).unwrap();
        let mid_watch = buffer_text(&mid);
        let first_line = mid_watch.lines().next().unwrap_or("");
        assert!(first_line.contains("watch"), "expected watch in header:\n{first_line}");
        assert!(!first_line.contains("auto-watch"), "unexpected auto-watch < 90 cols:\n{first_line}");
    });
}

#[test]
fn narrow_footer_preserves_primary_ctrl_p_and_help_on_65_cols() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let mut app = AppState::new(store).unwrap();

        let expected_primary = [
            (Tab::Pulse, "takeover"),
            (Tab::Board, "prompt"),
            (Tab::Radar, "fold"),
            (Tab::Gate, "merge"),
            (Tab::Plan, "prompt"),
        ];

        for (tab, primary) in expected_primary {
            app.tab = tab;
            app.inspector_focused = false;
            let pairs = footer_pairs(&app);
            let line = fit_footer_line(&pairs, 65, &app.config);
            assert!(line.width() <= 65, "tab={tab:?} width={}", line.width());
            let flat: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert!(flat.contains("Ctrl+P"), "missing Ctrl+P on {tab:?}: {flat:?}");
            assert!(flat.contains("cmd"), "missing cmd on {tab:?}: {flat:?}");
            assert!(flat.contains("? help"), "missing ? help on {tab:?}: {flat:?}");
            assert!(flat.contains(primary), "missing primary '{primary}' on {tab:?}: {flat:?}");
            assert!(!flat.contains("q quit"), "q quit should drop before Ctrl+P on 65 cols ({tab:?}): {flat:?}");
        }

        // Also verify order-independence if ("q", "quit") is passed first to fit_footer_line
        let custom_pairs = vec![
            ("q", "quit"),
            ("s", "prompt"),
            ("y", "brief"),
            ("r", "rethink"),
            ("Enter", "inspect"),
            ("/", "filter"),
            ("Ctrl+P", "cmd"),
            ("L", "log"),
            ("?", "help"),
        ];
        let line = fit_footer_line(&custom_pairs, 65, &app.config);
        assert!(line.width() <= 65);
        let flat: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(flat.contains("Ctrl+P cmd"), "missing Ctrl+P cmd: {flat:?}");
        assert!(flat.contains("? help"), "missing ? help: {flat:?}");
        assert!(flat.contains("s prompt"), "missing primary action: {flat:?}");
        assert!(!flat.contains("q quit"), "q quit should drop first: {flat:?}");
    });
}

#[test]
fn blueprint_indicator_and_empty_task_hints_render_in_pulse_and_plan() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let mut app = AppState::new(store).unwrap();

        // 1. No blueprint, 0 tasks -> onboarding hint + "No blueprint yet"
        for (w, h) in [(120u16, 40u16), (70u16, 28u16)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tab in [Tab::Pulse, Tab::Plan] {
                app.tab = tab;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
                let out = buffer_text(&terminal);
                assert!(
                    out.contains("No blueprint yet"),
                    "missing no-blueprint badge on {tab:?} ({w}x{h}):\n{out}"
                );
                assert!(
                    out.contains("gary-brainstorm"),
                    "missing gary-brainstorm hint on {tab:?} ({w}x{h}):\n{out}"
                );
                assert!(
                    out.contains("gary-mastermind"),
                    "missing gary-mastermind hint on {tab:?} ({w}x{h}):\n{out}"
                );
            }
        }

        // 2. Fallback root BLUEPRINT.md detected
        std::fs::write(repo.path().join("BLUEPRINT.md"), "# Blueprint\n").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        for tab in [Tab::Pulse, Tab::Plan] {
            app.tab = tab;
            terminal.draw(|f| ui::draw(f, &app)).unwrap();
            let out = buffer_text(&terminal);
            assert!(
                out.contains("BLUEPRINT.md") && !out.contains("docs/BLUEPRINT.md"),
                "expected fallback BLUEPRINT.md on {tab:?}:\n{out}"
            );
        }

        // 3. docs/BLUEPRINT.md takes precedence when present
        std::fs::create_dir_all(repo.path().join("docs")).unwrap();
        std::fs::write(repo.path().join("docs/BLUEPRINT.md"), "# Docs Blueprint\n").unwrap();
        for tab in [Tab::Pulse, Tab::Plan] {
            app.tab = tab;
            terminal.draw(|f| ui::draw(f, &app)).unwrap();
            let out = buffer_text(&terminal);
            assert!(
                out.contains("docs/BLUEPRINT.md"),
                "expected docs/BLUEPRINT.md on {tab:?}:\n{out}"
            );
        }
    });
}

#[test]
fn watchtower_rebrand_and_pet_ui_removed_from_tui() {
    with_data_dir(|_| {
        let repo = init_temp_repo();
        let mut store = Store::init(repo.path(), StoreMode::Global).unwrap();
        let pid = std::process::id();
        sessions::create_session(&mut store, "mm", "claude", "1.0", pid, 1, None).unwrap();
        sessions::register(&mut store, "mm", Role::Mastermind, "opus", false).unwrap();

        let mut app = AppState::new(store).unwrap();
        app.tab = Tab::Pulse;

        for (w, h, insp_focus) in [
            (120u16, 40u16, false),
            (70u16, 28u16, false),
            (70u16, 28u16, true),
        ] {
            app.inspector_focused = insp_focus;
            app.modal = Modal::None;
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal.draw(|f| ui::draw(f, &app)).unwrap();
            let out = buffer_text(&terminal);

            if !insp_focus {
                assert!(
                    out.contains("Watchtower"),
                    "expected Watchtower in Pulse ({w}x{h}):\n{out}"
                );
            }
            assert!(
                out.contains("Skills:")
                    && out.contains("gary-brainstorm")
                    && out.contains("gary-mastermind")
                    && out.contains("gary-worker"),
                "expected Skills summary in Pulse ({w}x{h}, focus={insp_focus}):\n{out}"
            );
            for forbidden in ["ATC", "Terrarium", "Gary Lv.", "f/P/H", "f:feed"] {
                assert!(
                    !out.contains(forbidden),
                    "unexpected '{forbidden}' in Pulse ({w}x{h}, focus={insp_focus}):\n{out}"
                );
            }
        }

        // Empty sessions state in Pulse also renders Watchtower + Skills without Pet UI
        app.snapshot.sessions.clear();
        app.inspector_focused = false;
        let mut empty_wide = Terminal::new(TestBackend::new(120, 40)).unwrap();
        empty_wide.draw(|f| ui::draw(f, &app)).unwrap();
        let empty_out = buffer_text(&empty_wide);
        assert!(empty_out.contains("Watchtower"));
        assert!(empty_out.contains("Skills: gary-brainstorm · gary-mastermind · gary-worker"));
        for forbidden in ["ATC", "Terrarium", "Gary Lv.", "f/P/H"] {
            assert!(!empty_out.contains(forbidden), "unexpected '{forbidden}':\n{empty_out}");
        }

        // Help modal has no Gary the Snail Pet section or f/P/H keybindings
        app.modal = Modal::Help { scroll: 0 };
        let mut help_term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        help_term.draw(|f| ui::draw(f, &app)).unwrap();
        let help_out = buffer_text(&help_term);
        assert!(!help_out.contains("Gary the Snail"), "unexpected pet help:\n{help_out}");
        assert!(!help_out.contains("f / P / H"), "unexpected f / P / H in help:\n{help_out}");

        // Palette items exclude Gary pet actions
        assert!(
            !gary::tui::app::PALETTE_ITEMS
                .iter()
                .any(|item| item.label.contains("Gary"))
        );

        // Old pet keys f / P / H do not trigger pet notices
        app.modal = Modal::None;
        for ch in ['f', 'P', 'H'] {
            handle_key(&mut app, KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert!(app.active_notice_display().is_none());
    });
}
