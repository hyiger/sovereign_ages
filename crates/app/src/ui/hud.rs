//! In-game HUD: top resource bar, notifications feed, idle-unit buttons,
//! announcements, and the bottom panels (minimap, selection, command card).

use super::describe;
use super::style::{self, pal};
use super::{card, minimap, selection};
use crate::client::Session;
use crate::input;
use egui::{Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::economy;

pub const TOP_H: f32 = 40.0;
pub const BOTTOM_H: f32 = 204.0;
pub const MINIMAP_W: f32 = 204.0;
pub const CARD_W: f32 = 290.0;
pub const GAP: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Info,
    Good,
    Alert,
    Warn,
    Other,
}

pub struct Note {
    pub text: String,
    pub kind: NoteKind,
    pub pos: Option<glam::Vec2>,
    /// Unit the note is about: clicking jumps to where it is now (else to `pos`).
    pub unit: Option<EntityId>,
    pub time: f64,
}

#[derive(Default)]
pub struct HudState {
    pub notes: Vec<Note>,
    pub last_alert: Option<glam::Vec2>,
    pub minimap: minimap::Minimap,
    pub show_tech: bool,
    pub show_scores: bool,
    pub gov_dialog: bool,
    pub market_open: bool,
    pub card: card::CardState,
    last_attack: Vec<(glam::Vec2, f64)>,
    /// Big centred announcement (text, colour, start time).
    pub banner: Option<(String, Color32, f64)>,
}

impl HudState {
    pub fn any_dialog_open(&self) -> bool {
        self.show_tech || self.show_scores || self.gov_dialog || self.market_open
    }
    pub fn close_dialogs(&mut self) {
        self.show_tech = false;
        self.show_scores = false;
        self.gov_dialog = false;
        self.market_open = false;
    }
    pub fn note(&mut self, text: impl Into<String>, kind: NoteKind, pos: Option<glam::Vec2>, now: f64) {
        self.note_unit(text, kind, pos, None, now);
    }
    /// A note about a unit (clicking it follows the unit).
    pub fn note_unit(&mut self, text: impl Into<String>, kind: NoteKind, pos: Option<glam::Vec2>, unit: Option<EntityId>, now: f64) {
        let text = text.into();
        // collapse duplicates arriving in quick succession
        if let Some(last) = self.notes.last_mut() {
            if last.text == text && now - last.time < 2.0 {
                last.time = now;
                return;
            }
        }
        self.notes.push(Note { text, kind, pos, unit, time: now });
        if self.notes.len() > 40 {
            self.notes.remove(0);
        }
    }
}

