//! Compaction instruction rendering (old `compactionInstruction.ts`).

/// Old `MAX_COMPACTION_RETRY_ATTEMPTS`.
pub const MAX_COMPACTION_RETRY_ATTEMPTS: usize = 5;
pub const DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS: u64 = 64 * 1024;
pub const COMPACTION_OUTPUT_MIN_TOKENS: u64 = 1_024;
pub const OVERFLOW_CONTEXT_SAFETY_RATIO: f64 = 0.85;

/// Old `compaction-instruction.md` template (with `${custom_instruction_block}`).
pub const COMPACTION_INSTRUCTION_TEMPLATE: &str = include_str!("compaction_instruction.md");

/// Old `renderCompactionInstruction`: template + optional user instruction.
pub fn render_compaction_instruction(custom_instruction: Option<&str>) -> String {
    let custom = custom_instruction.map(str::trim).unwrap_or("");
    let block = if custom.is_empty() {
        String::new()
    } else {
        format!("\nOptional user instruction:\n{custom}\n")
    };
    COMPACTION_INSTRUCTION_TEMPLATE
        .replace("${custom_instruction_block}", &block)
        .trim_end()
        .to_string()
}

/// Old `summaryHasRequiredHeadings`.
pub fn summary_has_required_headings(text: &str) -> bool {
    let headings: Vec<&str> = COMPACTION_INSTRUCTION_TEMPLATE
        .lines()
        .filter(|l| l.starts_with("## "))
        .map(str::trim)
        .collect();
    let lines: std::collections::BTreeSet<&str> = text.lines().map(str::trim).collect();
    headings.iter().any(|h| lines.contains(h))
}
