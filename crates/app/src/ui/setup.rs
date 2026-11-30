//! Skirmish setup: map, player slots (name, nation, team, colour, controller),
//! starting conditions and victory settings.

use super::describe;
use super::style::{self, pal};
use egui::{Align2, Color32, ComboBox, CornerRadius, Id, Order, Pos2, RichText, Sense, Stroke, StrokeKind, Vec2};
use sovereign_sim::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotKind {
    Human,
    Ai,
    Closed,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub name: String,
    /// Nation id; None = random.
    pub nation: Option<String>,
    pub team: u8,
    pub color: usize,
    pub kind: SlotKind,
    pub difficulty: Difficulty,
    pub personality: Personality,
}

pub struct SetupScreen {
    pub setup: MatchSetup,
    pub slots: Vec<Slot>,
    territory_on: bool,
    territory_pct: f32,
    territory_hold_min: f32,
    wonder_on: bool,
    wonder_pts: u32,
    time_on: bool,
    time_min: f32,
}

pub enum SetupAction {
    Back,
    Start(MatchSetup, PlayerId),
}

const AI_NAMES: [&str; 8] = ["You", "Aldren", "Corvina", "Thessaly", "Morrow", "Ishvane", "Petrel", "Ouro"];
/// Name stem for slots left unnamed (or a computer slot still called "You").
const SPARE_NAME: &str = "Sovereign";

/// Short description of each map type (local text; the map generator owns the rules).
pub fn map_desc(k: MapKind) -> &'static str {
    match k {
        MapKind::Continental => "One large landmass with scattered lakes and forests. A balanced land war.",
        MapKind::Highlands => "Rugged hills and mountain passes. Chokepoints favour defenders.",
        MapKind::Islands => "Each nation starts on its own island. Navies decide the war.",
        MapKind::Lakes => "Wide land broken by great inland lakes. Fishing and short sea lanes.",
        MapKind::Steppe => "Open grassland with little timber. Cavalry country.",
        MapKind::Desert => "Arid dunes with rich ore and oil, scarce forests and few oases.",
        MapKind::Tundra => "Frozen north: snowfields, sparse forest and slow going.",
        MapKind::Archipelago => "Dozens of small islands. Expansion means boats.",
        MapKind::Peninsula => "A long coast-hugging landmass with a shared sea.",
        MapKind::Rivers => "Fertile valleys divided by rivers crossable at fords.",
    }
}

impl SetupScreen {
    pub fn new(defs: &Defs) -> SetupScreen {
        let _ = defs;
        let setup = MatchSetup { map_size: MapSize::Medium, ..Default::default() };
        let slots = (0..MAX_PLAYERS)
            .map(|i| Slot {
                name: AI_NAMES[i].to_string(),
                nation: None,
                team: i as u8,
                color: i,
                kind: match i {
                    0 => SlotKind::Human,
                    1 => SlotKind::Ai,
                    _ => SlotKind::Closed,
                },
                difficulty: Difficulty::Moderate,
                personality: Personality::Balanced,
            })
            .collect();
        let v = &setup.victory;
        SetupScreen {
            territory_on: v.territory_frac.is_some(),
            territory_pct: v.territory_frac.unwrap_or(0.7) * 100.0,
            territory_hold_min: v.territory_hold / 60.0,
            wonder_on: v.wonder_points.is_some(),
            wonder_pts: v.wonder_points.unwrap_or(80),
            time_on: v.time_limit.is_some(),
            time_min: v.time_limit.unwrap_or(3600.0) / 60.0,
            setup,
            slots,
        }
    }

