//! Root CLI option validation, prompt-mode input reading and output-format
//! resolution (spec 0027b).

use std::io::Read;
use std::path::PathBuf;

use crate::cli_commands::Cli;
use crate::prompt_output::OutputFormat;

/// Environment variable that sets the default `-p` output format (the flag
/// wins; ignored outside prompt mode).
pub const OUTPUT_FORMAT_ENV: &str = "OMNICODE_MODEL_OUTPUT_FORMAT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    Text,
    StreamJson,
}

impl InputFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "text" => Some(Self::Text),
            "stream-json" => Some(Self::StreamJson),
            _ => None,
        }
    }
}

/// Validated root options shared by the TUI and prompt-mode launch paths.
#[derive(Debug, Clone)]
pub struct RootOptions {
    /// Merged `--session/-S` and hidden `-r/--resume` value (bare flag = `""`).
    pub session: Option<String>,
    pub continue_last: bool,
    pub model: Option<String>,
    pub prompt: Option<String>,
    pub prompt_mode: bool,
    pub input_format: Option<InputFormat>,
    pub output_format: OutputFormat,
    pub json_schema: Option<PathBuf>,
    pub yolo: bool,
    pub auto: bool,
    pub plan: bool,
    pub skills_dirs: Vec<PathBuf>,
    pub add_dirs: Vec<PathBuf>,
}

/// Apply the parity conflict rules and resolve effective root options.
pub fn validate(cli: &Cli, env: &dyn Fn(&str) -> Option<String>) -> Result<RootOptions, String> {
    let command_present = cli.command.is_some();
    let prompt_mode = !command_present && (cli.prompt.is_some() || cli.input_format.is_some());
    let yolo = cli.yolo || cli.yes || cli.auto_approve;
    let session = cli.session.clone().or_else(|| cli.resume_hidden.clone());
    let input_format = match cli.input_format.as_deref() {
        Some(raw) => Some(InputFormat::parse(raw).ok_or_else(|| {
            format!("Invalid input format \"{raw}\". Expected one of: text, stream-json.")
        })?),
        None => None,
    };
    if command_present && (cli.prompt.is_some() || cli.input_format.is_some()) {
        return Err("Prompt mode cannot be combined with a subcommand.".into());
    }
    if let Some(prompt) = &cli.prompt
        && prompt.trim().is_empty()
    {
        return Err("Prompt cannot be empty.".into());
    }
    if let Some(schema) = &cli.json_schema
        && schema.as_os_str().is_empty()
    {
        return Err("JSON schema path cannot be empty.".into());
    }
    if cli.json_schema.is_some() && !prompt_mode {
        return Err("--json-schema requires prompt mode (-p).".into());
    }
    if input_format.is_some() && cli.prompt.is_some() {
        return Err("Cannot combine --input-format with -p.".into());
    }
    if let Some(model) = &cli.model
        && model.trim().is_empty()
    {
        return Err("Model cannot be empty.".into());
    }
    if !prompt_mode && cli.output_format.is_some() {
        return Err("Output format is only supported in prompt mode.".into());
    }
    if prompt_mode && yolo {
        return Err("Cannot combine --prompt with --yolo.".into());
    }
    if prompt_mode && cli.auto {
        return Err("Cannot combine --prompt with --auto.".into());
    }
    if prompt_mode && cli.plan {
        return Err("Cannot combine --prompt with --plan.".into());
    }
    if prompt_mode && session.as_deref() == Some("") {
        return Err("Cannot use --session without an id in prompt mode.".into());
    }
    if cli.continue_last && session.is_some() {
        return Err("Cannot combine --continue, --session.".into());
    }
    if yolo && cli.auto {
        return Err("Cannot combine --yolo with --auto.".into());
    }
    for dir in &cli.add_dirs {
        if !dir.is_dir() {
            return Err(format!(
                "--add-dir \"{}\" is not a directory.",
                dir.display()
            ));
        }
    }
    let output_format = resolve_output_format(prompt_mode, cli.output_format.as_deref(), env)?;
    Ok(RootOptions {
        session,
        continue_last: cli.continue_last,
        model: cli.model.clone(),
        prompt: cli.prompt.clone(),
        prompt_mode,
        input_format,
        output_format,
        json_schema: cli.json_schema.clone(),
        yolo,
        auto: cli.auto,
        plan: cli.plan,
        skills_dirs: cli.skills_dirs.clone(),
        add_dirs: cli.add_dirs.clone(),
    })
}

/// Flag → `OMNICODE_MODEL_OUTPUT_FORMAT` (prompt mode only) → `text`.
pub fn resolve_output_format(
    prompt_mode: bool,
    flag: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<OutputFormat, String> {
    if let Some(value) = flag {
        return OutputFormat::parse(value).ok_or_else(|| {
            format!("Invalid output format \"{value}\". Expected one of: text, stream-json.")
        });
    }
    if !prompt_mode {
        return Ok(OutputFormat::Text);
    }
    let raw = env(OUTPUT_FORMAT_ENV)
        .unwrap_or_default()
        .trim()
        .to_string();
    if raw.is_empty() {
        return Ok(OutputFormat::Text);
    }
    OutputFormat::parse(&raw).ok_or_else(|| {
        format!("Invalid {OUTPUT_FORMAT_ENV} value \"{raw}\". Expected one of: text, stream-json.")
    })
}

/// Read the prompt from stdin for `--input-format text|stream-json`.
pub fn read_prompt_input(format: InputFormat) -> Result<String, String> {
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .map_err(|error| format!("cannot read stdin: {error}"))?;
    match format {
        InputFormat::Text => {
            if raw.trim().is_empty() {
                return Err("No input received on stdin.".into());
            }
            Ok(raw)
        }
        InputFormat::StreamJson => parse_stream_json_input(&raw),
    }
}

/// Parse newline-delimited JSON user messages. Lines that are bare JSON
/// strings or `{type:"user"|"text", text|content}` objects contribute text;
/// other typed lines are ignored; every remaining line must carry text.
fn parse_stream_json_input(raw: &str) -> Result<String, String> {
    let mut texts = Vec::new();
    for line in raw.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|_| format!("Invalid JSON input line: {}", preview(trimmed)))?;
        if let Some(object) = parsed.as_object()
            && let Some(kind) = object.get("type")
            && !matches!(kind.as_str(), Some("user") | Some("text"))
        {
            continue;
        }
        match text_of(&parsed) {
            Some(text) if !text.is_empty() => texts.push(text),
            _ => return Err("Every stream-json input line must carry text.".into()),
        }
    }
    if texts.is_empty() {
        return Err("No input received on stdin.".into());
    }
    Ok(texts.join("\n"))
}

fn text_of(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    let object = value.as_object()?;
    if let Some(text) = object.get("text").and_then(|v| v.as_str()) {
        return Some(text.to_string());
    }
    let content = object.get("content")?.as_array()?;
    let mut parts = Vec::new();
    for part in content {
        let Some(part) = part.as_object() else {
            continue;
        };
        if part.get("type").and_then(|v| v.as_str()) == Some("text")
            && let Some(text) = part.get("text").and_then(|v| v.as_str())
        {
            parts.push(text.to_string());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(""))
    }
}

fn preview(text: &str) -> String {
    text.chars().take(120).collect()
}
