//! egui/eframe + wgpu candidate demo for the 0032A desktop stack spike.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use spike_common::{
    IMAGE_HEIGHT, IMAGE_WIDTH, MdLine, ROW_COUNT, ROW_HEIGHT, SPIKE_PNG, STREAM_CHUNKS,
    SpikeMetrics, WINDOW_HEIGHT, WINDOW_WIDTH, elapsed_ms, parse_markdown, print_metrics,
    print_ready, read_memory_kb, report_path, row_label,
};

fn main() -> eframe::Result<()> {
    let started = Instant::now();
    let report = report_path();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WINDOW_WIDTH, WINDOW_HEIGHT])
            .with_title("OmniCode Desktop Spike — egui"),
        ..Default::default()
    };
    eframe::run_native(
        "OmniCode Desktop Spike — egui",
        options,
        Box::new(move |cc| Ok(Box::new(SpikeApp::new(cc, started, report)))),
    )
}

struct SpikeApp {
    started: Instant,
    report_path: Option<PathBuf>,
    first_update_at: Option<Instant>,
    ready: bool,
    first_frame_ms: f64,
    idle_started: Option<Instant>,
    active_started: Option<Instant>,
    idle_memory: (u64, u64),
    active_frames: u64,
    selected: usize,
    scroll_y: f32,
    input_text: String,
    markdown_text: String,
    markdown_chunks: usize,
    texture: Option<egui::TextureHandle>,
    image_loaded: bool,
    finished: bool,
    stop_timer: Arc<std::sync::atomic::AtomicBool>,
    metrics: SpikeMetrics,
}

impl SpikeApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        started: Instant,
        report_path: Option<PathBuf>,
    ) -> Self {
        let rgba = image::load_from_memory(SPIKE_PNG)
            .expect("embedded png")
            .to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let texture = cc
            .egui_ctx
            .load_texture("spike", color, egui::TextureOptions::LINEAR);
        let mut markdown_text = String::new();
        let initial_chunks = 3;
        for chunk in STREAM_CHUNKS.iter().take(initial_chunks) {
            markdown_text.push_str(chunk);
        }
        let mut metrics = SpikeMetrics::new("egui");
        let stop_timer = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let ctx = cc.egui_ctx.clone();
            let stop = stop_timer.clone();
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    ctx.request_repaint();
                    std::thread::sleep(Duration::from_millis(16));
                }
            });
        }
        metrics.image_loaded = true;
        metrics.markdown_chunks = initial_chunks;
        Self {
            started,
            report_path,
            first_update_at: None,
            ready: false,
            first_frame_ms: 0.0,
            idle_started: None,
            active_started: None,
            idle_memory: (0, 0),
            active_frames: 0,
            selected: 0,
            scroll_y: 0.0,
            input_text: String::new(),
            markdown_text,
            markdown_chunks: initial_chunks,
            texture: Some(texture),
            image_loaded: true,
            finished: false,
            stop_timer,
            metrics,
        }
    }

    fn advance_automation(&mut self, ctx: &egui::Context) {
        if self.report_path.is_none() || self.finished {
            return;
        }
        let now = Instant::now();
        if self.idle_started.is_none() {
            self.idle_started = Some(now);
            ctx.request_repaint();
            return;
        }
        if self.active_started.is_none() {
            let idle = self.idle_started.unwrap();
            if now.duration_since(idle) >= Duration::from_millis(1500) {
                self.idle_memory = read_memory_kb();
                self.active_started = Some(now);
                self.selected = 123;
                self.scroll_y = 0.0;
                ctx.request_repaint();
            } else {
                ctx.request_repaint();
            }
            return;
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
            self.metrics.input_text = self.input_text.clone();
            self.metrics.markdown_chunks = self.markdown_chunks;
            self.metrics.image_loaded = self.image_loaded;
            print_metrics(&self.metrics, self.report_path.as_ref());
            self.finished = true;
            self.stop_timer
                .store(true, std::sync::atomic::Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.active_frames += 1;
        self.scroll_y = (self.scroll_y + 32.0).min((ROW_COUNT as f32) * ROW_HEIGHT);
        if self.active_frames % 6 == 0 && self.markdown_chunks < STREAM_CHUNKS.len() {
            let chunk = STREAM_CHUNKS[self.markdown_chunks];
            self.markdown_text.push_str(chunk);
            self.markdown_chunks += 1;
        }
        if self.active_frames % 10 == 0 {
            self.input_text.push_str("typed ");
        }
        ctx.request_repaint();
    }

    fn list_ui(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        let height = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("rows-list")
            .max_height(height)
            .vertical_scroll_offset(self.scroll_y)
            .show_rows(ui, ROW_HEIGHT, ROW_COUNT, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in range {
                    let selected = self.selected == i;
                    let resp = ui
                        .allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), ROW_HEIGHT),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.selectable_label(
                                    selected,
                                    egui::RichText::new(row_label(i)).monospace().size(12.5),
                                )
                            },
                        )
                        .inner;
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
        if let Some(i) = clicked {
            self.selected = i;
        }
    }

    fn markdown_ui(&mut self, ui: &mut egui::Ui) {
        let lines = parse_markdown(&self.markdown_text);
        let md_height = (ui.available_height() - 64.0).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("markdown-panel")
            .max_height(md_height)
            .show(ui, |ui| {
                for line in lines {
                    match line {
                        MdLine::H1(text) => {
                            ui.label(egui::RichText::new(text).heading().strong());
                        }
                        MdLine::H2(text) => {
                            ui.label(egui::RichText::new(text).strong().size(18.0));
                        }
                        MdLine::Bullet(text) => {
                            ui.label(egui::RichText::new(format!("• {text}")).size(14.0));
                        }
                        MdLine::Code(text) => {
                            ui.label(egui::RichText::new(text).monospace().size(13.0));
                        }
                        MdLine::Body(text) => {
                            ui.label(egui::RichText::new(text).size(14.0));
                        }
                    }
                }
            });
        ui.separator();
        ui.label("Composer (text input / IME):");
        ui.add(
            egui::TextEdit::singleline(&mut self.input_text)
                .hint_text("Type here…")
                .desired_width(f32::INFINITY),
        );
    }
}

impl eframe::App for SpikeApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.report_path.is_some() && !self.finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.report_path.is_some() && !self.finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        if self.first_update_at.is_none() {
            self.first_update_at = Some(Instant::now());
            ctx.request_repaint();
        } else if !self.ready {
            self.ready = true;
            self.first_frame_ms = elapsed_ms(self.started);
            print_ready(self.first_frame_ms);
        }
        self.advance_automation(&ctx);

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("OmniCode Desktop Spike · egui/eframe + wgpu");
                if let Some(texture) = self.texture.as_ref() {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(IMAGE_WIDTH as f32, IMAGE_HEIGHT as f32),
                        egui::Sense::hover(),
                    );
                    ui.painter().image(
                        texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                ui.label(format!(
                    "{} rows virtualized · selected row {}",
                    ROW_COUNT, self.selected
                ));
            });
            ui.separator();
            let available = ui.available_size();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(available.x * 0.46, available.y),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.list_ui(ui),
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2(available.x * 0.50, available.y),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.markdown_ui(ui),
                );
            });
        });
    }
}
