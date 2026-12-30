use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ignore::WalkBuilder;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use streaming_iterator::StreamingIterator;
use tree_sitter::{Parser, Query, QueryCursor};

use crate::graph::languages::{self, CompiledLanguage, LangId};
use crate::graph::resolve;
use crate::store::Store;
use crate::util::now_ms;

const MAX_FILE_BYTES: u64 = 1_048_576; // 1 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    pub files_scanned: usize,
    pub files_changed: usize,
    pub nodes: usize,
    pub edges: usize,
    pub ms: u64,
}

struct ParsedDef {
    symbol_name: String,
    kind: String,
    start_line: i64,
    end_line: i64,
    signature: String,
}

struct ParsedCall {
    callee_name: String,
    line: i64,
}

struct ParsedFile {
    file_path: String,
    file_hash: String,
    language: &'static str,
    line_count: i64,
    defs: Vec<ParsedDef>,
    calls: Vec<ParsedCall>,
    imports: Vec<String>,
}

/// Incrementally index (or with `full = true`, rebuild) the repository's CodeGraph.
pub fn index_repo(store: &mut Store, full: bool) -> anyhow::Result<IndexStats> {
    index_repo_counting(store, full, &AtomicUsize::new(0))
}

/// [`index_repo`] that keeps the number of files read so far in `progress`.
pub fn index_repo_counting(
    store: &mut Store,
    full: bool,
    progress: &AtomicUsize,
) -> anyhow::Result<IndexStats> {
    let t0 = Instant::now();
    let compiled = languages::compile_all()?;

    let existing_hashes: HashMap<String, String> = if full {
        HashMap::new()
    } else {
        let mut stmt = store
            .conn
            .prepare("SELECT file_path, file_hash FROM graph_files")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for r in rows {
            let (p, h) = r?;
            map.insert(p, h);
        }
        map
    };

    let root = store.paths.root.clone();
    let worktrees_dir = store.paths.worktrees_dir.clone();

    let mut files_scanned = 0usize;
    let mut seen_paths = HashSet::new();
    let mut parsed_files = Vec::new();
    let mut parser = Parser::new();

    let walker = WalkBuilder::new(&root)
        .filter_entry(move |entry| {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str())
                && (name == ".git" || name == ".gary")
            {
                return false;
            }
            !(p == worktrees_dir.as_path() || p.starts_with(&worktrees_dir))
        })
        .build();

    for entry in walker {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(lang_id) = languages::detect_language(path) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(rel) = path.strip_prefix(&root) else {
            continue;
        };
        let rel_path = to_forward_slashes(rel);
        let Ok(bytes) = fs::read(path) else {
            continue;
        };

        files_scanned += 1;
        progress.store(files_scanned, Ordering::Relaxed);
        seen_paths.insert(rel_path.clone());

        let file_hash = blake3::hash(&bytes).to_hex().to_string();
        if !full && existing_hashes.get(&rel_path) == Some(&file_hash) {
            continue;
        }

        if let Some(lang_spec) = compiled.get(&lang_id)
            && let Ok(pf) = parse_file(&mut parser, lang_spec, &rel_path, &file_hash, &bytes)
        {
            parsed_files.push(pf);
        }
    }

    let files_changed = parsed_files.len();
    let deleted_paths: Vec<String> = if full {
        Vec::new()
    } else {
        existing_hashes
            .keys()
            .filter(|p| !seen_paths.contains(*p))
            .cloned()
            .collect()
    };

    let now = now_ms();
    let (nodes, edges) = store.tx(|tx| {
        if full {
            tx.execute("DELETE FROM graph_files", [])?;
        } else {
            let mut del_stmt = tx.prepare("DELETE FROM graph_files WHERE file_path = ?1")?;
            for p in &deleted_paths {
                del_stmt.execute([p])?;
            }
        }

        let mut del_file = tx.prepare("DELETE FROM graph_files WHERE file_path = ?1")?;
        let mut ins_file = tx.prepare(
            "INSERT INTO graph_files (file_path, file_hash, language, indexed_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        let mut ins_node = tx.prepare(
            "INSERT INTO graph_nodes (file_path, file_hash, symbol_name, kind, start_line, end_line, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut ins_edge = tx.prepare(
            "INSERT INTO graph_edges (src_node_id, dst_node_id, dst_name, edge_kind)
             VALUES (?1, NULL, ?2, ?3)",
        )?;

        for pf in &parsed_files {
            if !full {
                del_file.execute([&pf.file_path])?;
            }
            ins_file.execute(params![pf.file_path, pf.file_hash, pf.language, now])?;

            ins_node.execute(params![
                pf.file_path,
                pf.file_hash,
                pf.file_path,
                "file",
                1i64,
                pf.line_count.max(1),
                ""
            ])?;
            let file_node_id = tx.last_insert_rowid();

            let mut def_ranges: Vec<(i64, i64, i64)> = Vec::with_capacity(pf.defs.len());
            for d in &pf.defs {
                ins_node.execute(params![
                    pf.file_path,
                    pf.file_hash,
                    d.symbol_name,
                    d.kind,
                    d.start_line,
                    d.end_line,
                    d.signature
                ])?;
                let nid = tx.last_insert_rowid();
                def_ranges.push((d.start_line, d.end_line, nid));
            }

            for c in &pf.calls {
                let src_id = enclosing_def(&def_ranges, c.line).unwrap_or(file_node_id);
                ins_edge.execute(params![src_id, c.callee_name, "calls"])?;
            }

            for imp in &pf.imports {
                ins_edge.execute(params![file_node_id, imp, "imports"])?;
            }
        }

        drop(del_file);
        drop(ins_file);
        drop(ins_node);
        drop(ins_edge);

        resolve::resolve_edges(tx, &root)?;

        let ts_str = now.to_string();
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('last_index_ms', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [ts_str],
        )?;

        let nodes: usize =
            tx.query_row("SELECT COUNT(*) FROM graph_nodes", [], |r| r.get::<_, i64>(0))? as usize;
        let edges: usize =
            tx.query_row("SELECT COUNT(*) FROM graph_edges", [], |r| r.get::<_, i64>(0))? as usize;
        Ok((nodes, edges))
    })?;

    Ok(IndexStats {
        files_scanned,
        files_changed,
        nodes,
        edges,
        ms: t0.elapsed().as_millis() as u64,
    })
}

