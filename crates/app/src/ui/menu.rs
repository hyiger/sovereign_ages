//! Main menu, pause menu, end-of-match banner and the post-game summary.

use super::style::{self, pal};
use crate::client::{MatchResult, ResultKind, Session};
use egui::{epaint, Align2, Color32, CornerRadius, FontId, Id, Key, Modifiers, Order, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use sovereign_sim::prelude::*;

pub enum MenuAction {
    NewSkirmish,
    Campaign,
    Load,
    Settings,
    Quit,
}

pub enum PauseAction {
    Resume,
    Save,
    Load,
    Settings,
    Resign,
    QuitToMenu,
}

pub enum PostAction {
    /// Continue to the summary / back to the main menu.
    Menu,
    /// Return to the Grand Campaign map.
    Campaign,
}

fn vgrad(mesh: &mut epaint::Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

/// A mountain-range silhouette as a triangle fan strip from a height function.
fn ridge(mesh: &mut epaint::Mesh, r: Rect, base: f32, amp: f32, seed: f32, color: Color32) {
    let n = 64;
    let start = mesh.vertices.len() as u32;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = r.left() + t * r.width();
        let h = (t * 7.0 + seed).sin() * 0.5 + (t * 17.0 + seed * 2.3).sin() * 0.25 + (t * 41.0 + seed * 5.1).sin() * 0.1;
        let y = r.top() + r.height() * base - h * amp * r.height();
        mesh.colored_vertex(Pos2::new(x, y), color);
        mesh.colored_vertex(Pos2::new(x, r.bottom()), color);
    }
    for i in 0..n as u32 {
        let a = start + i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
}

/// Painted backdrop for menu screens: dusk sky, sun, layered ridges.
pub fn backdrop(ctx: &egui::Context) {
    let r = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::background());
    let mut mesh = epaint::Mesh::default();
    let mid = Rect::from_min_max(r.left_top(), Pos2::new(r.right(), r.top() + r.height() * 0.62));
    vgrad(&mut mesh, mid, Color32::from_rgb(16, 18, 30), Color32::from_rgb(120, 66, 34));
    vgrad(&mut mesh, Rect::from_min_max(Pos2::new(r.left(), mid.bottom()), r.right_bottom()), Color32::from_rgb(120, 66, 34), Color32::from_rgb(20, 14, 10));
    p.add(Shape::mesh(mesh));
    let sun = Pos2::new(r.left() + r.width() * 0.8, r.top() + r.height() * 0.58);
    for k in 0..6 {
        p.circle_filled(sun, r.height() * (0.07 + k as f32 * 0.035), Color32::from_rgba_unmultiplied(255, 170, 80, 26 - k * 4));
    }
    p.circle_filled(sun, r.height() * 0.06, Color32::from_rgb(255, 196, 110));
    let mut m = epaint::Mesh::default();
    ridge(&mut m, r, 0.6, 0.08, 1.3, Color32::from_rgb(70, 40, 30));
    ridge(&mut m, r, 0.68, 0.07, 4.1, Color32::from_rgb(46, 28, 22));
    ridge(&mut m, r, 0.78, 0.06, 2.2, Color32::from_rgb(28, 18, 14));
    ridge(&mut m, r, 0.9, 0.04, 6.7, Color32::from_rgb(14, 10, 8));
    p.add(Shape::mesh(m));
}

fn title_block(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(520.0, 120.0), Sense::hover());
    let p = ui.painter();
    let f = FontId::proportional(58.0);
    let c = rect.center() - Vec2::new(0.0, 14.0);
    p.text(c + Vec2::new(2.0, 3.0), Align2::CENTER_CENTER, "SOVEREIGN AGES", f.clone(), Color32::from_black_alpha(200));
    // faux-bold: stack slightly offset copies
    for dx in [-0.6f32, 0.0, 0.6] {
        p.text(c + Vec2::new(dx, 0.0), Align2::CENTER_CENTER, "SOVEREIGN AGES", f.clone(), pal::GOLD);
    }
    let y = rect.center().y + 26.0;
    p.line_segment([Pos2::new(rect.left() + 40.0, y), Pos2::new(rect.center().x - 120.0, y)], Stroke::new(1.0, pal::BRONZE));
    p.line_segment([Pos2::new(rect.center().x + 120.0, y), Pos2::new(rect.right() - 40.0, y)], Stroke::new(1.0, pal::BRONZE));
    p.text(Pos2::new(rect.center().x, y), Align2::CENTER_CENTER, "From founding to the digital age", FontId::proportional(15.0), pal::TEXT);
}

