//! In-game windows: technology overview (T), players & scores (Tab),
//! government choice (Capitol) and the market trading panel.

use super::describe;
use super::style::{self, pal};
use crate::client::Session;
use egui::{Align2, RichText, Sense, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::economy::{self, Market};
use sovereign_sim::systems::production;

pub fn draw(ctx: &egui::Context, s: &mut Session, defs: &Defs) {
    if s.hud.show_tech {
        let mut open = true;
        tech_overview(ctx, s, defs, &mut open);
        s.hud.show_tech = open;
    }
    if s.hud.show_scores {
        let mut open = true;
        scores(ctx, s, defs, &mut open);
        s.hud.show_scores = open;
    }
    if s.hud.gov_dialog {
        let mut open = true;
        government(ctx, s, defs, &mut open);
        s.hud.gov_dialog = open;
    }
    if s.hud.market_open {
        let mut open = true;
        market(ctx, s, defs, &mut open);
        s.hud.market_open = open;
    }
}

fn title(t: &str) -> RichText {
    RichText::new(t).color(pal::GOLD).size(17.0)
}

#[derive(PartialEq)]
enum TechState {
    Done,
    Researching,
    Available,
    Locked(String),
}

fn tech_state(defs: &Defs, w: &World, viewer: PlayerId, t: TechId) -> TechState {
    let p = w.player(viewer);
    if p.has_tech(t) {
        TechState::Done
    } else if p.researching.get(t.idx()).copied().unwrap_or(false) {
        TechState::Researching
    } else {
        // the simulation's own reason (era, prerequisites, line availability)
        match production::tech_status(defs, w, viewer, t) {
            Ok(()) => TechState::Available,
            Err(e) => TechState::Locked(e),
        }
    }
}

fn tech_overview(ctx: &egui::Context, s: &mut Session, defs: &Defs, open: &mut bool) {
    let w = &s.game.world;
    let viewer = s.viewer;
    let p = w.player(viewer);
    egui::Window::new(title("Technology"))
        .id(egui::Id::unique("tech-window"))
        .open(open)
        .collapsible(false)
        .default_size([700.0, 480.0])
        .max_width(760.0)
        .max_height((ctx.content_rect().height() - 300.0).max(220.0))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
        .show(ctx, |ui| {
            // eras strip
            ui.horizontal_wrapped(|ui| {
                for (i, e) in defs.eras.iter().enumerate() {
                    let cur = i == p.era as usize;
                    let past = i < p.era as usize;
                    let col = if cur {
                        pal::GOLD
                    } else if past {
                        pal::TEXT_DIM
                    } else {
                        pal::TEXT_FAINT
                    };
                    let txt = RichText::new(format!("{} {}", style::roman(i as u8 + 1), e.name)).color(col);
                    ui.add(egui::Label::new(if cur { txt.strong() } else { txt }).extend());
                    if i + 1 < defs.eras.len() {
                        ui.label(RichText::new("›").color(pal::BRONZE_DIM));
                    }
                }
            });
            ui.add_space(4.0);
            // research tracks
            ui.horizontal(|ui| {
                for tr in Track::ALL {
                    let lvl = p.track_level(defs, tr);
                    let max = defs.techs.iter().filter(|t| t.track == Some(tr)).map(|t| t.level).max().unwrap_or(7).max(1);
                    style::inset_frame().show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(140.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(describe::track_name(tr)).color(pal::BRONZE).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{lvl}/{max}")).small().color(pal::TEXT_DIM));
                                });
                            });
                            style::bar(ui, lvl as f32 / max as f32, Vec2::new(140.0, 8.0), pal::GOLD, None);
                        });
                    });
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{} techs researched (unit upgrades excluded)", p.non_upgrade_techs(defs))).color(pal::TEXT_DIM));
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (bi, bd) in defs.buildings.iter().enumerate() {
                    let techs = &defs.building_techs[bi];
                    // show each tech once, at its home building
                    let own: Vec<TechId> = techs.iter().copied().filter(|t| defs.tech_building[t.idx()].idx() == bi).collect();
                    if own.is_empty() {
                        continue;
                    }
                    let done = own.iter().filter(|t| p.has_tech(**t)).count();
                    egui::CollapsingHeader::new(RichText::new(format!("{}  ({done}/{})", bd.name, own.len())).color(pal::TEXT).strong())
                        .id_salt(("tech-bld", bi))
                        .default_open(own.len() <= 12)
                        .show(ui, |ui| {
                            egui::Grid::new(("tech-grid", bi)).num_columns(4).striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                                for t in own {
                                    let td = defs.tech(t);
                                    let st = tech_state(defs, w, viewer, t);
                                    style::icon(ui, 14.0, |p, r| match &st {
                                        TechState::Done => style::paint_check(p, r, pal::GREEN),
                                        TechState::Researching => {
                                            p.circle_stroke(r.center(), r.width() * 0.38, egui::Stroke::new(2.0, pal::GOLD));
                                            p.circle_filled(r.center(), r.width() * 0.16, pal::GOLD);
                                        }
                                        TechState::Available => {
                                            p.circle_stroke(r.center(), r.width() * 0.36, egui::Stroke::new(1.5, pal::TEXT));
                                        }
                                        TechState::Locked(_) => style::paint_lock(p, r, pal::TEXT_FAINT),
                                    });
                                    let name = ui.label(RichText::new(&td.name).color(if matches!(st, TechState::Locked(_)) { pal::TEXT_DIM } else { pal::TEXT }));
                                    name.on_hover_ui(|ui| {
                                        ui.label(RichText::new(&td.name).color(pal::GOLD).strong());
                                        if !td.desc.is_empty() {
                                            ui.label(&td.desc);
                                        }
                                        for e in &td.effects {
                                            ui.label(RichText::new(describe::effect(defs, e)).color(pal::GREEN));
                                        }
                                        ui.label(RichText::new(format!("Research time {}", style::fmt_secs(w.tech_time(defs, viewer, t)))).color(pal::TEXT_DIM));
                                    });
                                    ui.horizontal(|ui| style::cost_row(ui, &w.tech_cost(defs, viewer, t), Some(&p.res)));
                                    let status = match st {
                                        TechState::Done => RichText::new("Researched").color(pal::GREEN),
                                        TechState::Researching => RichText::new("In progress").color(pal::GOLD),
                                        TechState::Available => RichText::new("Available").color(pal::TEXT),
                                        TechState::Locked(r) => RichText::new(r).color(pal::TEXT_FAINT),
                                    };
                                    ui.label(status.size(12.0));
                                    ui.end_row();
                                }
                            });
                        });
                }
            });
        });
}

