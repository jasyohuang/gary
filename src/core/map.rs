//! The grand map: a plain-language, visual picture of a project for people.
//!
//! The words come from `docs/GRAND_MAP.md` (see `assets/map/writing-guide.md`).
//! Without that file, a rough draft is built from the CodeGraph and the plans.
//! Task progress is always read live from the ledger.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Component, Path};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::core::brief::{self, TaskRecord};
use crate::core::{mastermind, plan};
use crate::graph::query::module_coupling_table;
use crate::store::Store;

pub const MAP_PATH: &str = "docs/GRAND_MAP.md";
/// The self-contained page that draws a [`ProjectMap`].
pub const MAP_PAGE: &str = include_str!("../../assets/map/map.html");
const WRITING_GUIDE: &str = include_str!("../../assets/map/writing-guide.md");
const DATA_SLOT: &str = "/*GARY_MAP_DATA*/ null";

const MAX_MAP_BYTES: u64 = 512 * 1024;
const MAX_DRAFT_PARTS: usize = 10;
const MAX_DRAFT_LINKS_PER_PART: usize = 2;
/// Folders smaller than this are not worth reporting as missing from the map.
const MIN_UNMAPPED_FILES: usize = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapStep {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapPart {
    pub name: String,
    pub text: String,
    pub files: Vec<String>,
    /// Indexed source files that live under `files`.
    pub file_count: usize,
}

/// `from` relies on `to` (indexes into [`ProjectMap::parts`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapLink {
    pub from: usize,
    pub to: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FeatureStatus {
    Working,
    Building,
    Planned,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapFeature {
    pub name: String,
    pub text: String,
    pub status: FeatureStatus,
    /// Indexes into [`ProjectMap::parts`].
    pub uses: Vec<usize>,
    pub tasks_done: usize,
    pub tasks_total: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapDecision {
    pub title: String,
    pub text: String,
    pub instead_of: String,
    pub trade_off: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectMap {
    pub project_name: String,
    /// `false` when this is a draft built from the code instead of a written map.
    pub written: bool,
    pub summary: String,
    pub steps: Vec<MapStep>,
    pub parts: Vec<MapPart>,
    pub links: Vec<MapLink>,
    pub features: Vec<MapFeature>,
    pub decisions: Vec<MapDecision>,
    /// Places where the map and the project disagree, in plain sentences.
    pub notes: Vec<String>,
    /// Prompt that asks an AI assistant to write or refresh the map.
    pub prompt: String,
}

/// Build the map for the checkout at `source_root`, which is the repository
/// root or one of its linked worktrees.
pub fn build_project_map(store: &Store, source_root: &Path) -> anyhow::Result<ProjectMap> {
    let code = CodeFacts::load(store)?;
    let tasks = brief::list_tasks(&store.conn)?;
    let path = source_root.join(MAP_PATH);

    let (mut map, tracked_tasks) = if path.is_file() {
        let size = std::fs::metadata(&path)?.len();
        anyhow::ensure!(
            size <= MAX_MAP_BYTES,
            "{MAP_PATH} is too large to draw ({} KB, limit {} KB)",
            size / 1024,
            MAX_MAP_BYTES / 1024
        );
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        written_map(&raw, source_root, &code, &tasks)
    } else {
        (draft_map(store, source_root, &code)?, BTreeSet::new())
    };

    add_plans(store, &mut map, &tasks, &tracked_tasks)?;
    if map.project_name.is_empty() {
        map.project_name = repo_name(&store.paths.root);
    }
    map.prompt = writing_prompt(&map, &code);
    Ok(map)
}

/// Render `map` as one HTML file that works offline.
pub fn render_html(map: &ProjectMap) -> anyhow::Result<String> {
    // `<` never appears raw, so no text in the map can close the script tag.
    let json = serde_json::to_string(map)?.replace('<', "\\u003c");
    anyhow::ensure!(MAP_PAGE.contains(DATA_SLOT), "map page has no data slot");
    Ok(MAP_PAGE.replacen(DATA_SLOT, &json, 1))
}

// ---------------------------------------------------------------------------
// Facts from the code
// ---------------------------------------------------------------------------

struct CodeFacts {
    /// Indexed file path and language.
    files: Vec<(String, String)>,
    /// File pairs where the first uses the second, with the number of places.
    uses: Vec<(String, String, usize)>,
}

impl CodeFacts {
    fn load(store: &Store) -> anyhow::Result<Self> {
        let files = module_coupling_table(&store.conn)?
            .into_iter()
            .map(|r| (r.file_path, r.language))
            .filter(|(path, _)| !is_test_path(path))
            .collect();
        let mut stmt = store.conn.prepare(
            "SELECT src.file_path, dst.file_path, COUNT(*)
             FROM graph_edges e
             JOIN graph_nodes src ON src.node_id = e.src_node_id
             JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
             WHERE src.file_path != dst.file_path
             GROUP BY src.file_path, dst.file_path",
        )?;
        let uses = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { files, uses })
    }

    /// Count uses between groups of files. `group_of` maps a path to its group.
    fn uses_between<K: Ord + Clone>(
        &self,
        group_of: impl Fn(&str) -> Option<K>,
    ) -> Vec<(K, K, usize)> {
        let mut totals: BTreeMap<(K, K), usize> = BTreeMap::new();
        for (src, dst, count) in &self.uses {
            if let (Some(a), Some(b)) = (group_of(src), group_of(dst))
                && a != b
            {
                *totals.entry((a, b)).or_default() += count;
            }
        }
        let mut out: Vec<_> = totals.into_iter().map(|((a, b), n)| (a, b, n)).collect();
        out.sort_by_key(|(_, _, n)| std::cmp::Reverse(*n));
        out
    }
}

fn is_test_path(path: &str) -> bool {
    path.split('/').any(|seg| {
        matches!(seg, "tests" | "test" | "__tests__" | "spec" | "fixtures")
            || seg.contains(".test.")
            || seg.contains(".spec.")
            || seg.ends_with("_test.go")
    })
}

/// The folder a file is grouped under: at most two levels deep.
fn folder_of(path: &str) -> String {
    let mut segs: Vec<&str> = path.split('/').collect();
    segs.pop();
    segs.truncate(2);
    segs.join("/")
}

fn is_under(file: &str, prefix: &str) -> bool {
    file == prefix
        || file
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The part that owns `file`: the one with the longest matching path.
fn part_of(parts: &[MapPart], file: &str) -> Option<usize> {
    parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.files.iter().map(move |f| (i, f)))
        .filter(|(_, f)| is_under(file, f))
        .max_by_key(|(_, f)| f.len())
        .map(|(i, _)| i)
}

fn repo_name(root: &Path) -> String {
    root.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("This project")
        .to_string()
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---------------------------------------------------------------------------
// The written map
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Entry {
    title: String,
    text: String,
    fields: HashMap<&'static str, String>,
}

const FIELDS: &[&str] = &[
    "files",
    "connects to",
    "status",
    "uses",
    "tasks",
    "instead of",
    "trade-off",
];

#[derive(Default)]
struct Section {
    title: String,
    /// Lines before the first `###`.
    intro: Vec<String>,
    entries: Vec<Entry>,
}

/// Returns the map and the ids of the tasks its features track.
fn written_map(
    raw: &str,
    source_root: &Path,
    code: &CodeFacts,
    tasks: &[TaskRecord],
) -> (ProjectMap, BTreeSet<String>) {
    let (title, sections) = parse_sections(raw);
    let mut map = ProjectMap {
        project_name: title,
        written: true,
        ..Default::default()
    };
    let mut parts = Vec::new();
    let mut features = Vec::new();

    for section in sections {
        let name = section.title.to_lowercase();
        if name.is_empty() {
            map.summary = paragraphs(&section.intro);
        } else if name.starts_with("how it works") {
            map.steps = section.intro.iter().filter_map(|l| parse_step(l)).collect();
        } else if name.starts_with("blueprint") {
            parts = section.entries;
        } else if name.starts_with("feature") {
            features = section.entries;
        } else if name.starts_with("design") {
            map.decisions = section
                .entries
                .into_iter()
                .map(|mut e| MapDecision {
                    instead_of: e.fields.remove("instead of").unwrap_or_default(),
                    trade_off: e.fields.remove("trade-off").unwrap_or_default(),
                    title: e.title,
                    text: e.text,
                })
                .collect();
        } else {
            map.notes.push(format!(
                "The section \"{}\" is not one Gary knows, so it is not drawn.",
                section.title
            ));
        }
    }

    for entry in &parts {
        let files = split_list(entry.field("files"))
            .into_iter()
            .map(|(path, _)| clean_path(&path))
            .filter(|p| !p.is_empty())
            .collect();
        map.parts.push(MapPart {
            name: entry.title.clone(),
            text: entry.text.clone(),
            files,
            file_count: 0,
        });
    }
    count_files(&mut map.parts, code);
    check_files(&mut map, source_root, code);

    for (from, entry) in parts.iter().enumerate() {
        for (name, reason) in split_list(entry.field("connects to")) {
            match find_part(&map.parts, &name) {
                Some(to) if to != from => map.links.push(MapLink { from, to, reason }),
                Some(_) => {}
                None => map.notes.push(format!(
                    "\"{}\" connects to \"{name}\", but the blueprint has no part with that name.",
                    entry.title
                )),
            }
        }
    }

    let mut tracked_tasks = BTreeSet::new();
    for entry in features {
        let mut uses = Vec::new();
        for (name, _) in split_list(entry.field("uses")) {
            match find_part(&map.parts, &name) {
                Some(i) if !uses.contains(&i) => uses.push(i),
                Some(_) => {}
                None => map.notes.push(format!(
                    "The feature \"{}\" uses \"{name}\", but the blueprint has no part with that name.",
                    entry.title
                )),
            }
        }
        let wanted: BTreeSet<String> = split_list(entry.field("tasks"))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let mine: Vec<&TaskRecord> =
            tasks.iter().filter(|t| wanted.contains(&t.task_id)).collect();
        let stated = parse_status(entry.field("status"));
        // Tasks are live, so they win over a status written down earlier.
        // A working feature stays working while tasks improve it.
        let status = if mine.is_empty() || stated == FeatureStatus::Working {
            stated
        } else {
            status_from_tasks(&mine)
        };
        if status == FeatureStatus::Unknown {
            map.notes.push(format!(
                "The feature \"{}\" does not say whether it is working, building or planned.",
                entry.title
            ));
        }
        map.features.push(MapFeature {
            name: entry.title,
            text: entry.text,
            status,
            uses,
            tasks_done: mine.iter().filter(|t| t.status == "done").count(),
            tasks_total: mine.len(),
        });
        tracked_tasks.extend(wanted);
    }
    (map, tracked_tasks)
}

impl Entry {
    fn field(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or_default()
    }
}

/// Split the file into its title and `##` sections. The text above the first
/// `##` becomes a section with an empty title.
fn parse_sections(raw: &str) -> (String, Vec<Section>) {
    let mut title = String::new();
    let mut sections = vec![Section::default()];
    let mut body: Vec<String> = Vec::new();
    let mut in_comment = false;

    fn flush(section: &mut Section, body: &mut Vec<String>) {
        let lines = std::mem::take(body);
        match section.entries.last_mut() {
            Some(entry) => fill_entry(entry, &lines),
            None => section.intro = lines,
        }
    }

    for line in raw.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if in_comment || trimmed.starts_with("<!--") {
            in_comment = !trimmed.contains("-->");
            continue;
        }
        let current = sections.last_mut().expect("sections is never empty");
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush(current, &mut body);
            current.entries.push(Entry { title: plain(rest), ..Default::default() });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            flush(current, &mut body);
            sections.push(Section { title: plain(rest), ..Default::default() });
        } else if let Some(rest) = trimmed.strip_prefix("# ")
            && title.is_empty()
        {
            title = plain(rest);
        } else {
            body.push(trimmed.to_string());
        }
    }
    flush(sections.last_mut().expect("sections is never empty"), &mut body);
    (title, sections)
}

fn fill_entry(entry: &mut Entry, lines: &[String]) {
    let mut text = Vec::new();
    let mut last_field: Option<&'static str> = None;
    for line in lines {
        let bullet = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        let field = bullet.and_then(|b| {
            let (key, value) = b.split_once(':')?;
            let key = plain(key).to_lowercase().replace("tradeoff", "trade-off");
            let key = FIELDS.iter().find(|f| **f == key)?;
            Some((*key, plain(value.trim_start_matches("**"))))
        });
        if let Some((key, value)) = field {
            entry.fields.insert(key, value);
            last_field = Some(key);
        } else if let Some(key) = last_field.filter(|_| bullet.is_none() && !line.is_empty()) {
            // A wrapped line continues the field above it.
            let value = entry.fields.entry(key).or_default();
            value.push(' ');
            value.push_str(&plain(line));
        } else {
            last_field = None;
            text.push(line.clone());
        }
    }
    entry.text = paragraphs(&text);
}

/// Join wrapped lines, keeping blank lines and bullets as separate paragraphs.
fn paragraphs(lines: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in lines {
        let line = line.trim_start_matches("> ");
        if line.is_empty() || line == ">" {
            open = false;
            continue;
        }
        let bullet = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        match (out.last_mut(), bullet) {
            (Some(last), None) if open => {
                last.push(' ');
                last.push_str(&plain(line));
            }
            _ => out.push(plain(bullet.unwrap_or(line))),
        }
        open = true;
    }
    out.join("\n\n")
}

/// `1. **Title**: text` or `1. Title: text`.
fn parse_step(line: &str) -> Option<MapStep> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = line[digits..].strip_prefix(['.', ')'])?.trim();
    let bold = rest
        .strip_prefix("**")
        .and_then(|r| r.split_once("**"))
        .map(|(title, text)| (title, text.trim_start_matches([':', '.', ' '])));
    let (title, text) = bold.or_else(|| rest.split_once(": ")).unwrap_or((rest, ""));
    Some(MapStep {
        title: plain(title).trim_end_matches([':', '.']).to_string(),
        text: plain(text),
    })
}

/// Remove inline Markdown so the page can show the words as they are.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim();
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some((label, after)) = rest[1..].split_once("](")
            && let Some((_, tail)) = after.split_once(')')
            && !label.contains('[')
        {
            out.push_str(&plain(label));
            rest = tail;
            continue;
        }
        if let Some(tail) = rest.strip_prefix("**") {
            rest = tail;
            continue;
        }
        if c != '`' {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.trim().to_string()
}

/// Split `A (why, and how), B` into names and reasons. Commas and semicolons
/// inside parentheses do not split.
fn split_list(value: &str) -> Vec<(String, String)> {
    let mut items = vec![String::new()];
    let mut depth = 0usize;
    for c in value.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && matches!(c, ',' | ';') {
            items.push(String::new());
        } else {
            items.last_mut().expect("items is never empty").push(c);
        }
    }
    items
        .iter()
        .map(|item| match item.split_once('(') {
            Some((name, reason)) => {
                let reason = reason.trim();
                let reason = reason.strip_suffix(')').unwrap_or(reason);
                (name.trim().to_string(), reason.trim().to_string())
            }
            None => (item.trim().to_string(), String::new()),
        })
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

fn clean_path(raw: &str) -> String {
    raw.trim_start_matches("./")
        .trim_end_matches("**")
        .trim_end_matches('*')
        .trim_end_matches('/')
        .to_string()
}

fn find_part(parts: &[MapPart], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    parts.iter().position(|p| p.name.to_lowercase() == name)
}

fn parse_status(raw: &str) -> FeatureStatus {
    match raw.trim().to_lowercase().as_str() {
        "working" | "done" | "live" | "shipped" => FeatureStatus::Working,
        "building" | "in progress" => FeatureStatus::Building,
        "planned" | "idea" | "later" => FeatureStatus::Planned,
        _ => FeatureStatus::Unknown,
    }
}

fn status_from_tasks(tasks: &[&TaskRecord]) -> FeatureStatus {
    if tasks.is_empty() {
        FeatureStatus::Planned
    } else if tasks.iter().all(|t| t.status == "done") {
        FeatureStatus::Working
    } else if tasks.iter().all(|t| t.status == "ready") {
        FeatureStatus::Planned
    } else {
        FeatureStatus::Building
    }
}

fn count_files(parts: &mut [MapPart], code: &CodeFacts) {
    let mut counts = vec![0; parts.len()];
    for (file, _) in &code.files {
        if let Some(i) = part_of(parts, file) {
            counts[i] += 1;
        }
    }
    for (part, n) in parts.iter_mut().zip(counts) {
        part.file_count = n;
    }
}

/// Note paths that are gone and folders the map does not mention.
fn check_files(map: &mut ProjectMap, source_root: &Path, code: &CodeFacts) {
    for part in &map.parts {
        for file in &part.files {
            let inside = Path::new(file)
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
            if !inside || !source_root.join(file).exists() {
                map.notes.push(format!(
                    "\"{}\" points to {file}, which is not in the project.",
                    part.name
                ));
            }
        }
    }

    if map.parts.is_empty() {
        return;
    }
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();
    for (file, _) in &code.files {
        if part_of(&map.parts, file).is_none() {
            *missing.entry(folder_of(file)).or_default() += 1;
        }
    }
    missing.retain(|dir, n| !dir.is_empty() && *n >= MIN_UNMAPPED_FILES);
    if !missing.is_empty() {
        let dirs: Vec<String> = missing
            .iter()
            .map(|(dir, n)| format!("{dir} ({})", count(*n, "file", "files")))
            .collect();
        map.notes.push(format!(
            "No part of the map covers {}.",
            dirs.join(", ")
        ));
    }
}

// ---------------------------------------------------------------------------
// The draft map, used until someone writes one
// ---------------------------------------------------------------------------

fn draft_map(store: &Store, source_root: &Path, code: &CodeFacts) -> anyhow::Result<ProjectMap> {
    let doc = mastermind::load_doc(&store.conn);
    let summary = readme_summary(source_root)
        .or_else(|| Some(doc.project_goal.trim().to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_default();

    let mut folders: BTreeMap<String, BTreeMap<&str, usize>> = BTreeMap::new();
    for (file, language) in &code.files {
        *folders
            .entry(folder_of(file))
            .or_default()
            .entry(language)
            .or_default() += 1;
    }
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort_by_key(|(_, langs)| std::cmp::Reverse(langs.values().sum::<usize>()));
    folders.truncate(MAX_DRAFT_PARTS);

    let index: HashMap<&str, usize> = folders
        .iter()
        .enumerate()
        .map(|(i, (dir, _))| (dir.as_str(), i))
        .collect();
    let uses = code.uses_between(|f| {
        // Tests use everything, so they say little about how parts connect.
        if is_test_path(f) {
            return None;
        }
        index.get(folder_of(f).as_str()).copied()
    });

    let mut links: Vec<MapLink> = Vec::new();
    for &(from, to, n) in &uses {
        let outgoing = links.iter().filter(|l| l.from == from).count();
        let reversed = links.iter().any(|l| l.from == to && l.to == from);
        if outgoing < MAX_DRAFT_LINKS_PER_PART && !reversed {
            let reason = format!("uses it in {}", count(n, "place", "places"));
            links.push(MapLink { from, to, reason });
        }
    }

    let names = folder_names(folders.iter().map(|(dir, _)| dir.as_str()));
    let parts = folders
        .iter()
        .zip(names)
        .enumerate()
        .map(|(i, ((dir, langs), name))| {
            let file_count = langs.values().sum();
            let main_language = langs
                .iter()
                .max_by_key(|(_, n)| **n)
                .map(|(l, _)| language_name(l))
                .unwrap_or_default();
            let users = uses.iter().filter(|(_, to, _)| *to == i).count();
            let mut text = format!(
                "{}, mostly {main_language}.",
                count(file_count, "file", "files")
            );
            if users > 0 {
                let _ = write!(
                    text,
                    " {} on it.",
                    count(users, "other part relies", "other parts rely")
                );
            }
            MapPart {
                name,
                text,
                files: if dir.is_empty() { Vec::new() } else { vec![dir.clone()] },
                file_count,
            }
        })
        .collect();

    let decisions = doc
        .decisions
        .iter()
        .map(|d| MapDecision { title: plain(d), ..Default::default() })
        .collect();

    Ok(ProjectMap {
        summary,
        parts,
        links,
        decisions,
        ..Default::default()
    })
}

/// Turn folder paths into short names, keeping them distinct.
fn folder_names<'a>(dirs: impl Iterator<Item = &'a str>) -> Vec<String> {
    let dirs: Vec<&str> = dirs.collect();
    let short: Vec<String> = dirs
        .iter()
        .map(|dir| {
            let mut segs = dir.rsplit('/');
            let last = segs.next().unwrap_or_default();
            let generic = matches!(last, "src" | "lib" | "app" | "pkg" | "source");
            let name = match segs.next() {
                Some(parent) if generic => parent,
                _ => last,
            };
            humanize(name)
        })
        .collect();
    short
        .iter()
        .zip(&dirs)
        .map(|(name, dir)| {
            if dir.is_empty() {
                "Top-level files".to_string()
            } else if short.iter().filter(|n| *n == name).count() > 1 {
                format!("{name} ({dir})")
            } else {
                name.clone()
            }
        })
        .collect()
}

fn humanize(name: &str) -> String {
    let spaced = name.replace(['-', '_', '.'], " ");
    let mut chars = spaced.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name.to_string(),
    }
}

fn language_name(id: &str) -> String {
    match id {
        "javascript" => "JavaScript".into(),
        "typescript" | "tsx" => "TypeScript".into(),
        "cpp" => "C++".into(),
        "bash" => "shell scripts".into(),
        other => humanize(other),
    }
}

/// The first paragraph of prose in the README.
fn readme_summary(source_root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(source_root.join("README.md")).ok()?;
    let mut in_code = false;
    let mut para: Vec<&str> = Vec::new();
    for line in raw.lines().map(str::trim) {
        if line.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        let prose = !in_code
            && !line.is_empty()
            && !line.starts_with(['#', '<', '|', '!', '>', '-', '=', '*'])
            && !line.starts_with("[!")
            && !line.starts_with("[![");
        // A bold opening sentence is prose; a `* ` bullet is not.
        if prose || (!in_code && line.starts_with("**")) {
            para.push(line);
        } else if !para.is_empty() {
            break;
        }
    }
    let text = plain(&para.join(" "));
    (!text.is_empty()).then_some(text)
}

// ---------------------------------------------------------------------------
// Live plans and the writing prompt
// ---------------------------------------------------------------------------

/// Add plans as features: all of them on a draft, and on a written map only
/// the active ones that no written feature tracks.
fn add_plans(
    store: &Store,
    map: &mut ProjectMap,
    tasks: &[TaskRecord],
    tracked_tasks: &BTreeSet<String>,
) -> anyhow::Result<()> {
    let tracked: BTreeSet<&str> = tasks
        .iter()
        .filter(|t| tracked_tasks.contains(&t.task_id))
        .filter_map(|t| t.plan_id.as_deref())
        .collect();
    for p in plan::list_plans(&store.conn)? {
        let shown = if map.written { p.status == "active" } else { p.status != "archived" };
        if !shown || tracked.contains(p.plan_id.as_str()) {
            continue;
        }
        let mine: Vec<&TaskRecord> = tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(p.plan_id.as_str()))
            .collect();
        let uses: BTreeSet<usize> = mine
            .iter()
            .flat_map(|t| &t.modules)
            .filter_map(|m| part_of(&map.parts, m))
            .collect();
        map.features.push(MapFeature {
            name: plain(&p.title),
            text: plain(&p.goal),
            status: status_from_tasks(&mine),
            uses: uses.into_iter().collect(),
            tasks_done: p.done_tasks,
            tasks_total: p.total_tasks,
        });
    }
    Ok(())
}

