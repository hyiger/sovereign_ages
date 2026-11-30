//! Persistent user settings (RON file in the user data directory) and the
//! settings window.
//!
//! Location: macOS `~/Library/Application Support/SovereignAges/settings.ron`,
//! Linux `$XDG_DATA_HOME/SovereignAges` or `~/.local/share/SovereignAges`.

use super::style::{self, pal};
use egui::RichText;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// UI zoom factor (1.0 = native size; Retina scaling is applied on top).
    pub ui_scale: f32,
    pub edge_scroll: bool,
    /// Edge scrolling speed multiplier.
    pub edge_scroll_speed: f32,
    /// Keyboard pan speed multiplier.
    pub pan_speed: f32,
    /// W/A/S/D pan the camera (A and S act as commands while units are selected).
    pub wasd_pan: bool,
    /// Trackpad two-finger scrolling pans the camera (pinch zooms); when off it zooms.
    /// Mouse wheels always zoom.
    pub trackpad_pan: bool,
    /// Game speed a new match starts at.
    pub default_speed: f32,
    pub show_fps: bool,
    /// Audio volumes, 0..1 (perceptual; the mixer squares them).
    pub master_volume: f32,
    pub music_volume: f32,
    pub effects_volume: f32,
    pub interface_volume: f32,
    pub ambience_volume: f32,
    /// Silence the game while its window is in the background.
    pub mute_in_background: bool,
    /// Seed of the generated score (its main theme and keys); 0 = choose one at
    /// the next launch. Kept, so the game keeps "its" theme from launch to launch.
    pub music_seed: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ui_scale: 1.0,
            edge_scroll: true,
            edge_scroll_speed: 1.0,
            pan_speed: 1.0,
            wasd_pan: true,
            trackpad_pan: true,
            default_speed: 1.0,
            show_fps: false,
            master_volume: 0.8,
            music_volume: 0.6,
            effects_volume: 0.8,
            interface_volume: 0.7,
            ambience_volume: 0.6,
            mute_in_background: true,
            music_seed: 0,
        }
    }
}

/// Per-user data directory (created on demand).
pub fn data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home?.join("Library").join("Application Support").join("SovereignAges")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var_os("APPDATA")?).join("SovereignAges")
    } else if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(x).join("SovereignAges")
    } else {
        home?.join(".local").join("share").join("SovereignAges")
    };
    Some(dir)
}

pub fn saves_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("saves"))
}

impl Settings {
    fn path() -> Option<PathBuf> {
        data_dir().map(|d| d.join("settings.ron"))
    }

    pub fn load() -> Settings {
        let Some(p) = Self::path() else { return Settings::default() };
        match std::fs::read_to_string(&p) {
            Ok(s) => ron::from_str(&s).unwrap_or_else(|e| {
                eprintln!("[settings] {}: {e}; using defaults", p.display());
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
        .sanitized()
    }

    pub fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()) {
            Ok(s) => {
                if let Err(e) = std::fs::write(&p, s) {
                    eprintln!("[settings] could not write {}: {e}", p.display());
                }
            }
            Err(e) => eprintln!("[settings] serialize: {e}"),
        }
    }

    fn sanitized(mut self) -> Settings {
        self.ui_scale = self.ui_scale.clamp(0.75, 2.0);
        self.edge_scroll_speed = self.edge_scroll_speed.clamp(0.25, 3.0);
        self.pan_speed = self.pan_speed.clamp(0.25, 3.0);
        if ![0.5, 1.0, 1.5, 2.0].contains(&self.default_speed) {
            self.default_speed = 1.0;
        }
        for v in [&mut self.master_volume, &mut self.music_volume, &mut self.effects_volume, &mut self.interface_volume, &mut self.ambience_volume] {
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.8 };
        }
        self
    }
}

pub const SPEEDS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];

/// Width of the label column in the settings window (keeps the sections aligned).
const LABEL_W: f32 = 150.0;

pub fn speed_name(s: f32) -> &'static str {
    match s {
        x if x <= 0.5 => "Slow",
        x if x <= 1.0 => "Normal",
        x if x <= 1.5 => "Fast",
        _ => "Very fast",
    }
}

