use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::util::now_ms;

const LIST_CAP: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolMatch {
    #[serde(skip)]
    pub node_id: i64,
    pub symbol: String,
    pub kind: String,
    pub file: String,
    pub start_line: i64,
    pub end_line: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EdgeNodeRef {
    pub symbol: String,
    pub file: String,
    pub line: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hop2Slice {
    pub callers: Vec<EdgeNodeRef>,
    pub callees: Vec<EdgeNodeRef>,
    pub imported_by: Vec<EdgeNodeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveLockInfo {
    pub lock_id: i64,
    pub module_path: String,
    pub locked_by: String,
    pub task_id: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouplingMetrics {
    pub fan_in: usize,
    pub fan_out: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSlice {
    pub target: String,
    pub matches: Vec<SymbolMatch>,
    pub callers: Vec<EdgeNodeRef>,
    pub callees: Vec<EdgeNodeRef>,
    pub imports: Vec<EdgeNodeRef>,
    pub imported_by: Vec<EdgeNodeRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hop2: Option<Hop2Slice>,
    pub locks: Vec<ActiveLockInfo>,
    pub coupling: CouplingMetrics,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleCouplingRow {
    pub file_path: String,
    pub language: String,
    pub fan_in: usize,
    pub fan_out: usize,
    pub node_count: usize,
    pub indexed_at: i64,
}

/// Resolve `target` in order:
/// 1. exact file path
/// 2. path suffix match
/// 3. exact `symbol_name`
/// 4. FTS5 prefix match
pub fn resolve_target(conn: &Connection, target: &str) -> anyhow::Result<Vec<SymbolMatch>> {
    let target = target.trim();
    if target.is_empty() {
        return Ok(Vec::new());
    }

    // 1. Exact file path
    let mut rows = query_nodes_where(
        conn,
        "file_path = ?1 ORDER BY CASE WHEN kind = 'file' THEN 0 ELSE 1 END, start_line LIMIT 50",
        [target],
    )?;
    if !rows.is_empty() {
        return Ok(rows);
    }

    // 2. Path suffix match
    let suffix_pattern = format!("%/{target}");
    rows = query_nodes_where(
        conn,
        "file_path LIKE ?1 ORDER BY file_path, CASE WHEN kind = 'file' THEN 0 ELSE 1 END, start_line LIMIT 50",
        [suffix_pattern.as_str()],
    )?;
    if !rows.is_empty() {
        return Ok(rows);
    }

    // 3. Exact symbol name
    rows = query_nodes_where(
        conn,
        "symbol_name = ?1 ORDER BY file_path, start_line LIMIT 50",
        [target],
    )?;
    if !rows.is_empty() {
        return Ok(rows);
    }

    // 4. FTS5 prefix match
    fts_search(conn, target, LIST_CAP)
}

/// Search `graph_fts` by prefix or token query.
pub fn fts_search(conn: &Connection, query: &str, limit: usize) -> anyhow::Result<Vec<SymbolMatch>> {
    let Some(fts_expr) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT n.node_id, n.symbol_name, n.kind, n.file_path, n.start_line, n.end_line, n.signature
         FROM graph_fts f
         JOIN graph_nodes n ON n.node_id = f.rowid
         WHERE graph_fts MATCH ?1
         ORDER BY bm25(graph_fts), n.file_path, n.start_line
         LIMIT ?2",
    )?;
    let mapped = stmt.query_map(params![fts_expr, limit as i64], |r| {
        Ok(SymbolMatch {
            node_id: r.get(0)?,
            symbol: r.get(1)?,
            kind: r.get(2)?,
            file: r.get(3)?,
            start_line: r.get(4)?,
            end_line: r.get(5)?,
            signature: r.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in mapped {
        out.push(r?);
    }
    Ok(out)
}

fn build_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{s}\"*"))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn query_nodes_where<P: rusqlite::Params>(
    conn: &Connection,
    where_and_order: &str,
    params: P,
) -> anyhow::Result<Vec<SymbolMatch>> {
    let sql = format!(
        "SELECT node_id, symbol_name, kind, file_path, start_line, end_line, signature
         FROM graph_nodes
         WHERE {where_and_order}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mapped = stmt.query_map(params, |r| {
        Ok(SymbolMatch {
            node_id: r.get(0)?,
            symbol: r.get(1)?,
            kind: r.get(2)?,
            file: r.get(3)?,
            start_line: r.get(4)?,
            end_line: r.get(5)?,
            signature: r.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in mapped {
        out.push(r?);
    }
    Ok(out)
}

/// Query 1–2 hop callers, callees, imports, imported_by, coupling, and active locks
/// around `target`.
pub fn query_graph(conn: &Connection, target: &str, depth: u8) -> anyhow::Result<GraphSlice> {
    query_graph_capped(conn, target, depth, LIST_CAP)
}

/// Same as [`query_graph`] with a caller-supplied per-list cap (e.g. `20` for
/// compact worker context packs in `claim_task`).
pub fn query_graph_capped(
    conn: &Connection,
    target: &str,
    depth: u8,
    cap: usize,
) -> anyhow::Result<GraphSlice> {
    let cap = cap.max(1);
    let depth = depth.clamp(1, 2);
    let mut matches = resolve_target(conn, target)?;
    let mut truncated = false;
    if matches.len() > cap {
        matches.truncate(cap);
        truncated = true;
    }

    let match_ids: Vec<i64> = matches.iter().map(|m| m.node_id).collect();
    let match_id_set: HashSet<i64> = match_ids.iter().copied().collect();
    let match_syms: Vec<String> = matches
        .iter()
        .filter(|m| m.kind != "file")
        .map(|m| m.symbol.clone())
        .collect();
    let target_files: BTreeSet<String> = matches.iter().map(|m| m.file.clone()).collect();

    let (callers_full, caller_ids) = fetch_callers(conn, &match_ids, &match_syms)?;
    let (callees_full, callee_ids) = fetch_callees(conn, &match_ids)?;
    let imports_full = fetch_imports(conn, &target_files)?;
    let (imported_by_full, importer_files) = fetch_imported_by(conn, &target_files)?;

    let (callers, t1) = cap_list_n(callers_full, cap);
    let (callees, t2) = cap_list_n(callees_full, cap);
    let (imports, t3) = cap_list_n(imports_full, cap);
    let (imported_by, t4) = cap_list_n(imported_by_full, cap);
    truncated |= t1 || t2 || t3 || t4;

    let hop2 = if depth >= 2 {
        let hop1_caller_set: HashSet<EdgeNodeRef> = callers.iter().cloned().collect();
        let hop1_callee_set: HashSet<EdgeNodeRef> = callees.iter().cloned().collect();
        let hop1_imp_set: HashSet<EdgeNodeRef> = imported_by.iter().cloned().collect();

        let next_caller_ids: Vec<i64> = caller_ids
            .into_iter()
            .filter(|id| !match_id_set.contains(id))
            .collect();
        let next_callee_ids: Vec<i64> = callee_ids
            .into_iter()
            .filter(|id| !match_id_set.contains(id))
            .collect();

        let (h2_callers_raw, _) = fetch_callers(conn, &next_caller_ids, &[])?;
        let (h2_callees_raw, _) = fetch_callees(conn, &next_callee_ids)?;
        let (h2_imp_raw, _) = fetch_imported_by(conn, &importer_files)?;

        let (h2_callers, tc) = cap_list_n(
            h2_callers_raw
                .into_iter()
                .filter(|r| !hop1_caller_set.contains(r))
                .collect(),
            cap,
        );
        let (h2_callees, tl) = cap_list_n(
            h2_callees_raw
                .into_iter()
                .filter(|r| !hop1_callee_set.contains(r))
                .collect(),
            cap,
        );
        let (h2_imp, ti) = cap_list_n(
            h2_imp_raw
                .into_iter()
                .filter(|r| !target_files.contains(&r.file) && !hop1_imp_set.contains(r))
                .collect(),
            cap,
        );
        truncated |= tc || tl || ti;

        Some(Hop2Slice {
            callers: h2_callers,
            callees: h2_callees,
            imported_by: h2_imp,
        })
    } else {
        None
    };

    let mut involved_files: BTreeSet<String> = target_files.clone();
    for r in callers
        .iter()
        .chain(callees.iter())
        .chain(imports.iter())
        .chain(imported_by.iter())
    {
        if !r.file.is_empty() {
            involved_files.insert(r.file.clone());
        }
    }
    if let Some(h2) = &hop2 {
        for r in h2
            .callers
            .iter()
            .chain(h2.callees.iter())
            .chain(h2.imported_by.iter())
        {
            if !r.file.is_empty() {
                involved_files.insert(r.file.clone());
            }
        }
    }

    let locks = active_locks_for_files(conn, &involved_files, target)?;
    let coupling = compute_coupling(conn, &target_files)?;

    Ok(GraphSlice {
        target: target.to_string(),
        matches,
        callers,
        callees,
        imports,
        imported_by,
        hop2,
        locks,
        coupling,
        truncated,
    })
}

fn cap_list_n<T>(mut list: Vec<T>, cap: usize) -> (Vec<T>, bool) {
    if list.len() > cap {
        list.truncate(cap);
        (list, true)
    } else {
        (list, false)
    }
}

fn fetch_callers(
    conn: &Connection,
    dst_ids: &[i64],
    unresolved_syms: &[String],
) -> anyhow::Result<(Vec<EdgeNodeRef>, Vec<i64>)> {
    if dst_ids.is_empty() && unresolved_syms.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut seen_refs = BTreeSet::new();
    let mut src_ids = HashSet::new();

    if !dst_ids.is_empty() {
        let placeholders = vec!["?"; dst_ids.len()].join(",");
        let sql = format!(
            "SELECT DISTINCT src.node_id, src.symbol_name, src.file_path, src.start_line
             FROM graph_edges e
             JOIN graph_nodes src ON src.node_id = e.src_node_id
             WHERE e.edge_kind = 'calls' AND e.dst_node_id IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(dst_ids.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                EdgeNodeRef {
                    symbol: r.get(1)?,
                    file: r.get(2)?,
                    line: r.get(3)?,
                },
            ))
        })?;
        for r in rows {
            let (sid, er) = r?;
            src_ids.insert(sid);
            seen_refs.insert(er);
        }
    }

    if !unresolved_syms.is_empty() {
        let placeholders = vec!["?"; unresolved_syms.len()].join(",");
        let sql = format!(
            "SELECT DISTINCT src.node_id, src.symbol_name, src.file_path, src.start_line
             FROM graph_edges e
             JOIN graph_nodes src ON src.node_id = e.src_node_id
             WHERE e.edge_kind = 'calls' AND e.dst_node_id IS NULL AND e.dst_name IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(unresolved_syms.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                EdgeNodeRef {
                    symbol: r.get(1)?,
                    file: r.get(2)?,
                    line: r.get(3)?,
                },
            ))
        })?;
        for r in rows {
            let (sid, er) = r?;
            src_ids.insert(sid);
            seen_refs.insert(er);
        }
    }

    Ok((seen_refs.into_iter().collect(), src_ids.into_iter().collect()))
}

fn fetch_callees(
    conn: &Connection,
    src_ids: &[i64],
) -> anyhow::Result<(Vec<EdgeNodeRef>, Vec<i64>)> {
    if src_ids.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let placeholders = vec!["?"; src_ids.len()].join(",");
    let sql = format!(
        "SELECT DISTINCT e.dst_node_id,
                COALESCE(dst.symbol_name, e.dst_name),
                COALESCE(dst.file_path, ''),
                COALESCE(dst.start_line, 0)
         FROM graph_edges e
         LEFT JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE e.edge_kind = 'calls' AND e.src_node_id IN ({placeholders})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(src_ids.iter()), |r| {
        Ok((
            r.get::<_, Option<i64>>(0)?,
            EdgeNodeRef {
                symbol: r.get(1)?,
                file: r.get(2)?,
                line: r.get(3)?,
            },
        ))
    })?;
    let mut seen_refs = BTreeSet::new();
    let mut dst_ids = HashSet::new();
    for r in rows {
        let (did, er) = r?;
        if let Some(id) = did {
            dst_ids.insert(id);
        }
        seen_refs.insert(er);
    }
    Ok((seen_refs.into_iter().collect(), dst_ids.into_iter().collect()))
}

fn fetch_imports(conn: &Connection, files: &BTreeSet<String>) -> anyhow::Result<Vec<EdgeNodeRef>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; files.len()].join(",");
    let sql = format!(
        "SELECT DISTINCT COALESCE(dst.file_path, e.dst_name),
                COALESCE(dst.file_path, ''),
                1
         FROM graph_edges e
         JOIN graph_nodes src ON src.node_id = e.src_node_id
         LEFT JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE e.edge_kind = 'imports' AND src.file_path IN ({placeholders})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(files.iter()), |r| {
        Ok(EdgeNodeRef {
            symbol: r.get(0)?,
            file: r.get(1)?,
            line: r.get(2)?,
        })
    })?;
    let mut seen = BTreeSet::new();
    for r in rows {
        seen.insert(r?);
    }
    Ok(seen.into_iter().collect())
}

fn fetch_imported_by(
    conn: &Connection,
    files: &BTreeSet<String>,
) -> anyhow::Result<(Vec<EdgeNodeRef>, BTreeSet<String>)> {
    if files.is_empty() {
        return Ok((Vec::new(), BTreeSet::new()));
    }
    let placeholders = vec!["?"; files.len()].join(",");
    let sql = format!(
        "SELECT DISTINCT src.file_path
         FROM graph_edges e
         JOIN graph_nodes src ON src.node_id = e.src_node_id
         JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE e.edge_kind = 'imports' AND dst.file_path IN ({placeholders})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(files.iter()), |r| r.get::<_, String>(0))?;
    let mut importer_files = BTreeSet::new();
    let mut refs = BTreeSet::new();
    for r in rows {
        let fp = r?;
        importer_files.insert(fp.clone());
        refs.insert(EdgeNodeRef {
            symbol: fp.clone(),
            file: fp,
            line: 1,
        });
    }
    Ok((refs.into_iter().collect(), importer_files))
}

fn active_locks_for_files(
    conn: &Connection,
    involved_files: &BTreeSet<String>,
    target: &str,
) -> anyhow::Result<Vec<ActiveLockInfo>> {
    let now = now_ms();
    let mut stmt = conn.prepare(
        "SELECT lock_id, module_path, locked_by, task_id, reason
         FROM locks
         WHERE expires_at IS NULL OR expires_at > ?1
         ORDER BY module_path, lock_id",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok(ActiveLockInfo {
            lock_id: r.get(0)?,
            module_path: r.get(1)?,
            locked_by: r.get(2)?,
            task_id: r.get(3)?,
            reason: r.get(4)?,
        })
    })?;

    let mut out = Vec::new();
    let norm_target = target.trim().trim_end_matches('/');
    for r in rows {
        let lock = r?;
        let norm_mod = lock.module_path.trim_end_matches('/');
        let matches_file = involved_files.iter().any(|f| {
            f == norm_mod
                || f.starts_with(&format!("{norm_mod}/"))
                || norm_mod.starts_with(&format!("{f}/"))
        });
        let matches_target = !norm_target.is_empty()
            && (norm_target == norm_mod || norm_target.starts_with(&format!("{norm_mod}/")));
        if matches_file || matches_target {
            out.push(lock);
        }
    }
    Ok(out)
}

fn compute_coupling(conn: &Connection, target_files: &BTreeSet<String>) -> anyhow::Result<CouplingMetrics> {
    if target_files.is_empty() {
        return Ok(CouplingMetrics {
            fan_in: 0,
            fan_out: 0,
        });
    }
    let placeholders = vec!["?"; target_files.len()].join(",");

    let sql_in = format!(
        "SELECT COUNT(DISTINCT src.file_path)
         FROM graph_edges e
         JOIN graph_nodes src ON src.node_id = e.src_node_id
         JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE dst.file_path IN ({placeholders})
           AND src.file_path NOT IN ({placeholders})"
    );
    let doubled: Vec<&String> = target_files.iter().chain(target_files.iter()).collect();
    let fan_in: i64 =
        conn.query_row(&sql_in, rusqlite::params_from_iter(doubled.iter()), |r| {
            r.get(0)
        })?;

    let sql_out = format!(
        "SELECT COUNT(DISTINCT dst.file_path)
         FROM graph_edges e
         JOIN graph_nodes src ON src.node_id = e.src_node_id
         JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE src.file_path IN ({placeholders})
           AND dst.file_path NOT IN ({placeholders})"
    );
    let fan_out: i64 =
        conn.query_row(&sql_out, rusqlite::params_from_iter(doubled.iter()), |r| {
            r.get(0)
        })?;

    Ok(CouplingMetrics {
        fan_in: fan_in as usize,
        fan_out: fan_out as usize,
    })
}

/// Per-file coupling summary table for the Radar view.
pub fn module_coupling_table(conn: &Connection) -> anyhow::Result<Vec<ModuleCouplingRow>> {
    let mut files = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT f.file_path, f.language, f.indexed_at, COUNT(n.node_id)
             FROM graph_files f
             LEFT JOIN graph_nodes n ON n.file_path = f.file_path AND n.kind != 'file'
             GROUP BY f.file_path
             ORDER BY f.file_path",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)? as usize,
            ))
        })?;
        for r in rows {
            files.push(r?);
        }
    }

    let mut in_map: HashMap<String, HashSet<String>> = HashMap::new();
    let mut out_map: HashMap<String, HashSet<String>> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT src.file_path, dst.file_path
             FROM graph_edges e
             JOIN graph_nodes src ON src.node_id = e.src_node_id
             JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
             WHERE src.file_path != dst.file_path",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            let (s, d) = r?;
            out_map.entry(s.clone()).or_default().insert(d.clone());
            in_map.entry(d).or_default().insert(s);
        }
    }

    let out = files
        .into_iter()
        .map(|(file_path, language, indexed_at, node_count)| {
            let fan_in = in_map.get(&file_path).map_or(0, HashSet::len);
            let fan_out = out_map.get(&file_path).map_or(0, HashSet::len);
            ModuleCouplingRow {
                file_path,
                language,
                fan_in,
                fan_out,
                node_count,
                indexed_at,
            }
        })
        .collect();
    Ok(out)
}