pub fn main_menu(ctx: &egui::Context, has_campaign: bool, status: Option<&(String, bool)>, overlay: bool) -> Option<MenuAction> {
    backdrop(ctx);
    let mut action = None;
    let r = ctx.content_rect();
    egui::Area::new(Id::unique("main-menu")).order(Order::Middle).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(r.center().x, r.top() + r.height() * 0.1)).show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            title_block(ui);
            ui.add_space(18.0);
            egui::Frame::new().fill(Color32::from_rgba_premultiplied(20, 16, 12, 232)).stroke(Stroke::new(1.0, pal::BRONZE_DIM)).corner_radius(6).inner_margin(22).show(ui, |ui| {
                ui.set_width(300.0);
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let enabled = !overlay;
                    if style::menu_button(ui, "New Skirmish", 280.0, enabled).on_hover_text("Play a single match against computer opponents").clicked() {
                        action = Some(MenuAction::NewSkirmish);
                    }
                    let camp = if has_campaign { "Continue Campaign" } else { "Grand Campaign" };
                    if style::menu_button(ui, camp, 280.0, enabled).on_hover_text("Conquer a continent turn by turn, fighting real-time battles").clicked() {
                        action = Some(MenuAction::Campaign);
                    }
                    if style::menu_button(ui, "Load Game", 280.0, enabled).clicked() {
                        action = Some(MenuAction::Load);
                    }
                    if style::menu_button(ui, "Settings", 280.0, enabled).clicked() {
                        action = Some(MenuAction::Settings);
                    }
                    style::divider(ui, 240.0);
                    if style::menu_button(ui, "Quit", 280.0, enabled).clicked() {
                        action = Some(MenuAction::Quit);
                    }
                });
            });
            if let Some((msg, ok)) = status {
                ui.add_space(8.0);
                ui.label(RichText::new(msg).color(if *ok { pal::GREEN } else { pal::RED }));
            }
        });
    });
    egui::Area::new(Id::unique("menu-version")).order(Order::Middle).pivot(Align2::RIGHT_BOTTOM).fixed_pos(r.right_bottom() - Vec2::new(12.0, 10.0)).interactable(false).show(ctx, |ui| {
        ui.label(RichText::new(format!("v{}  ·  an original strategy game", env!("CARGO_PKG_VERSION"))).small().color(pal::TEXT_FAINT));
    });
    action
}

/// Darken everything below the foreground layer and swallow clicks on the HUD.
fn dim(ctx: &egui::Context, alpha: u8) {
    let r = ctx.content_rect();
    egui::Area::new(Id::unique("dim-layer")).order(Order::Middle).fixed_pos(r.min).show(ctx, |ui| {
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(alpha));
        ui.allocate_rect(r, Sense::click());
    });
    let layer = egui::LayerId::new(Order::Middle, Id::unique("dim-layer"));
    ctx.memory_mut(|m| m.areas_mut().move_to_top(layer));
}

pub fn pause_menu(ctx: &egui::Context, s: &Session) -> Option<PauseAction> {
    dim(ctx, 165);
    let mut action = None;
    egui::Window::new(RichText::new("Paused").color(pal::GOLD).size(20.0))
        .id(Id::unique("pause-menu"))
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(280.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("PAUSED").color(pal::GOLD).size(22.0));
                ui.label(RichText::new(format!("{} · {}", s.game.world.setup.map_kind.name(), crate::client::fmt_time(s.game.world.time))).color(pal::TEXT_DIM).small());
                style::divider(ui, 240.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                if style::menu_button(ui, "Resume", 260.0, true).on_hover_text("Esc").clicked() {
                    action = Some(PauseAction::Resume);
                }
                if style::menu_button(ui, "Save Game", 260.0, true).clicked() {
                    action = Some(PauseAction::Save);
                }
                if style::menu_button(ui, "Load Game", 260.0, true).clicked() {
                    action = Some(PauseAction::Load);
                }
                if style::menu_button(ui, "Settings", 260.0, true).clicked() {
                    action = Some(PauseAction::Settings);
                }
                style::divider(ui, 240.0);
                let resign = if s.campaign_battle { "Retreat" } else { "Resign" };
                // a spectator has nothing to concede (it would resign the watched computer player)
                let can_resign = s.result().is_none() && !s.spectating();
                if style::menu_button(ui, resign, 260.0, can_resign).on_hover_text("Concede this match").clicked() {
                    action = Some(PauseAction::Resign);
                }
                let quit = if s.campaign_battle { "Return to Campaign" } else { "Quit to Menu" };
                if style::menu_button(ui, quit, 260.0, true).on_hover_text(if s.campaign_battle { "Leaving the battle counts as a defeat" } else { "Abandon this match" }).clicked() {
                    action = Some(PauseAction::QuitToMenu);
                }
            });
        });
    if action.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        action = Some(PauseAction::Resume);
    }
    action
}

