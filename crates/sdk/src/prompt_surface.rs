//! Prompt-surface snapshot rendering (spec 0042b).
//!
//! Renders the model-facing surface (system prompt + canonical `tools[]`) for
//! the production matrix — surfaces (`cli`, `tui`, `web`, `acp`, `cron`) ×
//! model families (`anthropic`, `openai`, `google`) × `code-workspace` bool —
//! with pinned clock, synthetic paths (never the host cwd/home), pinned
//! OS/shell, no network, and skills/plugins/memory absent. Committed fixtures
//! live in `specs/prompt-surface/<surface>.<family>[-code]/`.

use std::path::{Path, PathBuf};

use omnicode_config::Config;
use omnicode_prompt::{PromptInput, SystemPrompt, assemble, environment};
use serde_json::{Value, json};

use crate::prompt_runtime;

/// Surfaces that own a model-facing prompt.
pub const SURFACES: [&str; 5] = ["cli", "tui", "web", "acp", "cron"];
/// Model families covered by the snapshot matrix.
pub const MODEL_FAMILIES: [&str; 3] = ["anthropic", "openai", "google"];

/// Pinned clock: 2026-12-25T12:00:00Z (matches prompt-runtime tests).
pub const PINNED_NOW_MS: u64 = 1_798_200_000_000;
/// Synthetic paths that never exist on the host, so no real cwd listing,
/// AGENTS.md or SYSTEM.md can leak into a fixture.
pub const PINNED_CWD: &str = "/omnicode-fixture/workspace";
pub const PINNED_HOME: &str = "/omnicode-fixture/home";
pub const PINNED_OS: &str = "linux";
pub const PINNED_SHELL: &str = "bash";

/// Representative model per family recorded in `meta.json`.
pub fn model_for_family(family: &str) -> Option<&'static str> {
    match family {
        "anthropic" => Some("claude-sonnet-4-5"),
        "openai" => Some("gpt-5"),
        "google" => Some("gemini-2.5-pro"),
        _ => None,
    }
}

/// One matrix cell: surface × model family × code-workspace flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceCase {
    pub surface: &'static str,
    pub family: &'static str,
    pub code_workspace: bool,
}

impl SurfaceCase {
    /// Resolve string inputs against the known matrix values.
    pub fn new(surface: &str, family: &str, code_workspace: bool) -> Option<Self> {
        let surface = SURFACES.iter().find(|s| **s == surface)?;
        let family = MODEL_FAMILIES.iter().find(|f| **f == family)?;
        Some(Self {
            surface,
            family,
            code_workspace,
        })
    }

    /// Fixture directory name: `<surface>.<family>` plus `-code`.
    pub fn slug(&self) -> String {
        format!(
            "{}.{}{}",
            self.surface,
            self.family,
            if self.code_workspace { "-code" } else { "" }
        )
    }
}

/// Every cell of the matrix (30 cases, deterministic order).
pub fn matrix() -> Vec<SurfaceCase> {
    let mut cases = Vec::new();
    for surface in SURFACES {
        for family in MODEL_FAMILIES {
            for code_workspace in [false, true] {
                cases.push(SurfaceCase {
                    surface,
                    family,
                    code_workspace,
                });
            }
        }
    }
    cases
}

/// Rendered fixture contents for one case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceRender {
    pub case: SurfaceCase,
    /// `system.md` content (system prompt + trailing newline).
    pub system_md: String,
    /// `tools.json` content (canonical compact JSON + trailing newline).
    pub tools_json: String,
    /// `meta.json` content (pretty JSON + trailing newline).
    pub meta_json: String,
}

