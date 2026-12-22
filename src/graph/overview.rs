use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::brief;
use crate::graph::query::{ActiveLockInfo, module_coupling_table};
use crate::store::Store;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanguageCount {
    pub language: String,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirSummary {
    pub path: String,
    pub files: usize,
    pub languages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HubSummary {
    pub file_path: String,
    pub language: String,
    pub fan_in: usize,
    pub fan_out: usize,
    pub symbol_count: usize,
    pub key_symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoOverview {
    pub repo_name: String,
    pub total_indexed_files: usize,
    pub total_symbols: usize,
    pub total_edges: usize,
    pub languages: Vec<LanguageCount>,
    pub top_directories: Vec<DirSummary>,
    pub manifests: Vec<String>,
    pub existing_docs: Vec<String>,
    pub detected_test_commands: Vec<String>,
    pub entrypoints: Vec<String>,
    pub coupling_hubs: Vec<HubSummary>,
    pub active_locks: Vec<ActiveLockInfo>,
}

/// Detect likely test/check commands from root repository manifests (read-only).
pub fn detect_test_commands(repo_root: &Path) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut push_unique = |cmd: String| {
        if !cmds.iter().any(|c| c == &cmd) {
            cmds.push(cmd);
        }
    };

    let cargo_toml = repo_root.join("Cargo.toml");
    if cargo_toml.is_file() {
        let raw = fs::read_to_string(&cargo_toml).unwrap_or_default();
        if raw.contains("[workspace]") {
            push_unique("cargo test --workspace".to_string());
        } else {
            push_unique("cargo test".to_string());
        }
    }

    let pkg_json = repo_root.join("package.json");
    if pkg_json.is_file()
        && let Ok(raw) = fs::read_to_string(&pkg_json)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(scripts) = val.get("scripts").and_then(|v| v.as_object())
    {
        let pm = detect_js_package_manager(repo_root);
        let run_prefix = match pm {
            "npm" => "npm run",
            other => other,
        };
        if let Some(test_script) = scripts.get("test").and_then(|v| v.as_str())
            && !test_script.to_ascii_lowercase().contains("no test specified")
            && !test_script.trim().is_empty()
        {
            push_unique(format!("{pm} test"));
        }
        if scripts.get("build").and_then(|v| v.as_str()).is_some() {
            push_unique(format!("{run_prefix} build"));
        }
        if scripts.get("typecheck").and_then(|v| v.as_str()).is_some() {
            push_unique(format!("{run_prefix} typecheck"));
        }
    }

    if repo_root.join("pyproject.toml").is_file()
        || repo_root.join("pytest.ini").is_file()
        || repo_root.join("setup.cfg").is_file()
    {
        push_unique("pytest".to_string());
    }

    if repo_root.join("go.mod").is_file() {
        push_unique("go test ./...".to_string());
    }

    if repo_root.join("pom.xml").is_file() {
        push_unique("mvn test".to_string());
    } else if repo_root.join("build.gradle").is_file()
        || repo_root.join("build.gradle.kts").is_file()
    {
        push_unique("./gradlew test".to_string());
    }

    let makefile = repo_root.join("Makefile");
    if makefile.is_file()
        && let Ok(raw) = fs::read_to_string(&makefile)
        && (raw.starts_with("test:") || raw.contains("\ntest:"))
    {
        push_unique("make test".to_string());
    }

    cmds
}

/// Return the single best default test command for this repository, if detected.
pub fn detect_default_test_command(repo_root: &Path) -> Option<String> {
    detect_test_commands(repo_root).into_iter().next()
}

fn detect_js_package_manager(repo_root: &Path) -> &'static str {
    if repo_root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if repo_root.join("yarn.lock").is_file() {
        "yarn"
    } else if repo_root.join("bun.lockb").is_file() || repo_root.join("bun.lock").is_file() {
        "bun"
    } else {
        "npm"
    }
}

/// Build a compact, zero-token architectural digest of the indexed repository.
pub fn build_repo_overview(store: &Store) -> anyhow::Result<RepoOverview> {
    let repo_name = store
        .paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string();

    let rows = module_coupling_table(&store.conn)?;
    let total_indexed_files = rows.len();
    let total_symbols: usize = rows.iter().map(|r| r.node_count).sum();
    let total_edges: usize = store
        .conn
        .query_row("SELECT COUNT(*) FROM graph_edges", [], |r| r.get::<_, i64>(0))?
        as usize;

    let mut lang_counts: HashMap<String, usize> = HashMap::new();
    let mut dir_files: HashMap<String, usize> = HashMap::new();
    let mut dir_langs: HashMap<String, BTreeMap<String, ()>> = HashMap::new();
    let mut entrypoints = Vec::new();

    for r in &rows {
        *lang_counts.entry(r.language.clone()).or_insert(0) += 1;

        let dir_key = top_dir_key(&r.file_path);
        *dir_files.entry(dir_key.clone()).or_insert(0) += 1;
        dir_langs
            .entry(dir_key)
            .or_default()
            .insert(r.language.clone(), ());

        if is_entrypoint(&r.file_path) && entrypoints.len() < 15 {
            entrypoints.push(r.file_path.clone());
        }
    }

    let mut languages: Vec<LanguageCount> = lang_counts
        .into_iter()
        .map(|(language, files)| LanguageCount { language, files })
        .collect();
    languages.sort_by(|a, b| b.files.cmp(&a.files).then_with(|| a.language.cmp(&b.language)));

    let mut top_directories: Vec<DirSummary> = dir_files
        .into_iter()
        .map(|(path, files)| {
            let langs = dir_langs
                .remove(&path)
                .map(|m| m.into_keys().collect())
                .unwrap_or_default();
            DirSummary {
                path,
                files,
                languages: langs,
            }
        })
        .collect();
    top_directories.sort_by(|a, b| b.files.cmp(&a.files).then_with(|| a.path.cmp(&b.path)));
    top_directories.truncate(15);

    let mut ranked = rows;
    ranked.sort_by(|a, b| {
        b.fan_in
            .cmp(&a.fan_in)
            .then_with(|| b.fan_out.cmp(&a.fan_out))
            .then_with(|| b.node_count.cmp(&a.node_count))
            .then_with(|| a.file_path.cmp(&b.file_path))
    });
    ranked.truncate(15);

    let mut sym_stmt = store.conn.prepare(
        "SELECT symbol_name, signature
         FROM graph_nodes
         WHERE file_path = ?1 AND kind != 'file'
         ORDER BY start_line ASC
         LIMIT 5",
    )?;
    let mut coupling_hubs = Vec::with_capacity(ranked.len());
    for hub in ranked {
        let syms_iter = sym_stmt.query_map([&hub.file_path], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut key_symbols = Vec::new();
        for s in syms_iter {
            let (name, sig) = s?;
            let display = if !sig.trim().is_empty() {
                truncate_chars(sig.trim(), 90)
            } else {
                name
            };
            key_symbols.push(display);
        }
        coupling_hubs.push(HubSummary {
            file_path: hub.file_path,
            language: hub.language,
            fan_in: hub.fan_in,
            fan_out: hub.fan_out,
            symbol_count: hub.node_count,
            key_symbols,
        });
    }

    let (manifests, existing_docs) = scan_manifests_and_docs(&store.paths.root);
    let detected_test_commands = detect_test_commands(&store.paths.root);
    let active_locks = brief::list_active_locks(&store.conn, None)?;

    Ok(RepoOverview {
        repo_name,
        total_indexed_files,
        total_symbols,
        total_edges,
        languages,
        top_directories,
        manifests,
        existing_docs,
        detected_test_commands,
        entrypoints,
        coupling_hubs,
        active_locks,
    })
}

fn top_dir_key(file_path: &str) -> String {
    let parts: Vec<&str> = file_path.split('/').collect();
    match parts.len() {
        0 | 1 => ".".to_string(),
        2 => parts[0].to_string(),
        _ => format!("{}/{}", parts[0], parts[1]),
    }
}

fn is_entrypoint(file_path: &str) -> bool {
    let depth = file_path.matches('/').count();
    if depth > 3 {
        return false;
    }
    let name = file_path.rsplit('/').next().unwrap_or(file_path);
    matches!(
        name,
        "main.rs"
            | "lib.rs"
            | "main.ts"
            | "main.tsx"
            | "index.ts"
            | "index.tsx"
            | "index.js"
            | "app.ts"
            | "app.tsx"
            | "App.tsx"
            | "server.ts"
            | "server.js"
            | "main.py"
            | "app.py"
            | "__main__.py"
            | "main.go"
            | "Main.java"
            | "main.c"
            | "main.cpp"
    )
}

fn scan_manifests_and_docs(repo_root: &Path) -> (Vec<String>, Vec<String>) {
    let mut manifests = Vec::new();
    let mut docs = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, usize)> = vec![(repo_root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut items: Vec<_> = entries.flatten().collect();
        items.sort_by_key(|e| e.file_name());

        for entry in items {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if path.is_dir() {
                if depth >= 3 {
                    continue;
                }
                if matches!(
                    name,
                    ".git"
                        | ".gary"
                        | "node_modules"
                        | "target"
                        | "dist"
                        | "build"
                        | ".venv"
                        | "venv"
                        | "vendor"
                        | ".next"
                ) {
                    continue;
                }
                stack.push((path, depth + 1));
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let Ok(rel) = path.strip_prefix(repo_root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");

            if is_manifest_name(name) && manifests.len() < 20 {
                manifests.push(rel_str.clone());
            }
            if is_key_doc(&rel_str, name) && docs.len() < 15 {
                docs.push(rel_str);
            }
        }
    }

    manifests.sort();
    docs.sort_by_key(|d| {
        let lower = d.to_ascii_lowercase();
        let rank = if lower.contains("blueprint") {
            0
        } else if lower == "agents.md" || lower == "claude.md" {
            1
        } else if lower == "architecture.md" || lower == "readme.md" {
            2
        } else {
            3
        };
        (rank, d.clone())
    });

    (manifests, docs)
}

fn is_manifest_name(name: &str) -> bool {
    matches!(
        name,
        "Cargo.toml"
            | "package.json"
            | "tsconfig.json"
            | "jsconfig.json"
            | "pyproject.toml"
            | "requirements.txt"
            | "pytest.ini"
            | "setup.cfg"
            | "go.mod"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "Makefile"
            | "CMakeLists.txt"
            | "tauri.conf.json"
            | "docker-compose.yml"
            | "docker-compose.yaml"
            | "Dockerfile"
    )
}

fn is_key_doc(rel_path: &str, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "readme.md"
            | "architecture.md"
            | "claude.md"
            | "agents.md"
            | "contributing.md"
            | "blueprint.md"
    ) {
        return true;
    }
    let rel_lower = rel_path.to_ascii_lowercase();
    rel_lower.starts_with("docs/") && rel_lower.ends_with(".md")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

/// Format a [`RepoOverview`] concisely for terminal display (`gary ask "overview"`).
pub fn format_repo_overview_text(ov: &RepoOverview) -> String {
    let mut out = format!(
        "Repo Overview: {} ({} files, {} symbols, {} edges)\n",
        ov.repo_name, ov.total_indexed_files, ov.total_symbols, ov.total_edges
    );

    if !ov.languages.is_empty() {
        let langs = ov
            .languages
            .iter()
            .map(|l| format!("{} ({})", l.language, l.files))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("Languages: {langs}\n"));
    }

    if !ov.detected_test_commands.is_empty() {
        out.push_str(&format!(
            "Detected Commands: {}\n",
            ov.detected_test_commands.join(" | ")
        ));
    }

    if !ov.existing_docs.is_empty() {
        out.push_str(&format!("Existing Docs: {}\n", ov.existing_docs.join(", ")));
    }

    if !ov.manifests.is_empty() {
        out.push_str(&format!("Manifests: {}\n", ov.manifests.join(", ")));
    }

    if !ov.entrypoints.is_empty() {
        out.push_str(&format!("Entrypoints: {}\n", ov.entrypoints.join(", ")));
    }

    if !ov.top_directories.is_empty() {
        out.push_str("\nTop Directories:\n");
        for d in &ov.top_directories {
            out.push_str(&format!(
                "  {:<28} {:>3} file(s)  [{}]\n",
                d.path,
                d.files,
                d.languages.join(", ")
            ));
        }
    }

    if !ov.coupling_hubs.is_empty() {
        out.push_str("\nHighest-Coupling Hubs (lock candidates):\n");
        for h in &ov.coupling_hubs {
            out.push_str(&format!(
                "  {} (fan_in={}, fan_out={}, syms={})\n",
                h.file_path, h.fan_in, h.fan_out, h.symbol_count
            ));
            for sym in &h.key_symbols {
                out.push_str(&format!("    · {sym}\n"));
            }
        }
    }

    if !ov.active_locks.is_empty() {
        out.push_str("\nActive Locks:\n");
        for l in &ov.active_locks {
            out.push_str(&format!(
                "  {} [{}] {}\n",
                l.module_path, l.locked_by, l.reason
            ));
        }
    }

    out
}