/// Turn this frame's simulation events into notifications for the local player.
pub fn ingest_events(defs: &Defs, s: &mut Session, events: &[GameEvent], now: f64) {
    let viewer = s.viewer;
    for ev in events {
        let w = &s.game.world;
        let pname = |p: PlayerId| w.players.get(p as usize).map_or_else(|| "Someone".to_string(), |p| p.name.clone());
        let ent_pos = |id: EntityId| w.entities.get(id).map(|e| e.pos);
        let ent_name = |id: EntityId| w.entities.get(id).map(|e| describe::entity_name(defs, e)).unwrap_or_else(|| "A city".into());
        match ev {
            GameEvent::BuildingComplete { player, id } if *player == viewer => {
                let n = ent_name(*id);
                let p = ent_pos(*id);
                s.hud.note(format!("{n} completed"), NoteKind::Info, p, now);
            }
            GameEvent::ResearchComplete { player, tech } if *player == viewer => {
                let n = defs.tech(*tech).name.clone();
                s.hud.note(format!("Research complete: {n}"), NoteKind::Good, None, now);
            }
            GameEvent::EraAdvanced { player, era } => {
                let en = defs.eras.get(*era as usize).map_or("a new era".to_string(), |e| e.name.clone());
                if *player == viewer {
                    s.hud.banner = Some((format!("Your nation enters the {en}"), pal::GOLD, now));
                    s.hud.note(format!("Entered the {en}"), NoteKind::Good, None, now);
                } else {
                    let n = pname(*player);
                    s.hud.note(format!("{n} has entered the {en}"), NoteKind::Other, None, now);
                }
            }
            GameEvent::GovernmentAdopted { player, government } => {
                let g = defs.government(*government).name.clone();
                if *player == viewer {
                    s.hud.note(format!("Government adopted: {g}"), NoteKind::Good, None, now);
                } else {
                    let n = pname(*player);
                    s.hud.note(format!("{n} adopted {g}"), NoteKind::Other, None, now);
                }
            }
            GameEvent::UnderAttack { player, pos } if *player == viewer => {
                s.hud.last_alert = Some(*pos);
                let recent = s.hud.last_attack.iter().any(|(p, t)| p.distance(*pos) < 24.0 && now - t < 10.0);
                if !recent {
                    s.hud.last_attack.retain(|(_, t)| now - t < 10.0);
                    s.hud.last_attack.push((*pos, now));
                    s.hud.note("We are under attack!  (Space)", NoteKind::Alert, Some(*pos), now);
                    s.hud.minimap.ping(*pos, pal::RED, now);
                }
            }
            GameEvent::CityCaptured { city, from, to } => {
                let n = ent_name(*city);
                let p = ent_pos(*city);
                if *to == viewer {
                    s.hud.note(format!("We captured {n}!"), NoteKind::Good, p, now);
                } else if *from == viewer {
                    let who = pname(*to);
                    s.hud.note(format!("{n} was captured by {who}!"), NoteKind::Alert, p, now);
                    s.hud.last_alert = p;
                    if let Some(p) = p {
                        s.hud.minimap.ping(p, pal::RED, now);
                    }
                } else {
                    let (a, b) = (pname(*to), pname(*from));
                    s.hud.note(format!("{a} captured {n} from {b}"), NoteKind::Other, None, now);
                }
            }
            GameEvent::CityFounded { player, city } => {
                if *player == viewer {
                    let n = ent_name(*city);
                    let p = ent_pos(*city);
                    s.hud.note(format!("City founded: {n}"), NoteKind::Good, p, now);
                } else {
                    let a = pname(*player);
                    s.hud.note(format!("{a} founded a new city"), NoteKind::Other, None, now);
                }
            }
            GameEvent::PlayerEliminated { player } => {
                if *player == viewer {
                    s.hud.note("You have been eliminated.", NoteKind::Alert, None, now);
                } else {
                    let a = pname(*player);
                    s.hud.note(format!("{a} has been eliminated"), NoteKind::Warn, None, now);
                }
            }
            GameEvent::CommandRejected { player, error } if *player == viewer => {
                s.hud.note(describe::command_error(defs, error), NoteKind::Warn, None, now);
            }
            GameEvent::ExploreFinished { player, unit, returning, complete } if *player == viewer => {
                let n = w.entities.get(*unit).map_or_else(|| "A unit".to_string(), |e| describe::entity_name(defs, e));
                // not complete: what is left is guarded by known enemy defenses (or out of its reach)
                let done = if *complete { "finished exploring" } else { "explored all it can safely reach" };
                let text = if *returning { format!("{n} {done} and is returning home") } else { format!("{n} {done}") };
                let p = ent_pos(*unit);
                s.hud.note_unit(text, NoteKind::Info, p, Some(*unit), now);
            }
            GameEvent::Notice { player, text } if *player == viewer || *player == NEUTRAL => {
                s.hud.note(text.clone(), NoteKind::Info, None, now);
            }
            GameEvent::Died { owner, pos, was_building: true, killer: Some(k), .. } if *owner == viewer && *k != viewer => {
                s.hud.note("A building was destroyed", NoteKind::Alert, Some(*pos), now);
                s.hud.last_alert = Some(*pos);
            }
            _ => {}
        }
    }
}

fn note_color(k: NoteKind) -> Color32 {
    match k {
        NoteKind::Info => pal::TEXT,
        NoteKind::Good => pal::GOLD,
        NoteKind::Alert => pal::RED,
        NoteKind::Warn => pal::AMBER,
        NoteKind::Other => pal::TEXT_DIM,
    }
}

