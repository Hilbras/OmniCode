//! Rune candidate demo for the 0032A desktop stack spike.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use rune::tok::{self, Theme};
use rune::{
    AppSpec, Cx, El, GrowthSpec, Pixels, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text,
    text_input,
};
use spike_common::{
    MdLine, ROW_COUNT, ROW_HEIGHT, SPIKE_PNG, STREAM_CHUNKS, SpikeMetrics, WINDOW_HEIGHT,
    WINDOW_WIDTH, elapsed_ms, parse_markdown, print_metrics, print_ready, read_memory_kb,
    report_path, row_label,
};

#[derive(Clone)]
struct Config {
    started: Instant,
    report_path: Option<PathBuf>,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

struct State {
    cfg: Config,
    image: Pixels,
    image_loaded: bool,
    keys: Vec<String>,
    doc: TextEdit,
    selected: usize,
    markdown_text: String,
    markdown_chunks: usize,
    ready: bool,
    first_frame_ms: f64,
    idle_started: Option<Instant>,
    active_started: Option<Instant>,
    idle_memory: (u64, u64),
    active_frames: u64,
    scroll_y: f32,
    finished: bool,
    metrics: SpikeMetrics,
}

fn init() -> State {
    let cfg = CONFIG.get().cloned().unwrap_or_else(|| Config {
        started: Instant::now(),
        report_path: None,
    });
    let decoded = image::load_from_memory(SPIKE_PNG).map(|img| img.to_rgba8());
    let image_loaded = decoded.is_ok();
    let image = Pixels::new();
    if let Ok(rgba) = decoded {
        image.set(rgba.width(), rgba.height(), rgba.into_raw());
    }
    let keys = (0..ROW_COUNT).map(|i| format!("row-{i}")).collect();
    let mut markdown_text = String::new();
    let initial_chunks = 3;
    for chunk in STREAM_CHUNKS.iter().take(initial_chunks) {
        markdown_text.push_str(chunk);
    }
    let mut metrics = SpikeMetrics::new("rune");
    metrics.image_loaded = image_loaded;
    metrics.markdown_chunks = initial_chunks;
    State {
        cfg,
        image,
        image_loaded,
        keys,
        doc: TextEdit::default(),
        selected: 0,
        markdown_text,
        markdown_chunks: initial_chunks,
        ready: false,
        first_frame_ms: 0.0,
        idle_started: None,
        active_started: None,
        idle_memory: (0, 0),
        active_frames: 0,
        scroll_y: 0.0,
        finished: false,
        metrics,
    }
}

fn row_for(s: &State, i: usize) -> El {
    let t = tok::theme(true);
    let selected = s.selected == i;
    let bg = if selected {
        tok::accent(0, true).alpha(0.25)
    } else {
        t.card
    };
    row()
        .key(format!("row-{i}"))
        .w_full()
        .h(ROW_HEIGHT)
        .px(8.0)
        .center_y()
        .fill(bg)
        .child(
            text(row_label(i))
                .font(TextStyle::new(12.5, 400.0))
                .color(t.text),
        )
        .on_press(move |s: &mut State| s.selected = i)
}

fn markdown_line(line: MdLine, theme: Theme) -> El {
    match line {
        MdLine::H1(body) => text(body)
            .font(TextStyle::new(24.0, 700.0))
            .color(theme.text),
        MdLine::H2(body) => text(body)
            .font(TextStyle::new(17.0, 700.0))
            .color(theme.text),
        MdLine::Bullet(body) => text(format!("• {body}"))
            .font(TextStyle::new(14.0, 400.0))
            .color(theme.text),
        MdLine::Code(body) => text(body)
            .font(TextStyle::new(13.0, 400.0))
            .color(tok::accent(0, true)),
        MdLine::Body(body) => text(body)
            .font(TextStyle::new(14.0, 400.0))
            .color(theme.text_secondary),
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let header = row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            text("OmniCode Desktop Spike · Rune")
                .font(TextStyle::new(24.0, 700.0))
                .color(t.text),
        )
        .child(el().key("spike-image").size(64.0, 64.0).pixels(&s.image))
        .child(
            text(format!(
                "{} rows virtualized · selected row {}",
                ROW_COUNT, s.selected
            ))
            .font(TextStyle::new(13.0, 400.0))
            .color(t.text_secondary),
        );

    let list = col()
        .key("rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            ROW_COUNT,
            ROW_HEIGHT,
            |s: &State, i| Cow::Borrowed(s.keys[i].as_str()),
            row_for,
        );
    let list_panel = col()
        .key("list-panel")
        .w(520.0)
        .h_full()
        .min_h(0.0)
        .fill(t.card)
        .radius(8.0)
        .child(
            col()
                .key("viewport")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );

    let lines: Vec<El> = parse_markdown(&s.markdown_text)
        .into_iter()
        .map(|line| markdown_line(line, t))
        .collect();
    let markdown = col()
        .key("markdown-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().gap(4.0).children(lines));

    let composer = col()
        .w_full()
        .gap(6.0)
        .child(
            text("Composer (text input / IME):")
                .font(TextStyle::new(12.0, 400.0))
                .color(t.text_secondary),
        )
        .child(
            text_input(&s.doc, TextStyle::new(14.0, 400.0))
                .key("composer")
                .w_full()
                .color(t.text)
                .on_edit(|s: &mut State| &mut s.doc),
        );

    let right_panel = col()
        .key("right-panel")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(markdown)
        .child(composer);

    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .padding(16.0)
        .gap(12.0)
        .child(header)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(16.0)
                .child(list_panel)
                .child(right_panel),
        )
}

fn poll(s: &mut State, _t: f64, tx: &mut Tx) -> bool {
    if s.cfg.report_path.is_none() || s.finished {
        return false;
    }
    let now = Instant::now();
    if !s.ready {
        s.ready = true;
        s.first_frame_ms = elapsed_ms(s.cfg.started);
        print_ready(s.first_frame_ms);
        s.idle_started = Some(now);
    }
    if s.active_started.is_none() {
        if now.duration_since(s.idle_started.unwrap()) >= Duration::from_millis(1500) {
            s.idle_memory = read_memory_kb();
            s.active_started = Some(now);
            s.active_frames = 0;
            s.selected = 123;
            s.scroll_y = 0.0;
            tx.scroll_to_instant("viewport", 0.0, 0.0);
        }
        tx.wake_after(Duration::ZERO);
        return true;
    }
    let active = s.active_started.unwrap();
    let elapsed = now.duration_since(active);
    if elapsed >= Duration::from_secs(3) {
        let (active_rss, active_vm) = read_memory_kb();
        s.metrics.cold_start_ms = 0.0;
        s.metrics.first_frame_ms = s.first_frame_ms;
        s.metrics.idle_rss_anon_kb = s.idle_memory.0;
        s.metrics.idle_vm_rss_kb = s.idle_memory.1;
        s.metrics.active_rss_anon_kb = active_rss;
        s.metrics.active_vm_rss_kb = active_vm;
        s.metrics.scroll_frames = s.active_frames;
        s.metrics.scroll_elapsed_ms = elapsed_ms(active);
        s.metrics.scroll_fps = s.active_frames as f64 / elapsed.as_secs_f64().max(0.001);
        s.metrics.selected_row = s.selected;
        s.metrics.input_text = s.doc.text.clone();
        s.metrics.markdown_chunks = s.markdown_chunks;
        s.metrics.image_loaded = s.image_loaded;
        print_metrics(&s.metrics, s.cfg.report_path.as_ref());
        s.finished = true;
        tx.quit();
        return false;
    }
    s.active_frames += 1;
    s.scroll_y = (s.scroll_y + 32.0).min((ROW_COUNT as f32) * ROW_HEIGHT);
    tx.scroll_to_instant("viewport", 0.0, s.scroll_y);
    if s.active_frames % 6 == 0 && s.markdown_chunks < STREAM_CHUNKS.len() {
        s.markdown_text.push_str(STREAM_CHUNKS[s.markdown_chunks]);
        s.markdown_chunks += 1;
    }
    if s.active_frames % 10 == 0 {
        s.doc.insert("typed ");
    }
    tx.wake_after(Duration::ZERO);
    true
}

fn main() {
    let started = Instant::now();
    let _ = CONFIG.set(Config {
        started,
        report_path: report_path(),
    });
    rune::run(AppSpec::<State> {
        poll: Some(poll),
        ..AppSpec::new(
            "OmniCode Desktop Spike — Rune",
            (WINDOW_WIDTH, WINDOW_HEIGHT),
            init,
            view,
        )
    });
}
