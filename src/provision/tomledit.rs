use anyhow::Context;
use toml_edit::{Array, DocumentMut, Item, Table, Value};

/// Upsert `[mcp_servers.gary]` in a Codex `config.toml` preserving comments
/// and unrelated tables/entries.
pub fn upsert_codex_mcp(raw: Option<&str>, exe: &str) -> anyhow::Result<String> {
    let mut doc: DocumentMut = match raw {
        Some(s) if !s.trim().is_empty() => s
            .parse::<DocumentMut>()
            .context("failed to parse TOML config")?,
        _ => DocumentMut::new(),
    };

    if !doc.contains_key("mcp_servers") || !doc["mcp_servers"].is_table() {
        let mut tbl = Table::new();
        tbl.set_implicit(true);
        doc["mcp_servers"] = Item::Table(tbl);
    }

    let servers = doc["mcp_servers"]
        .as_table_mut()
        .context("mcp_servers is not a TOML table")?;

    let mut gary_tbl = Table::new();
    gary_tbl["command"] = toml_edit::value(exe);
    let mut args = Array::new();
    args.push("mcp");
    gary_tbl["args"] = Item::Value(Value::Array(args));

    servers.insert("gary", Item::Table(gary_tbl));

    let mut out = doc.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Remove `[mcp_servers.gary]` from a Codex `config.toml`, preserving comments.
/// Returns `Ok(Some(updated))` if removed, or `Ok(None)` if not present.
pub fn remove_codex_mcp(raw: &str) -> anyhow::Result<Option<String>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let mut doc = raw
        .parse::<DocumentMut>()
        .context("failed to parse TOML config")?;
    let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut) else {
        return Ok(None);
    };
    if servers.remove("gary").is_none() {
        return Ok(None);
    }
    let mut out = doc.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(Some(out))
}

/// Read `mcp_servers.gary.command` from a Codex `config.toml`.
pub fn read_codex_command(raw: &str) -> anyhow::Result<Option<String>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let doc = raw
        .parse::<DocumentMut>()
        .context("failed to parse TOML config")?;
    let cmd = doc
        .get("mcp_servers")
        .and_then(Item::as_table)
        .and_then(|t| t.get("gary"))
        .and_then(Item::as_table)
        .and_then(|g| g.get("command"))
        .and_then(Item::as_str)
        .map(ToString::to_string);
    Ok(cmd)
}
