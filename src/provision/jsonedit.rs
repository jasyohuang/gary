use anyhow::bail;
use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde_json::Value;

/// Upsert a nested object key path in a JSON/JSONC document while preserving
/// existing comments and formatting via `jsonc_parser::cst`.
pub fn upsert_nested_key(
    raw: Option<&str>,
    path: &[&str],
    value: CstInputValue,
) -> anyhow::Result<String> {
    if path.is_empty() {
        bail!("json key path cannot be empty");
    }
    let source = match raw {
        Some(s) if !s.trim().is_empty() => s,
        _ => "{\n}\n",
    };

    let root = CstRootNode::parse(source, &ParseOptions::default())
        .map_err(|e| anyhow::anyhow!("failed to parse JSON/JSONC: {e}"))?;
    let mut obj: CstObject = root.object_value_or_set();

    for &seg in &path[..path.len() - 1] {
        obj = obj.object_value_or_set(seg);
    }

    let leaf = path[path.len() - 1];
    if let Some(prop) = obj.get(leaf) {
        prop.set_value(value);
    } else {
        obj.append(leaf, value);
    }

    let mut out = root.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Remove a nested key path from a JSON/JSONC document while preserving comments.
/// Returns `Ok(Some(updated))` if the key existed and was removed, or `Ok(None)` if absent.
pub fn remove_nested_key(raw: &str, path: &[&str]) -> anyhow::Result<Option<String>> {
    if path.is_empty() || raw.trim().is_empty() {
        return Ok(None);
    }
    let root = CstRootNode::parse(raw, &ParseOptions::default())
        .map_err(|e| anyhow::anyhow!("failed to parse JSON/JSONC: {e}"))?;
    let Some(mut obj) = root.object_value() else {
        return Ok(None);
    };

    for &seg in &path[..path.len() - 1] {
        let Some(prop) = obj.get(seg) else {
            return Ok(None);
        };
        let Some(next_obj) = prop.object_value() else {
            return Ok(None);
        };
        obj = next_obj;
    }

    let leaf = path[path.len() - 1];
    let Some(prop) = obj.get(leaf) else {
        return Ok(None);
    };
    prop.remove();

    let mut out = root.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(Some(out))
}

/// Parse a JSON/JSONC file and traverse `path` to return the `serde_json::Value`.
pub fn read_nested_value(raw: &str, path: &[&str]) -> anyhow::Result<Option<Value>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let val: Option<Value> = jsonc_parser::parse_to_serde_value(raw, &ParseOptions::default())
        .map_err(|e| anyhow::anyhow!("failed to parse JSON/JSONC: {e}"))?;
    let Some(mut cur) = val else {
        return Ok(None);
    };
    for &seg in path {
        let Some(obj) = cur.as_object() else {
            return Ok(None);
        };
        let Some(next) = obj.get(seg) else {
            return Ok(None);
        };
        cur = next.clone();
    }
    Ok(Some(cur))
}

/// Helper to build a `CstInputValue::Object` from string pairs.
pub fn cst_object(entries: Vec<(&str, CstInputValue)>) -> CstInputValue {
    CstInputValue::Object(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

/// Helper to build a `CstInputValue::Array` of strings.
pub fn cst_string_array(items: &[&str]) -> CstInputValue {
    CstInputValue::Array(
        items
            .iter()
            .map(|s| CstInputValue::String((*s).to_string()))
            .collect(),
    )
}

/// Extract command path from a JSON MCP config entry (`command` string or `[exe, ...]` array).
pub fn extract_command_from_entry(entry: &Value) -> anyhow::Result<Option<String>> {
    let Some(cmd) = entry.get("command") else {
        return Ok(None);
    };
    match cmd {
        Value::String(s) => Ok(Some(s.clone())),
        Value::Array(arr) => Ok(arr
            .first()
            .and_then(|v| v.as_str())
            .map(ToString::to_string)),
        _ => bail!("unexpected 'command' field type in MCP config"),
    }
}
