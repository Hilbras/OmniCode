//! Notebook parsing, summarization and JSON edits (spec 0021e helpers).

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

use super::notebook::{NOTEBOOK_MAX_CELLS, NOTEBOOK_MAX_SOURCE_CHARS, NOTEBOOK_READ_MAX_CHARS};

pub(super) fn parse_notebook(text: &str) -> Result<Value, String> {
    let doc: Value =
        serde_json::from_str(text).map_err(|e| format!("Invalid notebook JSON: {e}"))?;
    let Some(obj) = doc.as_object() else {
        return Err("Invalid notebook: root must be a JSON object.".into());
    };
    if obj.get("nbformat").and_then(|v| v.as_u64()) != Some(4) {
        return Err("Invalid notebook: nbformat must be 4.".into());
    }
    if obj.get("nbformat_minor").and_then(|v| v.as_u64()).is_none() {
        return Err("Invalid notebook: nbformat_minor must be a non-negative integer.".into());
    }
    if !obj.get("metadata").is_some_and(|v| v.is_object()) {
        return Err("Invalid notebook: metadata must be an object.".into());
    }
    let Some(cells) = obj.get("cells").and_then(|v| v.as_array()) else {
        return Err("Invalid notebook: cells must be an array.".into());
    };
    if cells.len() > NOTEBOOK_MAX_CELLS {
        return Err(format!(
            "Notebook cell limit reached (max {NOTEBOOK_MAX_CELLS})."
        ));
    }
    for (idx, cell) in cells.iter().enumerate() {
        let Some(cell) = cell.as_object() else {
            return Err(format!("Invalid notebook: cells[{idx}] must be an object."));
        };
        let cell_type = cell.get("cell_type").and_then(|v| v.as_str());
        if !matches!(cell_type, Some("code" | "markdown" | "raw")) {
            return Err(format!(
                "Invalid notebook: cells[{idx}].cell_type is invalid."
            ));
        }
        match cell.get("source") {
            Some(Value::String(_)) => {}
            Some(Value::Array(lines)) if lines.iter().all(Value::is_string) => {}
            _ => {
                return Err(format!(
                    "Invalid notebook: cells[{idx}].source must be a string or string array."
                ));
            }
        }
    }
    Ok(doc)
}

