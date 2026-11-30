//! Bottom-centre selection panel: details of a single unit or building (with
//! production queue), or a grid of unit types for a multi-selection.

use super::describe;
use super::style::{self, pal, CmdGlyph};
use crate::client::Session;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};

pub fn show(ui: &mut Ui, s: &mut Session, defs: &Defs) {
    let sel: Vec<EntityId> = s.selection.iter().copied().filter(|id| s.game.world.entities.alive(*id)).collect();
    match sel.len() {
        0 => empty(ui, s, defs),
        1 => single(ui, s, defs, sel[0]),
        _ => multi(ui, s, defs, &sel),
    }
}

fn empty(ui: &mut Ui, s: &Session, defs: &Defs) {
    let w = &s.game.world;
    let p = w.player(s.viewer);
    let nation = defs.nations.get(p.nation.idx());
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, 3.0, style::player_color(p.color));
            ui.label(RichText::new(&p.name).size(17.0).color(pal::GOLD));
            if let Some(n) = nation {
                ui.label(RichText::new(format!("— {}", n.name)).color(pal::TEXT_DIM));
            }
        });
        if let Some(g) = p.government {
            ui.label(RichText::new(format!("Government: {}", defs.government(g).name)).color(pal::TEXT_DIM));
        }
        ui.add_space(4.0);
        if let Some(n) = nation {
            for pw in &n.powers {
                ui.label(RichText::new(format!("◆ {}", pw.name)).color(pal::BRONZE)).on_hover_ui(|ui| {
                    if !pw.desc.is_empty() {
                        ui.label(&pw.desc);
                    }
                    for e in &pw.effects {
                        ui.label(RichText::new(describe::effect(defs, e)).color(pal::TEXT_DIM));
                    }
                });
            }
        }
        ui.add_space(6.0);
        let units = w.owned(s.viewer).filter(|e| e.is_unit()).count();
        let blds = w.owned(s.viewer).filter(|e| e.is_building()).count();
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let line = format!("{} · {} · {}", plural(units as usize, "unit", "units"), plural(blds as usize, "building", "buildings"), plural(p.city_count as usize, "city", "cities"));
        ui.label(RichText::new(line).color(pal::TEXT_DIM));
        ui.label(RichText::new("Click or drag to select. Right-click to order. H: home city, '.': idle civilian.").color(pal::TEXT_FAINT).small());
    });
}

fn owner_line(w: &World, defs: &Defs, viewer: PlayerId, e: &Entity) -> (String, Color32) {
    if e.owner == NEUTRAL {
        return ("Neutral".into(), pal::TEXT_DIM);
    }
    let p = w.player(e.owner);
    let rel = match w.relation(viewer, e.owner) {
        Relation::Own => "",
        Relation::Ally => " (ally)",
        Relation::Enemy => " (enemy)",
        Relation::Neutral => "",
    };
    let nation = defs.nations.get(p.nation.idx()).map_or(String::new(), |n| format!(", {}", n.adjective));
    (format!("{}{nation}{rel}", p.name), style::player_color(p.color))
}

fn portrait(ui: &mut Ui, size: f32, color: Color32, draw: impl FnOnce(&egui::Painter, Rect)) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    style::paint_portrait(ui.painter(), r, color, draw);
}

fn stat(ui: &mut Ui, label: &str, value: String, tip: &str) {
    ui.label(RichText::new(label).color(pal::TEXT_DIM).size(12.5)).on_hover_text(tip);
    ui.label(RichText::new(value).size(13.5));
    ui.end_row();
}