fn scores(ctx: &egui::Context, s: &mut Session, defs: &Defs, open: &mut bool) {
    let w = &s.game.world;
    egui::Window::new(title("Players"))
        .id(egui::Id::unique("scores-window"))
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 60.0))
        .show(ctx, |ui| {
            egui::Grid::new("scores-grid").num_columns(9).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                for h in ["", "Player", "Nation", "Team", "Era", "Score", "Territory", "Military", "Status"] {
                    ui.label(RichText::new(h).color(pal::BRONZE).small().strong());
                }
                ui.end_row();
                let mut order: Vec<&PlayerState> = w.players.iter().filter(|p| !matches!(p.controller, Controller::None)).collect();
                order.sort_by(|a, b| b.score.total_cmp(&a.score));
                for p in order {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().rect_filled(r, 3.0, style::player_color(p.color));
                    let me = p.id == s.viewer;
                    let name = RichText::new(&p.name).color(if me { pal::GOLD } else { pal::TEXT });
                    ui.label(if me { name.strong() } else { name });
                    ui.label(defs.nations.get(p.nation.idx()).map_or("?", |n| n.name.as_str()));
                    ui.label(format!("{}", p.team + 1));
                    ui.label(defs.eras.get(p.era as usize).map_or("?", |e| e.name.as_str()));
                    ui.label(RichText::new(format!("{:.0}", p.score)).strong());
                    ui.label(format!("{:.0}%", p.territory_frac * 100.0));
                    // army sizes of rivals are hidden information
                    if w.is_friendly(s.viewer, p.id) || w.player(s.viewer).is_ai() {
                        let mil = w.owned(p.id).filter(|e| crate::input::is_military(defs, e)).count();
                        ui.label(mil.to_string());
                    } else {
                        ui.label(RichText::new("?").color(pal::TEXT_FAINT)).on_hover_text("Enemy army size is unknown");
                    }
                    let status = if !p.alive {
                        RichText::new("Eliminated").color(pal::RED)
                    } else {
                        match p.controller {
                            Controller::Human => RichText::new("Human").color(pal::TEXT_DIM),
                            Controller::Ai { difficulty, personality } => RichText::new(format!("AI · {} {}", difficulty.name(), personality.name())).color(pal::TEXT_DIM),
                            Controller::None => RichText::new("—"),
                        }
                    };
                    ui.label(status);
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            let v = &w.setup.victory;
            let mut conds = Vec::new();
            if v.conquest {
                conds.push("Conquest".to_string());
            }
            if let Some(f) = v.territory_frac {
                conds.push(format!("Territory {:.0}% for {}", f * 100.0, style::fmt_secs(v.territory_hold)));
            }
            if let Some(wp) = v.wonder_points {
                conds.push(format!("Wonders {wp} pts"));
            }
            if let Some(t) = v.time_limit {
                conds.push(format!("Time limit {}", style::fmt_secs(t)));
            }
            ui.label(RichText::new(format!("Victory: {}", conds.join(" · "))).color(pal::TEXT_DIM).small());
        });
}