/// Draw the whole HUD. `now` is client wall-clock seconds.
#[allow(clippy::too_many_arguments)]
pub fn draw(ctx: &egui::Context, s: &mut Session, defs: &Defs, settings: &super::settings::Settings, fps: f32, now: f64, overlay: bool) {
    let screen = ctx.content_rect();
    top_bar(ctx, s, defs, settings, fps, screen);

    let bottom = screen.bottom() - BOTTOM_H - GAP;
    egui::Area::new(Id::unique("hud-minimap")).order(Order::Middle).fixed_pos(Pos2::new(screen.left() + GAP, bottom)).show(ctx, |ui| {
        style::panel_frame().inner_margin(6).show(ui, |ui| {
            let side = BOTTOM_H - 12.0 - 2.0;
            ui.set_min_size(Vec2::splat(side));
            minimap::show(ui, s, defs, side, now);
        });
    });
    let card_x = screen.right() - GAP - CARD_W;
    egui::Area::new(Id::unique("hud-card")).order(Order::Middle).fixed_pos(Pos2::new(card_x, bottom)).show(ctx, |ui| {
        style::panel_frame().show(ui, |ui| {
            ui.set_min_size(Vec2::new(CARD_W - 18.0, BOTTOM_H - 18.0));
            ui.set_max_size(Vec2::new(CARD_W - 18.0, BOTTOM_H - 18.0));
            card::show(ui, s, defs, overlay || s.menu_open);
        });
    });
    let sel_x = screen.left() + GAP + MINIMAP_W + GAP;
    let sel_w = (card_x - GAP - sel_x).max(260.0);
    egui::Area::new(Id::unique("hud-selection")).order(Order::Middle).fixed_pos(Pos2::new(sel_x, bottom)).show(ctx, |ui| {
        style::panel_frame().show(ui, |ui| {
            ui.set_min_size(Vec2::new(sel_w - 18.0, BOTTOM_H - 18.0));
            ui.set_max_size(Vec2::new(sel_w - 18.0, BOTTOM_H - 18.0));
            selection::show(ui, s, defs);
        });
    });

    idle_buttons(ctx, s, defs, Pos2::new(screen.left() + GAP + MINIMAP_W + GAP, bottom - GAP));
    notifications(ctx, s, now, Pos2::new(screen.left() + GAP, bottom - GAP - 46.0));
    banners(ctx, s, now, screen);
}