fn single(ui: &mut Ui, s: &mut Session, defs: &Defs, id: EntityId) {
    let w = &s.game.world;
    let Some(e) = w.entities.get(id) else { return };
    let pc = if e.owner == NEUTRAL { Color32::GRAY } else { style::player_color(w.player(e.owner).color) };
    let max = w.max_hp(defs, e).max(1.0);
    let frac = e.hp / max;
    let mut cancel: Option<usize> = None;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(84.0);
            match e.kind {
                EntityKind::Unit(u) => portrait(ui, 84.0, pc, |p, r| style::paint_unit_glyph(p, r, defs.unit(u).class, Color32::WHITE)),
                EntityKind::Building(b) => portrait(ui, 84.0, pc, |p, r| style::paint_building_glyph(p, r, defs.building(b), Color32::WHITE)),
            }
            style::bar(ui, frac, Vec2::new(84.0, 14.0), style::hp_color(frac), Some(format!("{:.0}/{:.0}", e.hp.max(0.0).ceil(), max)));
            if let Some(b) = &e.building {
                if !b.constructed {
                    style::bar(ui, b.build_progress, Vec2::new(84.0, 10.0), pal::BLUE, None).on_hover_text(format!("Under construction: {:.0}%", b.build_progress * 100.0));
                }
            }
        });
        ui.add_space(4.0);
        ui.vertical(|ui| {
            let (owner, oc) = owner_line(w, defs, s.viewer, e);
            match e.kind {
                EntityKind::Unit(ut) => {
                    let ud = defs.unit(ut);
                    let us = e.u();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&ud.name).size(19.0).color(pal::GOLD));
                        if ud.nation.is_some() {
                            ui.label(RichText::new("unique").small().color(pal::BRONZE)).on_hover_text("Nation-unique unit");
                        }
                    });
                    let line = defs.line(defs.unit_line[ut.idx()]).name.clone();
                    ui.label(RichText::new(format!("{} · {} line · {}", describe::class_name(ud.class), line, describe::armor_name(ud.armor_class))).color(pal::TEXT_DIM).size(12.0));
                    ui.label(RichText::new(owner).color(oc).size(12.0));
                    ui.add_space(2.0);
                    ui.horizontal_top(|ui| {
                        egui::Grid::new("unit-stats").num_columns(2).spacing([10.0, 1.0]).show(ui, |ui| {
                            if let Some(a) = &ud.attack {
                                let dmg = w.unit_stat(defs, e, UnitStat::Damage);
                                let mut dv = format!("{dmg:.0}");
                                if (dmg - a.damage).abs() > 0.05 {
                                    dv = format!("{dmg:.1} (base {:.0})", a.damage);
                                }
                                stat(ui, "Attack", dv, "Damage per hit, after upgrades and buffs");
                                let rng = w.unit_stat(defs, e, UnitStat::Range);
                                stat(ui, "Range", if rng < 1.0 { "melee".into() } else { format!("{rng:.1}") }, "Attack range in tiles");
                                let cd = w.unit_stat(defs, e, UnitStat::AttackSpeed);
                                stat(ui, "Rate", format!("{cd:.1}s"), "Seconds between attacks");
                            }
                            stat(ui, "Armor", format!("{:.0}%", w.unit_stat(defs, e, UnitStat::Armor) * 100.0), "Fraction of incoming damage blocked");
                            stat(ui, "Speed", format!("{:.1}", w.unit_stat(defs, e, UnitStat::Speed)), "Tiles per second");
                        });
                        ui.add_space(8.0);
                        egui::Grid::new("unit-stats2").num_columns(2).spacing([10.0, 1.0]).show(ui, |ui| {
                            stat(ui, "Sight", format!("{:.0}", w.unit_stat(defs, e, UnitStat::Sight)), "Line of sight in tiles");
                            if ud.gather_rate > 0.0 {
                                stat(ui, "Gather", format!("{:.2}/s", w.unit_stat(defs, e, UnitStat::GatherRate)), "Resources per second while working");
                            }
                            if ud.build_rate > 0.0 {
                                stat(ui, "Build", format!("{:.1}/s", w.unit_stat(defs, e, UnitStat::BuildRate)), "Construction points per second");
                            }
                            stat(ui, "Pop", ud.pop.to_string(), "Population used");
                            if us.kills > 0 {
                                stat(ui, "Kills", us.kills.to_string(), "Enemies defeated");
                            }
                        });
                    });
                    if let Some(a) = &ud.attack {
                        if !a.bonus_vs.is_empty() {
                            let b: Vec<String> = a.bonus_vs.iter().map(|(c, k)| format!("×{k} vs {}", describe::armor_name(*c))).collect();
                            ui.label(RichText::new(b.join(", ")).color(pal::GREEN).size(12.0));
                        }
                    }
                    if e.owner == s.viewer {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(describe::order(defs, w, &us.order)).color(pal::TEXT));
                            if !us.queue.is_empty() {
                                ui.label(RichText::new(format!("(+{} queued)", us.queue.len())).color(pal::TEXT_DIM).small());
                            }
                            ui.label(RichText::new(format!("· {}", describe::stance_name(us.stance))).color(pal::TEXT_DIM)).on_hover_text(describe::stance_desc(us.stance));
                        });
                    }
                    if !ud.abilities.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for a in &ud.abilities {
                                let (name, desc, cd) = describe::ability(a);
                                let ready = cd.is_none() || us.ability_cooldown <= 0.0;
                                let txt = match cd {
                                    Some(_) if !ready => format!("{name} ({})", style::fmt_secs(us.ability_cooldown)),
                                    Some(_) => format!("{name} — ready"),
                                    None => name.clone(),
                                };
                                egui::Frame::new().fill(pal::INSET).corner_radius(3).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                                    ui.label(RichText::new(txt).size(12.0).color(if ready { pal::GOLD } else { pal::TEXT_DIM }));
                                })
                                .response
                                .on_hover_text(desc);
                            }
                        });
                    }
                    if us.hostile_time > 0.0 {
                        ui.label(RichText::new("In hostile territory — suffering attrition").color(pal::AMBER).small());
                    }
                }
                EntityKind::Building(bt) => {
                    let bd = defs.building(bt);
                    let bs = e.b();
                    ui.horizontal(|ui| {
                        let title = if bd.is_city && !bs.name.is_empty() { bs.name.clone() } else { bd.name.clone() };
                        ui.label(RichText::new(title).size(19.0).color(pal::GOLD));
                        if bs.is_capital {
                            style::icon(ui, 13.0, |p, r| style::paint_star(p, r, pal::GOLD));
                            ui.label(RichText::new("Capital").color(pal::GOLD).size(12.0));
                        }
                    });
                    let sub = if bd.is_city { format!("{} · {}", bd.name, describe::category_name(bd.category)) } else { describe::category_name(bd.category).to_string() };
                    ui.label(RichText::new(sub).color(pal::TEXT_DIM).size(12.0));
                    ui.label(RichText::new(owner).color(oc).size(12.0));
                    ui.add_space(2.0);
                    // worker and garrison counts of rival buildings are hidden information
                    let friendly = w.is_friendly(s.viewer, e.owner);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(g) = bd.gather.as_ref().filter(|_| friendly && bs.constructed) {
                            // live workers only (members whose order still targets this building)
                            let n = economy::worker_count(w, id);
                            if let Some(r) = g.resource {
                                style::res_icon(ui, r, 16.0);
                            }
                            let txt = if g.max_workers > 0 { format!("Workers {n}/{}", g.max_workers) } else { format!("Workers {n}") };
                            ui.label(txt).on_hover_text("Assign workers by right-clicking this building with civilians selected");
                            let eff = economy::building_efficiency(defs, w, id);
                            if eff < 0.999 {
                                ui.label(RichText::new(format!("{:.0}% efficiency", eff * 100.0)).color(pal::AMBER)).on_hover_text("Lumber camps need forest within their work radius");
                            }
                            ui.add_space(6.0);
                        }
                        let gcap = w.building_type_stat(defs, e.owner, bt, BuildingStat::Garrison);
                        if gcap >= 1.0 && friendly {
                            ui.label(format!("Garrison {}/{:.0}", bs.garrison.len(), gcap)).on_hover_text("Alt + right-click with units selected to garrison. Garrisoned units add arrows.");
                            ui.add_space(6.0);
                        }
                        if bd.attack.is_some() {
                            let d = w.building_type_stat(defs, e.owner, bt, BuildingStat::Damage);
                            let r = w.building_type_stat(defs, e.owner, bt, BuildingStat::Range);
                            ui.label(format!("Attack {d:.0} · Range {r:.0}"));
                            ui.add_space(6.0);
                        }
                        let infl = w.building_type_stat(defs, e.owner, bt, BuildingStat::Influence);
                        if infl > 0.0 {
                            ui.label(RichText::new(format!("Territory {infl:.0}")).color(pal::TEXT_DIM)).on_hover_text("Influence radius in tiles");
                        }
                        let armor = w.building_type_stat(defs, e.owner, bt, BuildingStat::Armor);
                        if armor > 0.0 {
                            ui.label(RichText::new(format!("Armor {:.0}%", armor * 100.0)).color(pal::TEXT_DIM));
                        }
                    });
                    if let Some((who, t)) = bs.capture {
                        let pn = w.players.get(who as usize).map_or("?".into(), |p| p.name.clone());
                        ui.label(RichText::new(format!("Being captured by {pn}: {:.0}%", (t / defs.rules.capture_time.max(0.1) * 100.0).min(100.0))).color(pal::RED));
                    }
                    if bs.disabled > 0.0 {
                        ui.label(RichText::new(format!("Sabotaged — production halted for {}", style::fmt_secs(bs.disabled))).color(pal::RED));
                    }
                    if e.owner == s.viewer && bs.constructed && !s.spectating() {
                        cancel = queue_row(ui, w, defs, e);
                    } else if !bs.constructed {
                        ui.label(RichText::new(format!("Under construction — {:.0}%", bs.build_progress * 100.0)).color(pal::BLUE));
                    }
                }
            }
        });
    });
    if let Some(i) = cancel {
        s.game.command(s.viewer, Command::CancelQueue { building: id, index: i });
    }
}

