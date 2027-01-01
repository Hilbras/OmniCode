//! External editor resolution and launch (`editor` command, `Ctrl-G`).

use crate::tui_prefs::TuiPrefs;

/// Resolve the editor command: explicit override > `tui.toml` editor >
/// `$VISUAL` > `$EDITOR`.
pub fn resolve_editor(prefs: &TuiPrefs, override_cmd: Option<&str>) -> Option<String> {
    let pick = |value: &str| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    override_cmd
        .and_then(pick)
        .or_else(|| prefs.editor.as_deref().and_then(pick))
        .or_else(|| std::env::var("VISUAL").ok().as_deref().and_then(pick))
        .or_else(|| std::env::var("EDITOR").ok().as_deref().and_then(pick))
}

/// Run `editor` on a temporary file seeded with `initial` and return the
/// edited text. The filename is passed via `OMNICODE_EDITOR_FILE` so editor
/// commands with arguments (e.g. `code --wait`) keep working.
pub fn edit_text(editor: &str, initial: &str) -> Result<String, String> {
    let editor = editor.trim();
    if editor.is_empty() {
        return Err("no editor configured (set tui.toml editor, $VISUAL or $EDITOR)".into());
    }
    let stamp = crate::goal_ops::now_ms();
    let file =
        std::env::temp_dir().join(format!("omnicode-draft-{}-{stamp}.md", std::process::id()));
    std::fs::write(&file, initial).map_err(|error| error.to_string())?;
    let status = run_editor(editor, &file);
    let edited = std::fs::read_to_string(&file)
        .map_err(|error| format!("cannot read edited draft: {error}"));
    let _ = std::fs::remove_file(&file);
    let status = status?;
    if !status.success() {
        return Err(format!("editor exited with {}", status));
    }
    edited
}

fn run_editor(editor: &str, file: &std::path::Path) -> Result<std::process::ExitStatus, String> {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd");
        command
            .arg("/C")
            .arg(format!("{editor} \"%OMNICODE_EDITOR_FILE%\""));
        command
    } else {
        let mut command = std::process::Command::new("sh");
        command
            .arg("-c")
            .arg(format!("{editor} \"$OMNICODE_EDITOR_FILE\""));
        command
    };
    command
        .env("OMNICODE_EDITOR_FILE", file)
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit());
    command
        .status()
        .map_err(|error| format!("cannot launch editor `{editor}`: {error}"))
}
