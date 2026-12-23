//! Native eframe/egui GUI: layout, widgets wiring and background services.

pub mod preview;
pub mod skin;
pub mod theme;
mod window;

use crate::config::{Saver, Settings};
use crate::state::{BgStyle, HeadMode, Hub, Lang, Skin};
use crate::update::{self, Failure, Status, Updater};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder,
};
use preview::PreviewState;
use skin::{AssetSource, SkinManager};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct GuiArgs {
    pub hub: Hub,
    pub port: u16,
    pub root: Option<PathBuf>,
    pub device: String,
    pub log_raw: bool,
    pub record: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub looping: bool,
    pub fake_beat: Option<f64>,
    pub record_audio: Option<PathBuf>,
    pub saver: Saver,
    pub size: Option<(f32, f32)>,
    pub scroll: Option<f32>,
    pub shot: Option<PathBuf>,
    pub preview_bg: Option<String>,
    pub open_combo: bool,
    pub after_update: bool,
    pub updater: Updater,
}

pub fn run(args: GuiArgs) -> eframe::Result<()> {
    let size = args.size.unwrap_or((1080.0, 720.0));
    let size = (size.0.max(900.0), size.1.max(620.0));
    let icon = {
        let bytes = include_bytes!("../../assets/icon.png");
        image::load_from_memory(bytes).ok().and_then(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            Some(Arc::new(egui::IconData {
                rgba: rgba.into_raw(),
                width: w,
                height: h,
            }))
        })
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("BongoDJ")
        .with_inner_size(vec2(size.0, size.1))
        .with_min_inner_size(vec2(900.0, 620.0))
        // The header carries the window buttons (see gui/window.rs).
        .with_decorations(false);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "BongoDJ",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, args)))),
    )
}

// ---------------------------------------------------------------------------
// service startup (port bind + MIDI/audio/replay before GUI is usable)
// ---------------------------------------------------------------------------

struct ServiceRunner {
    hub: Hub,
    port: u16,
    root: Option<PathBuf>,
    device: String,
    log_raw: bool,
    record: Option<PathBuf>,
    replay: Option<PathBuf>,
    looping: bool,
    fake_beat: Option<f64>,
    record_audio: Option<PathBuf>,
    after_update: bool,
    started: bool,
}

/// Why the services could not start: (title, detail) for the error screen.
type StartError = (String, String);

impl ServiceRunner {
    fn try_start(&mut self) -> Result<(), StartError> {
        if self.started {
            return Ok(());
        }
        let lang = self.hub.lang();
        if let Some(path) = &self.replay {
            std::fs::File::open(path)
                .map_err(|e| (lang.tr("Could not open the replay file", "Không mở được file phát lại").to_owned(), e.to_string()))?;
        }
        let recorder = match &self.record {
            Some(path) => Some(Arc::new(Mutex::new(
                std::fs::File::create(path)
                    .map_err(|e| (lang.tr("Could not create the recording file", "Không tạo được file ghi").to_owned(), e.to_string()))?,
            ))),
            None => None,
        };
        // Right after an update the previous version may need a moment to exit.
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Err(_) = crate::server::start(self.port, self.root.clone(), self.hub.clone()) {
            if self.after_update && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            return Err((
                match lang {
                    Lang::En => format!("Port {} is in use", self.port),
                    Lang::Vi => format!("Cổng {} đang bận", self.port),
                },
                lang.tr("BongoDJ may already be running.", "Có thể BongoDJ đang chạy sẵn.").to_owned(),
            ));
        }
        self.started = true;
        crate::audio::spawn(self.hub.clone(), self.fake_beat, self.record_audio.clone());
        let start = Instant::now();
        if let Some(path) = self.replay.clone() {
            let hub = self.hub.clone();
            let looping = self.looping;
            let _ = std::thread::Builder::new()
                .name("replay".into())
                .spawn(move || {
                    let _ = crate::replay_loop(&path, looping, &hub, recorder, start);
                });
        } else {
            let hub = self.hub.clone();
            let device = self.device.clone();
            let log_raw = self.log_raw;
            let _ = std::thread::Builder::new()
                .name("midi".into())
                .spawn(move || {
                    // midi_loop only returns on a Windows MIDI error: never leave
                    // the window claiming a deck is connected, and keep trying.
                    loop {
                        let result =
                            crate::midi_loop(&device, log_raw, hub.clone(), recorder.clone(), start);
                        if let Err(error) = result {
                            crate::errln!("MIDI error: {error}; retrying");
                        }
                        if let (true, name) = hub.midi_status() {
                            let name = name.unwrap_or_default();
                            crate::device_event(&hub, &recorder, false, &name);
                        }
                        std::thread::sleep(Duration::from_secs(2));
                    }
                });
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// audio device list loader
// ---------------------------------------------------------------------------

struct AudioDevices {
    outputs: Vec<String>,
    inputs: Vec<String>,
    loaded: bool,
    loading: bool,
    tx: Sender<(Vec<String>, Vec<String>)>,
    rx: Receiver<(Vec<String>, Vec<String>)>,
}

impl AudioDevices {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            outputs: Vec::new(),
            inputs: Vec::new(),
            loaded: false,
            loading: false,
            tx,
            rx,
        }
    }
    fn request(&mut self) {
        if self.loading {
            return;
        }
        self.loading = true;
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name("audio-devices".into())
            .spawn(move || {
                let outputs = crate::audio::list_output_devices();
                let inputs = crate::audio::list_input_devices();
                let _ = tx.send((outputs, inputs));
            });
    }
    fn poll(&mut self) {
        while let Ok((outputs, inputs)) = self.rx.try_recv() {
            self.outputs = outputs;
            self.inputs = inputs;
            self.loaded = true;
            self.loading = false;
        }
    }
}

// ---------------------------------------------------------------------------
// app state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewBg {
    Dark,
    Light,
    Checker,
}

