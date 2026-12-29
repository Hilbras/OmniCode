//! `ApplyPatch` — a small patch-language applier (Add File / Delete File / Update File hunks).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

const PATCH_FILE_PREFIXES: [&str; 3] = ["*** Add File:", "*** Update File:", "*** Delete File:"];

/// Every file path targeted by a Begin/End Patch document (shared by
/// `accesses()` and patch execution so policy and execution never disagree).
pub(crate) fn patch_targets(patch: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in patch.lines() {
        let trimmed = line.trim();
        for prefix in PATCH_FILE_PREFIXES {
            if let Some(name) = trimmed.strip_prefix(prefix) {
                let name = name.trim();
                if !name.is_empty() {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

pub struct PatchTool {
    meta: ToolMeta,
}

impl PatchTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "ApplyPatch",
            "Apply a patch in the Begin/End Patch format. Supports *** Add File:, *** Delete File:, *** Update File: with @@ hunks (-/+ lines).",
            json!({
                "type": "object",
                "properties": { "patch": {"type": "string"} },
                "required": ["patch"]
            }),
        );
        meta.aliases = vec!["apply_patch".into()];
        meta.side_effect = crate::contract::SideEffect::Workspace;
        meta.destructive = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(PatchTool::new()));
}

/// Apply a patch using an explicit target resolver (the tool passes
/// `ToolContext::guard_path` so every target is policy-checked before IO).
fn apply_patch_with(
    patch: &str,
    resolve: &dyn Fn(&str) -> std::path::PathBuf,
) -> Result<Vec<String>, String> {
    let mut lines = patch.lines().peekable();
    // tolerate preamble before "*** Begin Patch"
    for line in lines.by_ref() {
        if line.trim() == "*** Begin Patch" {
            break;
        }
    }
    let mut summary = Vec::new();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if t == "*** End Patch" || t.is_empty() {
            continue;
        }
        if let Some(name) = t.strip_prefix("*** Add File:") {
            let path = resolve(name.trim());
            let mut body = String::new();
            while let Some(l) = lines.peek() {
                if l.starts_with("*** ") {
                    break;
                }
                let l = lines.next().unwrap();
                body.push_str(l.strip_prefix('+').unwrap_or(l));
                body.push('\n');
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, &body).map_err(|e| format!("add {}: {e}", path.display()))?;
            summary.push(format!("added {}", path.display()));
        } else if let Some(name) = t.strip_prefix("*** Delete File:") {
            let path = resolve(name.trim());
            std::fs::remove_file(&path).map_err(|e| format!("delete {}: {e}", path.display()))?;
            summary.push(format!("deleted {}", path.display()));
        } else if let Some(name) = t.strip_prefix("*** Update File:") {
            let path = resolve(name.trim());
            let mut text = std::fs::read_to_string(&path)
                .map_err(|e| format!("update {}: {e}", path.display()))?;
            let mut hunks: Vec<(Vec<String>, Vec<String>)> = Vec::new();
            while let Some(l) = lines.peek() {
                if !l.starts_with("@@") {
                    break;
                }
                lines.next();
                let mut minus = Vec::new();
                let mut plus = Vec::new();
                while let Some(hl) = lines.peek() {
                    if hl.starts_with("@@") || hl.starts_with("*** ") {
                        break;
                    }
                    let hl = lines.next().unwrap();
                    if let Some(rest) = hl.strip_prefix('-') {
                        minus.push(rest.to_string());
                    } else if let Some(rest) = hl.strip_prefix('+') {
                        plus.push(rest.to_string());
                    } else if let Some(rest) = hl.strip_prefix(' ') {
                        minus.push(rest.to_string());
                        plus.push(rest.to_string());
                    } else {
                        minus.push(hl.to_string());
                        plus.push(hl.to_string());
                    }
                }
                hunks.push((minus, plus));
            }
            for (minus, plus) in hunks {
                let old = minus.join("\n");
                let new = plus.join("\n");
                let idx = text
                    .find(&old)
                    .ok_or_else(|| format!("hunk not found in {}", path.display()))?;
                if text.matches(&old).count() > 1 {
                    return Err(format!("hunk ambiguous in {}", path.display()));
                }
                text.replace_range(idx..idx + old.len(), &new);
            }
            std::fs::write(&path, text).map_err(|e| format!("update {}: {e}", path.display()))?;
            summary.push(format!("updated {}", path.display()));
        }
    }
    Ok(summary)
}

#[async_trait]
impl Tool for PatchTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        let patch = args.get("patch").and_then(|v| v.as_str()).unwrap_or("");
        let out: Vec<ToolAccess> = patch_targets(patch)
            .into_iter()
            .map(ToolAccess::write)
            .collect();
        if out.is_empty() {
            vec![ToolAccess::All]
        } else {
            out
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(patch) = args.get("patch").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'patch'");
        };
        // Resolve+guard every target before any file IO.
        let mut resolved: std::collections::HashMap<String, std::path::PathBuf> =
            std::collections::HashMap::new();
        for target in patch_targets(patch) {
            match ctx.guard_path(&target) {
                Ok(p) => {
                    resolved.insert(target, p);
                }
                Err(e) => return ToolResult::err(e),
            }
        }
        for path in resolved.values() {
            if let Err(error) = ctx.record_history_before(path) {
                return ToolResult::err(error);
            }
        }
        let guard = |raw: &str| -> std::path::PathBuf {
            resolved
                .get(raw)
                .cloned()
                .unwrap_or_else(|| ctx.resolve_path(raw))
        };
        match apply_patch_with(patch, &guard) {
            Ok(lines) if lines.is_empty() => ToolResult::ok("patch applied (no file changes)"),
            Ok(lines) => ToolResult::ok(lines.join("\n")),
            Err(e) => ToolResult::err(e),
        }
    }
}
