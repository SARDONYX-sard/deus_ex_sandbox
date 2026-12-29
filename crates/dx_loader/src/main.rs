#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod i18n;
use dx_game as game;
use eframe::egui::{self, Color32, RichText};
use std::{collections::BTreeMap, fs, io, path::Path, process::Command, thread, time::Duration};

#[derive(serde::Serialize, serde::Deserialize)]
struct Preferences {
    root: String,
    language: String,
    settings: game::Settings,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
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
impl eframe::App for Launcher {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.add_space(8.);
        let before = self.prefs.language.clone();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("DEUS EX   /   SANDBOX")
                    .size(24.)
                    .color(Color32::from_rgb(244, 197, 98)),
            );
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
        let tr = |key: &str| {
            self.labels
                .get(key)
                .filter(|v| !v.is_empty())
                .cloned()
                .unwrap_or_else(|| key.to_owned())
        };
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            self.status = match self.task.take().unwrap().join() {
                Ok(Ok(s)) if s.success() => tr("Game closed"),
                Ok(Ok(s)) => format!("{} {s}", tr("Abnormal exit")),
                Ok(Err(e)) => e.to_string(),
                Err(_) => tr("Preparation failed"),
            };
        }
        ui.add_space(8.);
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            ui.spacing_mut().item_spacing.y = 9.;
            ui.horizontal(|ui| {
                ui.label(tr("Game directory"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.root).desired_width(f32::INFINITY),
                );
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
            ui.add(egui::Slider::new(&mut s.fov, 75..=110).text(tr("Horizontal FOV")));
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
            if ui
                .add_sized([ui.available_width(), 42.], egui::Button::new(tr("Play")))
                .clicked()
            {
                if let Err(e) = self.prefs.save() {
                    self.status = e.to_string();
                    return;
                }
                let root = self.prefs.root.clone();
                let settings = self.prefs.settings;
                self.status = tr("Preparing or playing…");
                self.task = Some(thread::spawn(move || {
                    let path = game::prepare(Path::new(&root), settings)?;
                    Command::new(path.join("DeusEx.exe"))
                        .current_dir(path)
                        .status()
                }));
            }
        });
        ui.label(&self.status);
        if self.task.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(400));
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
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([590., 590.])
            .with_min_inner_size([550., 565.]),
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
                labels: Default::default(),
                task: None,
                status: String::new(),
            };
            launcher.reload();
            Ok(Box::new(launcher))
        }),
    )
}