fn top_bar(ctx: &egui::Context, s: &mut Session, defs: &Defs, settings: &super::settings::Settings, fps: f32, screen: Rect) {
    egui::Area::new(Id::unique("hud-top")).order(Order::Middle).fixed_pos(screen.left_top()).show(ctx, |ui| {
        let rect = Rect::from_min_size(screen.left_top(), Vec2::new(screen.width(), TOP_H));
        let p = ui.painter();
        p.add(egui::Shape::gradient_rect(rect, egui::epaint::Direction::TopDown, [Color32::from_rgb(40, 33, 25), Color32::from_rgb(20, 17, 13)]));
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.5, pal::BRONZE_DIM));
        p.line_segment([rect.left_bottom() + Vec2::new(0.0, 1.5), rect.right_bottom() + Vec2::new(0.0, 1.5)], Stroke::new(1.0, Color32::from_black_alpha(160)));
        ui.allocate_rect(rect, Sense::hover());

        let w = &s.game.world;
        let pl = w.player(s.viewer);
        let mut x = rect.left() + 10.0;
        let cy = rect.center().y;
        // cells shrink on narrow windows so the right-hand controls never overlap
        let cell_w = ((rect.width() - 420.0) / 7.0).clamp(84.0, 112.0);
        for r in Resource::ALL {
            let cell = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(cell_w - 4.0, TOP_H - 6.0));
            resource_cell(ui, cell, w, s.viewer, r);
            x += cell_w;
        }
        // population
        let cell = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(cell_w - 4.0, TOP_H - 6.0));
        pop_cell(ui, cell, defs, w, s.viewer);

        // right side: menu buttons, speed, clock, era
        let mut rx = rect.right() - 8.0;
        let btn = |ui: &mut egui::Ui, rx: &mut f32, label: &str, tip: &str| -> bool {
            let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), pal::TEXT);
            let bw = galley.size().x + 18.0;
            let r = Rect::from_min_size(Pos2::new(*rx - bw, cy - 12.0), Vec2::new(bw, 24.0));
            *rx -= bw + 6.0;
            let resp = ui.interact(r, Id::unique(("top-btn", label)), Sense::click()).on_hover_text(tip);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let fill = if resp.hovered() { pal::BUTTON_HOVER } else { pal::BUTTON };
            ui.painter().rect(r, CornerRadius::same(3), fill, Stroke::new(1.0, if resp.hovered() { pal::BRONZE } else { pal::BRONZE_DARK }), StrokeKind::Inside);
            ui.painter().galley(r.center() - galley.size() * 0.5, galley, pal::TEXT);
            resp.clicked()
        };
        if btn(ui, &mut rx, "Menu", "Pause menu — save, load, settings, resign  (Esc)") {
            s.menu_open = true;
        }
        if btn(ui, &mut rx, "Scores", "Players and scores  (Tab)") {
            s.hud.show_scores = !s.hud.show_scores;
        }
        if btn(ui, &mut rx, "Tech", "Technology overview  (T)") {
            s.hud.show_tech = !s.hud.show_tech;
        }
        // speed
        let speed_label = if s.paused { "Paused".to_string() } else { format!("{}×", s.speed) };
        if btn(ui, &mut rx, &speed_label, "Game speed — click to cycle (or resume when paused).\nF1 slow (0.5×) · F2 normal · F3 fast (1.5×) · F4 very fast (2×)\nP pauses") {
            if s.paused {
                s.paused = false;
            } else {
                let i = super::settings::SPEEDS.iter().position(|v| *v == s.speed).unwrap_or(1);
                s.speed = super::settings::SPEEDS[(i + 1) % super::settings::SPEEDS.len()];
            }
        }
        // clock
        let t = w.time;
        let clock = if t >= 3600.0 { crate::client::fmt_time(t) } else { format!("{:02}:{:02}", (t as u32) / 60, (t as u32) % 60) };
        let cr = ui.painter().text(Pos2::new(rx - 4.0, cy), Align2::RIGHT_CENTER, &clock, FontId::monospace(15.0), pal::TEXT);
        rx = cr.left() - 14.0;
        // era
        let era = pl.era as usize;
        let era_name = defs.eras.get(era).map_or("?", |e| e.name.as_str());
        let er = ui.painter().text(Pos2::new(rx, cy - 5.0), Align2::RIGHT_CENTER, era_name, FontId::proportional(15.0), pal::GOLD);
        let sub = format!("Era {} of {}", style::roman(era as u8 + 1), style::roman(defs.era_count()));
        ui.painter().text(Pos2::new(rx, cy + 10.0), Align2::RIGHT_CENTER, sub, FontId::proportional(10.5), pal::TEXT_DIM);
        let era_rect = Rect::from_min_max(Pos2::new(er.left(), rect.top()), Pos2::new(rx, rect.bottom()));
        // era advancement progress
        if let Some((frac, _)) = era_progress(defs, w, s.viewer) {
            let br = Rect::from_min_size(Pos2::new(era_rect.left(), rect.bottom() - 6.0), Vec2::new(era_rect.width(), 3.0));
            ui.painter().rect_filled(br, 1.0, pal::INSET);
            let mut f = br;
            f.max.x = br.left() + br.width() * frac;
            ui.painter().rect_filled(f, 1.0, pal::GOLD);
        }
        ui.interact(era_rect, Id::unique("era-tip"), Sense::hover()).on_hover_ui(|ui| {
            ui.label(RichText::new(era_name).color(pal::GOLD).strong());
            if let Some(d) = defs.eras.get(era).map(|e| e.desc.as_str()).filter(|d| !d.is_empty()) {
                ui.label(d);
            }
            match era_progress(defs, w, s.viewer) {
                Some((frac, name)) => {
                    ui.label(format!("Advancing to the {name}: {:.0}%", frac * 100.0));
                }
                None => {
                    if let Some(next) = defs.eras.get(era + 1) {
                        ui.label(format!("Next: {} — advance at a City Center.", next.name));
                        if let Some(c) = w.era_cost(defs, s.viewer) {
                            style::cost_row(ui, &c, Some(&pl.res));
                        }
                        let have = pl.non_upgrade_techs(defs);
                        ui.label(RichText::new(format!("Requires {} researched techs ({have} done)", next.min_techs)).color(if have >= next.min_techs as u32 { pal::TEXT_DIM } else { pal::AMBER }));
                    }
                }
            }
        });
        if settings.show_fps {
            // just under the bar's right end: never collides with the resource cells
            let g = ui.painter().layout_no_wrap(format!("{fps:.0} fps"), FontId::monospace(12.0), pal::TEXT);
            let fr = Rect::from_min_size(Pos2::new(rect.right() - 10.0 - g.size().x, rect.bottom() + 5.0), g.size());
            ui.painter().rect_filled(fr.expand2(Vec2::new(5.0, 2.0)), CornerRadius::same(3), Color32::from_rgba_unmultiplied(18, 15, 12, 200));
            ui.painter().galley(fr.min, g, pal::TEXT);
        }
    });
}