/// Seconds a queue item takes (`production::item_time`; items that can no longer
/// complete count as instant so their bars and timers stay finite).
pub fn item_time(defs: &Defs, w: &World, owner: PlayerId, item: &ProdItem) -> f32 {
    production::item_time(defs, w, owner, *item).unwrap_or(0.0).max(0.01)
}

pub fn item_name(defs: &Defs, w: &World, owner: PlayerId, item: &ProdItem) -> String {
    match item {
        ProdItem::Train(line) => w.player(owner).line_unit(defs, *line).map_or_else(|| defs.line(*line).name.clone(), |u| defs.unit(u).name.clone()),
        ProdItem::Research(t) => defs.tech(*t).name.clone(),
        ProdItem::AdvanceEra => {
            let next = w.player(owner).era as usize + 1;
            format!("Advance to the {}", defs.eras.get(next).map_or("next era", |e| e.name.as_str()))
        }
    }
}

pub fn paint_item(p: &egui::Painter, r: Rect, defs: &Defs, w: &World, owner: PlayerId, item: &ProdItem) {
    match item {
        ProdItem::Train(line) => {
            let class = w.player(owner).line_unit(defs, *line).map_or(defs.line(*line).class, |u| defs.unit(u).class);
            style::paint_unit_glyph(p, r, class, pal::TEXT);
        }
        ProdItem::Research(t) => {
            let g = if defs.tech(*t).upgrade_to.is_some() { CmdGlyph::Upgrade } else { CmdGlyph::Research };
            style::paint_cmd_glyph(p, r, g, pal::TEXT);
        }
        ProdItem::AdvanceEra => style::paint_cmd_glyph(p, r, CmdGlyph::Era, pal::TEXT),
    }
}

