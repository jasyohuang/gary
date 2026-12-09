use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Transaction, params};

struct UnresolvedEdge {
    edge_id: i64,
    src_file: String,
    dst_name: String,
    edge_kind: String,
}

/// Resolve `dst_node_id` on `graph_edges` where `dst_node_id IS NULL`.
pub fn resolve_edges(tx: &Transaction<'_>) -> anyhow::Result<()> {
    let mut file_nodes: HashMap<String, i64> = HashMap::new();
    let mut all_files: Vec<String> = Vec::new();
    {
        let mut stmt =
            tx.prepare("SELECT node_id, file_path FROM graph_nodes WHERE kind = 'file'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            let (nid, path) = r?;
            all_files.push(path.clone());
            file_nodes.insert(path, nid);
        }
    }
    all_files.sort();

    // symbol_name -> Vec<(node_id, file_path)>
    let mut symbols: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT node_id, symbol_name, file_path FROM graph_nodes WHERE kind != 'file'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for r in rows {
            let (nid, sym, fp) = r?;
            symbols.entry(sym).or_default().push((nid, fp));
        }
    }
    for list in symbols.values_mut() {
        list.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    }

    let mut unresolved: Vec<UnresolvedEdge> = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT e.edge_id, n.file_path, e.dst_name, e.edge_kind
             FROM graph_edges e
             JOIN graph_nodes n ON n.node_id = e.src_node_id
             WHERE e.dst_node_id IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UnresolvedEdge {
                edge_id: r.get(0)?,
                src_file: r.get(1)?,
                dst_name: r.get(2)?,
                edge_kind: r.get(3)?,
            })
        })?;
        for r in rows {
            unresolved.push(r?);
        }
    }

    let mut upd = tx.prepare("UPDATE graph_edges SET dst_node_id = ?1 WHERE edge_id = ?2")?;

    // First pass: resolve imports so calls can prefer imported files.
    for edge in unresolved.iter().filter(|e| e.edge_kind == "imports") {
        if let Some(target_file) =
            resolve_import_path(&edge.src_file, &edge.dst_name, &file_nodes, &all_files)
            && let Some(&dst_id) = file_nodes.get(&target_file)
        {
            upd.execute(params![dst_id, edge.edge_id])?;
        }
    }

    // Build src_file -> imported file paths map from all resolved import edges.
    let mut imported_by_file: HashMap<String, HashSet<String>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT src.file_path, dst.file_path
             FROM graph_edges e
             JOIN graph_nodes src ON src.node_id = e.src_node_id
             JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
             WHERE e.edge_kind = 'imports' AND e.dst_node_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            let (s, d) = r?;
            imported_by_file.entry(s).or_default().insert(d);
        }
    }

    // Second pass: resolve call edges.
    for edge in unresolved.iter().filter(|e| e.edge_kind == "calls") {
        let Some(cands) = symbols.get(&edge.dst_name) else {
            continue;
        };
        let imports = imported_by_file.get(&edge.src_file);

        // 1. Same file
        let chosen = cands
            .iter()
            .find(|(_, fp)| fp == &edge.src_file)
            // 2. Imported file
            .or_else(|| {
                imports.and_then(|set| cands.iter().find(|(_, fp)| set.contains(fp)))
            })
            // 3. Any matching symbol
            .or_else(|| cands.first());

        if let Some((dst_id, _)) = chosen {
            upd.execute(params![dst_id, edge.edge_id])?;
        }
    }

    Ok(())
}