fn enclosing_def(defs: &[(i64, i64, i64)], line: i64) -> Option<i64> {
    defs.iter()
        .filter(|(s, e, _)| *s <= line && line <= *e)
        .min_by_key(|(s, e, _)| e - s)
        .map(|(_, _, id)| *id)
}

fn to_forward_slashes(p: &Path) -> String {
    p.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn parse_file(
    parser: &mut Parser,
    spec: &CompiledLanguage,
    rel_path: &str,
    file_hash: &str,
    bytes: &[u8],
) -> anyhow::Result<ParsedFile> {
    parser.set_language(&spec.language)?;
    let tree = parser
        .parse(bytes, None)
        .ok_or_else(|| anyhow::anyhow!("tree-sitter failed to parse {rel_path}"))?;
    let root = tree.root_node();

    let line_count = bytes.iter().filter(|&&b| b == b'\n').count() as i64 + 1;

    let mut defs = Vec::new();
    let mut calls = Vec::new();
    let mut seen_defs = HashSet::new();
    let mut seen_calls = HashSet::new();

    if let Some(q) = &spec.tags_query {
        collect_tags(
            q,
            spec.id,
            root,
            bytes,
            &mut defs,
            &mut calls,
            &mut seen_defs,
            &mut seen_calls,
        );
    }
    if let Some(q) = &spec.extra_query {
        collect_tags(
            q,
            spec.id,
            root,
            bytes,
            &mut defs,
            &mut calls,
            &mut seen_defs,
            &mut seen_calls,
        );
    }

    let imports = collect_imports(&spec.import_query, spec.id, root, bytes);

    Ok(ParsedFile {
        file_path: rel_path.to_string(),
        file_hash: file_hash.to_string(),
        language: spec.id.as_str(),
        line_count,
        defs,
        calls,
        imports,
    })
}

#[allow(clippy::too_many_arguments)]
fn collect_tags(
    query: &Query,
    lang: LangId,
    root: tree_sitter::Node<'_>,
    bytes: &[u8],
    defs: &mut Vec<ParsedDef>,
    calls: &mut Vec<ParsedCall>,
    seen_defs: &mut HashSet<(String, String, i64, i64)>,
    seen_calls: &mut HashSet<(String, i64)>,
) {
    let capture_names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, bytes);

    while let Some(m) = matches.next() {
        let mut name_node = None;
        let mut def_node = None;
        let mut def_kind: Option<&str> = None;
        let mut call_node = None;

        for cap in m.captures() {
            let cname = capture_names[cap.index as usize];
            if cname == "name" {
                name_node = Some(cap.node);
            } else if let Some(kind) = cname.strip_prefix("definition.") {
                def_node = Some(cap.node);
                def_kind = Some(kind);
            } else if cname == "reference.call" {
                call_node = Some(cap.node);
            }
        }

        let Some(name_n) = name_node else { continue };
        let Ok(name_txt) = name_n.utf8_text(bytes) else {
            continue;
        };
        let symbol_name = name_txt.trim().to_string();
        if symbol_name.is_empty() {
            continue;
        }

        if let (Some(dn), Some(dk)) = (def_node, def_kind) {
            let start_line = dn.start_position().row as i64 + 1;
            let end_line = dn.end_position().row as i64 + 1;
            let key = (
                symbol_name.clone(),
                dk.to_string(),
                start_line,
                end_line,
            );
            if seen_defs.insert(key) {
                let signature = dn
                    .utf8_text(bytes)
                    .ok()
                    .map(|raw| extract_signature(lang, raw))
                    .unwrap_or_default();
                defs.push(ParsedDef {
                    symbol_name,
                    kind: dk.to_string(),
                    start_line,
                    end_line,
                    signature,
                });
            }
        } else if let Some(cn) = call_node {
            let line = cn.start_position().row as i64 + 1;
            if seen_calls.insert((symbol_name.clone(), line)) {
                calls.push(ParsedCall {
                    callee_name: symbol_name,
                    line,
                });
            }
        }
    }
}