fn result_color(r: &MatchResult) -> Color32 {
    match r.kind {
        ResultKind::Victory => pal::GOLD,
        ResultKind::Defeat => pal::RED,
        ResultKind::Draw | ResultKind::Over => pal::TEXT,
    }
}

pub fn outcome_banner(ctx: &egui::Context, res: &MatchResult, campaign: bool) -> Option<PostAction> {
    dim(ctx, 110);
    let mut action = None;
    let r = ctx.content_rect();
    egui::Area::new(Id::unique("outcome")).order(Order::Foreground).pivot(Align2::CENTER_CENTER).fixed_pos(r.center() - Vec2::new(0.0, r.height() * 0.08)).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_premultiplied(20, 16, 12, 235)).stroke(Stroke::new(1.5, result_color(res))).corner_radius(8).inner_margin(28).show(ui, |ui| {
            ui.set_width(420.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(res.title()).size(46.0).color(result_color(res)));
                ui.label(RichText::new(&res.reason).size(16.0).color(pal::TEXT));
                ui.add_space(14.0);
                if style::menu_button(ui, "View Summary", 260.0, true).clicked() {
                    action = Some(PostAction::Menu);
                }
                if campaign {
                    ui.add_space(6.0);
                    if style::menu_button(ui, "Return to Campaign", 260.0, true).clicked() {
                        action = Some(PostAction::Campaign);
                    }
                }
            });
        });
    });
    action
}

/// Full-screen post-game summary: per-player statistics and the score graph.
pub fn post_game(ctx: &egui::Context, defs: &Defs, s: &Session) -> Option<PostAction> {
    backdrop(ctx);
    dim(ctx, 150);
    let w = &s.game.world;
    let res = s.result().unwrap_or(MatchResult { kind: ResultKind::Over, reason: "Match ended".into() });
    let mut action = None;
    let r = ctx.content_rect();
    let width = (r.width() - 80.0).clamp(640.0, 1100.0);
    egui::Area::new(Id::unique("postgame")).order(Order::Foreground).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(r.center().x, r.top() + 30.0)).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_premultiplied(22, 18, 14, 240)).stroke(Stroke::new(1.0, pal::BRONZE_DIM)).corner_radius(8).inner_margin(24).show(ui, |ui| {
            ui.set_width(width);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(res.title()).size(38.0).color(result_color(&res)));
                ui.label(RichText::new(format!("{}  ·  {} on {} ({})", res.reason, crate::client::fmt_time(w.time), w.setup.map_kind.name(), w.setup.map_size.name())).color(pal::TEXT_DIM));
            });
            ui.add_space(10.0);
            style::heading(ui, "Statistics");
            let players: Vec<&PlayerState> = w.players.iter().filter(|p| !matches!(p.controller, Controller::None)).collect();
            egui::ScrollArea::horizontal().show(ui, |ui| {
                egui::Grid::new("post-stats").striped(true).num_columns(12).spacing([16.0, 6.0]).show(ui, |ui| {
                    for h in ["Player", "Nation", "Score", "Era", "Gathered", "Spent", "Trained", "Killed", "Lost", "Built", "Razed", "Techs"] {
                        ui.label(RichText::new(h).small().color(pal::BRONZE).strong());
                    }
                    ui.end_row();
                    for p in &players {
                        let st = &p.stats;
                        ui.horizontal(|ui| {
                            let (sw, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            ui.painter().rect_filled(sw, 2.0, style::player_color(p.color));
                            ui.label(RichText::new(&p.name).color(if p.id == s.viewer { pal::GOLD } else { pal::TEXT }));
                        });
                        ui.label(defs.nations.get(p.nation.idx()).map_or("?", |n| n.name.as_str()));
                        ui.label(RichText::new(format!("{:.0}", p.score)).strong());
                        ui.label(defs.eras.get(p.era as usize).map_or("?", |e| e.name.as_str()));
                        ui.label(format!("{:.0}", st.gathered.total())).on_hover_text(super::describe::res_list(&st.gathered.round()));
                        ui.label(format!("{:.0}", st.spent.total())).on_hover_text(super::describe::res_list(&st.spent.round()));
                        ui.label(st.units_trained.to_string());
                        ui.label(st.units_killed.to_string());
                        ui.label(st.units_lost.to_string());
                        ui.label(st.buildings_built.to_string());
                        ui.label(st.buildings_razed.to_string());
                        ui.label(st.techs_researched.to_string());
                        ui.end_row();
                    }
                });
            });
            ui.add_space(12.0);
            style::heading(ui, "Score over time");
            score_graph(ui, &players, w.time, Vec2::new(width, 220.0));
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                if s.campaign_battle {
                    if style::menu_button(ui, "Return to Campaign", 280.0, true).clicked() {
                        action = Some(PostAction::Campaign);
                    }
                } else if style::menu_button(ui, "Main Menu", 280.0, true).clicked() {
                    action = Some(PostAction::Menu);
                }
            });
        });
    });
    action
}