/// The writing guide plus what Gary already knows, so the assistant can start
/// from facts instead of exploring the whole repository.
///
/// It names the project but not its folder: the saved page includes this prompt,
/// and people share that page.
fn writing_prompt(map: &ProjectMap, code: &CodeFacts) -> String {
    let mut out = format!("Project: {}\n\n{}", map.project_name, WRITING_GUIDE.trim_end());

    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    for (file, _) in &code.files {
        *folders.entry(folder_of(file)).or_default() += 1;
    }
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    if !folders.is_empty() {
        out.push_str("\n\n## What Gary found in the code\n\nFolders by size:\n");
        for (dir, n) in folders.iter().take(20) {
            let dir = if dir.is_empty() { "(top level)" } else { dir };
            let _ = writeln!(out, "- {dir}: {}", count(*n, "file", "files"));
        }
    }
    let uses = code.uses_between(|f| (!is_test_path(f)).then(|| folder_of(f)));
    if !uses.is_empty() {
        out.push_str("\nStrongest connections:\n");
        for (from, to, n) in uses.iter().take(20) {
            let _ = writeln!(out, "- {from} uses {to} in {}", count(*n, "place", "places"));
        }
    }
    if !map.notes.is_empty() {
        out.push_str("\n## Worth checking in the current map\n\n");
        for note in &map.notes {
            let _ = writeln!(out, "- {note}");
        }
    }
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_strips_inline_markdown_but_keeps_ordinary_punctuation() {
        assert_eq!(plain("**Bold** `code` and [a link](https://x.y)"), "Bold code and a link");
        assert_eq!(plain("list[0] costs 2 * 3 (six)"), "list[0] costs 2 * 3 (six)");
    }

    #[test]
    fn split_list_keeps_commas_inside_reasons() {
        assert_eq!(
            split_list("Notebook (saves, then reads), Code reader; Cockpit"),
            vec![
                ("Notebook".into(), "saves, then reads".into()),
                ("Code reader".into(), String::new()),
                ("Cockpit".into(), String::new()),
            ]
        );
    }

    #[test]
    fn steps_accept_bold_and_plain_titles() {
        let step = |t: &str, x: &str| Some(MapStep { title: t.into(), text: x.into() });
        assert_eq!(parse_step("1. **Plan it**: split the work."), step("Plan it", "split the work."));
        assert_eq!(parse_step("2) Build: write code"), step("Build", "write code"));
        assert_eq!(parse_step("Not a step"), None);
    }

    #[test]
    fn part_of_prefers_the_most_specific_path() {
        let part = |f: &str| MapPart { files: vec![f.into()], ..Default::default() };
        let parts = [part("src"), part("src/core")];
        assert_eq!(part_of(&parts, "src/core/a.rs"), Some(1));
        assert_eq!(part_of(&parts, "src/corelib/a.rs"), Some(0));
        assert_eq!(part_of(&parts, "docs/a.md"), None);
    }
}