fn collect_imports(
    query: &Query,
    lang: LangId,
    root: tree_sitter::Node<'_>,
    bytes: &[u8],
) -> Vec<String> {
    let capture_names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, bytes);
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    while let Some(m) = matches.next() {
        for cap in m.captures() {
            if capture_names[cap.index as usize] != "import" {
                continue;
            }
            let Ok(raw) = cap.node.utf8_text(bytes) else {
                continue;
            };
            let cleaned = clean_import_text(lang, raw);
            if !cleaned.is_empty() && seen.insert(cleaned.clone()) {
                out.push(cleaned);
            }
        }
    }
    out
}

fn extract_signature(lang: LangId, raw: &str) -> String {
    let header = match lang {
        LangId::Python | LangId::Bash => {
            let first_non_empty = raw
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            if matches!(lang, LangId::Python) {
                // Keep multi-line def headers up to the closing ':' if needed.
                let mut acc = String::new();
                for line in raw.lines() {
                    let t = line.trim();
                    if t.is_empty() {
                        continue;
                    }
                    if !acc.is_empty() {
                        acc.push(' ');
                    }
                    acc.push_str(t);
                    if t.ends_with(':') {
                        break;
                    }
                    if acc.len() >= 160 {
                        break;
                    }
                }
                acc
            } else {
                first_non_empty
                    .split('{')
                    .next()
                    .unwrap_or(first_non_empty)
                    .to_string()
            }
        }
        _ => raw.split('{').next().unwrap_or(raw).to_string(),
    };

    let collapsed = header.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_end_matches(';').trim();
    let mut chars = trimmed.chars();
    let out: String = chars.by_ref().take(140).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

fn clean_import_text(lang: LangId, raw: &str) -> String {
    let s = raw.trim();
    match lang {
        LangId::Go | LangId::C | LangId::Cpp | LangId::Bash => s
            .trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>')
            .to_string(),
        _ => s.to_string(),
    }
}