impl SurfaceRender {
    /// Fixture files in write order.
    pub fn files(&self) -> [(&'static str, &str); 3] {
        [
            ("system.md", &self.system_md),
            ("tools.json", &self.tools_json),
            ("meta.json", &self.meta_json),
        ]
    }
}

/// Build the deterministic `PromptInput` for one matrix cell.
fn surface_input(case: SurfaceCase) -> PromptInput {
    let model = model_for_family(case.family).unwrap_or_default();
    let mut input = prompt_runtime::prompt_input(
        &Config::default(),
        Path::new(PINNED_CWD),
        Path::new(PINNED_HOME),
        model,
        PINNED_NOW_MS,
        None,
    );
    input.os = PINNED_OS.to_string();
    input.shell = PINNED_SHELL.to_string();
    // Explicitly fixed absent: no skills/plugins/memory or extra dirs.
    input.skills_listing = None;
    input.plugin_sections = None;
    input.memory_guidance = None;
    input.additional_dirs.clear();
    input
}

/// Render one matrix cell through production prompt + tool-spec code.
pub fn render(case: SurfaceCase) -> SurfaceRender {
    let input = surface_input(case);
    let prompt = assemble(&input);
    let registry = omnicode_tools::builtins::registry();
    let specs = omnicode_agent::grant::visible_tool_specs(&registry, None, &[], None);
    let tools_compact = serde_json::to_string(&specs).unwrap_or_else(|_| "[]".to_string());
    let tools_blake3 = SystemPrompt::new(&tools_compact).cache_prefix_hash;
    let model = model_for_family(case.family).unwrap_or_default();
    let meta = json!({
        "surface": case.surface,
        "family": case.family,
        "model": model,
        "code_workspace": case.code_workspace,
        "pinned": {
            "cwd": PINNED_CWD,
            "home": PINNED_HOME,
            "os": PINNED_OS,
            "shell": PINNED_SHELL,
            "now_ms": PINNED_NOW_MS,
            "date": environment::date_utc(PINNED_NOW_MS),
        },
        "skills": "absent",
        "plugins": "absent",
        "memory": "absent",
        "tools_count": specs.len(),
        "tools_blake3": tools_blake3,
        "cache_prefix_hash": prompt.cache_prefix_hash,
    });
    SurfaceRender {
        case,
        system_md: format!("{}\n", prompt.system),
        tools_json: format!("{tools_compact}\n"),
        meta_json: format!(
            "{}\n",
            serde_json::to_string_pretty(&meta).unwrap_or_else(|_| "{}".to_string())
        ),
    }
}

/// Render the whole matrix in deterministic order.
pub fn render_all() -> Vec<SurfaceRender> {
    matrix().into_iter().map(render).collect()
}

/// Directory for one case under `out`.
pub fn case_dir(out: &Path, case: SurfaceCase) -> PathBuf {
    out.join(case.slug())
}

/// Write every fixture file under `out` (creating directories).
pub fn write_fixtures(out: &Path) -> Result<usize, String> {
    let renders = render_all();
    for rendered in &renders {
        let dir = case_dir(out, rendered.case);
        std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        for (name, content) in rendered.files() {
            let path = dir.join(name);
            std::fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
        }
    }
    Ok(renders.len())
}

/// Compare the regenerated render against files under `out`, returning one
/// compact summary line per drifted/missing fixture file.
pub fn check_fixtures(out: &Path) -> Result<(), Vec<String>> {
    let mut drift = Vec::new();
    for rendered in render_all() {
        let dir = case_dir(out, rendered.case);
        for (name, expected) in rendered.files() {
            let path = dir.join(name);
            let actual = std::fs::read_to_string(&path).ok();
            if actual.as_deref() != Some(expected) {
                drift.push(describe_drift(
                    &rendered.case,
                    name,
                    expected,
                    actual.as_deref(),
                ));
            }
        }
    }
    if drift.is_empty() { Ok(()) } else { Err(drift) }
}

fn describe_drift(case: &SurfaceCase, file: &str, expected: &str, actual: Option<&str>) -> String {
    let location = format!("{}/{file}", case.slug());
    match actual {
        None => format!("{location}: missing (expected {} bytes)", expected.len()),
        Some(actual) => {
            let line = first_diff_line(expected, actual);
            format!(
                "{location}: differs ({line}; expected {} bytes, found {} bytes)",
                expected.len(),
                actual.len()
            )
        }
    }
}

fn first_diff_line(expected: &str, actual: &str) -> String {
    for (index, (a, b)) in expected.lines().zip(actual.lines()).enumerate() {
        if a != b {
            return format!("first diff at line {}", index + 1);
        }
    }
    let expected_lines = expected.lines().count();
    let actual_lines = actual.lines().count();
    if expected_lines != actual_lines {
        format!("line count {} vs {}", expected_lines, actual_lines)
    } else {
        "trailing newline differs".to_string()
    }
}

/// CLI/script entry: write fixtures or verify them (non-zero on drift).
pub fn write_or_check(out: &Path, check: bool) -> Result<String, String> {
    if check {
        match check_fixtures(out) {
            Ok(()) => Ok(format!("prompt surface ok: {} cases", matrix().len())),
            Err(drift) => Err(format!(
                "prompt surface stale ({} file(s)):\n{}",
                drift.len(),
                drift.join("\n")
            )),
        }
    } else {
        let count = write_fixtures(out)?;
        Ok(format!(
            "prompt surface written: {count} cases -> {}",
            out.display()
        ))
    }
}

/// Convenience for callers that want raw meta for a case.
pub fn render_meta(case: SurfaceCase) -> Value {
    let rendered = render(case);
    serde_json::from_str(&rendered.meta_json).unwrap_or(Value::Null)
}
