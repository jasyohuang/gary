use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use gary::core::sessions::{self, Role};
use gary::core::tasks::{self, LockInput, TaskInput};
use gary::graph::indexer::index_repo;
use gary::store::{Store, StoreMode};
use gary::tui::anim;
use gary::tui::app::{
    AppState, CollisionSeverity, Modal, Tab, compute_collisions, fuzzy_score, split_main_layout,
};
use gary::tui::diff::highlight_diff;
use gary::tui::ui;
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

            for tab in [Tab::Pulse, Tab::Board, Tab::Radar, Tab::Gate] {
                app.tab = tab;
                if tab == Tab::Radar {
                    app.ensure_selected_radar_graph();
                }
                app.modal = Modal::None;
                terminal.draw(|f| ui::draw(f, &app)).unwrap();
            }

            app.feed_gary();
            app.pat_gary();
            app.cycle_gary_hat();
            app.tab = Tab::Pulse;
            app.modal = Modal::None;
            terminal.draw(|f| ui::draw(f, &app)).unwrap();

            app.modal = Modal::Palette {
                query: "gate".into(),
                selected: 0,
            };
            terminal.draw(|f| ui::draw(f, &app)).unwrap();

            app.modal = Modal::Help;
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