impl PreviewBg {
    fn index(self) -> usize {
        match self {
            PreviewBg::Dark => 0,
            PreviewBg::Light => 1,
            PreviewBg::Checker => 2,
        }
    }
    fn from_index(index: usize) -> Self {
        match index {
            1 => PreviewBg::Light,
            2 => PreviewBg::Checker,
            _ => PreviewBg::Dark,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StrengthTarget {
    Idle,
    Music,
}

struct StrengthDrag {
    target: StrengthTarget,
    value: f64,
    last_sent: f64,
    dirty: bool,
}

struct Shot {
    path: PathBuf,
    ready_at: Option<f64>,
    requested: bool,
    done: Arc<Mutex<Option<Result<(), String>>>>,
}

pub struct App {
    hub: Hub,
    port: u16,
    services: ServiceRunner,
    start_error: Option<StartError>,
    start: Instant,
    rx: Receiver<String>,
    preview: PreviewState,
    skins: SkinManager,
    last_applied_skin: Option<Skin>,
    preview_bg: PreviewBg,
    copy_until: f64,
    devices: AudioDevices,
    combo_open: bool,
    combo_reload: bool,
    combo_button_rect: Option<Rect>,
    combo_popup_rect: Option<Rect>,
    combo_open_frame: bool,
    strength_drag: Option<StrengthDrag>,
    music_since: f64,
    last_audible: f64,
    last_mode: HeadMode,
    icon: Option<TextureHandle>,
    saver: Saver,
    gui_scroll: Option<f32>,
    shot: Option<Shot>,
    shot_due: bool,
    updater: Updater,
    update_first: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, args: GuiArgs) -> Self {
        theme::install(&cc.egui_ctx);
        cc.egui_ctx.style_mut_of(egui::Theme::Light, |style| {
            style.spacing.item_spacing = vec2(8.0, 6.0);
            style.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 8.0,
                bar_inner_margin: 6.0,
                bar_outer_margin: 0.0,
                ..egui::style::ScrollStyle::solid()
            };
        });
        let icon = theme::icon_texture(&cc.egui_ctx);
        let (rx, _snapshot) = args.hub.subscribe();
        let source = match &args.root {
            Some(root) => AssetSource::Disk(root.clone()),
            None => AssetSource::Embedded,
        };
        let initial_skin = args.hub.skin();
        let mut services = ServiceRunner {
            hub: args.hub.clone(),
            port: args.port,
            root: args.root.clone(),
            device: args.device.clone(),
            log_raw: args.log_raw,
            record: args.record.clone(),
            replay: args.replay.clone(),
            looping: args.looping,
            fake_beat: args.fake_beat,
            record_audio: args.record_audio.clone(),
            after_update: args.after_update,
            started: false,
        };
        let start_error = services.try_start().err();
        if args.shot.is_none() {
            args.updater.check(true);
        }
        let shot = args.shot.map(|path| Shot {
            path,
            ready_at: None,
            requested: false,
            done: Arc::new(Mutex::new(None)),
        });
        let preview_bg = match args.preview_bg.as_deref() {
            Some("light") => PreviewBg::Light,
            Some("checker") => PreviewBg::Checker,
            _ => PreviewBg::Dark,
        };
        Self {
            hub: args.hub.clone(),
            port: args.port,
            services,
            start_error,
            start: Instant::now(),
            rx,
            preview: PreviewState::new(args.hub.head_mode()),
            skins: SkinManager::new(source, initial_skin),
            last_applied_skin: None,
            preview_bg,
            copy_until: 0.0,
            devices: AudioDevices::new(),
            combo_open: args.open_combo,
            combo_reload: args.open_combo,
            combo_button_rect: None,
            combo_popup_rect: None,
            combo_open_frame: false,
            strength_drag: None,
            music_since: 0.0,
            last_audible: 0.0,
            last_mode: args.hub.head_mode(),
            icon,
            saver: args.saver,
            gui_scroll: args.scroll,
            shot,
            shot_due: false,
            updater: args.updater,
            update_first: false,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn settings(&self) -> Settings {
        Settings::from_hub(&self.hub)
    }

    fn set_skin(&self, skin: Skin) {
        self.hub
            .set_all_settings(None, None, None, None, None, None, Some(skin));
    }
    fn set_bg(&self, on: bool, style: Option<BgStyle>) {
        self.hub
            .set_all_settings(Some(on), style, None, None, None, None, None);
    }
    fn set_head_mode(&self, mode: HeadMode) {
        self.hub
            .set_all_settings(None, None, Some(mode), None, None, None, None);
    }
    fn set_audio_device(&self, device: String) {
        self.hub
            .set_all_settings(None, None, None, Some(device), None, None, None);
    }
    fn set_strength(&self, target: StrengthTarget, value: f64) {
        let value = value.clamp(0.0, 3.0);
        match target {
            StrengthTarget::Idle => self
                .hub
                .set_all_settings(None, None, None, None, Some(value), None, None),
            StrengthTarget::Music => self
                .hub
                .set_all_settings(None, None, None, None, None, Some(value), None),
        }
    }

    fn drain_events(&mut self, now: f64) {
        while let Ok(line) = self.rx.try_recv() {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {
                self.preview.handle_message(&value, now);
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = self.now();
        self.drain_events(now);
        self.skins.poll(ctx);
        if let Some(current_skin) = self.skins.current().map(|cur| cur.skin) {
            if self.last_applied_skin != Some(current_skin) {
                self.last_applied_skin = Some(current_skin);
                if let Some(cur) = self.skins.current() {
                    self.preview.set_skin_maps(&cur.model);
                }
                self.preview.reset_paw_render();
            }
        }
        let settings = self.settings();
        if settings.skin != self.skins.target() {
            self.skins.request_skin(settings.skin);
        }
        self.devices.poll();
        if settings.head_mode == HeadMode::Music {
            if self.last_mode != HeadMode::Music {
                self.music_since = now;
            }
            if !self.devices.loaded && !self.devices.loading {
                self.devices.request();
            }
            if self.combo_reload && !self.devices.loading {
                self.devices.request();
                self.combo_reload = false;
            }
        }
        if self.last_mode != settings.head_mode {
            if settings.head_mode == HeadMode::Music {
                self.music_since = now;
                self.devices.request();
            }
            self.last_mode = settings.head_mode;
        }
        if self.combo_open && self.combo_reload && !self.devices.loading {
            self.devices.request();
            self.combo_reload = false;
        }
        let audio = self.hub.audio_status();
        if audio.level >= 0.005 {
            self.last_audible = now;
        }
        let head = self.skins.current().map(|cur| cur.model.head.clone());
        self.preview.update_frame(
            now,
            settings.head_mode,
            settings.idle_strength,
            settings.music_strength,
            audio.active,
            head.as_ref().and_then(|head| head.as_ref()),
        );
        // Persist settings 500 ms after the last change.
        let instant = Instant::now();
        self.saver.observe(settings, instant);
        self.saver.flush_if_due(instant);

        // The new version is in place: close, `main` starts it.
        if matches!(self.updater.status(), Status::Ready(_)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Screenshot helper --gui-shot: wait for images + 1.5 s, then shoot.
        if let Some(shot) = &mut self.shot {
            if shot.ready_at.is_none() && self.skins.ready() {
                shot.ready_at = Some(now);
            }
            if let (Some(at), false) = (shot.ready_at, shot.requested) {
                if now - at >= 1500.0 {
                    self.shot_due = true;
                }
            }
        }
        let finished = self
            .shot
            .as_ref()
            .and_then(|shot| shot.done.lock().ok().and_then(|mut slot| slot.take()));
        if let Some(result) = finished {
            if let Err(error) = result {
                crate::errln!("screenshot failed: {error}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let visible = ctx.input(|i| {
            let viewport = i.viewport();
            viewport.visible().unwrap_or(true) && !viewport.minimized.unwrap_or(false)
        });
        if !visible {
            // Hidden/minimized: do not paint, but keep draining Hub events.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, CornerRadius::ZERO, theme::PAPER);
        window::title_bar(ui, self.hub.lang());
        if let Some(error) = self.start_error.clone() {
            self.error_screen(ui, &error);
        } else {
            self.paint_header(ui);
            self.main_body(ui);
        }
        window::resize_edges(ui);
        if self.shot_due {
            self.shot_due = false;
            if let Some(shot) = &mut self.shot {
                if !shot.requested {
                    shot.requested = true;
                    let path = shot.path.clone();
                    let done = Arc::clone(&shot.done);
                    let ctx = ui.ctx().clone();
                    let repaint_ctx = ctx.clone();
                    ctx.request_screenshot(move |image| {
                        let width = image.width() as u32;
                        let height = image.height() as u32;
                        let raw = image.as_raw().to_vec();
                        let result = (|| -> Result<(), String> {
                            if let Some(parent) = path.parent() {
                                if !parent.as_os_str().is_empty() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                            }
                            image::save_buffer(
                                &path,
                                &raw,
                                width,
                                height,
                                image::ColorType::Rgba8,
                            )
                            .map_err(|e| e.to_string())
                        })();
                        if let Ok(mut slot) = done.lock() {
                            *slot = Some(result);
                        }
                        repaint_ctx.request_repaint();
                    });
                }
            }
        }
        // 30 fps live preview while visible.
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::PAPER.to_normalized_gamma_f32()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.saver.observe(self.settings(), Instant::now());
        self.saver.flush_now();
    }
}

// ---------------------------------------------------------------------------
// header / error screen
// ---------------------------------------------------------------------------

impl App {
    fn paint_header(&self, ui: &mut Ui) {
        let lang = self.hub.lang();
        let full = ui.max_rect();
        let painter = &ui.painter().clone();
        let left = full.left() + 24.0;
        let center_y = full.top() + 30.0;
        if let Some(icon) = &self.icon {
            let icon_rect = Rect::from_min_size(
                pos2(left, center_y - 18.0),
                vec2(36.0, 36.0),
            );
            painter.image(
                icon.id(),
                icon_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.text(
            pos2(left + 36.0 + 12.0, center_y),
            Align2::LEFT_CENTER,
            "BongoDJ",
            theme::bold(24.0),
            theme::INK,
        );

        let (connected, midi_name) = self.hub.midi_status();
        let port_text = format!("{} {}", lang.tr("Port", "Cổng"), self.port);
        let port_size = theme::chip_size(painter, &port_text);
        let lang_rect = Rect::from_min_size(
            pos2(full.right() - 24.0 - window::BUTTONS_WIDTH - 14.0 - 112.0, center_y - 18.0),
            vec2(112.0, 36.0),
        );
        let picked = ui
            .scope_builder(
                UiBuilder::new()
                    .id_salt("language")
                    .max_rect(lang_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| theme::segmented(ui, "lang", &["EN", "VI"], Some((lang == Lang::Vi) as usize)),
            )
            .inner;
        if let Some(index) = picked.clicked {
            self.hub.set_lang(if index == 1 { Lang::Vi } else { Lang::En });
        }
        let right = lang_rect.left() - 12.0;
        let port_rect = Rect::from_min_size(
            pos2(right - port_size.x, center_y - port_size.y / 2.0),
            port_size,
        );
        theme::paint_chip(painter, port_rect, &port_text, theme::ChipTone::Ok);

        let device_text = if connected {
            let name = midi_name.unwrap_or_else(|| lang.tr("DJ deck", "Bàn DJ").to_owned());
            format!("{name} {}", lang.tr("connected", "đã kết nối"))
        } else {
            lang.tr("No DJ deck", "Chưa cắm bàn DJ").to_owned()
        };
        let device_tone = if connected {
            theme::ChipTone::Ok
        } else {
            theme::ChipTone::Neutral
        };
        let device_size = theme::chip_size(painter, &device_text);
        let device_rect = Rect::from_min_size(
            pos2(port_rect.left() - 10.0 - device_size.x, center_y - device_size.y / 2.0),
            device_size,
        );
        theme::paint_chip(painter, device_rect, &device_text, device_tone);
    }

    fn error_screen(&mut self, ui: &mut Ui, error: &StartError) {
        let lang = self.hub.lang();
        let full = ui.max_rect();
        let card_size = vec2(430.0, 205.0);
        let card_rect = Rect::from_center_size(full.center(), card_size);
        let ctx = ui.ctx().clone();
        let mut retry = false;
        let mut quit = false;
        {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("port_error")
                    .max_rect(card_rect)
                    .layout(Layout::top_down(Align::Center)),
            );
            theme::card(&mut child, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(&error.0)
                        .font(theme::bold(20.0))
                        .color(theme::INK),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new(&error.1)
                        .font(theme::regular(14.0))
                        .color(theme::MUTED),
                );
                ui.add_space(22.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add_space(((ui.available_width() - 232.0) / 2.0 - 12.0).max(0.0));
                    if theme::button(ui, lang.tr("Retry", "Thử lại"), 110.0, 40.0, theme::ButtonKind::Primary)
                        .clicked()
                    {
                        retry = true;
                    }
                    if theme::button(ui, lang.tr("Quit", "Thoát"), 110.0, 40.0, theme::ButtonKind::Secondary)
                        .clicked()
                    {
                        quit = true;
                    }
                });
            });
        }
        if retry {
            self.start_error = self.services.try_start().err();
            if self.start_error.is_none() {
                self.music_since = self.now();
                if self.hub.head_mode() == HeadMode::Music {
                    self.devices.request();
                }
            }
            ctx.request_repaint();
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn main_body(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let top = full.top() + 66.0;
        let bottom = full.bottom() - 16.0;
        let left_edge = full.left() + 24.0;
        let right_edge = full.right() - 24.0;
        let right_w = 400.0f32;
        let gap = 20.0;
        let left_w = (right_edge - left_edge - right_w - gap).max(0.0);
        let left_rect = Rect::from_min_max(pos2(left_edge, top), pos2(left_edge + left_w, bottom));
        let right_rect = Rect::from_min_max(
            pos2(right_edge - right_w, top),
            pos2(right_edge, bottom),
        );
        ui.scope_builder(
            UiBuilder::new()
                .id_salt("left_col")
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_width(left_w);
                self.left_column(ui);
            },
        );
        ui.scope_builder(
            UiBuilder::new()
                .id_salt("right_col")
                .max_rect(right_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_width(right_w);
                self.right_column(ui);
            },
        );
    }

    // -----------------------------------------------------------------------
    // left column
    // -----------------------------------------------------------------------

    fn left_column(&mut self, ui: &mut Ui) {
        let lang = self.hub.lang();
        let now = self.now();
        let settings = self.settings();
        let mut clicked_bg: Option<PreviewBg> = None;
        {
            let preview = &mut self.preview;
            let skins = &self.skins;
            let preview_bg = self.preview_bg;
            let bg_color = if preview_bg == PreviewBg::Light {
                theme::WHITE
            } else {
                theme::DARK_PREVIEW
            };
            let bg_white = settings.bg_white;
            let bg_style = settings.bg_style;
            theme::card(ui, |ui| {
                theme::card_title(ui, lang.tr("Preview", "Xem trước"));
                ui.add_space(10.0);
                let width = ui.available_width();
                // On a tall/maximised window the height is the limit: always
                // leave room for the background switch and the OBS card.
                let height = (width * 9.0 / 16.0).min((ui.available_height() - 233.0).max(120.0));
                let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let rect = Rect::from_center_size(
                    area.center(),
                    vec2((height * 16.0 / 9.0).min(width), height),
                );
                let painter = ui.painter();
                if let Some(current) = skins.current() {
                    preview.draw_scene(
                        painter,
                        rect,
                        &current.model,
                        &current.images,
                        now,
                        bg_white,
                        bg_style,
                        bg_color,
                        theme::WHITE,
                        preview_bg == PreviewBg::Checker,
                    );
                } else {
                    painter.rect_filled(rect, CornerRadius::ZERO, theme::DARK_PREVIEW);
                }
                theme::mask_rounded_corners(painter, rect, 12.0, theme::CARD);
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(12),
                    Stroke::new(2.0, theme::INK),
                    StrokeKind::Inside,
                );
                ui.add_space(14.0);
                let row = vec2(ui.available_width(), 36.0);
                ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(
                        RichText::new(lang.tr("Preview background", "Nền xem thử"))
                            .font(theme::bold(13.0))
                            .color(theme::INK_SOFT),
                    );
                    let available = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(available, 36.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_width(available);
                            let res = theme::segmented(
                                ui,
                                "preview_bg",
                                &[lang.tr("Dark", "Tối"), lang.tr("Light", "Sáng"), lang.tr("Checker", "Ca rô")],
                                Some(preview_bg.index()),
                            );
                            if let Some(index) = res.clicked {
                                clicked_bg = Some(PreviewBg::from_index(index));
                            }
                        },
                    );
                });
            });
        }
        if let Some(bg) = clicked_bg {
            self.preview_bg = bg;
        }
        ui.add_space(16.0);

        // OBS card
        let url = format!("http://127.0.0.1:{}/overlay", self.port);
        let copied = now < self.copy_until;
        let mut copy_clicked = false;
        {
            let url_ref = url.clone();
            theme::card(ui, |ui| {
                theme::card_title(ui, lang.tr("Add to OBS", "Thêm vào OBS"));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let button_w = 106.0;
                    let field_w = (ui.available_width() - button_w - 8.0).max(40.0);
                    let (field_rect, _) =
                        ui.allocate_exact_size(vec2(field_w, 40.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(field_rect, CornerRadius::same(10), theme::PAPER);
                    painter.rect_stroke(
                        field_rect,
                        CornerRadius::same(10),
                        Stroke::new(2.0, theme::INK),
                        StrokeKind::Inside,
                    );
                    let text = theme::fit_text(
                        painter,
                        &url_ref,
                        theme::regular(13.0),
                        field_rect.width() - 22.0,
                    );
                    painter.text(
                        pos2(field_rect.left() + 11.0, field_rect.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        theme::regular(13.0),
                        theme::INK,
                    );
                    let label = if copied { lang.tr("Copied", "Đã chép") } else { lang.tr("Copy", "Sao chép") };
                    let kind = if copied {
                        theme::ButtonKind::Success
                    } else {
                        theme::ButtonKind::Primary
                    };
                    if theme::button(ui, label, button_w, 40.0, kind).clicked() {
                        copy_clicked = true;
                    }
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(lang.tr("Browser Source 1600 × 900, already transparent.", "Browser Source 1600 × 900, nền trong suốt sẵn."))
                        .font(theme::regular(13.0))
                        .color(theme::MUTED),
                );
            });
        }
        if copy_clicked {
            ui.ctx().copy_text(url);
            self.copy_until = now + 1500.0;
            ui.ctx().request_repaint_after(Duration::from_millis(1500));
        }
    }

    // -----------------------------------------------------------------------
    // right column
    // -----------------------------------------------------------------------

    fn right_column(&mut self, ui: &mut Ui) {
        let now = self.now();
        let mut scroll = ScrollArea::vertical()
            .id_salt("right_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
        if let Some(offset) = self.gui_scroll {
            scroll = scroll.vertical_scroll_offset(offset.max(0.0));
        }
        scroll.show(ui, |ui| {
            let width = (ui.available_width() - 4.0).max(0.0);
            ui.set_width(width);
            // An offered update goes first, otherwise the card stays at the end.
            let update = self.updater.status();
            match update {
                Status::Available(_) => self.update_first = true,
                Status::Idle | Status::UpToDate => self.update_first = false,
                _ => {} // stay put, so a failed update is reported where it was clicked
            }
            let first = self.update_first;
            if first {
                self.update_card(ui, &update);
                ui.add_space(16.0);
            }
            self.right_cards(ui, now);
            if !first {
                ui.add_space(16.0);
                self.update_card(ui, &update);
            }
            ui.add_space(8.0);
        });
    }

    fn update_card(&self, ui: &mut Ui, status: &Status) {
        let lang = self.hub.lang();
        let text = match status {
            Status::Idle => String::new(),
            Status::Checking => lang.tr("Checking for updates…", "Đang kiểm tra bản mới…").to_owned(),
            Status::UpToDate => lang.tr("You have the latest version.", "Đang dùng bản mới nhất.").to_owned(),
            Status::Available(release) => match lang {
                Lang::En => format!("Version {} is available. BongoDJ restarts to install it; the OBS overlay reconnects by itself.", release.version),
                Lang::Vi => format!("Đã có bản {}. BongoDJ sẽ mở lại để cài, overlay trong OBS tự kết nối lại.", release.version),
            },
            Status::Downloading { version, progress } => match lang {
                Lang::En => format!("Downloading {version}… {:.0}%", progress * 100.0),
                Lang::Vi => format!("Đang tải bản {version}… {:.0}%", progress * 100.0),
            },
            Status::Ready(_) => lang.tr("Restarting…", "Đang mở lại…").to_owned(),
            Status::Failed(failure) => match failure {
                Failure::Network => lang.tr("Could not reach GitHub. Check the connection and try again.", "Không kết nối được GitHub. Kiểm tra mạng rồi thử lại."),
                Failure::NoRelease => lang.tr("No release has been published yet.", "Chưa có bản phát hành nào."),
                Failure::Invalid => lang.tr("The update file is not valid, nothing was changed.", "File cập nhật không hợp lệ, app chưa bị thay đổi."),
                Failure::Replace => lang.tr("Could not replace bongodj.exe. Download the new version by hand.", "Không thay được bongodj.exe. Hãy tải bản mới thủ công."),
            }
            .to_owned(),
        };
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::card_title(ui, lang.tr("Updates", "Cập nhật"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("v{}", update::VERSION))
                            .font(theme::mono(14.0))
                            .color(theme::MUTED),
                    );
                });
            });
            if !text.is_empty() {
                ui.add_space(6.0);
                let color = if matches!(status, Status::Failed(_)) { theme::ACCENT_INK } else { theme::INK_SOFT };
                ui.add(egui::Label::new(RichText::new(text).font(theme::regular(13.0)).color(color)).wrap());
            }
            ui.add_space(10.0);
            match status {
                Status::Checking | Status::Ready(_) => {}
                Status::Downloading { progress, .. } => {
                    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(track, CornerRadius::same(7), theme::PAPER);
                    let mut fill = track.shrink(2.0);
                    fill.set_width(fill.width() * progress.clamp(0.0, 1.0));
                    painter.rect_filled(fill, CornerRadius::same(5), theme::ACCENT);
                    painter.rect_stroke(track, CornerRadius::same(7), Stroke::new(2.0, theme::INK), StrokeKind::Inside);
                }
                Status::Available(_) => {
                    if theme::button(ui, lang.tr("Update and restart", "Cập nhật và mở lại"), 160.0, 40.0, theme::ButtonKind::Primary).clicked() {
                        self.updater.install();
                    }
                }
                Status::Failed(Failure::Replace) => {
                    if theme::button(ui, lang.tr("Open download page", "Mở trang tải"), 160.0, 40.0, theme::ButtonKind::Secondary).clicked() {
                        let _ = std::process::Command::new("explorer.exe").arg(update::RELEASES_PAGE).spawn();
                    }
                }
                _ => {
                    if theme::button(ui, lang.tr("Check for updates", "Kiểm tra cập nhật"), 160.0, 40.0, theme::ButtonKind::Secondary).clicked() {
                        self.updater.check(false);
                    }
                }
            }
        });
    }

    fn right_cards(&mut self, ui: &mut Ui, now: f64) {
        let settings = self.settings();
        let lang = settings.lang;
        let audio = self.hub.audio_status();
        let mut new_skin: Option<Skin> = None;
        let mut new_bg: Option<(bool, Option<BgStyle>)> = None;
        let mut new_head: Option<HeadMode> = None;
        let mut new_device: Option<String> = None;
        let mut new_strength: Option<(StrengthTarget, f64)> = None;
        let mut toggle_combo = false;

        // ---- Nhân vật -----------------------------------------------------
        {
            let skins = &self.skins;
            let selected_skin = settings.skin;
            theme::card(ui, |ui| {
                theme::card_title(ui, lang.tr("Character", "Nhân vật"));
                ui.add_space(10.0);
                let gap = 10.0;
                let cell_w = ((ui.available_width() - gap) / 2.0).max(40.0);
                let thumb_h = cell_w * 9.0 / 16.0;
                let cell_h = thumb_h + 34.0;
                let skins_all = [Skin::Default, Skin::Miku, Skin::Hutao, Skin::Cheems];
                for row in 0..2 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for col in 0..2 {
                            let skin = skins_all[row * 2 + col];
                            let selected = selected_skin == skin;
                            let thumb = skins.thumb(skin);
                            let cell = theme::option_cell(
                                ui,
                                ("char", skin.as_str()),
                                vec2(cell_w, cell_h),
                                selected,
                                |painter, content| {
                                    let footer_h = 24.0;
                                    let thumb_rect = Rect::from_min_size(
                                        content.min,
                                        vec2(content.width(), (content.height() - footer_h).max(1.0)),
                                    );
                                    if let Some(thumb) = thumb {
                                        preview::draw_composite_static(
                                            painter,
                                            thumb_rect,
                                            &thumb.model,
                                            &thumb.images,
                                            None,
                                        );
                                    } else {
                                        painter.rect_filled(
                                            thumb_rect,
                                            CornerRadius::ZERO,
                                            theme::DARK_PREVIEW,
                                        );
                                    }
                                    let mask = if selected {
                                        theme::ACCENT_TINT
                                    } else {
                                        theme::CARD
                                    };
                                    theme::mask_rounded_corners(painter, thumb_rect, 9.0, mask);
                                    painter.rect_stroke(
                                        thumb_rect,
                                        CornerRadius::same(9),
                                        Stroke::new(2.0, theme::INK),
                                        StrokeKind::Inside,
                                    );
                                    painter.text(
                                        pos2(
                                            content.left() + 3.0,
                                            content.bottom() - footer_h / 2.0 - 1.0,
                                        ),
                                        Align2::LEFT_CENTER,
                                        skin_title(skin),
                                        theme::bold(14.0),
                                        theme::INK,
                                    );
                                },
                            );
                            if cell.response.clicked() {
                                new_skin = Some(skin);
                            }
                        }
                    });
                    if row == 0 {
                        ui.add_space(gap);
                    }
                }
            });
        }
        if let Some(skin) = new_skin {
            self.set_skin(skin);
        }
        ui.add_space(16.0);

        // ---- Nền trắng -----------------------------------------------------
        {
            let skins = &self.skins;
            let bg_white = settings.bg_white;
            let bg_style = settings.bg_style;
            theme::card(ui, |ui| {
                theme::card_title(ui, lang.tr("White background", "Nền trắng"));
                ui.add_space(10.0);
                let gap = 8.0;
                let cell_w = ((ui.available_width() - gap * 2.0) / 3.0).max(30.0);
                let thumb_h = cell_w * 9.0 / 16.0;
                let cell_h = thumb_h + 34.0;
                let options = [
                    (lang.tr("Off", "Tắt"), !bg_white, None, "off"),
                    (
                        "Card",
                        bg_white && bg_style == BgStyle::Card,
                        Some(BgStyle::Card),
                        "card",
                    ),
                    (
                        "Sticker",
                        bg_white && bg_style == BgStyle::Sticker,
                        Some(BgStyle::Sticker),
                        "sticker",
                    ),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (label, selected, style, key) in options {
                        let thumb_set = skins.current();
                        let cell = theme::option_cell(
                            ui,
                            ("bg", key),
                            vec2(cell_w, cell_h),
                            selected,
                            |painter, content| {
                                let footer_h = 24.0;
                                let thumb_rect = Rect::from_min_size(
                                    content.min,
                                    vec2(content.width(), (content.height() - footer_h).max(1.0)),
                                );
                                match style {
                                    None => {
                                        theme::checker_inside(painter, thumb_rect, 8.0);
                                        let text = lang.tr("Transparent", "Trong suốt");
                                        let galley = painter.layout_no_wrap(
                                            text.to_owned(),
                                            theme::bold(10.0),
                                            theme::INK,
                                        );
                                        let pill_size = vec2(galley.size().x + 14.0, 19.0);
                                        let pill = Rect::from_center_size(
                                            thumb_rect.center(),
                                            pill_size,
                                        );
                                        painter.rect_filled(
                                            pill,
                                            CornerRadius::same(10),
                                            theme::WHITE,
                                        );
                                        painter.rect_stroke(
                                            pill,
                                            CornerRadius::same(10),
                                            Stroke::new(2.0, theme::INK),
                                            StrokeKind::Inside,
                                        );
                                        painter.galley(
                                            pos2(
                                                pill.center().x - galley.size().x / 2.0,
                                                pill.center().y - galley.size().y / 2.0,
                                            ),
                                            galley,
                                            theme::INK,
                                        );
                                    }
                                    Some(style) => {
                                        if let Some(current) = thumb_set {
                                            preview::draw_composite_static(
                                                painter,
                                                thumb_rect,
                                                &current.model,
                                                &current.images,
                                                Some(style),
                                            );
                                        } else {
                                            painter.rect_filled(
                                                thumb_rect,
                                                CornerRadius::ZERO,
                                                theme::DARK_PREVIEW,
                                            );
                                        }
                                    }
                                }
                                let mask = if selected {
                                    theme::ACCENT_TINT
                                } else {
                                    theme::CARD
                                };
                                theme::mask_rounded_corners(painter, thumb_rect, 9.0, mask);
                                painter.rect_stroke(
                                    thumb_rect,
                                    CornerRadius::same(9),
                                    Stroke::new(2.0, theme::INK),
                                    StrokeKind::Inside,
                                );
                                painter.text(
                                    pos2(
                                        content.left() + 2.0,
                                        content.bottom() - footer_h / 2.0 - 1.0,
                                    ),
                                    Align2::LEFT_CENTER,
                                    label,
                                    theme::bold(14.0),
                                    theme::INK,
                                );
                            },
                        );
                        if cell.response.clicked() {
                            new_bg = Some(match style {
                                None => (false, None),
                                Some(style) => (true, Some(style)),
                            });
                        }
                    }
                });
            });
        }
        if let Some((on, style)) = new_bg {
            self.set_bg(on, style);
        }
        ui.add_space(16.0);

        // ---- Gật gù --------------------------------------------------------
        let mode = settings.head_mode;
        let selected_mode = match mode {
            HeadMode::Off => 0,
            HeadMode::Idle => 1,
            HeadMode::Music => 2,
        };
        {
            theme::card(ui, |ui| {
                theme::card_title(ui, lang.tr("Head bob", "Gật gù"));
                ui.add_space(10.0);
                let res = theme::segmented(
                    ui,
                    "head_mode",
                    &[lang.tr("Off", "Tắt"), lang.tr("Idle", "Bình thường"), lang.tr("To the music", "Theo nhạc")],
                    Some(selected_mode),
                );
                if let Some(index) = res.clicked {
                    new_head = Some(match index {
                        0 => HeadMode::Off,
                        1 => HeadMode::Idle,
                        _ => HeadMode::Music,
                    });
                }
                if mode != HeadMode::Off {
                    let (target, hub_value, label) = match mode {
                        HeadMode::Idle => (
                            StrengthTarget::Idle,
                            settings.idle_strength,
                            lang.tr("Idle bob strength", "Độ mạnh gật bình thường"),
                        ),
                        _ => (
                            StrengthTarget::Music,
                            settings.music_strength,
                            lang.tr("Music sensitivity", "Độ nhạy theo nhạc"),
                        ),
                    };
                    ui.add_space(12.0);
                    let drag = self.strength_drag.as_ref();
                    let value = if let Some(drag) = drag {
                        if drag.target == target {
                            drag.value
                        } else {
                            hub_value
                        }
                    } else {
                        hub_value
                    };
                    Frame::new()
                        .fill(theme::CARD)
                        .stroke(Stroke::new(2.0, theme::INK))
                        .corner_radius(CornerRadius::same(11))
                        .inner_margin(Margin::same(10))
                        .shadow(egui::epaint::Shadow {
                            offset: [2, 2],
                            blur: 0,
                            spread: 0,
                            color: theme::INK,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(label)
                                        .font(theme::bold(13.0))
                                        .color(theme::INK_SOFT),
                                );
                                ui.with_layout(
                                    Layout::right_to_left(Align::Center),
                                    |ui| {
                                        if theme::reset_button(
                                            ui,
                                            ("strength_reset", label),
                                            lang.tr("Back to 100%", "Về 100%"),
                                        )
                                        .clicked()
                                        {
                                            new_strength = Some((target, 1.0));
                                        }
                                        ui.label(
                                            RichText::new(format!("{:.0}%", value * 100.0))
                                                .font(theme::mono(14.0))
                                                .color(theme::ACCENT_INK),
                                        );
                                    },
                                );
                            });
                            ui.add_space(5.0);
                            let mut slider_value = value;
                            let mut slider_resp = None;
                            let row = vec2(ui.available_width(), 30.0);
                            ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new(lang.tr("Soft", "Nhẹ"))
                                        .font(theme::bold(11.5))
                                        .color(theme::MUTED),
                                );
                                let avail = (ui.available_width() - 40.0).max(40.0);
                                ui.allocate_ui_with_layout(
                                    vec2(avail, 30.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_width(avail);
                                        let resp = theme::strength_slider(
                                            ui,
                                            ("strength_slider", label),
                                            &mut slider_value,
                                        );
                                        slider_resp = Some(resp);
                                    },
                                );
                                ui.label(
                                    RichText::new(lang.tr("Strong", "Mạnh"))
                                        .font(theme::bold(11.5))
                                        .color(theme::MUTED),
                                );
                            });
                            if let Some(resp) = slider_resp {
                                if resp.double_clicked {
                                    new_strength = Some((target, 1.0));
                                    self.strength_drag = None;
                                } else {
                                    if resp.changed {
                                        let entry = self.strength_drag.get_or_insert(
                                            StrengthDrag {
                                                target,
                                                value: slider_value,
                                                last_sent: now - 1000.0,
                                                dirty: true,
                                            },
                                        );
                                        if entry.target != target {
                                            entry.target = target;
                                            entry.last_sent = now - 1000.0;
                                        }
                                        entry.value = slider_value;
                                        entry.dirty = true;
                                        if now - entry.last_sent >= 50.0 {
                                            new_strength = Some((target, slider_value));
                                            entry.last_sent = now;
                                            entry.dirty = false;
                                        }
                                    }
                                    if resp.released {
                                        if let Some(entry) = self.strength_drag.take() {
                                            if entry.dirty
                                                || !resp.changed
                                                || entry.target != target
                                            {
                                                let value = if resp.changed {
                                                    slider_value
                                                } else {
                                                    entry.value
                                                };
                                                new_strength = Some((target, value));
                                            } else {
                                                new_strength = Some((target, entry.value));
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }
                if mode == HeadMode::Music {
                    ui.add_space(12.0);
                    let mut combo_clicked = false;
                    {
                        let response = Frame::new()
                            .fill(theme::PAPER)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(lang.tr("Audio source for beat detection", "Nguồn âm thanh cho bộ dò nhịp"))
                                        .font(theme::bold(12.5))
                                        .color(theme::INK_SOFT),
                                );
                                ui.add_space(5.0);
                                let display = combo_display(
                                    lang,
                                    &settings.audio_device,
                                    &self.devices.outputs,
                                    &self.devices.inputs,
                                );
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 36.0),
                                    Sense::click(),
                                );
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                self.combo_button_rect = Some(rect);
                                let painter = ui.painter();
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(9),
                                    theme::CARD,
                                );
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(9),
                                    Stroke::new(2.0, theme::INK),
                                    StrokeKind::Inside,
                                );
                                let text = theme::fit_text(
                                    painter,
                                    &display,
                                    theme::bold(13.0),
                                    rect.width() - 38.0,
                                );
                                painter.text(
                                    pos2(rect.left() + 10.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    text,
                                    theme::bold(13.0),
                                    theme::INK,
                                );
                                let cx = rect.right() - 17.0;
                                let cy = rect.center().y;
                                let up = self.combo_open;
                                if up {
                                    painter.line_segment(
                                        [pos2(cx - 5.0, cy + 2.5), pos2(cx, cy - 3.0)],
                                        Stroke::new(2.0, theme::INK),
                                    );
                                    painter.line_segment(
                                        [pos2(cx, cy - 3.0), pos2(cx + 5.0, cy + 2.5)],
                                        Stroke::new(2.0, theme::INK),
                                    );
                                } else {
                                    painter.line_segment(
                                        [pos2(cx - 5.0, cy - 2.5), pos2(cx, cy + 3.0)],
                                        Stroke::new(2.0, theme::INK),
                                    );
                                    painter.line_segment(
                                        [pos2(cx, cy + 3.0), pos2(cx + 5.0, cy - 2.5)],
                                        Stroke::new(2.0, theme::INK),
                                    );
                                }
                                if resp.has_focus() {
                                    painter.rect_stroke(
                                        rect.expand(2.5),
                                        CornerRadius::same(11),
                                        Stroke::new(2.5, theme::ACCENT),
                                        StrokeKind::Middle,
                                    );
                                }
                                if resp.clicked() {
                                    combo_clicked = true;
                                }
                                ui.add_space(10.0);
                                // BPM badge + level meter
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let (badge_rect, _) = ui.allocate_exact_size(
                                        vec2(74.0, 42.0),
                                        Sense::hover(),
                                    );
                                    let painter = ui.painter();
                                    painter.rect_filled(
                                        badge_rect.translate(vec2(2.0, 2.0)),
                                        CornerRadius::same(10),
                                        theme::INK,
                                    );
                                    painter.rect_filled(
                                        badge_rect,
                                        CornerRadius::same(10),
                                        theme::ACCENT_SOFT,
                                    );
                                    painter.rect_stroke(
                                        badge_rect,
                                        CornerRadius::same(10),
                                        Stroke::new(2.0, theme::INK),
                                        StrokeKind::Inside,
                                    );
                                    let bpm_text = audio
                                        .bpm
                                        .filter(|v| v.is_finite() && *v > 0.0)
                                        .map(|v| format!("{:.0}", v))
                                        .unwrap_or_else(|| "—".to_owned());
                                    let num = painter.layout_no_wrap(
                                        bpm_text,
                                        theme::mono(20.0),
                                        theme::ACCENT_DEEP,
                                    );
                                    let unit = painter.layout_no_wrap(
                                        "BPM".to_owned(),
                                        theme::mono(10.0),
                                        theme::ACCENT_DEEP,
                                    );
                                    let total = num.size().x + 4.0 + unit.size().x;
                                    let start_x = badge_rect.center().x - total / 2.0;
                                    let baseline = badge_rect.center().y;
                                    painter.galley(
                                        pos2(
                                            start_x,
                                            baseline - num.size().y / 2.0,
                                        ),
                                        num.clone(),
                                        theme::ACCENT_DEEP,
                                    );
                                    painter.galley(
                                        pos2(
                                            start_x + num.size().x + 4.0,
                                            baseline - unit.size().y / 2.0 + 3.0,
                                        ),
                                        unit.clone(),
                                        theme::ACCENT_DEEP,
                                    );
                                    let level_w = ui.available_width().max(80.0);
                                    let (level_rect, _) = ui.allocate_exact_size(
                                        vec2(level_w, 42.0),
                                        Sense::hover(),
                                    );
                                    let painter = ui.painter();
                                    let is_input = settings.audio_device.starts_with("in:");
                                    let state_text = if audio.active {
                                        audio.device.clone().unwrap_or_else(|| {
                                            if is_input || audio.kind.as_deref() == Some("input")
                                            {
                                                lang.tr("Listening to an input device", "Đang nghe thiết bị thu").to_owned()
                                            } else {
                                                lang.tr("Listening to the speakers", "Đang nghe loa").to_owned()
                                            }
                                        })
                                    } else {
                                        lang.tr("No audio captured yet", "Chưa thu được âm").to_owned()
                                    };
                                    let percent =
                                        (audio.level.clamp(0.0, 1.0) * 100.0).round() as i32;
                                    let font = theme::bold(11.5);
                                    let state_fit = theme::fit_text(
                                        painter,
                                        &state_text,
                                        font.clone(),
                                        level_rect.width() - 48.0,
                                    );
                                    painter.text(
                                        pos2(level_rect.left(), level_rect.top() + 2.0),
                                        Align2::LEFT_TOP,
                                        state_fit,
                                        font,
                                        theme::MUTED,
                                    );
                                    painter.text(
                                        pos2(level_rect.right(), level_rect.top() + 2.0),
                                        Align2::RIGHT_TOP,
                                        format!("{percent}%"),
                                        theme::mono(11.5),
                                        theme::MUTED,
                                    );
                                    let track = Rect::from_min_size(
                                        pos2(level_rect.left(), level_rect.top() + 22.0),
                                        vec2(level_rect.width(), 12.0),
                                    );
                                    painter.rect_filled(
                                        track,
                                        CornerRadius::same(6),
                                        theme::CARD,
                                    );
                                    let fill_w =
                                        ((track.width() - 4.0) * audio.level.clamp(0.0, 1.0)).max(0.0);
                                    if fill_w > 0.0 {
                                        let fill = Rect::from_min_max(
                                            pos2(track.left() + 2.0, track.top() + 2.0),
                                            pos2(
                                                track.left() + 2.0 + fill_w,
                                                track.bottom() - 2.0,
                                            ),
                                        );
                                        painter.rect_filled(
                                            fill,
                                            CornerRadius::same(4),
                                            theme::ACCENT,
                                        );
                                    }
                                    painter.rect_stroke(
                                        track,
                                        CornerRadius::same(6),
                                        Stroke::new(2.0, theme::INK),
                                        StrokeKind::Inside,
                                    );
                                });
                                let is_input = settings.audio_device.starts_with("in:");
                                let silence_by_level = audio.level < 0.005
                                    && now - self.last_audible.max(self.music_since) > 2500.0;
                                if !is_input && (!audio.active || silence_by_level) {
                                    ui.add_space(6.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                lang.tr("No music heard, check the rekordbox output device", "Không nghe thấy nhạc, kiểm tra thiết bị phát của rekordbox"),
                                            )
                                            .font(theme::bold(12.5))
                                            .color(theme::ACCENT_INK),
                                        )
                                        .wrap(),
                                    );
                                }
                                if audio.silent {
                                    ui.add_space(6.0);
                                    Frame::new()
                                        .fill(theme::ACCENT_TINT)
                                        .stroke(Stroke::new(2.0, theme::ACCENT))
                                        .corner_radius(CornerRadius::same(9))
                                        .inner_margin(Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        lang.tr("No signal. Check microphone access in Windows Settings > Privacy > Microphone", "Không có tín hiệu. Kiểm tra quyền micro trong Windows Settings > Privacy > Microphone"),
                                                    )
                                                    .font(theme::bold(12.5))
                                                    .color(theme::ACCENT_INK),
                                                )
                                                .wrap(),
                                            );
                                        });
                                }
                            });
                        let rect = response.response.rect;
                        theme::dashed_rounded_rect(
                            ui.painter(),
                            rect,
                            12.0,
                            Stroke::new(2.0, theme::LINE_DASH),
                            6.0,
                            4.0,
                        );
                    }
                    if combo_clicked {
                        toggle_combo = true;
                    }
                }
            });
        }
        if let Some(mode) = new_head {
            self.set_head_mode(mode);
            if mode != HeadMode::Music {
                self.combo_open = false;
            }
        }
        if let Some((target, value)) = new_strength {
            self.set_strength(target, value);
        }
        if toggle_combo {
            self.combo_open = !self.combo_open;
            self.combo_open_frame = true;
            if self.combo_open {
                self.combo_reload = true;
                self.devices.request();
            }
        }

        // Dropdown is drawn on the foreground layer after the cards.
        if self.combo_open && mode == HeadMode::Music {
            self.audio_combo_popup(ui, now, &mut new_device);
        }
        if let Some(device) = new_device {
            self.set_audio_device(device);
            self.combo_open = false;
        }
        if self.combo_open && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.combo_open = false;
        }
        if self.combo_open && !self.combo_open_frame {
            let click = ui.input(|i| i.pointer.any_click().then(|| i.pointer.interact_pos()).flatten());
            if let Some(pos) = click {
                let in_button = self.combo_button_rect.is_some_and(|r| r.contains(pos));
                let in_popup = self.combo_popup_rect.is_some_and(|r| r.contains(pos));
                if !in_button && !in_popup {
                    self.combo_open = false;
                }
            }
        }
        self.combo_open_frame = false;
    }

    fn audio_combo_popup(&mut self, ui: &mut Ui, _now: f64, new_device: &mut Option<String>) {
        let lang = self.hub.lang();
        let Some(anchor) = self.combo_button_rect else { return };
        let width = anchor.width();
        let screen = ui.ctx().content_rect();
        let space_below = (screen.bottom() - 8.0 - (anchor.bottom() + 6.0)).max(0.0);
        let space_above = (anchor.top() - 6.0 - screen.top() - 8.0).max(0.0);
        let open_up = space_below < 230.0 && space_above > space_below;
        let max_height = if open_up {
            space_above.min(320.0)
        } else {
            space_below.min(320.0)
        }
        .max(96.0);
        let popup_id = ui.make_persistent_id("audio_combo_popup");
        let mut selected_value: Option<String> = None;
        let current = self.hub.audio_device();
        let outputs = self.devices.outputs.clone();
        let inputs = self.devices.inputs.clone();
        let spacing = 6.0f32;
        let row = 30.0f32;
        let header = 22.0f32;
        let empty = 20.0f32;
        let mut content_h = row;
        content_h += spacing + 4.0 + header;
        if outputs.is_empty() {
            content_h += spacing + empty;
        } else {
            content_h += outputs.len() as f32 * (spacing + row);
        }
        content_h += spacing + 4.0 + header;
        if inputs.is_empty() {
            content_h += spacing + empty;
        } else {
            content_h += inputs.len() as f32 * (spacing + row);
        }
        let total_h = (content_h + 18.0).min(max_height).max(96.0);
        let inner_h = (total_h - 16.0).max(60.0);
        let mut area = egui::Area::new(popup_id)
            .order(Order::Foreground)
            .constrain_to(screen)
            .default_size(vec2(width, total_h));
        area = if open_up {
            area.pivot(Align2::LEFT_BOTTOM)
                .fixed_pos(pos2(anchor.left(), anchor.top() - 6.0))
        } else {
            area.pivot(Align2::LEFT_TOP)
                .fixed_pos(pos2(anchor.left(), anchor.bottom() + 6.0))
        };
        let area = area.show(ui.ctx(), |ui| {
            Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(2.0, theme::INK))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(6))
                .shadow(egui::epaint::Shadow {
                    offset: [3, 3],
                    blur: 0,
                    spread: 0,
                    color: theme::INK,
                })
                .show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    ui.set_min_height(inner_h);
                    ScrollArea::vertical()
                        .id_salt("audio_combo_scroll")
                        .auto_shrink([false, false])
                        .max_height(inner_h)
                        .show(ui, |ui| {
                            if combo_item(ui, lang.tr("Automatic (DDJ-FLX4)", "Tự động (DDJ-FLX4)"), current.is_empty()) {
                                selected_value = Some(String::new());
                            }
                            combo_header(ui, lang.tr("Speakers / outputs", "Loa / đầu ra"));
                            if outputs.is_empty() {
                                combo_empty(ui, lang.tr("No devices", "Không có thiết bị"));
                            }
                            for name in &outputs {
                                if combo_item(ui, name, current == *name) {
                                    selected_value = Some(name.clone());
                                }
                            }
                            combo_header(ui, lang.tr("Input devices", "Thiết bị thu"));
                            if inputs.is_empty() {
                                combo_empty(ui, lang.tr("No devices", "Không có thiết bị"));
                            }
                            for name in &inputs {
                                let value = format!("in:{name}");
                                if combo_item(ui, name, current == value) {
                                    selected_value = Some(value);
                                }
                            }
                        });
                });
        });
        self.combo_popup_rect = Some(area.response.rect);
        if let Some(value) = selected_value {
            *new_device = Some(value);
        }
    }
}