/// Progress toward the next era if any own City Center is advancing.
fn era_progress(defs: &Defs, w: &World, viewer: PlayerId) -> Option<(f32, String)> {
    let p = w.player(viewer);
    if !p.era_researching {
        return None;
    }
    let total = w.era_time(defs, viewer).max(0.01);
    let mut best: Option<f32> = None;
    for e in w.owned(viewer) {
        if let Some(b) = &e.building {
            if b.queue.front() == Some(&ProdItem::AdvanceEra) {
                best = Some(best.unwrap_or(0.0).max(b.prod_progress / total));
            }
        }
    }
    let next = defs.eras.get(p.era as usize + 1).map_or(String::new(), |e| e.name.clone());
    Some((best.unwrap_or(0.0).clamp(0.0, 1.0), next))
}

fn resource_cell(ui: &mut egui::Ui, cell: Rect, w: &World, viewer: PlayerId, r: Resource) {
    let pl = w.player(viewer);
    let p = ui.painter();
    let icon = Rect::from_center_size(Pos2::new(cell.left() + 12.0, cell.center().y), Vec2::splat(22.0));
    style::paint_res_icon(p, icon, r);
    let amount = pl.res[r];
    p.text(Pos2::new(cell.left() + 27.0, cell.top() + 10.0), Align2::LEFT_CENTER, format!("{:.0}", amount.floor()), FontId::proportional(16.0), pal::TEXT);
    // credited income per minute: gathering after caps + trickle + trade + rares
    let rate = pl.income_rate[r];
    let raw = economy::raw_gather_rate(w, viewer)[r];
    let cap = pl.mods.gather_cap[r.idx()];
    let trickle = pl.mods.income[r.idx()];
    let at_cap = economy::at_cap(w, viewer, r);
    let rate_col = if at_cap { pal::AMBER } else { pal::TEXT_DIM };
    let rt = p.text(Pos2::new(cell.left() + 27.0, cell.bottom() - 7.0), Align2::LEFT_CENTER, format!("+{:.0}", rate.max(0.0)), FontId::proportional(11.0), rate_col);
    p.text(Pos2::new(rt.right() + 2.0, cell.bottom() - 7.0), Align2::LEFT_CENTER, format!("/ {cap:.0}"), FontId::proportional(10.0), if at_cap { pal::AMBER } else { pal::TEXT_FAINT });
    ui.interact(cell, Id::unique(("res-cell", r.idx())), Sense::hover()).on_hover_ui(|ui| {
        ui.horizontal(|ui| {
            style::res_icon(ui, r, 18.0);
            ui.label(RichText::new(r.name()).strong().color(style::res_color(r)));
        });
        ui.label(format!("Stockpile: {amount:.0}"));
        ui.label(format!("Income: {:.0}/min", rate.max(0.0)));
        ui.label(format!("Gathering {raw:.0}/min of a {cap:.0}/min cap"));
        if trickle > 0.0 {
            ui.label(format!("Trickle income: +{trickle:.0}/min (not capped)"));
        }
        if at_cap {
            ui.label(RichText::new(format!("At the gather cap — {:.0}/min is wasted. Research Commerce to raise it.", (raw - cap).max(0.0))).color(pal::AMBER));
        } else {
            ui.label(RichText::new("Income beyond the per-minute cap is lost. Commerce research raises caps.").color(pal::TEXT_DIM).small());
        }
    });
}

