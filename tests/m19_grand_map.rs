//! `gary map`: the visual, plain-language map of a project.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::LazyLock;

use gary::core::map::{FeatureStatus, MAP_PATH, ProjectMap, build_project_map, render_html};
use gary::graph::indexer::index_repo;
use gary::store::paths::{ProjectPaths, StoreMode};
use gary::store::Store;
use tempfile::TempDir;

const MAP: &str = "\
# Corner Shop

Sells things to **neighbours**, from any
[browser](https://example.com).

## How it works

1. **Browse**: Look around.
2. Pay: Hand over the money.

## Blueprint

### Counter
Where people pay.
- Files: src/counter
- Connects to: Stock room (checks what is left, then reserves it), Moon

### Stock room
Knows what is
left.
- Files: `src/stock`, src/gone

## Features

### Pay by card
Tap and go.
- Status: planned
- Uses: Counter, Stock room
- Tasks: T1, T2

### Gift wrap
Looks nice.
- Uses: Counter

## Design

### One till
Simple.
- Instead of: many tills
- Trade-off: a queue on
  busy days

## Gossip
";

/// Every store registers itself here instead of in the developer's real data
/// directory. Set once, before the first store opens, and never changed.
static DATA_DIR: LazyLock<TempDir> = LazyLock::new(|| {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: tests touch the environment only after this has run.
    unsafe { std::env::set_var("GARY_DATA_DIR", dir.path()) };
    dir
});

struct Fixture {
    dir: TempDir,
    store: Store,
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

impl Fixture {
    fn new() -> Self {
        LazyLock::force(&DATA_DIR);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "README.md", "# Shop\n\n[![badge](x)](y)\n\n**A tiny shop.**\nOpen daily.\n");
        write(root, "src/lib.rs", "pub mod counter;\npub mod stock;\n");
        write(root, "src/counter/mod.rs", "use crate::stock::left;\npub fn pay() { left(); }\n");
        write(root, "src/stock/mod.rs", "pub fn left() -> u32 { 1 }\n");
        write(root, "tests/pay.rs", "#[test]\nfn pays() {}\n");
        git(root, &["init", "-q"]);
        git(root, &["config", "user.name", "Gary Test"]);
        git(root, &["config", "user.email", "gary@example.com"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "init"]);
        let mut store = Store::init(root, StoreMode::Local).unwrap();
        index_repo(&mut store, true).unwrap();
        Self { dir, store }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn map(&self) -> ProjectMap {
        build_project_map(&self.store, self.root()).unwrap()
    }

    fn add_task(&self, id: &str, plan: &str, status: &str) {
        self.store
            .conn
            .execute(
                "INSERT OR IGNORE INTO plans (plan_id, title, goal, created_at, updated_at)
                 VALUES (?1, 'Plan ' || ?1, 'Goal of ' || ?1, 1, 1)",
                [plan],
            )
            .unwrap();
        self.store
            .conn
            .execute(
                "INSERT INTO tasks (task_id, title, status, modules_json, plan_id, created_at, updated_at)
                 VALUES (?1, 'Do it', ?2, '[\"src/stock/mod.rs\"]', ?3, 1, 1)",
                [id, status, plan],
            )
            .unwrap();
    }

    fn gary(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gary"))
            .current_dir(self.root())
            .env("GARY_DATA_DIR", DATA_DIR.path())
            .args(args)
            .output()
            .unwrap()
    }
}

#[test]
fn written_map_is_read_as_plain_words() {
    let fx = Fixture::new();
    write(fx.root(), MAP_PATH, MAP);
    let map = fx.map();

    assert!(map.written);
    assert_eq!(map.project_name, "Corner Shop");
    assert_eq!(map.summary, "Sells things to neighbours, from any browser.");
    let steps: Vec<_> = map.steps.iter().map(|s| (s.title.as_str(), s.text.as_str())).collect();
    assert_eq!(steps, [("Browse", "Look around."), ("Pay", "Hand over the money.")]);

    assert_eq!(map.parts[1].name, "Stock room");
    assert_eq!(map.parts[1].text, "Knows what is left.");
    assert_eq!(map.parts[1].files, ["src/stock", "src/gone"]);
    assert_eq!(map.parts[1].file_count, 1);
    assert_eq!(map.links.len(), 1);
    assert_eq!((map.links[0].from, map.links[0].to), (0, 1));
    assert_eq!(map.links[0].reason, "checks what is left, then reserves it");

    assert_eq!(map.features[0].uses, [0, 1]);
    assert_eq!(map.decisions[0].instead_of, "many tills");
    assert_eq!(map.decisions[0].trade_off, "a queue on busy days");
}

#[test]
fn map_says_where_it_disagrees_with_the_project() {
    let fx = Fixture::new();
    write(fx.root(), MAP_PATH, MAP);
    write(fx.root(), "src/till/a.rs", "pub fn a() {}\n");
    write(fx.root(), "src/till/b.rs", "pub fn b() {}\n");
    let mut store = Store::open(fx.root()).unwrap();
    index_repo(&mut store, false).unwrap();

    let mut notes = fx.map().notes;
    notes.sort();
    assert_eq!(
        notes,
        [
            "\"Counter\" connects to \"Moon\", but the blueprint has no part with that name.",
            "\"Stock room\" points to src/gone, which is not in the project.",
            "No part of the map covers src/till (2 files).",
            "The feature \"Gift wrap\" does not say whether it is working, building or planned.",
            "The section \"Gossip\" is not one Gary knows, so it is not drawn.",
        ]
    );
}

#[test]
fn paths_outside_the_project_are_never_followed() {
    let fx = Fixture::new();
    write(fx.root(), MAP_PATH, "## Blueprint\n\n### Out\n- Files: ../, /etc\n");
    assert_eq!(fx.map().notes.iter().filter(|n| n.contains("not in the project")).count(), 2);
}

#[test]
fn feature_progress_follows_the_tasks() {
    let fx = Fixture::new();
    write(fx.root(), MAP_PATH, MAP);
    assert_eq!(fx.map().features[0].status, FeatureStatus::Planned);

    fx.add_task("T1", "P001", "done");
    fx.add_task("T2", "P001", "ready");
    fx.add_task("X1", "P002", "in_progress");
    let map = fx.map();
    let card = &map.features[0];
    assert_eq!(card.status, FeatureStatus::Building);
    assert_eq!((card.tasks_done, card.tasks_total), (1, 2));

    // P001 is already told by "Pay by card"; P002 is new to the map.
    let names: Vec<_> = map.features.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Pay by card", "Gift wrap", "Plan P002"]);
    assert_eq!(map.features[2].uses, [1]);
    assert_eq!(map.features[2].status, FeatureStatus::Building);
}

#[test]
fn without_a_written_map_a_draft_comes_from_the_code() {
    let fx = Fixture::new();
    fx.add_task("T1", "P001", "done");
    let map = fx.map();

    assert!(!map.written);
    assert_eq!(map.summary, "A tiny shop. Open daily.");
    let names: Vec<_> = map.parts.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"Counter") && names.contains(&"Stock"), "{names:?}");
    assert!(!names.contains(&"Tests"), "{names:?}");
    let at = |name: &str| map.parts.iter().position(|p| p.name == name).unwrap();
    assert!(map.links.iter().any(|l| l.from == at("Counter") && l.to == at("Stock")));
    assert_eq!(map.features[0].name, "Plan P001");
    assert_eq!(map.features[0].status, FeatureStatus::Working);
    assert!(map.prompt.contains(MAP_PATH) && map.prompt.contains("src/counter uses src/stock"));
}

