//! GPUI 0.3 candidate demo for the 0032A desktop stack spike.

mod input;
mod input_render;

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AssetSource, Bounds, ClickEvent, Context, Entity, FontWeight, Role, ScrollStrategy,
    SharedString, TaskExt, TitlebarOptions, UniformListScrollHandle, Window, WindowBounds,
    WindowOptions, div, img, px, rgb, size, uniform_list,
};
use spike_common::{
    MdLine, ROW_COUNT, ROW_HEIGHT, SPIKE_PNG, STREAM_CHUNKS, SpikeMetrics, WINDOW_HEIGHT,
    WINDOW_WIDTH, elapsed_ms, parse_markdown, print_metrics, print_ready, read_memory_kb,
    report_path, row_label,
};

use crate::input::TextInput;

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == "spike.png" {
            Ok(Some(Cow::Borrowed(SPIKE_PNG)))
        } else {
            Ok(None)
        }
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    let started = Instant::now();
    let report = report_path();
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("OmniCode Desktop Spike — GPUI".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let report = report.clone();
            cx.open_window(options, move |window, cx| {
                let input = cx.new(|cx| TextInput::new("Type here…", cx));
                let started = started;
                let report = report.clone();
                cx.new(|cx| SpikeView::new(started, report, input, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

struct SpikeView {
    started: Instant,
    report_path: Option<PathBuf>,
    input: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    ready: bool,
    first_frame_ms: f64,
    idle_started: Option<Instant>,
    active_started: Option<Instant>,
    idle_memory: (u64, u64),
    active_frames: u64,
    selected: usize,
    markdown_text: String,
    markdown_chunks: usize,
    image_loaded: bool,
    finished: bool,
    metrics: SpikeMetrics,
}

impl SpikeView {
    fn new(
        started: Instant,
        report_path: Option<PathBuf>,
        input: Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let image_loaded = image::load_from_memory(SPIKE_PNG).is_ok();
        let initial_chunks = 3;
        let mut markdown_text = String::new();
        for chunk in STREAM_CHUNKS.iter().take(initial_chunks) {
            markdown_text.push_str(chunk);
        }
        let mut metrics = SpikeMetrics::new("gpui");
        metrics.image_loaded = image_loaded;
        metrics.markdown_chunks = initial_chunks;
        if report_path.is_some() {
            let task = cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(8))
                        .await;
                    let keep = this
                        .update_in(cx, |view, window, cx| view.tick(window, cx))
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            });
            task.detach();
        }
        Self {
            started,
            report_path,
            input,
            scroll: UniformListScrollHandle::new(),
            ready: false,
            first_frame_ms: 0.0,
            idle_started: None,
            active_started: None,
            idle_memory: (0, 0),
            active_frames: 0,
            selected: 0,
            markdown_text,
            markdown_chunks: initial_chunks,
            image_loaded,
            finished: false,
            metrics,
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.finished {
            return false;
        }
        let now = Instant::now();
        if self.idle_started.is_none() {
            if self.ready {
                self.idle_started = Some(now);
            }
            cx.notify();
            return true;
        }
        if self.active_started.is_none() {
            if now.duration_since(self.idle_started.unwrap()) >= Duration::from_millis(1500) {
                self.idle_memory = read_memory_kb();
                self.active_started = Some(now);
                self.active_frames = 0;
                self.selected = 123;
                self.scroll.scroll_to_item_strict(123, ScrollStrategy::Top);
            }
            cx.notify();
            return true;
        }
        let active = self.active_started.unwrap();
        let elapsed = now.duration_since(active);
        if elapsed >= Duration::from_secs(3) {
            let (active_rss, active_vm) = read_memory_kb();
            self.metrics.cold_start_ms = 0.0;
            self.metrics.first_frame_ms = self.first_frame_ms;
            self.metrics.idle_rss_anon_kb = self.idle_memory.0;
            self.metrics.idle_vm_rss_kb = self.idle_memory.1;
            self.metrics.active_rss_anon_kb = active_rss;
            self.metrics.active_vm_rss_kb = active_vm;
            self.metrics.scroll_frames = self.active_frames;
            self.metrics.scroll_elapsed_ms = elapsed_ms(active);
            self.metrics.scroll_fps = self.active_frames as f64 / elapsed.as_secs_f64().max(0.001);
            self.metrics.selected_row = self.selected;
            self.metrics.input_text = self.input.read(cx).content.to_string();
            self.metrics.markdown_chunks = self.markdown_chunks;
            self.metrics.image_loaded = self.image_loaded;
            print_metrics(&self.metrics, self.report_path.as_ref());
            self.finished = true;
            cx.quit();
            return false;
        }
        let _ = window;
        cx.notify();
        true
    }

    fn frame_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready {
            self.ready = true;
            self.first_frame_ms = elapsed_ms(self.started);
            print_ready(self.first_frame_ms);
        }
        if self.active_started.is_some() && !self.finished {
            self.active_frames += 1;
            self.scroll
                .scroll_to_item_strict(123 + (self.active_frames as usize), ScrollStrategy::Top);
            if self.active_frames % 6 == 0 && self.markdown_chunks < STREAM_CHUNKS.len() {
                let chunk = STREAM_CHUNKS[self.markdown_chunks];
                self.markdown_text.push_str(chunk);
                self.markdown_chunks += 1;
            }
            if self.active_frames % 10 == 0 {
                let text = format!("{}typed ", self.input.read(cx).content);
                self.input
                    .update(cx, |input, cx| input.set_text(text, window, cx));
            }
            window.request_animation_frame();
        }
    }

    fn markdown_panel(&self) -> impl IntoElement {
        let mut lines: Vec<gpui::AnyElement> = Vec::new();
        for line in parse_markdown(&self.markdown_text) {
            let element = match line {
                MdLine::H1(text) => div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child(text)
                    .into_any_element(),
                MdLine::H2(text) => div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .child(text)
                    .into_any_element(),
                MdLine::Bullet(text) => div()
                    .text_size(px(14.))
                    .child(format!("• {text}"))
                    .into_any_element(),
                MdLine::Code(text) => div()
                    .text_size(px(13.))
                    .font_family("monospace")
                    .text_color(rgb(0x8fd6ff))
                    .child(text)
                    .into_any_element(),
                MdLine::Body(text) => div()
                    .text_size(px(14.))
                    .text_color(rgb(0xd5deee))
                    .child(text)
                    .into_any_element(),
            };
            lines.push(element);
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap_1()
            .id("markdown-panel")
            .overflow_y_scroll()
            .children(lines)
    }
}

impl Render for SpikeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frame_step(window, cx);
        let header = div()
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child("OmniCode Desktop Spike · GPUI"),
            )
            .child(img("spike.png").w(px(64.)).h(px(64.)))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(0x9fb0cc))
                    .child(format!(
                        "{} rows virtualized · selected row {}",
                        ROW_COUNT, self.selected
                    )),
            );

        let this = cx.entity();
        let rows = uniform_list(
            "rows-list",
            ROW_COUNT,
            cx.processor(
                move |this_view: &mut Self, range: std::ops::Range<usize>, _window, _cx| {
                    let entity = this.clone();
                    let selected = this_view.selected;
                    range
                        .map(|i| {
                            let entity = entity.clone();
                            let bg = if selected == i {
                                rgb(0x243555)
                            } else {
                                rgb(0x111827)
                            };
                            let label = row_label(i);
                            div()
                                .id(format!("row-{i}"))
                                .h(px(ROW_HEIGHT))
                                .w_full()
                                .flex()
                                .items_center()
                                .px_2()
                                .bg(bg)
                                .text_size(px(12.))
                                .text_color(rgb(0xdbe5f5))
                                .cursor_pointer()
                                .role(Role::ListItem)
                                .aria_label(label.clone())
                                .aria_selected(selected == i)
                                .child(label)
                                .on_click(move |_: &ClickEvent, _window, cx| {
                                    let i = i;
                                    entity.update(cx, |view, cx| {
                                        view.selected = i;
                                        cx.notify();
                                    });
                                })
                        })
                        .collect::<Vec<_>>()
                },
            ),
        )
        .track_scroll(&self.scroll)
        .h_full();

        let list_panel = div()
            .flex()
            .flex_col()
            .w(px(520.))
            .h_full()
            .min_h(px(0.))
            .border_1()
            .border_color(rgb(0x263043))
            .rounded_md()
            .overflow_hidden()
            .child(rows);

        let composer = div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_2()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(0x9fb0cc))
                    .child("Composer (text input / IME):"),
            )
            .child(self.input.clone());

        let right_panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(self.markdown_panel())
            .child(composer);

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x0b0f18))
            .text_color(rgb(0xe6edf7))
            .p_4()
            .gap_3()
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .gap_4()
                    .child(list_panel)
                    .child(right_panel),
            )
    }
}