fn government(ctx: &egui::Context, s: &mut Session, defs: &Defs, open: &mut bool) {
    let viewer = s.viewer;
    let mut choose: Option<GovernmentId> = None;
    {
        let w = &s.game.world;
        let p = w.player(viewer);
        let max_tier = defs.governments.iter().map(|g| g.tier).max().unwrap_or(0);
        let has_seat = production::government_seat(defs, w, viewer).is_some();
        let seat_name = defs.buildings.iter().find(|b| b.government_seat).map_or("government seat", |b| b.name.as_str());
        egui::Window::new(title("Choose a Government"))
            .id(egui::Id::unique("gov-window"))
            .open(open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(RichText::new("Adopting a government replaces the current one and grants its leader. Civic research unlocks higher tiers.").color(pal::TEXT_DIM));
                if !has_seat {
                    ui.label(RichText::new(format!("Requires a completed {seat_name}.")).color(pal::RED));
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 170.0).max(200.0)).show(ui, |ui| {
                    for tier in 1..=max_tier.max(1) {
                        let unlocked = tier <= p.mods.gov_tier;
                        style::heading(ui, &format!("Tier {}{}", style::roman(tier), if unlocked { "" } else { "  — locked" }));
                        ui.horizontal_top(|ui| {
                            for (gi, g) in defs.governments.iter().enumerate().filter(|(_, g)| g.tier == tier) {
                                let gid = GovernmentId(gi as u16);
                                let current = p.government == Some(gid);
                                style::inset_frame().show(ui, |ui| {
                                    // the cards sit in a horizontal row; their contents stack vertically
                                    ui.vertical(|ui| {
                                        ui.set_width(250.0);
                                        ui.label(RichText::new(&g.name).size(16.0).color(if unlocked { pal::GOLD } else { pal::TEXT_DIM }));
                                        if !g.desc.is_empty() {
                                            ui.label(RichText::new(&g.desc).color(pal::TEXT));
                                        }
                                        for e in &g.effects {
                                            ui.label(RichText::new(format!("• {}", describe::effect(defs, e))).color(pal::GREEN));
                                        }
                                        if let Some(u) = defs.unit_id(&g.leader) {
                                            let ud = defs.unit(u);
                                            ui.label(RichText::new(format!("Leader: {}", ud.name)).color(pal::BRONZE));
                                            for a in &ud.abilities {
                                                let (n, d, _) = describe::ability(a);
                                                ui.label(RichText::new(format!("{n}: {d}")).small().color(pal::TEXT_DIM));
                                            }
                                        }
                                        ui.add_space(4.0);
                                        let label = if current { "Current government" } else { "Adopt" };
                                        let why = if current {
                                            None
                                        } else if !unlocked {
                                            Some(format!("Requires Civic research (tier {tier})"))
                                        } else if !has_seat {
                                            Some(format!("Requires a completed {seat_name}"))
                                        } else {
                                            None
                                        };
                                        let btn = ui.add_enabled(!current && why.is_none(), egui::Button::new(label));
                                        crate::ui::style::tag(ui.ctx(), &format!("gov-adopt:{}", g.id), btn.rect);
                                        let btn = match why {
                                            Some(w) => btn.on_disabled_hover_text(w),
                                            None => btn,
                                        };
                                        if btn.clicked() {
                                            choose = Some(gid);
                                        }
                                    });
                                });
                            }
                        });
                    }
                });
            });
    }
    if let Some(g) = choose {
        s.game.command(viewer, Command::ChooseGovernment { government: g });
        *open = false;
    }
}