#[test]
fn text_in_the_map_cannot_break_out_of_the_page() {
    let map = ProjectMap {
        project_name: "</script><script>alert(1)</script><!--".into(),
        ..Default::default()
    };
    let html = render_html(&map).unwrap();
    assert!(!html.contains("alert(1)</script>"));
    assert!(html.contains("\\u003c/script>\\u003cscript>alert(1)"));
}

#[test]
fn cli_saves_the_page_outside_the_project_and_draws_a_worktree_copy() {
    let fx = Fixture::new();
    write(fx.root(), MAP_PATH, MAP);
    let out = fx.gary(&["map"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Grand map of Corner Shop: 2 parts, 2 features, 1 design choices"), "{text}");
    assert!(text.contains("Worth checking:"), "{text}");
    let page = std::fs::read_to_string(fx.root().join(".gary/grand-map.html")).unwrap();
    assert!(page.contains("\"project_name\":\"Corner Shop\""));
    // People share this file, so it must not reveal where the project lives.
    let folder = fx.root().file_name().unwrap().to_str().unwrap();
    assert!(!page.contains(folder));

    let other = tempfile::tempdir().unwrap();
    let tree = other.path().join("tree");
    git(fx.root(), &["worktree", "add", "-q", tree.to_str().unwrap()]);
    write(&tree, MAP_PATH, "# From the worktree\n");
    let out = fx.gary(&["--repo", tree.to_str().unwrap(), "map", "--json"]);
    let map: ProjectMap = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(map.project_name, "From the worktree");
}

/// Gary's own map is the example people copy, so it has to stay true.
#[test]
fn garys_own_map_matches_its_code() {
    LazyLock::force(&DATA_DIR);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let state = tempfile::tempdir().unwrap();
    let mut paths = ProjectPaths::for_mode(root.to_path_buf(), StoreMode::Local).unwrap();
    paths.state_dir = state.path().to_path_buf();
    paths.db_path = state.path().join("state.db");
    paths.worktrees_dir = state.path().join("worktrees");
    let mut store = Store::open_at_paths(paths).unwrap();
    index_repo(&mut store, true).unwrap();
    let map = build_project_map(&store, root).unwrap();
    assert!(map.parts.len() >= 5 && !map.features.is_empty() && !map.decisions.is_empty());
    assert_eq!(map.notes, Vec::<String>::new());
}