    fn build(&self) -> Result<(MatchSetup, PlayerId), String> {
        let mut setup = self.setup.clone();
        setup.players.clear();
        let mut viewer: Option<PlayerId> = None;
        for s in self.slots.iter().filter(|s| s.kind != SlotKind::Closed) {
            let controller = match s.kind {
                SlotKind::Human => {
                    viewer.get_or_insert(setup.players.len() as PlayerId);
                    Controller::Human
                }
                _ => Controller::Ai { difficulty: s.difficulty, personality: s.personality },
            };
            // a computer slot keeps no default "You" (e.g. after switching slot 1 to Computer to spectate)
            let name = s.name.trim();
            let name = if name.is_empty() || (s.kind != SlotKind::Human && name == AI_NAMES[0]) { format!("{} {}", SPARE_NAME, setup.players.len() + 1) } else { name.to_string() };
            setup.players.push(PlayerSetup {
                name,
                nation: s.nation.clone(),
                team: s.team,
                color: PLAYER_COLORS[s.color % PLAYER_COLORS.len()],
                controller,
                ..Default::default()
            });
        }
        if setup.players.len() < 2 {
            return Err("At least two players are needed.".into());
        }
        let t0 = setup.players[0].team;
        if setup.players.iter().all(|p| p.team == t0) {
            return Err("Put at least one player on a different team.".into());
        }
        setup.victory.territory_frac = self.territory_on.then_some(self.territory_pct / 100.0);
        setup.victory.territory_hold = self.territory_hold_min * 60.0;
        setup.victory.wonder_points = self.wonder_on.then_some(self.wonder_pts);
        setup.victory.time_limit = self.time_on.then_some(self.time_min * 60.0);
        if !setup.victory.conquest && setup.victory.territory_frac.is_none() && setup.victory.wonder_points.is_none() && setup.victory.time_limit.is_none() {
            return Err("Enable at least one victory condition.".into());
        }
        // spectating when no human slot: watch player 0 with the map revealed
        if viewer.is_none() {
            setup.reveal_map = true;
        }
        Ok((setup, viewer.unwrap_or(0)))
    }