fn market(ctx: &egui::Context, s: &mut Session, defs: &Defs, open: &mut bool) {
    let viewer = s.viewer;
    let mut cmd: Option<Command> = None;
    {
        let w = &s.game.world;
        let p = w.player(viewer);
        let lot = economy::LOT;
        let can_trade = economy::has_market(defs, w, viewer);
        egui::Window::new(title("Market"))
            .id(egui::Id::unique("market-window"))
            .open(open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-300.0, -220.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    style::res_icon(ui, Resource::Gold, 18.0);
                    ui.label(RichText::new(format!("{:.0} Gold", p.res.gold)).strong());
                });
                ui.label(RichText::new(format!("Trade in lots of {lot:.0}. Prices rise as you buy and fall as you sell.")).small().color(pal::TEXT_DIM));
                if !can_trade {
                    ui.label(RichText::new("Requires a completed Market.").color(pal::RED));
                }
                ui.add_space(4.0);
                egui::Grid::new("market-grid").num_columns(5).spacing([12.0, 6.0]).show(ui, |ui| {
                    for h in ["", "Stock", &format!("Buy {lot:.0}"), &format!("Sell {lot:.0}"), ""] {
                        ui.label(RichText::new(h).small().color(pal::BRONZE));
                    }
                    ui.end_row();
                    for r in Resource::ALL.into_iter().filter(|r| Market::tradeable(*r)) {
                        ui.horizontal(|ui| {
                            style::res_icon(ui, r, 18.0);
                            ui.label(r.name());
                        });
                        ui.label(format!("{:.0}", p.res[r]));
                        // what `market_buy` / `market_sell` would actually charge and pay
                        // (nation and wonder price bonuses included)
                        let buy = economy::market_quote_buy(defs, w, viewer, r, lot).unwrap_or(f32::INFINITY);
                        let sell = economy::market_quote_sell(defs, w, viewer, r, lot).unwrap_or(0.0);
                        let buy_ok = can_trade && p.res.gold + 1e-4 >= buy;
                        let b = ui.add_enabled(buy_ok, egui::Button::new(format!("{buy:.0} g")));
                        style::tag(ui.ctx(), &format!("market-buy:{}", r.name()), b.rect);
                        let b = if buy_ok { b.on_hover_text(format!("Buy {lot:.0} {} for {buy:.0} Gold", r.name())) } else { b.on_disabled_hover_text(if can_trade { format!("Need {buy:.0} Gold") } else { "Requires a completed Market".into() }) };
                        if b.clicked() {
                            cmd = Some(Command::MarketBuy { res: r, amount: lot });
                        }
                        let sell_ok = can_trade && p.res[r] + 1e-4 >= lot;
                        let b = ui.add_enabled(sell_ok, egui::Button::new(format!("{sell:.0} g")));
                        style::tag(ui.ctx(), &format!("market-sell:{}", r.name()), b.rect);
                        let b = if sell_ok { b.on_hover_text(format!("Sell {lot:.0} {} for {sell:.0} Gold", r.name())) } else { b.on_disabled_hover_text(if can_trade { format!("Need {lot:.0} {}", r.name()) } else { "Requires a completed Market".into() }) };
                        if b.clicked() {
                            cmd = Some(Command::MarketSell { res: r, amount: lot });
                        }
                        // price trend relative to the base the market recovers toward
                        let base = if w.market.base[r] > 0.0 { w.market.base[r] } else { defs.rules.market_base_price.max(1.0) };
                        let rel = w.market.buy_price(r) / base;
                        let trend = if rel > 1.1 {
                            RichText::new("▲ high").color(pal::RED)
                        } else if rel < 0.9 {
                            RichText::new("▼ low").color(pal::GREEN)
                        } else {
                            RichText::new("— fair").color(pal::TEXT_DIM)
                        };
                        ui.label(trend.small()).on_hover_text(format!("Market price {:.0} (sale {:.0}); recovers toward {base:.0}", w.market.buy_price(r), w.market.sell_price(r)));
                        ui.end_row();
                    }
                });
            });
    }
    if let Some(c) = cmd {
        crate::audio::cue(crate::audio::Cue::Coins);
        s.game.command(viewer, c);
    }
}