/// Settings window. Returns true when it should close. Changes are applied live
/// and saved when the window closes.
pub fn window(ctx: &egui::Context, s: &mut Settings) -> bool {
    let mut close = false;
    egui::Window::new(RichText::new("Settings").color(pal::GOLD).size(18.0))
        .id(egui::Id::unique("settings-window"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .min_width(380.0)
        .show(ctx, |ui| {
            style::heading(ui, "Interface");
            egui::Grid::new("settings-ui").num_columns(2).min_col_width(LABEL_W).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("UI scale");
                ui.add(egui::Slider::new(&mut s.ui_scale, 0.75..=2.0).step_by(0.05).fixed_decimals(2).suffix("×"))
                    .on_hover_text("Scale of all menus and the HUD. Retina scaling is applied automatically on top.");
                ui.end_row();
                let effective = ctx.zoom_factor();
                if effective + 0.01 < s.ui_scale {
                    ui.label("");
                    ui.label(RichText::new(format!("Limited to {effective:.2}× so the HUD fits this window")).small().color(pal::AMBER));
                    ui.end_row();
                }
                ui.label("Show FPS");
                ui.checkbox(&mut s.show_fps, "").on_hover_text("Frame rate counter in the top bar.");
                ui.end_row();
            });
            ui.add_space(6.0);
            style::heading(ui, "Camera");
            egui::Grid::new("settings-cam").num_columns(2).min_col_width(LABEL_W).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Edge scrolling");
                ui.checkbox(&mut s.edge_scroll, "").on_hover_text("Pan the camera when the pointer touches the window edge.");
                ui.end_row();
                ui.label("Edge scroll speed");
                ui.add_enabled(s.edge_scroll, egui::Slider::new(&mut s.edge_scroll_speed, 0.25..=3.0).fixed_decimals(2).suffix("×"));
                ui.end_row();
                ui.label("Keyboard pan speed");
                ui.add(egui::Slider::new(&mut s.pan_speed, 0.25..=3.0).fixed_decimals(2).suffix("×"));
                ui.end_row();
                ui.label("WASD panning");
                ui.checkbox(&mut s.wasd_pan, "")
                    .on_hover_text("W/A/S/D pan the camera. While units are selected, A is attack-move and S is stop; arrow keys always pan.");
                ui.end_row();
                ui.label("Trackpad scroll pans");
                ui.checkbox(&mut s.trackpad_pan, "").on_hover_text(
                    "Two-finger scrolling on a trackpad drags the map and pinching zooms.\nTurn off to zoom with two-finger scrolling instead (e.g. with a Magic Mouse). Mouse wheels always zoom.",
                );
                ui.end_row();
            });
            ui.add_space(6.0);
            style::heading(ui, "Game");
            egui::Grid::new("settings-game").num_columns(2).min_col_width(LABEL_W).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Default game speed");
                egui::ComboBox::from_id_salt("default-speed").selected_text(format!("{} ({}×)", speed_name(s.default_speed), s.default_speed)).show_ui(ui, |ui| {
                    for v in SPEEDS {
                        ui.selectable_value(&mut s.default_speed, v, format!("{} ({v}×)", speed_name(v)));
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            style::heading(ui, "Audio");
            egui::Grid::new("settings-audio").num_columns(2).min_col_width(LABEL_W).spacing([16.0, 8.0]).show(ui, |ui| {
                let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0}%", v * 100.0);
                for (label, v, tip) in [
                    ("Master volume", &mut s.master_volume, "Overall loudness."),
                    ("Music", &mut s.music_volume, "The generated score."),
                    ("Effects", &mut s.effects_volume, "Battle, construction and other sounds of the world."),
                    ("Interface", &mut s.interface_volume, "Clicks, unit acknowledgments, notifications and alerts."),
                    ("Ambience", &mut s.ambience_volume, "Wind, birds, surf and the distant sounds of your era."),
                ] {
                    ui.label(label);
                    ui.add(egui::Slider::new(v, 0.0..=1.0).custom_formatter(percent)).on_hover_text(tip);
                    ui.end_row();
                }
                ui.label("Mute in background");
                ui.checkbox(&mut s.mute_in_background, "").on_hover_text("Silence the game while its window is not in front.");
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Restore defaults").clicked() {
                    // the score's theme is not a preference: keep it
                    let seed = s.music_seed;
                    *s = Settings::default();
                    s.music_seed = seed;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(RichText::new("  Done  ").strong()).clicked() {
                        close = true;
                    }
                });
            });
            if let Some(p) = data_dir() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Saved to {}", p.join("settings.ron").display())).small().color(pal::TEXT_FAINT));
            }
        });
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        close = true;
    }
    close
}
