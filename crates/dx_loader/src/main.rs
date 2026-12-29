#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod i18n;
mod present;
mod volume;
use dx_game as game;
use eframe::egui::{self, Color32, RichText};
use std::os::windows::process::CommandExt;
use std::{collections::BTreeMap, fs, io, path::Path, process::Command, thread, time::Duration};

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Preferences {
    volume: u8,
    muted: bool,
    root: String,
    language: String,
    settings: game::Settings,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 100,
            muted: false,
            root: game::ROOT.into(),
            language: "system".into(),
            settings: Default::default(),
        }
    }
}
impl Preferences {
    fn read() -> Self {
        fs::read(game::data_dir().join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> io::Result<()> {
        let dir = game::data_dir();
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("settings.json"), serde_json::to_vec_pretty(self)?)
    }
}

struct Launcher {
    mixer: volume::Mixer,
    show_settings: bool,
    display: Option<present::Display>,
    autoplay: bool,
    closing: bool,
    prefs: Preferences,
    labels: BTreeMap<String, String>,
    task: Option<thread::JoinHandle<io::Result<std::process::ExitStatus>>>,
    status: String,
}
impl Launcher {
    fn reload(&mut self) {
        match i18n::load(&self.prefs.language) {
            Ok(labels) => {
                self.labels = labels;
                self.status.clear();
            }
            Err(e) => {
                self.status = e.to_string();
                self.labels.clear();
            }
        }
    }
}

fn quick(ui: &mut egui::Ui, label: String, color: Color32, show: impl FnOnce(&mut egui::Ui)) {
    let response = ui.add(
        egui::Button::new(RichText::new(label).color(color).size(13.))
            .fill(color.gamma_multiply(0.15))
            .corner_radius(7.),
    );
    egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::TOP)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.vertical(show);
        });
}
impl Launcher {
    fn settings(&mut self, ui: &mut egui::Ui) {
        let before = self.prefs.language.clone();
        ui.horizontal(|ui| {
            ui.label(i18n::translated(&self.labels, "Language"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("language")
                    .selected_text(&before)
                    .show_ui(ui, |ui| {
                        for name in i18n::available() {
                            ui.selectable_value(&mut self.prefs.language, name.clone(), name);
                        }
                    });
            });
        });
        if before != self.prefs.language {
            self.reload();
        }
        let tr = |key: &str| i18n::translated(&self.labels, key);
        ui.spacing_mut().item_spacing.y = 9.;
        ui.add_enabled_ui(self.display.is_none(), |ui| {
            ui.label(tr("Game directory"));
            ui.add(egui::TextEdit::singleline(&mut self.prefs.root).desired_width(f32::INFINITY));
        });
        let s = &mut self.prefs.settings;
        ui.heading(tr("Display"));
        ui.horizontal_wrapped(|ui| {
            for size in [
                (1280, 720),
                (1600, 900),
                (1920, 1080),
                (2560, 1440),
                (3840, 2160),
            ] {
                ui.selectable_value(&mut s.resolution, size, format!("{}×{}", size.0, size.1));
            }
        });
        ui.checkbox(&mut s.fullscreen, tr("Fullscreen"));
        ui.spacing_mut().slider_width = 240.;
        if self.display.is_some() {
            ui.label(tr("Changes below apply next launch"));
        }
        ui.add(egui::Slider::new(&mut s.fov, 75..=110).text(tr("Horizontal FOV")));
        ui.checkbox(&mut s.meiryo, tr("Meiryo (4x supersampling)"));
        ui.add(egui::Slider::new(&mut s.contrast, 0..=100).text(tr("Japanese font contrast")));
        ui.separator();
        ui.checkbox(&mut s.camera, tr("Shoulder camera (experimental)"));
        ui.add_enabled_ui(s.camera, |ui| {
            ui.add(egui::Slider::new(&mut s.distance, 65.0..=175.).text(tr("Camera distance")));
            ui.add(egui::Slider::new(&mut s.side, -40.0..=40.).text(tr("Shoulder offset")));
            ui.label(tr("J for third person, H for first person"));
        });
        ui.separator();
        ui.label(tr("Reduced walking bob   /   Saves in dx_data\\Save"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Translation"));
            if ui.button(tr("Export game text")).clicked() {
                let path = game::data_dir().join("translation.json");
                self.status = match self.prefs.save().and_then(|_| {
                    dx_translation::export(&Path::new(&self.prefs.root).join("System"), &path)
                }) {
                    Ok(n) => format!("{} ({n}) {}", tr("Saved"), path.display()),
                    Err(e) => format!("{e} ({})", path.display()),
                };
            }
            if ui.button(tr("Create custom.json")).clicked() {
                self.status = match i18n::custom() {
                    Ok(p) => format!("{} {}", tr("Saved"), p.display()),
                    Err(e) => e.to_string(),
                };
            }
        });
    }
    fn play(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        let tr = |key: &str| i18n::translated(&self.labels, key);
        if let Err(e) = self.prefs.save() {
            self.status = e.to_string();
            return;
        }
        let screen = match present::Display::open(frame, self.prefs.settings.resolution) {
            Ok(s) => s,
            Err(e) => {
                self.status = e.to_string();
                return;
            }
        };
        let channel = screen.channel.clone();

        self.display = Some(screen);

        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
            self.prefs.settings.fullscreen,
        ));
        let root = self.prefs.root.clone();
        let settings = self.prefs.settings;
        self.status = tr("Preparing or playing…");
        self.task = Some(thread::spawn(move || {
            let path = game::prepare(Path::new(&root), settings)?;
            let mut game = Command::new(path.join("DeusEx.exe"));
            game.show_window(0)
                .env("DX_FRAME_CHANNEL", channel)
                .args(["-windowed", "-nosplash"])
                .current_dir(path);
            game.status()
        }));
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        let tr = |key: &str| i18n::translated(&self.labels, key);
        let screen = &mut self.display;
        let s = &mut self.prefs.settings;
        ui.spacing_mut().item_spacing.x = 7.;
        let state = match screen.as_ref() {
            None => tr("Ready"),
            Some(d) if d.stopping => tr("Stopping"),
            Some(d) if d.texture.is_none() => tr("Preparing"),
            Some(d) if d.input => tr("Playing"),
            _ => tr("Input released"),
        };
        ui.colored_label(Color32::from_rgb(107, 219, 171), state);
        if ui.available_width() > 870. {
            ui.small(if screen.as_ref().is_some_and(|d| !d.input) {
                tr("Click game to resume")
            } else {
                tr("Ctrl+Alt to release")
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let volume = if self.prefs.muted {
                tr("Mute")
            } else {
                format!("{} {}%", tr("Volume"), self.prefs.volume)
            };
            quick(ui, volume, Color32::from_rgb(145, 205, 255), |ui| {
                ui.strong(tr("Volume"));
                ui.checkbox(&mut self.prefs.muted, tr("Mute"));
                if ui
                    .add(egui::Slider::new(&mut self.prefs.volume, 0..=100).suffix("%"))
                    .changed()
                {
                    self.prefs.muted = false;
                }
                if self.mixer.unavailable {
                    ui.small(tr("Waiting for game audio"));
                }
            });
            let (w, h) = s.resolution;
            let label = if ui.available_width() > 500. {
                format!("{}  {w}×{h}", tr("High resolution"))
            } else {
                format!("{w}×{h}")
            };
            quick(ui, label, Color32::from_rgb(193, 167, 255), |ui| {
                ui.strong(tr("Internal resolution"));
                for (w, h) in [
                    (1280, 720),
                    (1600, 900),
                    (1920, 1080),
                    (2560, 1440),
                    (3840, 2160),
                ] {
                    ui.selectable_value(&mut s.resolution, (w, h), format!("{w} × {h}"));
                }
                if let Some(d) = screen.as_mut() {
                    ui.separator();
                    ui.checkbox(&mut d.linear, tr("Smooth"));
                    if let Some(texture) = &d.texture {
                        let [w, h] = texture.resolution();
                        ui.small(format!("{} {w}×{h}", tr("Rendering")));
                    }
                }
            });
            if let Some(d) = screen {
                quick(
                    ui,
                    format!("{} fps", d.fps),
                    Color32::from_rgb(124, 220, 174),
                    |ui| {
                        ui.strong(tr("Limit"));
                        for n in [30, 60] {
                            if ui
                                .selectable_label(d.limit() == n, format!("{n} fps"))
                                .clicked()
                            {
                                d.set_limit(n);
                            }
                        }
                    },
                );
                if s.camera && ui.available_width() > 165. {
                    if ui.button(tr("First person")).clicked() {
                        d.camera(false);
                    }
                    if ui.button(tr("Third person")).clicked() {
                        d.camera(true);
                    }
                }
            }
        });
    }
}
impl eframe::App for Launcher {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let tr = |key: &str| i18n::translated(&self.labels, key);
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            self.status = match self.task.take().unwrap().join() {
                Ok(Ok(s)) if s.success() => tr("Game closed"),
                Ok(Ok(s)) => format!("{} {s}", tr("Abnormal exit")),
                Ok(Err(e)) => e.to_string(),
                Err(_) => tr("Preparation failed"),
            };
        }
        let ctx = ui.ctx().clone();
        if self.task.is_none() && self.display.take().is_some() {
            if self.closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            self.mixer = Default::default();
        }
        if let Some(screen) = &mut self.display {
            screen.update(&ctx);
            if ctx.input(|i| i.viewport().close_requested()) {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                screen.stop();
            }
        }
        let before = self.prefs.settings.resolution;
        let before_full = self.prefs.settings.fullscreen;
        let mut play = std::mem::take(&mut self.autoplay);
        egui::Panel::top("toolbar").exact_size(36.).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("DEUS EX   /   SANDBOX")
                        .color(Color32::from_rgb(244, 197, 98))
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .toggle_value(&mut self.show_settings, tr("Settings"))
                        .clicked()
                        && let Some(d) = &mut self.display
                    {
                        d.focus(false);
                    }
                    if let Some(d) = &mut self.display {
                        if ui.button(tr("Stop")).clicked() {
                            d.stop();
                        }
                        ui.toggle_value(&mut self.prefs.settings.fullscreen, tr("Fullscreen"));
                    } else if ui.button(tr("Play")).clicked() {
                        play = true;
                    }
                });
            });
        });
        let title = tr("Settings");
        let mut opened = self.show_settings;
        if opened {
            egui::Window::new(title)
                .id(egui::Id::unique("preferences"))
                .open(&mut opened)
                .collapsible(false)
                .resizable(false)
                .default_width(480.)
                .default_pos(egui::pos2((ui.max_rect().right() - 520.).max(12.), 48.))
                .show(&ctx, |ui| self.settings(ui));
            self.show_settings = opened;
        }
        egui::Panel::bottom("quick-controls")
            .exact_size(36.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| self.controls(ui));
            });
        let settings = self.prefs.settings;
        if let Some(screen) = &mut self.display {
            if before != settings.resolution {
                screen.resize(settings.resolution);
            }
            if before_full != settings.fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(settings.fullscreen));
            }
            if let Some(pid) = screen.pid() {
                self.mixer.update(pid, self.prefs.volume, self.prefs.muted);
            }
            let area = ui.available_rect_before_wrap();
            ui.painter().rect_filled(area, 0., Color32::BLACK);
            if let Some(texture) = &screen.texture {
                let size = texture.resolution_vec2();
                let fit = (area.width() / size.x).min(area.height() / size.y);
                let rect = egui::Rect::from_center_size(
                    area.center(),
                    egui::vec2(size.x * fit, size.y * fit),
                );
                let uv = egui::Rect::from_min_max(egui::pos2(0., 1.), egui::pos2(1., 0.));
                ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
                screen.pointer(&ctx, rect, size, !self.show_settings);
                if ui
                    .interact(rect, ui.scope_id().with("viewport"), egui::Sense::click())
                    .clicked()
                    && !self.show_settings
                {
                    screen.focus(true);
                }
            } else {
                ui.painter().text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    &self.status,
                    egui::FontId::proportional(18.),
                    Color32::WHITE,
                );
            }
            ctx.request_repaint_after(Duration::from_millis(5));
            return;
        }

        let tr = |key: &str| i18n::translated(&self.labels, key);
        ui.painter().rect_filled(
            ui.available_rect_before_wrap(),
            0.,
            Color32::from_rgb(10, 16, 25),
        );
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - 105.).max(10.));
            ui.label(
                RichText::new("DEUS EX")
                    .size(48.)
                    .strong()
                    .color(Color32::from_rgb(242, 195, 99)),
            );
            ui.label(
                RichText::new("S A N D B O X")
                    .size(16.)
                    .color(Color32::from_rgb(130, 175, 221)),
            );
            ui.add_space(20.);
            if ui
                .add_sized(
                    [265., 42.],
                    egui::Button::new(RichText::new(tr("Play")).size(16.)),
                )
                .clicked()
            {
                play = true;
            }
            ui.add_space(10.);
            ui.small(&self.prefs.root);
            ui.label(&self.status);
        });
        if play {
            self.show_settings = false;
            self.play(frame, &ctx);
            ctx.request_repaint();
        }
    }
    fn on_exit(&mut self) {
        let _ = self.prefs.save();
    }
}
fn main() -> eframe::Result {
    let prefs = Preferences::read();
    if std::env::args().any(|a| a == "--prepare") {
        println!(
            "{}",
            game::prepare(Path::new(&prefs.root), prefs.settings)
                .expect("prepare")
                .display()
        );
        return Ok(());
    }
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_msg_hook(present::mouse_message);
        })),
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1152., 730.])
            .with_min_inner_size([640., 580.]),
        ..Default::default()
    };
    eframe::run_native(
        "Deus Ex Sandbox",
        options,
        Box::new(|cc| {
            let mut fonts = egui::FontDefinitions::default();
            if let Some(bytes) = ["meiryo.ttc", "YuGothM.ttc", "msgothic.ttc"]
                .iter()
                .find_map(|name| fs::read(Path::new("C:/Windows/Fonts").join(name)).ok())
            {
                fonts
                    .font_data
                    .insert("Japanese".into(), egui::FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("Japanese".into());
                cc.egui_ctx.set_fonts(fonts);
            }
            let mut launcher = Launcher {
                prefs,
                mixer: Default::default(),
                show_settings: false,
                display: None,
                closing: false,
                autoplay: std::env::args().any(|a| a == "--play"),
                labels: Default::default(),
                task: None,
                status: String::new(),
            };
            launcher.reload();
            Ok(Box::new(launcher))
        }),
    )
}