fn resolve_import_path(
    src_file: &str,
    imp: &str,
    file_nodes: &HashMap<String, i64>,
    all_files: &[String],
) -> Option<String> {
    let ext = Path::new(src_file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let src_dir = Path::new(src_file)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    match ext.as_str() {
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" => {
            if imp.starts_with('.') {
                let base = join_normalize(&src_dir, imp);
                let exts = ["", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"];
                for e in exts {
                    let cand = format!("{base}{e}");
                    if file_nodes.contains_key(&cand) {
                        return Some(cand);
                    }
                }
                for e in ["index.ts", "index.tsx", "index.js", "index.jsx"] {
                    let cand = if base.is_empty() {
                        e.to_string()
                    } else {
                        format!("{base}/{e}")
                    };
                    if file_nodes.contains_key(&cand) {
                        return Some(cand);
                    }
                }
            }
            None
        }
        "py" => {
            // Handle relative `.foo` or dotted `a.b.c`
            let trimmed = imp.trim_start_matches('.');
            let dots = imp.len() - trimmed.len();
            let base = if dots > 0 {
                let mut dir = Path::new(src_file)
                    .parent()
                    .unwrap_or(Path::new(""))
                    .to_path_buf();
                for _ in 1..dots {
                    if let Some(p) = dir.parent() {
                        dir = p.to_path_buf();
                    }
                }
                let prefix = dir.to_string_lossy().replace('\\', "/");
                let sub = trimmed.replace('.', "/");
                if prefix.is_empty() {
                    sub
                } else if sub.is_empty() {
                    prefix
                } else {
                    format!("{prefix}/{sub}")
                }
            } else {
                trimmed.replace('.', "/")
            };

            if base.is_empty() {
                return None;
            }
            for cand in [format!("{base}.py"), format!("{base}/__init__.py")] {
                if file_nodes.contains_key(&cand) {
                    return Some(cand);
                }
            }
            // Suffix fallback (e.g., src/pkg/mod.py)
            let suffix_py = format!("/{base}.py");
            let suffix_init = format!("/{base}/__init__.py");
            all_files
                .iter()
                .find(|f| f.ends_with(&suffix_py) || f.ends_with(&suffix_init))
                .cloned()
        }
        "rs" => {
            // Handle `crate::x::y`, `self::foo`, `super::foo`, or `mod foo;`
            let clean = imp
                .split(['{', ';'])
                .next()
                .unwrap_or(imp)
                .trim();
            if let Some(rest) = clean.strip_prefix("crate::") {
                let parts: Vec<&str> = rest
                    .split("::")
                    .filter(|s| !s.is_empty() && *s != "*")
                    .collect();
                for len in (1..=parts.len()).rev() {
                    let sub = parts[..len].join("/");
                    for cand in [format!("src/{sub}.rs"), format!("src/{sub}/mod.rs")] {
                        if file_nodes.contains_key(&cand) {
                            return Some(cand);
                        }
                    }
                }
            } else if !clean.contains("::") && !clean.contains(' ') {
                // Likely `mod foo;`
                let prefix = if src_dir.is_empty() {
                    clean.to_string()
                } else {
                    format!("{src_dir}/{clean}")
                };
                for cand in [format!("{prefix}.rs"), format!("{prefix}/mod.rs")] {
                    if file_nodes.contains_key(&cand) {
                        return Some(cand);
                    }
                }
            } else if let Some(rest) = clean.strip_prefix("self::") {
                let first = rest.split("::").next().unwrap_or("");
                if !first.is_empty() {
                    let prefix = if src_dir.is_empty() {
                        first.to_string()
                    } else {
                        format!("{src_dir}/{first}")
                    };
                    for cand in [format!("{prefix}.rs"), format!("{prefix}/mod.rs")] {
                        if file_nodes.contains_key(&cand) {
                            return Some(cand);
                        }
                    }
                }
            } else if let Some(rest) = clean.strip_prefix("super::") {
                let first = rest.split("::").next().unwrap_or("");
                let parent_dir = Path::new(&src_dir)
                    .parent()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if !first.is_empty() {
                    let prefix = if parent_dir.is_empty() {
                        first.to_string()
                    } else {
                        format!("{parent_dir}/{first}")
                    };
                    for cand in [format!("{prefix}.rs"), format!("{prefix}/mod.rs")] {
                        if file_nodes.contains_key(&cand) {
                            return Some(cand);
                        }
                    }
                }
            }
            None
        }
        "go" => {
            // Import path suffix matching a directory containing Go files
            let segs: Vec<&str> = imp.split('/').filter(|s| !s.is_empty()).collect();
            for start in 0..segs.len() {
                let dir_suffix = segs[start..].join("/");
                if let Some(hit) = all_files.iter().find(|f| {
                    f.ends_with(".go")
                        && (f.starts_with(&format!("{dir_suffix}/"))
                            || f.contains(&format!("/{dir_suffix}/")))
                }) {
                    return Some(hit.clone());
                }
            }
            None
        }
        "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" => {
            let rel = join_normalize(&src_dir, imp);
            if file_nodes.contains_key(&rel) {
                return Some(rel);
            }
            let suffix = format!("/{}", imp.trim_start_matches("./"));
            all_files
                .iter()
                .find(|f| *f == imp || f.ends_with(&suffix))
                .cloned()
        }
        "java" => {
            let path = format!("{}.java", imp.replace('.', "/"));
            let suffix = format!("/{path}");
            all_files
                .iter()
                .find(|f| *f == &path || f.ends_with(&suffix))
                .cloned()
        }
        "sh" | "bash" => {
            let rel = join_normalize(&src_dir, imp);
            if file_nodes.contains_key(&rel) {
                return Some(rel);
            }
            if file_nodes.contains_key(imp) {
                return Some(imp.to_string());
            }
            None
        }
        _ => None,
    }
}

fn join_normalize(base: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}
