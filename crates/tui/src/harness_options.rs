//! Launch-time harness overrides shared by the TUI's harness builders
//! (`--skills-dir` / `--add-dir`, spec 0027b).

use omnicode_sdk::harness::HarnessOptions;

use crate::state::AppState;

impl AppState {
    /// Harness options shared by every harness this state builds, carrying the
    /// launch-time `--skills-dir` / `--add-dir` overrides.
    pub fn harness_options(&self) -> HarnessOptions {
        HarnessOptions::new(&self.home)
            .with_cwd(&self.work_dir)
            .with_trusted(self.trusted)
            .with_skills_dirs(self.skills_dirs.clone())
            .with_additional_dirs(self.additional_dirs.clone())
    }
}