/// Return file-level adjacency (calls + imports, both directions) within `hops`
/// (1 or 2) of `file_path`, excluding `file_path` itself.
pub fn file_neighbors(
    conn: &Connection,
    file_path: &str,
    hops: u8,
) -> anyhow::Result<HashSet<String>> {
    let hops = hops.clamp(1, 2);
    let mut adj: HashMap<String, HashSet<String>> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT DISTINCT src.file_path, dst.file_path
         FROM graph_edges e
         JOIN graph_nodes src ON src.node_id = e.src_node_id
         JOIN graph_nodes dst ON dst.node_id = e.dst_node_id
         WHERE src.file_path != dst.file_path",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for r in rows {
        let (a, b) = r?;
        adj.entry(a.clone()).or_default().insert(b.clone());
        adj.entry(b).or_default().insert(a);
    }

    let mut visited = HashSet::new();
    visited.insert(file_path.to_string());
    let mut frontier: Vec<String> = vec![file_path.to_string()];

    for _ in 0..hops {
        let mut next = Vec::new();
        for f in frontier {
            if let Some(neighbors) = adj.get(&f) {
                for n in neighbors {
                    if visited.insert(n.clone()) {
                        next.push(n.clone());
                    }
                }
            }
        }
        frontier = next;
    }

    visited.remove(file_path);
    Ok(visited)
}