fn pop_cell(ui: &mut egui::Ui, cell: Rect, defs: &Defs, w: &World, viewer: PlayerId) {
    let pl = w.player(viewer);
    let p = ui.painter();
    let icon = Rect::from_center_size(Pos2::new(cell.left() + 11.0, cell.center().y), Vec2::new(18.0, 22.0));
    let full = pl.pop >= pl.mods.pop_cap;
    style::paint_pop_icon(p, icon, if full { pal::AMBER } else { Color32::from_rgb(200, 190, 170) });
    p.text(Pos2::new(cell.left() + 25.0, cell.top() + 10.0), Align2::LEFT_CENTER, format!("{}/{}", pl.pop, pl.mods.pop_cap), FontId::proportional(16.0), if full { pal::AMBER } else { pal::TEXT });
    // units in training reserve population (`pop` already includes them)
    let training = pl.reserved_pop;
    let sub = if training > 0 { format!("{training} in training") } else { "population".to_string() };
    p.text(Pos2::new(cell.left() + 25.0, cell.bottom() - 7.0), Align2::LEFT_CENTER, sub, FontId::proportional(10.5), pal::TEXT_DIM);
    ui.interact(cell, Id::unique("pop-cell"), Sense::hover()).on_hover_ui(|ui| {
        ui.label(RichText::new("Population").strong());
        ui.label(format!("{} of {} (max {})", pl.pop, pl.mods.pop_cap, defs.rules.max_pop_cap));
        if training > 0 {
            ui.label(format!("{training} reserved by units in training"));
        }
        ui.label(RichText::new("Martial research raises the population cap.").color(pal::TEXT_DIM).small());
        ui.label(RichText::new(format!("Cities: {} of {} allowed", pl.city_count, pl.mods.city_limit)).color(pal::TEXT_DIM).small());
    });
}

fn idle_buttons(ctx: &egui::Context, s: &mut Session, defs: &Defs, bottom_left: Pos2) {
    let workers = input::idle_workers(defs, &s.game.world, s.viewer);
    let military = input::idle_military(defs, &s.game.world, s.viewer);
    egui::Area::new(Id::unique("hud-idle")).order(Order::Middle).pivot(Align2::LEFT_BOTTOM).fixed_pos(bottom_left).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (is_worker, n) in [(true, workers.len()), (false, military.len())] {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 38.0), Sense::click());
                let p = ui.painter();
                let active = n > 0;
                let fill = if resp.hovered() && active { pal::BUTTON_HOVER } else { pal::PANEL_SOLID };
                p.rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, if active { pal::BRONZE } else { pal::BRONZE_DARK }), StrokeKind::Inside);
                let gc = if active { pal::TEXT } else { pal::TEXT_FAINT };
                let g = Rect::from_center_size(rect.center() - Vec2::new(6.0, 0.0), Vec2::splat(24.0));
                style::paint_unit_glyph(p, g, if is_worker { UnitClass::Worker } else { UnitClass::HeavyInfantry }, gc);
                if active {
                    let badge = Rect::from_center_size(rect.right_top() + Vec2::new(-10.0, 10.0), Vec2::new(18.0, 15.0));
                    p.rect_filled(badge, CornerRadius::same(7), if is_worker { pal::AMBER } else { pal::RED });
                    p.text(badge.center(), Align2::CENTER_CENTER, n.to_string(), FontId::proportional(11.0), Color32::BLACK);
                }
                let tip = if is_worker {
                    format!("Idle civilians: {n}\nClick or '.' to cycle, Shift-click / Shift+'.' to select all")
                } else {
                    format!("Idle military: {n}\nClick or ',' to cycle, Shift-click / Shift+',' to select all")
                };
                let resp = resp.on_hover_text(tip);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, active, "idle units"));
                if resp.clicked() && active {
                    let shift = ui.input(|i| i.modifiers.shift);
                    input::cycle_idle(defs, s, is_worker, shift);
                }
            }
        });
    });
}