// ---------------------------------------------------------------------------
// small combo helpers
// ---------------------------------------------------------------------------

fn combo_display(lang: Lang, audio_device: &str, outputs: &[String], inputs: &[String]) -> String {
    if audio_device.is_empty() {
        return lang.tr("Automatic (DDJ-FLX4)", "Tự động (DDJ-FLX4)").to_owned();
    }
    if let Some(name) = audio_device.strip_prefix("in:") {
        if inputs.iter().any(|item| item == name) {
            return name.to_owned();
        }
        return format!("{audio_device} ({})", lang.tr("not found", "không thấy"));
    }
    if outputs.iter().any(|item| item == audio_device) {
        audio_device.to_owned()
    } else {
        format!("{audio_device} ({})", lang.tr("not found", "không thấy"))
    }
}

fn combo_header(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(text)
            .font(theme::bold(12.0))
            .color(theme::MUTED),
    );
}

fn combo_empty(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::regular(12.0))
            .color(theme::MUTED),
    );
}

fn combo_item(ui: &mut Ui, text: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(6), theme::ACCENT_SOFT);
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(6), theme::PAPER);
    }
    let color = if selected {
        theme::ACCENT_DEEP
    } else {
        theme::INK
    };
    let text = theme::fit_text(painter, text, theme::bold(13.0), rect.width() - 18.0);
    painter.text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        theme::bold(13.0),
        color,
    );
    resp.clicked()
}

fn skin_title(skin: Skin) -> &'static str {
    match skin {
        Skin::Default => "Bongo Cat",
        Skin::Miku => "Miku",
        Skin::Hutao => "Hu Tao",
        Skin::Cheems => "Cheems",
    }
}