    pub fn show(&mut self, ctx: &egui::Context, defs: &Defs) -> Option<SetupAction> {
        super::menu::backdrop(ctx);
        let mut action = None;
        let r = ctx.content_rect();
        let width = (r.width() - 40.0).clamp(760.0, 1160.0);
        egui::Area::new(Id::unique("setup-screen")).order(Order::Middle).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(r.center().x, r.top() + 20.0)).show(ctx, |ui| {
            egui::Frame::new().fill(Color32::from_rgb(24, 20, 15)).stroke(Stroke::new(1.0, pal::BRONZE_DIM)).corner_radius(8).inner_margin(20).show(ui, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("New Skirmish").size(26.0).color(pal::GOLD));
                    ui.add_space(12.0);
                    ui.label(RichText::new("Configure the world and your rivals").color(pal::TEXT_DIM));
                });
                style::divider(ui, width);
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    let left_w = width * 0.64;
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        self.players_ui(ui, defs);
                    });
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.set_width(width - left_w - 18.0);
                        self.rules_ui(ui, defs);
                    });
                });
                ui.add_space(8.0);
                style::divider(ui, width);
                let built = self.build();
                ui.horizontal(|ui| {
                    if style::menu_button(ui, "Back", 160.0, true).clicked() {
                        action = Some(SetupAction::Back);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = built.is_ok();
                        if style::menu_button_primary(ui, "Start Game", 220.0, ok).clicked() {
                            if let Ok((s, v)) = &built {
                                action = Some(SetupAction::Start(s.clone(), *v));
                            }
                        }
                        if let Err(e) = &built {
                            ui.label(RichText::new(e).color(pal::RED));
                        } else if !self.slots.iter().any(|s| s.kind == SlotKind::Human) {
                            ui.label(RichText::new("No human player — you will spectate.").color(pal::AMBER));
                        }
                    });
                });
            });
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            action = Some(SetupAction::Back);
        }
        action
    }

    fn players_ui(&mut self, ui: &mut egui::Ui, defs: &Defs) {
        style::heading(ui, "Players");
        ui.add_space(2.0);
        let mut make_human: Option<usize> = None;
        egui::Grid::new("slots").num_columns(6).spacing([8.0, 6.0]).show(ui, |ui| {
            for h in ["", "Name", "Controller", "Nation", "Team", ""] {
                ui.label(RichText::new(h).small().color(pal::BRONZE));
            }
            ui.end_row();
            for (i, slot) in self.slots.iter_mut().enumerate() {
                let closed = slot.kind == SlotKind::Closed;
                // colour swatch with picker
                let col = PLAYER_COLORS[slot.color % PLAYER_COLORS.len()];
                let (sr, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
                ui.painter().rect(sr, CornerRadius::same(4), if closed { style::mul(style::player_color(col), 0.35) } else { style::player_color(col) }, Stroke::new(1.0, pal::BRONZE_DARK), StrokeKind::Inside);
                let resp = resp.on_hover_text("Click to change colour");
                egui::Popup::menu(&resp).show(|ui| {
                    ui.horizontal(|ui| {
                        for (ci, c) in PLAYER_COLORS.iter().enumerate() {
                            let (r, rr) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            ui.painter().rect(r, CornerRadius::same(4), style::player_color(*c), Stroke::new(if ci == slot.color { 2.0 } else { 1.0 }, if ci == slot.color { Color32::WHITE } else { pal::BRONZE_DARK }), StrokeKind::Inside);
                            if rr.clicked() {
                                slot.color = ci;
                                ui.close();
                            }
                        }
                    });
                });
                ui.add_enabled_ui(!closed, |ui| ui.add_sized([118.0, 22.0], egui::TextEdit::singleline(&mut slot.name).char_limit(20)));
                // controller
                ui.horizontal(|ui| {
                    let label = match slot.kind {
                        SlotKind::Human => "Human".to_string(),
                        SlotKind::Ai => "Computer".to_string(),
                        SlotKind::Closed => "Closed".to_string(),
                    };
                    ComboBox::from_id_salt(("ctrl", i)).width(96.0).selected_text(label).show_ui(ui, |ui| {
                        if ui.selectable_label(slot.kind == SlotKind::Human, "Human").clicked() {
                            make_human = Some(i);
                        }
                        ui.selectable_value(&mut slot.kind, SlotKind::Ai, "Computer");
                        ui.selectable_value(&mut slot.kind, SlotKind::Closed, "Closed");
                    });
                    if slot.kind == SlotKind::Ai {
                        ComboBox::from_id_salt(("diff", i)).width(84.0).selected_text(slot.difficulty.name()).show_ui(ui, |ui| {
                            for d in Difficulty::ALL {
                                ui.selectable_value(&mut slot.difficulty, d, d.name());
                            }
                        });
                        ComboBox::from_id_salt(("pers", i)).width(100.0).selected_text(slot.personality.name()).show_ui(ui, |ui| {
                            for p in Personality::ALL {
                                ui.selectable_value(&mut slot.personality, p, p.name()).on_hover_text(personality_desc(p));
                            }
                        });
                    }
                });
                // nation
                let nname = slot.nation.as_ref().and_then(|n| defs.nation_id(n)).map_or("Random".to_string(), |n| defs.nation(n).name.clone());
                ui.add_enabled_ui(!closed, |ui| {
                    let r = ComboBox::from_id_salt(("nation", i)).width(128.0).selected_text(nname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut slot.nation, None, "Random").on_hover_text("A nation picked at random when the match starts");
                        for n in &defs.nations {
                            let resp = ui.selectable_value(&mut slot.nation, Some(n.id.clone()), &n.name);
                            resp.on_hover_ui(|ui| nation_tooltip(ui, defs, n));
                        }
                    });
                    if let Some(n) = slot.nation.as_ref().and_then(|n| defs.nation_id(n)) {
                        r.response.on_hover_ui(|ui| nation_tooltip(ui, defs, defs.nation(n)));
                    }
                });
                ui.add_enabled_ui(!closed, |ui| {
                    ComboBox::from_id_salt(("team", i)).width(46.0).selected_text(format!("{}", slot.team + 1)).show_ui(ui, |ui| {
                        for t in 0..MAX_PLAYERS as u8 {
                            ui.selectable_value(&mut slot.team, t, format!("Team {}", t + 1));
                        }
                    });
                });
                ui.label("");
                ui.end_row();
            }
        });
        if let Some(h) = make_human {
            for (i, s) in self.slots.iter_mut().enumerate() {
                if i == h {
                    s.kind = SlotKind::Human;
                } else if s.kind == SlotKind::Human {
                    s.kind = SlotKind::Ai;
                }
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Free for all").on_hover_text("Every player on their own team").clicked() {
                for (i, s) in self.slots.iter_mut().enumerate() {
                    s.team = i as u8;
                }
            }
            if ui.button("Two teams").on_hover_text("Split open slots into two alternating teams").clicked() {
                for (k, s) in self.slots.iter_mut().filter(|s| s.kind != SlotKind::Closed).enumerate() {
                    s.team = (k % 2) as u8;
                }
            }
            if ui.button("Me vs. all").on_hover_text("All computer players allied against you").clicked() {
                for s in self.slots.iter_mut() {
                    s.team = if s.kind == SlotKind::Human { 0 } else { 1 };
                }
            }
            let open = self.slots.iter().filter(|s| s.kind != SlotKind::Closed).count();
            ui.label(RichText::new(format!("{open} players")).color(pal::TEXT_DIM));
        });
    }

    fn rules_ui(&mut self, ui: &mut egui::Ui, defs: &Defs) {
        let s = &mut self.setup;
        style::heading(ui, "Map");
        egui::Grid::new("map-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Type");
            ComboBox::from_id_salt("map-kind").width(170.0).selected_text(s.map_kind.name()).show_ui(ui, |ui| {
                for k in MapKind::ALL {
                    ui.selectable_value(&mut s.map_kind, k, k.name()).on_hover_text(map_desc(k));
                }
            });
            ui.end_row();
            ui.label("Size");
            ComboBox::from_id_salt("map-size").width(170.0).selected_text(format!("{} ({}²)", s.map_size.name(), s.map_size.tiles())).show_ui(ui, |ui| {
                for k in MapSize::ALL {
                    ui.selectable_value(&mut s.map_size, k, format!("{} ({}²)", k.name(), k.tiles()));
                }
            });
            ui.end_row();
            ui.label("Seed");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.seed).speed(1.0));
                if ui.button("Random").clicked() {
                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
                    s.seed = (t ^ (t >> 17)).wrapping_mul(0x9E37_79B9_7F4A_7C15) % 1_000_000;
                }
            });
            ui.end_row();
        });
        ui.label(RichText::new(map_desc(s.map_kind)).color(pal::TEXT_DIM).small());
        ui.add_space(6.0);
        style::heading(ui, "Start");
        egui::Grid::new("start-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Resources");
            let rn = |r: StartResources| match r {
                StartResources::Low => "Low",
                StartResources::Standard => "Standard",
                StartResources::High => "High",
                StartResources::Deathmatch => "Deathmatch",
            };
            ComboBox::from_id_salt("start-res").width(170.0).selected_text(rn(s.start_res)).show_ui(ui, |ui| {
                for (i, r) in [StartResources::Low, StartResources::Standard, StartResources::High, StartResources::Deathmatch].into_iter().enumerate() {
                    let tip = defs.rules.start_res.get(i).map(describe::res_list).unwrap_or_default();
                    ui.selectable_value(&mut s.start_res, r, rn(r)).on_hover_text(tip);
                }
            });
            ui.end_row();
            let era_name = |e: u8| defs.eras.get(e as usize).map_or("?".to_string(), |x| x.name.clone());
            ui.label("Start era");
            ComboBox::from_id_salt("start-era").width(170.0).selected_text(era_name(s.start_era)).show_ui(ui, |ui| {
                for e in 0..defs.era_count() {
                    ui.selectable_value(&mut s.start_era, e, era_name(e));
                }
            });
            ui.end_row();
            ui.label("End era");
            ComboBox::from_id_salt("end-era").width(170.0).selected_text(era_name(s.end_era)).show_ui(ui, |ui| {
                for e in 0..defs.era_count() {
                    ui.selectable_value(&mut s.end_era, e, era_name(e));
                }
            });
            ui.end_row();
            if s.end_era < s.start_era {
                s.end_era = s.start_era;
            }
            ui.label("Reveal map");
            ui.checkbox(&mut s.reveal_map, "").on_hover_text("No fog of war or unexplored territory");
            ui.end_row();
            ui.label("Attrition");
            ui.checkbox(&mut s.attrition, "").on_hover_text("Enemy military units lose health inside your borders");
            ui.end_row();
        });
        ui.add_space(6.0);
        style::heading(ui, "Victory");
        ui.checkbox(&mut s.victory.conquest, "Conquest").on_hover_text("Capture or destroy every enemy city");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.territory_on, "Territory");
            ui.add_enabled(self.territory_on, egui::DragValue::new(&mut self.territory_pct).range(30.0..=95.0).suffix("%").speed(1.0));
            ui.label("for");
            ui.add_enabled(self.territory_on, egui::DragValue::new(&mut self.territory_hold_min).range(1.0..=20.0).suffix(" min").speed(0.25));
        })
        .response
        .on_hover_text("Hold this share of all land territory for the given time");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.wonder_on, "Wonders");
            ui.add_enabled(self.wonder_on, egui::DragValue::new(&mut self.wonder_pts).range(10..=500).suffix(" pts").speed(1.0));
        })
        .response
        .on_hover_text("Accumulate wonder points from standing wonders");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.time_on, "Time limit");
            ui.add_enabled(self.time_on, egui::DragValue::new(&mut self.time_min).range(10.0..=240.0).suffix(" min").speed(1.0));
        })
        .response
        .on_hover_text("When time runs out the highest score wins");
    }
}

