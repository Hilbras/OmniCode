//! Shared fixtures and metrics helpers for the 0032A desktop stack spike.

use std::io::Write as _;
use std::path::PathBuf;
use std::time::Instant;

pub const ROW_COUNT: usize = 10_000;
pub const ROW_HEIGHT: f32 = 28.0;
pub const WINDOW_WIDTH: f32 = 1280.0;
pub const WINDOW_HEIGHT: f32 = 800.0;
pub const IMAGE_WIDTH: u32 = 64;
pub const IMAGE_HEIGHT: u32 = 64;

/// Embedded 64×64 PNG shown by every spike demo.
pub const SPIKE_PNG: &[u8] = include_bytes!("../../assets/spike.png");

/// Streaming markdown chunks appended one at a time by the active workload.
pub const STREAM_CHUNKS: &[&str] = &[
    "# OmniCode Desktop Spike\n",
    "Streaming **markdown** rendered incrementally with headings, lists, code and emphasis.\n",
    "- Virtualized list of 10,000 rows\n",
    "- One embedded PNG image\n",
    "- Editable text input (IME-ready)\n",
    "```\nlet rows = 10_000;\nlet frame_budget_ms = 16.6;\n```\n",
    "## Live stream\n",
    "The transcript keeps **appending** chunks while the viewport stays responsive.\n",
    "- chunk 01: tool output streams in\n",
    "- chunk 02: markdown headings update\n",
    "- chunk 03: list virtualization holds steady\n",
    "- chunk 04: scrolling remains smooth\n",
    "- chunk 05: input keeps focus\n",
    "- chunk 06: image stays decoded once\n",
    "- chunk 07: only visible rows are laid out\n",
    "- chunk 08: text shaping is cached\n",
    "- chunk 09: frame timestamps recorded\n",
    "- chunk 10: idle renders stop\n",
    "- chunk 11: active memory sampled\n",
    "- chunk 12: report written at the end\n",
];

/// Simplified markdown line classification shared by the demos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdLine {
    H1(String),
    H2(String),
    Bullet(String),
    Code(String),
    Body(String),
}

fn clean(text: &str) -> String {
    text.replace("**", "")
}

/// Parse the demo's markdown subset into styled lines.
pub fn parse_markdown(text: &str) -> Vec<MdLine> {
    let mut in_code = false;
    let mut lines = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            lines.push(MdLine::Code(line.to_string()));
        } else if let Some(rest) = line.strip_prefix("# ") {
            lines.push(MdLine::H1(clean(rest)));
        } else if let Some(rest) = line.strip_prefix("## ") {
            lines.push(MdLine::H2(clean(rest)));
        } else if let Some(rest) = line.strip_prefix("- ") {
            lines.push(MdLine::Bullet(clean(rest)));
        } else if !line.is_empty() {
            lines.push(MdLine::Body(clean(line)));
        }
    }
    lines
}

pub fn row_label(index: usize) -> String {
    format!(
        "row {index:05} · session transcript item · tool result #{} · status ok",
        index % 97
    )
}

/// Process memory from `/proc/self/status`: `(RssAnon, VmRSS)` in KiB.
pub fn read_memory_kb() -> (u64, u64) {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return (0, 0);
    };
    let mut rss_anon = 0;
    let mut vm_rss = 0;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("RssAnon:") {
            rss_anon = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("VmRSS:") {
            vm_rss = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    (rss_anon, vm_rss)
}

/// Metrics collected by one demo process.
#[derive(Debug, Clone)]
pub struct SpikeMetrics {
    pub backend: String,
    pub cold_start_ms: f64,
    pub first_frame_ms: f64,
    pub idle_rss_anon_kb: u64,
    pub active_rss_anon_kb: u64,
    pub idle_vm_rss_kb: u64,
    pub active_vm_rss_kb: u64,
    pub scroll_frames: u64,
    pub scroll_elapsed_ms: f64,
    pub scroll_fps: f64,
    pub selected_row: usize,
    pub input_text: String,
    pub markdown_chunks: usize,
    pub image_loaded: bool,
    pub platform: String,
}

impl SpikeMetrics {
    pub fn new(backend: &str) -> Self {
        Self {
            backend: backend.to_string(),
            cold_start_ms: 0.0,
            first_frame_ms: 0.0,
            idle_rss_anon_kb: 0,
            active_rss_anon_kb: 0,
            idle_vm_rss_kb: 0,
            active_vm_rss_kb: 0,
            scroll_frames: 0,
            scroll_elapsed_ms: 0.0,
            scroll_fps: 0.0,
            selected_row: 0,
            input_text: String::new(),
            markdown_chunks: 0,
            image_loaded: false,
            platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        }
    }

    /// Fill the process-wide cold-start wall time reported by the harness.
    pub fn set_cold_start(&mut self, wall_ms: f64) {
        self.cold_start_ms = wall_ms;
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"backend\": \"{}\",\n  \"platform\": \"{}\",\n  \"cold_start_ms\": {:.2},\n  \"first_frame_ms\": {:.2},\n  \"idle_rss_anon_kb\": {},\n  \"active_rss_anon_kb\": {},\n  \"idle_vm_rss_kb\": {},\n  \"active_vm_rss_kb\": {},\n  \"scroll_frames\": {},\n  \"scroll_elapsed_ms\": {:.2},\n  \"scroll_fps\": {:.2},\n  \"selected_row\": {},\n  \"input_text\": \"{}\",\n  \"markdown_chunks\": {},\n  \"image_loaded\": {}\n}}\n",
            self.backend,
            self.platform,
            self.cold_start_ms,
            self.first_frame_ms,
            self.idle_rss_anon_kb,
            self.active_rss_anon_kb,
            self.idle_vm_rss_kb,
            self.active_vm_rss_kb,
            self.scroll_frames,
            self.scroll_elapsed_ms,
            self.scroll_fps,
            self.selected_row,
            self.input_text.replace('"', "'"),
            self.markdown_chunks,
            self.image_loaded
        )
    }

    pub fn write_if_requested(&self, path: Option<&PathBuf>) {
        if let Some(path) = path {
            let _ = std::fs::write(path, self.to_json());
        }
    }
}

/// Parse `--report <path>` from process args.
pub fn report_path() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--report" {
            return args.next().map(PathBuf::from);
        }
        if let Some(value) = arg.strip_prefix("--report=") {
            return Some(PathBuf::from(value));
        }
    }
    None
}

pub fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

pub fn print_ready(first_frame_ms: f64) {
    println!("READY {:.3}", first_frame_ms);
    let _ = std::io::stdout().flush();
}

/// Print the final metrics JSON on stdout after writing the file.
pub fn print_metrics(metrics: &SpikeMetrics, path: Option<&PathBuf>) {
    metrics.write_if_requested(path);
    print!("METRICS {}", metrics.to_json());
    let _ = std::io::stdout().flush();
}