/// Production queue slots; returns an index to cancel if one was clicked.
fn queue_row(ui: &mut Ui, w: &World, defs: &Defs, e: &Entity) -> Option<usize> {
    let bs = e.b();
    let mut cancel = None;
    if bs.queue.is_empty() {
        if !defs.building_trains[e.building_type().unwrap().idx()].is_empty() || !defs.building_techs[e.building_type().unwrap().idx()].is_empty() {
            ui.label(RichText::new("Production queue empty").color(pal::TEXT_FAINT).size(12.0));
        }
        return None;
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (i, item) in bs.queue.iter().enumerate() {
            let size = if i == 0 { 40.0 } else { 32.0 };
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
            let p = ui.painter();
            p.rect(r, CornerRadius::same(3), if resp.hovered() { pal::BUTTON_HOVER } else { pal::BUTTON }, Stroke::new(1.0, if i == 0 { pal::BRONZE } else { pal::BRONZE_DARK }), StrokeKind::Inside);
            paint_item(p, r.shrink(size * 0.18), defs, w, e.owner, item);
            let total = item_time(defs, w, e.owner, item);
            if i == 0 {
                let frac = production::queue_progress(defs, w, e.id);
                let br = Rect::from_min_max(Pos2::new(r.left() + 2.0, r.bottom() - 5.0), Pos2::new(r.right() - 2.0, r.bottom() - 2.0));
                style::paint_bar(p, br, frac, pal::GOLD, None);
            }
            if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(3), Color32::from_rgba_unmultiplied(160, 40, 30, 60));
                p.text(r.right_top() + Vec2::new(-5.0, 6.0), Align2::CENTER_CENTER, "×", FontId::proportional(12.0), pal::RED);
            }
            let name = item_name(defs, w, e.owner, item);
            let remain = if i == 0 { total - bs.prod_progress } else { total };
            let resp = resp.on_hover_text(format!("{name}\n{} remaining\nClick to cancel (refunded)", style::fmt_secs(remain)));
            if resp.clicked() || resp.secondary_clicked() {
                cancel = Some(i);
            }
        }
        if let Some(front) = bs.queue.front() {
            let total = item_time(defs, w, e.owner, front);
            ui.label(RichText::new(format!("{} · {}", item_name(defs, w, e.owner, front), style::fmt_secs(total - bs.prod_progress))).size(12.0).color(pal::TEXT_DIM));
        }
    });
    cancel
}