fn notifications(ctx: &egui::Context, s: &mut Session, now: f64, bottom_left: Pos2) {
    const LIFE: f64 = 14.0;
    let recent: Vec<usize> = s.hud.notes.iter().enumerate().filter(|(_, n)| now - n.time < LIFE).map(|(i, _)| i).collect();
    let shown: Vec<usize> = recent.iter().rev().take(6).rev().copied().collect();
    if shown.is_empty() {
        return;
    }
    let mut jump: Option<glam::Vec2> = None;
    egui::Area::new(Id::unique("hud-notes")).order(Order::Middle).pivot(Align2::LEFT_BOTTOM).fixed_pos(bottom_left).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for i in shown {
            let n = &s.hud.notes[i];
            let age = now - n.time;
            let alpha = if age > LIFE - 2.0 { ((LIFE - age) / 2.0).clamp(0.0, 1.0) as f32 } else { 1.0 };
            let col = note_color(n.kind);
            let font = FontId::proportional(13.5);
            let galley = ui.painter().layout_no_wrap(n.text.clone(), font, col.gamma_multiply(alpha));
            let size = galley.size() + Vec2::new(22.0, 6.0);
            // a note about a unit follows it (while it lives and is on the map)
            let target = n.unit.and_then(|u| s.game.world.entities.get(u)).filter(|e| e.on_map()).map(|e| e.pos).or(n.pos);
            let (rect, resp) = ui.allocate_exact_size(size, if target.is_some() { Sense::click() } else { Sense::hover() });
            // a short, sound-less pulse: the outline flashes in the note's colour when it arrives
            let pulse = if age < 1.5 { (1.0 - age / 1.5) as f32 } else { 0.0 };
            // near-opaque dark plate: coloured text must stay legible over bright terrain
            ui.painter().rect_filled(rect, CornerRadius::same(3), Color32::from_rgba_unmultiplied(18, 15, 12, (228.0 * alpha) as u8));
            if pulse > 0.0 {
                ui.painter().rect_stroke(rect.expand(pulse * 2.0), CornerRadius::same(4), Stroke::new(1.5, col.gamma_multiply(pulse * alpha)), StrokeKind::Outside);
            }
            ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())), CornerRadius::same(1), col.gamma_multiply(alpha));
            ui.painter().galley(rect.min + Vec2::new(12.0, 3.0), galley, col);
            if target.is_some() {
                let resp = resp.on_hover_text("Click to jump there");
                if resp.clicked() {
                    jump = target;
                }
            }
        }
    });
    if let Some(p) = jump {
        s.camera.target = p;
    }
}

fn banners(ctx: &egui::Context, s: &mut Session, now: f64, screen: Rect) {
    if s.paused && !s.menu_open {
        egui::Area::new(Id::unique("hud-paused")).order(Order::Middle).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(screen.center().x, TOP_H + 14.0)).interactable(false).show(ctx, |ui| {
            egui::Frame::new().fill(Color32::from_black_alpha(180)).stroke(Stroke::new(1.0, pal::BRONZE)).corner_radius(4).inner_margin(egui::Margin::symmetric(18, 6)).show(ui, |ui| {
                ui.label(RichText::new("PAUSED  —  press P to resume").color(pal::GOLD).size(16.0));
            });
        });
    }
    if let Some((text, col, t0)) = s.hud.banner.clone() {
        let age = now - t0;
        if age > 5.0 {
            s.hud.banner = None;
            return;
        }
        let a = if age < 0.4 { age / 0.4 } else if age > 4.0 { 5.0 - age } else { 1.0 } as f32;
        egui::Area::new(Id::unique("hud-banner")).order(Order::Middle).pivot(Align2::CENTER_CENTER).fixed_pos(Pos2::new(screen.center().x, screen.top() + screen.height() * 0.24)).interactable(false).show(ctx, |ui| {
            let g = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(28.0), col.gamma_multiply(a));
            let (rect, _) = ui.allocate_exact_size(g.size() + Vec2::new(60.0, 22.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_black_alpha((150.0 * a) as u8));
            ui.painter().line_segment([rect.left_top() + Vec2::new(20.0, 0.0), rect.right_top() - Vec2::new(20.0, 0.0)], Stroke::new(1.0, pal::BRONZE.gamma_multiply(a)));
            ui.painter().line_segment([rect.left_bottom() + Vec2::new(20.0, 0.0), rect.right_bottom() - Vec2::new(20.0, 0.0)], Stroke::new(1.0, pal::BRONZE.gamma_multiply(a)));
            ui.painter().galley(rect.center() - g.size() * 0.5, g, col);
        });
    }
}