fn score_graph(ui: &mut egui::Ui, players: &[&PlayerState], end_time: f32, size: Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(4), pal::INSET, Stroke::new(1.0, pal::BRONZE_DARK), StrokeKind::Inside);
    let plot = rect.shrink2(Vec2::new(44.0, 20.0)).translate(Vec2::new(16.0, -4.0));
    let mut tmax = end_time.max(1.0);
    let mut smax: f32 = 10.0;
    let series: Vec<Vec<(f32, f32)>> = players
        .iter()
        .map(|pl| {
            let mut v = vec![(0.0, 0.0)];
            v.extend(pl.stats.score_history.iter().copied());
            if v.last().is_some_and(|l| l.0 < end_time) {
                v.push((end_time, pl.score));
            }
            v
        })
        .collect();
    for sr in &series {
        for (t, sc) in sr {
            tmax = tmax.max(*t);
            smax = smax.max(*sc);
        }
    }
    let smax = (smax * 1.1 / 50.0).ceil() * 50.0;
    let to = |t: f32, sc: f32| Pos2::new(plot.left() + t / tmax * plot.width(), plot.bottom() - sc / smax * plot.height());
    // grid
    for k in 0..=4 {
        let v = smax * k as f32 / 4.0;
        let y = to(0.0, v).y;
        p.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(14)));
        p.text(Pos2::new(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{v:.0}"), FontId::proportional(10.0), pal::TEXT_FAINT);
    }
    let minutes = (tmax / 60.0).ceil().max(1.0) as u32;
    let step = ((minutes as f32 / 8.0).ceil() as u32).max(1);
    for m in (0..=minutes).step_by(step as usize) {
        let x = to(m as f32 * 60.0, 0.0).x;
        if x <= plot.right() + 1.0 {
            p.text(Pos2::new(x, plot.bottom() + 9.0), Align2::CENTER_CENTER, format!("{m}m"), FontId::proportional(10.0), pal::TEXT_FAINT);
        }
    }
    for (pl, sr) in players.iter().zip(&series) {
        let pts: Vec<Pos2> = sr.iter().map(|(t, sc)| to(*t, *sc)).collect();
        if pts.len() >= 2 {
            p.add(Shape::line(pts, Stroke::new(2.0, style::player_color(pl.color))));
        }
    }
    if let Some(hp) = resp.hover_pos() {
        if plot.contains(hp) {
            let t = (hp.x - plot.left()) / plot.width() * tmax;
            p.line_segment([Pos2::new(hp.x, plot.top()), Pos2::new(hp.x, plot.bottom())], Stroke::new(1.0, Color32::from_white_alpha(40)));
            let lines: Vec<String> = players
                .iter()
                .zip(&series)
                .map(|(pl, sr)| {
                    let v = sr.iter().rev().find(|(tt, _)| *tt <= t).map_or(0.0, |x| x.1);
                    format!("{}: {v:.0}", pl.name)
                })
                .collect();
            resp.on_hover_text(format!("{}\n{}", style::fmt_secs(t), lines.join("\n")));
        }
    }
}
