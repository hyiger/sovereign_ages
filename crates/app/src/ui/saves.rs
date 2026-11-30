//! Saved games: `saves/*.ron` in the user data directory, written with
//! `Game::save()` and read back with `Game::load()`. The first line of each
//! file is a comment header carrying client metadata (local player).

use super::settings::saves_dir;
use super::style::{self, pal};
use egui::RichText;
use sovereign_sim::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

pub struct SaveEntry {
    pub name: String,
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

const HEADER: &str = "// sovereign-ages-save v1";

pub fn list() -> Vec<SaveEntry> {
    let Some(dir) = saves_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut v: Vec<SaveEntry> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "ron"))
        .map(|e| {
            let md = e.metadata().ok();
            SaveEntry {
                name: e.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                path: e.path(),
                modified: md.as_ref().and_then(|m| m.modified().ok()),
                size: md.map_or(0, |m| m.len()),
            }
        })
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.modified));
    v
}

fn sanitize(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect();
    if s.is_empty() {
        "save".into()
    } else {
        s
    }
}

pub fn save(game: &Game, viewer: PlayerId, name: &str) -> Result<PathBuf, String> {
    let dir = saves_dir().ok_or("no user data directory")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.ron", sanitize(name)));
    save_to(game, viewer, &path)?;
    Ok(path)
}

/// Write a save file to an explicit path.
pub fn save_to(game: &Game, viewer: PlayerId, path: &std::path::Path) -> Result<(), String> {
    let body = game.save()?;
    let text = format!("{HEADER} viewer={viewer}\n{body}");
    // write to a temporary file first so a failed save never truncates an existing one
    let tmp = path.with_extension("ron.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Load a save; returns the game and the local player id.
pub fn load(defs: Arc<Defs>, path: &std::path::Path) -> Result<(Game, PlayerId), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut viewer: Option<PlayerId> = None;
    if let Some(first) = text.lines().next() {
        if let Some(rest) = first.strip_prefix(HEADER) {
            viewer = rest.split_whitespace().find_map(|kv| kv.strip_prefix("viewer=")).and_then(|v| v.parse().ok());
        }
    }
    let game = Game::load(defs, &text)?;
    let viewer = viewer
        .filter(|v| (*v as usize) < game.world.players.len())
        .or_else(|| game.world.players.iter().position(|p| matches!(p.controller, Controller::Human)).map(|i| i as PlayerId))
        .unwrap_or(0);
    Ok((game, viewer))
}

pub fn delete(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}

/// UTC calendar date/time from a `SystemTime` (no external time crate).
pub fn fmt_time(t: SystemTime) -> String {
    let secs = t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    // civil-from-days (H. Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", sod / 3600, (sod / 60) % 60)
}

pub enum SavesAction {
    Close,
    Save(String),
    Load(PathBuf),
}

/// State of the save/load window.
pub struct SavesWindow {
    pub saving: bool,
    pub name: String,
    pub entries: Vec<SaveEntry>,
    pub selected: Option<usize>,
    pub status: Option<(String, bool)>,
    confirm_delete: Option<usize>,
}

impl SavesWindow {
    pub fn new(saving: bool, default_name: String) -> SavesWindow {
        SavesWindow { saving, name: default_name, entries: list(), selected: None, status: None, confirm_delete: None }
    }

    pub fn refresh(&mut self) {
        self.entries = list();
        self.selected = None;
        self.confirm_delete = None;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<SavesAction> {
        let mut action = None;
        let title = if self.saving { "Save Game" } else { "Load Game" };
        egui::Window::new(RichText::new(title).color(pal::GOLD).size(18.0))
            .id(egui::Id::unique("saves-window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .order(egui::Order::Foreground)
            .fixed_size([520.0, 380.0])
            .show(ctx, |ui| {
                if self.saving {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(300.0));
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let exists = self.entries.iter().any(|e| e.name == sanitize(&self.name));
                        let label = if exists { "Overwrite" } else { "Save" };
                        let b = ui.button(RichText::new(label).strong());
                        style::tag(ui.ctx(), "saves-save", b.rect);
                        if b.clicked() || enter {
                            action = Some(SavesAction::Save(self.name.clone()));
                        }
                    });
                    ui.add_space(4.0);
                }
                style::inset_frame().show(ui, |ui| {
                    ui.set_min_size(egui::vec2(490.0, 250.0));
                    egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
                        if self.entries.is_empty() {
                            ui.label(RichText::new("No saved games yet.").color(pal::TEXT_DIM));
                        }
                        for (i, e) in self.entries.iter().enumerate() {
                            let sel = self.selected == Some(i);
                            let date = e.modified.map(fmt_time).unwrap_or_default();
                            let resp = ui
                                .add_sized(
                                    [470.0, 26.0],
                                    egui::Button::selectable(sel, RichText::new(format!("{:<28}", e.name)).monospace())
                                        .right_text(RichText::new(format!("{date}   {:>5} KB", e.size / 1024)).color(pal::TEXT_DIM).small()),
                                )
                                .on_hover_text(e.path.display().to_string());
                            style::tag(ui.ctx(), &format!("saves-entry:{}", e.name), resp.rect);
                            if resp.clicked() {
                                self.selected = Some(i);
                                self.confirm_delete = None;
                                if self.saving {
                                    self.name = e.name.clone();
                                }
                            }
                            if resp.double_clicked() {
                                action = Some(if self.saving { SavesAction::Save(e.name.clone()) } else { SavesAction::Load(e.path.clone()) });
                            }
                        }
                    });
                });
                if let Some((msg, ok)) = &self.status {
                    ui.label(RichText::new(msg).color(if *ok { pal::GREEN } else { pal::RED }));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if !self.saving {
                        let can = self.selected.is_some();
                        let b = ui.add_enabled(can, egui::Button::new(RichText::new("  Load  ").strong()));
                        style::tag(ui.ctx(), "saves-load", b.rect);
                        if b.clicked() {
                            if let Some(e) = self.selected.and_then(|i| self.entries.get(i)) {
                                action = Some(SavesAction::Load(e.path.clone()));
                            }
                        }
                    }
                    let can_del = self.selected.is_some();
                    let del_label = if self.confirm_delete.is_some() && self.confirm_delete == self.selected { "Really delete?" } else { "Delete" };
                    if ui.add_enabled(can_del, egui::Button::new(del_label)).clicked() {
                        if self.confirm_delete.is_some() && self.confirm_delete == self.selected {
                            if let Some(e) = self.selected.and_then(|i| self.entries.get(i)) {
                                delete(&e.path);
                            }
                            self.refresh();
                        } else {
                            self.confirm_delete = self.selected;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            action = Some(SavesAction::Close);
                        }
                    });
                });
            });
        if action.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            action = Some(SavesAction::Close);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_roundtrip_keeps_viewer_and_state() {
        let defs = Arc::new(sovereign_sim::data::load_embedded());
        let mut game = Game::new(defs.clone(), MatchSetup { seed: 9, ..Default::default() });
        game.run_ticks(5);
        let dir = std::env::temp_dir().join(format!("sovereign-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("roundtrip.ron");
        save_to(&game, 1, &path).unwrap();
        let (loaded, viewer) = load(defs, &path).unwrap();
        assert_eq!(viewer, 1);
        assert_eq!(loaded.world.tick, game.world.tick);
        assert_eq!(loaded.world.entities.len(), game.world.entities.len());
        assert_eq!(loaded.world.players.len(), game.world.players.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn utc_dates_format() {
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        assert_eq!(fmt_time(t), "2023-11-14 22:13 UTC");
    }
}