fn multi(ui: &mut Ui, s: &mut Session, defs: &Defs, sel: &[EntityId]) {
    let w = &s.game.world;
    // group by entity kind, preserving first-seen order
    let mut groups: Vec<(EntityKind, Vec<EntityId>, f32, f32)> = Vec::new();
    for id in sel {
        let Some(e) = w.entities.get(*id) else { continue };
        let max = w.max_hp(defs, e);
        match groups.iter_mut().find(|g| g.0 == e.kind) {
            Some(g) => {
                g.1.push(*id);
                g.2 += e.hp;
                g.3 += max;
            }
            None => groups.push((e.kind, vec![*id], e.hp, max)),
        }
    }
    let total_hp: f32 = groups.iter().map(|g| g.2).sum();
    let total_max: f32 = groups.iter().map(|g| g.3).sum::<f32>().max(1.0);
    let pc = sel.first().and_then(|id| w.entities.get(*id)).map_or(Color32::GRAY, |e| if e.owner == NEUTRAL { Color32::GRAY } else { style::player_color(w.player(e.owner).color) });
    let mut narrow: Option<(EntityKind, bool)> = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} selected", sel.len())).size(16.0).color(pal::GOLD));
        ui.add_space(8.0);
        style::bar(ui, total_hp / total_max, Vec2::new(160.0, 12.0), style::hp_color(total_hp / total_max), Some(format!("{:.0}%", total_hp / total_max * 100.0)));
        let mil = sel.iter().filter(|id| w.entities.get(**id).is_some_and(|e| crate::input::is_military(defs, e))).count();
        if mil > 0 {
            ui.label(RichText::new(format!("{mil} military")).color(pal::TEXT_DIM).size(12.0));
        }
    });
    ui.add_space(4.0);
    egui::ScrollArea::vertical().max_height(140.0).auto_shrink([false, true]).show(ui, |ui| ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for (kind, ids, hp, max) in &groups {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(48.0, 56.0), Sense::click());
            let p = ui.painter();
            let hov = resp.hovered();
            p.rect(r, CornerRadius::same(3), if hov { pal::BUTTON_HOVER } else { pal::BUTTON }, Stroke::new(1.0, if hov { pal::GOLD } else { style::mul(pc, 0.7) }), StrokeKind::Inside);
            let gr = Rect::from_min_size(r.min + Vec2::new(7.0, 4.0), Vec2::splat(34.0));
            let name = match kind {
                EntityKind::Unit(u) => {
                    style::paint_unit_glyph(p, gr, defs.unit(*u).class, pal::TEXT);
                    defs.unit(*u).name.clone()
                }
                EntityKind::Building(b) => {
                    style::paint_building_glyph(p, gr, defs.building(*b), pal::TEXT);
                    defs.building(*b).name.clone()
                }
            };
            let frac = hp / max.max(1.0);
            let br = Rect::from_min_max(Pos2::new(r.left() + 4.0, r.bottom() - 9.0), Pos2::new(r.right() - 4.0, r.bottom() - 5.0));
            style::paint_bar(p, br, frac, style::hp_color(frac), None);
            if ids.len() > 1 {
                let badge = Rect::from_min_size(Pos2::new(r.right() - 20.0, r.top() + 2.0), Vec2::new(18.0, 14.0));
                p.rect_filled(badge, CornerRadius::same(4), Color32::from_black_alpha(200));
                p.text(badge.center(), Align2::CENTER_CENTER, ids.len().to_string(), FontId::proportional(11.0), pal::GOLD);
            }
            let resp = resp.on_hover_text(format!("{name} ×{}\nClick: select only these · Shift-click: remove from selection", ids.len()));
            if resp.clicked() {
                narrow = Some((*kind, ui.input(|i| i.modifiers.shift)));
            }
        }
    }));
    if let Some((kind, remove)) = narrow {
        let w = &s.game.world;
        let ids: Vec<EntityId> = s.selection.iter().copied().filter(|id| w.entities.get(*id).is_some_and(|e| (e.kind == kind) != remove)).collect();
        crate::input::set_selection(s, ids);
    }
}