fn personality_desc(p: Personality) -> &'static str {
    match p {
        Personality::Balanced => "Adapts its plan to the situation.",
        Personality::Rusher => "Early aggression with cheap units.",
        Personality::Builder => "Economy, research and wonders first.",
        Personality::Expansionist => "Founds cities quickly and claims territory.",
        Personality::Admiral => "Builds a strong navy on water maps.",
    }
}

pub fn nation_tooltip(ui: &mut egui::Ui, defs: &Defs, n: &NationDef) {
    ui.set_max_width(330.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        ui.painter().rect_filled(r, 3.0, style::player_color(n.color));
        ui.label(RichText::new(&n.name).size(16.0).color(pal::GOLD));
    });
    if !n.desc.is_empty() {
        ui.label(RichText::new(&n.desc).color(pal::TEXT_DIM));
    }
    for p in &n.powers {
        ui.label(RichText::new(&p.name).color(pal::BRONZE).strong());
        if !p.desc.is_empty() {
            ui.label(&p.desc);
        }
        for e in &p.effects {
            ui.label(RichText::new(format!("• {}", describe::effect(defs, e))).color(pal::GREEN).small());
        }
    }
    if let Some(id) = defs.nation_id(&n.id) {
        let uniq = &defs.nation_uniques[id.idx()];
        if !uniq.is_empty() {
            ui.label(RichText::new("Unique units").color(pal::BRONZE).strong());
            for u in uniq {
                let ud = defs.unit(*u);
                let era = defs.eras.get(ud.era as usize).map_or("", |e| e.name.as_str());
                ui.label(RichText::new(format!("• {} — {} ({era})", ud.name, describe::class_name(ud.class))).small());
            }
        }
    }
}