pub(super) fn cell_source(cell: &Value) -> String {
    match cell.get("source") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

pub(super) fn summarize(document: &Value) -> String {
    let minor = document
        .get("nbformat_minor")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cells = document
        .get("cells")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut lines = vec![
        format!("nbformat: 4.{minor}"),
        format!("cells: {}", cells.len()),
    ];
    let mut remaining = NOTEBOOK_READ_MAX_CHARS.saturating_sub(lines.join("\n").len() + 2);
    for (index, cell) in cells.iter().enumerate() {
        let cell_type = cell.get("cell_type").and_then(|v| v.as_str()).unwrap_or("");
        let id_suffix = cell
            .get("id")
            .and_then(|v| v.as_str())
            .map(|id| format!(" id={id}"))
            .unwrap_or_default();
        let header = format!("--- cell {index} [{cell_type}]{id_suffix} ---\n");
        if remaining <= header.len() {
            lines.push("...[notebook output truncated]".to_string());
            break;
        }
        let source = cell_source(cell);
        let budget = remaining - header.len();
        let body = if source.chars().count() + 1 > budget {
            let take = budget.saturating_sub(1);
            format!("{}…", source.chars().take(take).collect::<String>())
        } else {
            source
        };
        let chunk = format!("{header}{body}");
        remaining = remaining.saturating_sub(chunk.chars().count() + 1);
        lines.push(chunk);
    }
    lines.join("\n")
}

pub(super) fn cell_index(document: &Value, args: &Value, action: &str) -> Result<usize, String> {
    let cells = document
        .get("cells")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if let Some(value) = args.get("index") {
        if value.is_null() {
            // fall through to cell_id
        } else {
            let Some(index) = value.as_i64() else {
                return Err("index must be a non-negative integer.".into());
            };
            if index < 0 {
                return Err("index must be a non-negative integer.".into());
            }
            let index = index as usize;
            if index >= cells.len() {
                return Err(format!(
                    "Cell index {index} is out of range 0..{}.",
                    cells.len()
                ));
            }
            return Ok(index);
        }
    }
    if let Some(cell_id) = args.get("cell_id").and_then(|v| v.as_str()) {
        let found = cells
            .iter()
            .position(|cell| cell.get("id").and_then(|v| v.as_str()) == Some(cell_id));
        return found.ok_or_else(|| format!("Cell id '{cell_id}' not found."));
    }
    Err(format!("{action} requires index."))
}

pub(super) fn edit_document(
    document: &mut Value,
    action: &str,
    args: &Value,
) -> Result<String, String> {
    let source = args.get("source").and_then(|v| v.as_str());
    let cell_type = args.get("cell_type").and_then(|v| v.as_str());
    if let Some(ct) = cell_type
        && !matches!(ct, "code" | "markdown" | "raw")
    {
        return Err("cell_type must be one of code, markdown, raw.".into());
    }
    if let Some(source) = source
        && source.chars().count() > NOTEBOOK_MAX_SOURCE_CHARS
    {
        return Err(format!(
            "Cell source is too large (limit is {NOTEBOOK_MAX_SOURCE_CHARS} characters)."
        ));
    }
    if action == "insert" {
        let Some(source) = source else {
            return Err("insert requires source.".into());
        };
        let Some(cell_type) = cell_type else {
            return Err("insert requires cell_type.".into());
        };
        let cells = document
            .get_mut("cells")
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| "Invalid notebook: cells must be an array.".to_string())?;
        if cells.len() >= NOTEBOOK_MAX_CELLS {
            return Err(format!(
                "Notebook cell limit reached (max {NOTEBOOK_MAX_CELLS})."
            ));
        }
        let index = match args.get("index") {
            None | Some(Value::Null) => cells.len(),
            Some(value) => {
                let n = value
                    .as_i64()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| "index must be a non-negative integer.".to_string())?;
                let index = n as usize;
                if index > cells.len() {
                    return Err(format!(
                        "Cell index {index} is out of range 0..{}.",
                        cells.len()
                    ));
                }
                index
            }
        };
        let mut map = Map::new();
        map.insert("cell_type".into(), json!(cell_type));
        map.insert("source".into(), json!(source));
        map.insert("metadata".into(), json!({}));
        if cell_type == "code" {
            map.insert("execution_count".into(), Value::Null);
            map.insert("outputs".into(), json!([]));
        }
        cells.insert(index, Value::Object(map));
        return Ok(format!("Inserted cell at index {index}."));
    }
    if action == "replace" {
        if source.is_none() && cell_type.is_none() {
            return Err("replace requires source or cell_type.".into());
        }
        let index = cell_index(document, args, "replace")?;
        let cells = document
            .get_mut("cells")
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| "Invalid notebook: cells must be an array.".to_string())?;
        let Some(cell) = cells[index].as_object_mut() else {
            return Err(format!(
                "Invalid notebook: cells[{index}] must be an object."
            ));
        };
        if let Some(source) = source {
            cell.insert("source".into(), json!(source));
        }
        if let Some(cell_type) = cell_type {
            cell.insert("cell_type".into(), json!(cell_type));
            if cell_type == "code" {
                if !cell.contains_key("outputs") {
                    cell.insert("outputs".into(), json!([]));
                }
            } else {
                cell.remove("execution_count");
                cell.remove("outputs");
            }
        }
        return Ok(format!("Replaced cell at index {index}."));
    }
    if action == "delete" {
        let index = cell_index(document, args, "delete")?;
        let cells = document
            .get_mut("cells")
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| "Invalid notebook: cells must be an array.".to_string())?;
        let removed = cells.remove(index);
        if removed
            .get("cell_type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        {
            return Err(format!("Cell index {index} is out of range."));
        }
        return Ok(format!("Deleted cell at index {index}."));
    }
    Err(format!("Unsupported notebook action '{action}'."))
}

pub(super) fn atomic_write(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "notebook.ipynb".to_string());
    let tmp = dir.join(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    if let Err(e) = std::fs::write(&tmp, content) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}
