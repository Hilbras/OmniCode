//! CLI `session compact` command (spec 0045b): shares the manual `/compact`
//! parser with the TUI (`here [N]`, focus, `--preview`, `--aggressive`).

use std::path::{Path, PathBuf};

pub fn run(home: &Path, cwd: PathBuf, id: &str, args: &[String]) -> Result<(), String> {
    let request = omnicode_sdk::compaction_modes::parse_compact_args(&args.join(" "));
    let trusted = omnicode_tui::trust_store::is_trusted(home, &cwd);
    let harness = omnicode_sdk::Harness::with_options(
        omnicode_sdk::harness::HarnessOptions::new(home)
            .with_cwd(cwd)
            .with_trusted(trusted),
    )
    .map_err(|e| e.message)?;
    let handle = harness.get_session(id).map_err(|e| e.message)?;
    if request.preview {
        let preview = handle.compact_preview(&request).map_err(|e| e.message)?;
        println!("{}", preview.render());
        Ok(())
    } else {
        let event = handle.compact_request(&request).map_err(|e| e.message)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&event).map_err(|e| e.to_string())?
        );
        Ok(())
    }
}
