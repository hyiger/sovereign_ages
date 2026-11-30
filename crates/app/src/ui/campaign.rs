//! Grand Campaign screen (strategic map). Owned by the campaign module.
//!
//! Contract with the client:
//! * `CampaignScreen::new(defs, seed)` starts a new campaign (`new_with` takes a
//!   full `CampaignSetup`); `CampaignScreen::load(defs, &str)` resumes one.
//! * `show(ctx, defs)` draws the screen every frame and may return an action.
//!   Call it at the `Context` level (not inside `ctx.root_ui`); from inside a
//!   `Ui` use `show_ui(ui, defs)` instead.
//! * `CampaignAction::StartBattle { setup, viewer }`: start a real-time match with
//!   `setup` (call `sovereign_sim::campaign::apply_battle_scenario(&defs, &mut game.world)`
//!   right after `Game::new` so fortified cities and head starts are applied);
//!   the human plays `viewer`. When it ends, call
//!   `battle_finished(outcome.winning_team, human_team)` and show the campaign again.
//! * `CampaignAction::ExitToMenu`: leave; `save_string()` returns the campaign
//!   to persist (RON) when the player chose "Save & Exit".

use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use sovereign_sim::campaign::battle as cbattle;
use sovereign_sim::campaign::map::{self as cmap, ProvinceId, ProvinceTerrain};
use sovereign_sim::campaign::{
    era_name, militia, role_available, role_era, BattleReport, BattleSide, Campaign, CampaignSetup, CampaignStatus, Card, LogKind, MoveResult, Role, Troops,
    FORT_COST, HUMAN, MAX_CARDS_PER_BATTLE, MAX_FORT,
};
use sovereign_sim::prelude::*;
use std::collections::HashMap;

pub enum CampaignAction {
    /// Launch a real-time battle with this setup; the human plays `viewer`.
    StartBattle { setup: MatchSetup, viewer: PlayerId },
    ExitToMenu,
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

const SEA_TOP: Color32 = Color32::from_rgb(20, 44, 70);
const SEA_BOTTOM: Color32 = Color32::from_rgb(10, 25, 44);
const SEA_WAVE: Color32 = Color32::from_rgba_premultiplied(40, 70, 100, 110);
const SHALLOW: Color32 = Color32::from_rgba_premultiplied(38, 74, 98, 120);
const SHALLOW_INNER: Color32 = Color32::from_rgba_premultiplied(70, 120, 140, 150);
const PARCHMENT: Color32 = Color32::from_rgb(208, 194, 160);
const BORDER: Color32 = Color32::from_rgb(34, 28, 22);
const COAST: Color32 = Color32::from_rgb(52, 44, 32);
const GOLD: Color32 = Color32::from_rgb(236, 196, 84);
const LABEL: Color32 = Color32::from_rgb(250, 242, 222);
const ATTACK: Color32 = Color32::from_rgb(232, 84, 60);
const MARCH: Color32 = Color32::from_rgb(120, 220, 120);
const DIM: Color32 = Color32::from_rgb(150, 150, 160);

/// Map zoom range (1 = the whole Expanse fits the view).
const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 4.5;

fn c32(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

fn shade(c: Color32, f: f32) -> Color32 {
    let s = |x: u8| (x as f32 * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(s(c.r()), s(c.g()), s(c.b()), c.a())
}

fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn hash01(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0
}

fn terrain_tint(base: Color32, t: ProvinceTerrain, var: f32) -> Color32 {
    // keep the owner's hue recognisable: terrain only nudges lightness/warmth
    let c = match t {
        ProvinceTerrain::Mountains => shade(base, 0.88),
        ProvinceTerrain::Hills | ProvinceTerrain::Forest => shade(base, 0.93),
        ProvinceTerrain::Marsh => shade(base, 0.95),
        ProvinceTerrain::Desert => mix(base, Color32::from_rgb(226, 200, 140), 0.1),
        ProvinceTerrain::Tundra => mix(base, Color32::from_rgb(230, 236, 242), 0.12),
        _ => base,
    };
    shade(c, var)
}

// ---------------------------------------------------------------------------
// Precomputed geometry
// ---------------------------------------------------------------------------

/// Part of a province outline shared with one neighbour (None = coast).
type BorderRun = (Option<ProvinceId>, Vec<(f32, f32)>);
/// Outline edge keyed by quantized endpoints.
type EdgeKey = ((i32, i32), (i32, i32));

struct ProvinceGeom {
    tris: Vec<[u16; 3]>,
    /// Outline split into runs by neighbour.
    runs: Vec<BorderRun>,
    /// Decoration spots (map space) for terrain glyphs.
    glyphs: Vec<(f32, f32)>,
}

/// Static map decoration: per-province geometry, sea-lane endpoints, wave marks.
struct MapGeometry {
    provinces: Vec<ProvinceGeom>,
    sea: Vec<((f32, f32), (f32, f32))>,
    waves: Vec<(f32, f32)>,
}

fn build_geometry() -> MapGeometry {
    let ps = cmap::provinces();
    let key = |p: (f32, f32)| ((p.0 * 10.0).round() as i32, (p.1 * 10.0).round() as i32);
    let mut edge_owner: HashMap<EdgeKey, ProvinceId> = HashMap::new();
    for (i, p) in ps.iter().enumerate() {
        let o = p.outline;
        for k in 0..o.len() {
            edge_owner.insert((key(o[k]), key(o[(k + 1) % o.len()])), i as ProvinceId);
        }
    }
    let mut geoms = Vec::with_capacity(ps.len());
    for (i, p) in ps.iter().enumerate() {
        let o = p.outline;
        let n = o.len();
        let other: Vec<Option<ProvinceId>> = (0..n).map(|k| edge_owner.get(&(key(o[(k + 1) % n]), key(o[k]))).copied()).collect();
        // start at an edge where the neighbour changes so runs don't wrap
        let start = (0..n).find(|&k| other[k] != other[(k + n - 1) % n]).unwrap_or(0);
        let mut runs: Vec<BorderRun> = Vec::new();
        for j in 0..n {
            let k = (start + j) % n;
            let (a, b) = (o[k], o[(k + 1) % n]);
            match runs.last_mut() {
                Some((nb, pts)) if *nb == other[k] => pts.push(b),
                _ => runs.push((other[k], vec![a, b])),
            }
        }
        // glyph spots on a jittered grid, away from the label and the outline
        let mut glyphs = Vec::new();
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in o {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
        let step = 27.0;
        let mut gy = (miny / step).floor() * step;
        let mut row = 0u32;
        while gy < maxy {
            let mut gx = (minx / step).floor() * step + if row % 2 == 1 { step * 0.5 } else { 0.0 };
            let mut col = 0u32;
            while gx < maxx {
                let h = (i as u32) * 7919 + row * 131 + col;
                let pt = (gx + (hash01(h, 1) - 0.5) * 12.0, gy + (hash01(h, 2) - 0.5) * 12.0);
                let dl = ((pt.0 - p.label.0) / 1.6).hypot(pt.1 - p.label.1 - 6.0);
                if cmap::point_in_polygon(o, pt) && dl > 34.0 && cmap::distance_to_outline(o, pt) > 8.0 {
                    glyphs.push(pt);
                }
                gx += step;
                col += 1;
            }
            gy += step;
            row += 1;
        }
        geoms.push(ProvinceGeom { tris: cmap::triangulate(o), runs, glyphs });
    }
    // sea links: closest pair of outline points
    let sea = cmap::sea_links()
        .iter()
        .map(|&(a, b)| {
            let (oa, ob) = (ps[a as usize].outline, ps[b as usize].outline);
            let mut best = (f32::MAX, oa[0], ob[0]);
            for &pa in oa {
                for &pb in ob {
                    let d = (pa.0 - pb.0).hypot(pa.1 - pb.1);
                    if d < best.0 {
                        best = (d, pa, pb);
                    }
                }
            }
            (best.1, best.2)
        })
        .collect();
    // wave marks on a jittered grid, only in open sea
    let mut waves = Vec::new();
    let step = 42.0;
    let mut row = 0u32;
    let mut y = -step;
    while y < cmap::MAP_H + step {
        let mut col = 0u32;
        let mut x = -step + if row % 2 == 1 { step * 0.5 } else { 0.0 };
        while x < cmap::MAP_W + step {
            let q = (x + (hash01(row, col) - 0.5) * 24.0, y + (hash01(col + 999, row) - 0.5) * 20.0);
            if ps.iter().all(|p| !cmap::point_in_polygon(p.outline, q) && cmap::distance_to_outline(p.outline, q) > 12.0) {
                waves.push(q);
            }
            x += step;
            col += 1;
        }
        y += step;
        row += 1;
    }
    MapGeometry { provinces: geoms, sea, waves }
}

/// Map-space → screen transform.
#[derive(Clone, Copy)]
struct Xf {
    origin: Pos2,
    s: f32,
}

impl Xf {
    fn p(&self, q: (f32, f32)) -> Pos2 {
        Pos2::new(self.origin.x + q.0 * self.s, self.origin.y + q.1 * self.s)
    }
    fn inv(&self, p: Pos2) -> (f32, f32) {
        ((p.x - self.origin.x) / self.s, (p.y - self.origin.y) / self.s)
    }
}

// ---------------------------------------------------------------------------
// Screen
// ---------------------------------------------------------------------------

enum Intent {
    Select(Option<ProvinceId>),
    SendHalf(bool),
    Move { army: u32, to: ProvinceId, half: bool },
    Buy(ProvinceId, Role, u16),
    BuyFort(ProvinceId),
    BuyCard(Card),
    ToggleCard(Card),
    EndTurn,
    Fight,
    AutoResolve,
    CallOff,
    DismissReport,
    SaveExit,
    /// Feedback shown in the toast (e.g. why a right-click order is not possible).
    Notice(String),
}

pub struct CampaignScreen {
    pub campaign: Campaign,
    geo: MapGeometry,
    /// Map-space point at the centre of the map view.
    center: (f32, f32),
    zoom: f32,
    selected: Option<ProvinceId>,
    send_half: bool,
    picked_cards: Vec<Card>,
    picked_for: u32,
    report: Option<BattleReport>,
    /// A real-time battle was launched and has not reported back yet.
    in_battle: bool,
    toast: Option<(String, f64)>,
    time: f64,
}

impl CampaignScreen {
    pub fn new(defs: &Defs, seed: u64) -> CampaignScreen {
        Self::new_with(defs, CampaignSetup { seed, ..Default::default() })
    }

    pub fn new_with(defs: &Defs, setup: CampaignSetup) -> CampaignScreen {
        Self::from_campaign(Campaign::new(defs, setup))
    }

    /// Resume a campaign saved with `save_string`.
    pub fn load(_defs: &Defs, s: &str) -> Result<CampaignScreen, String> {
        Ok(Self::from_campaign(Campaign::load(s)?))
    }

    pub fn from_campaign(campaign: Campaign) -> CampaignScreen {
        let selected = Some(campaign.human().capital);
        CampaignScreen {
            campaign,
            geo: build_geometry(),
            center: (cmap::MAP_W * 0.5, cmap::MAP_H * 0.5),
            zoom: 1.0,
            selected,
            send_half: false,
            picked_cards: Vec::new(),
            picked_for: 0,
            report: None,
            in_battle: false,
            toast: None,
            time: 0.0,
        }
    }

    /// Centre the map on a province and select it (`zoom` 1 = whole map).
    pub fn focus(&mut self, p: ProvinceId, zoom: f32) {
        if (p as usize) < cmap::province_count() {
            self.selected = Some(p);
            self.center = cmap::province(p).label;
            self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    /// The player may give orders: their turn, and no battle or report waiting.
    fn can_act(&self) -> bool {
        self.campaign.is_human_turn() && self.campaign.pending.is_none() && self.report.is_none() && !self.in_battle
    }

    pub fn save_string(&self) -> Option<String> {
        self.campaign.save().ok()
    }

    /// Launch the pending battle in real time (what the "Fight" button does).
    pub fn start_pending_battle(&mut self, defs: &Defs) -> Option<CampaignAction> {
        let (setup, viewer) = self.campaign.pending_setup(defs)?;
        self.in_battle = true;
        Some(CampaignAction::StartBattle { setup, viewer })
    }

    /// Report a finished battle. `winning_team` is from `Outcome`; `human_team` is the viewer's team.
    pub fn battle_finished(&mut self, winning_team: Option<u8>, human_team: u8) {
        self.in_battle = false;
        let Some(b) = self.campaign.pending.clone() else { return };
        let human_side = if b.attacker == HUMAN { BattleSide::Attacker } else { BattleSide::Defender };
        let other = if human_side == BattleSide::Attacker { BattleSide::Defender } else { BattleSide::Attacker };
        let winner = match winning_team {
            Some(t) if t == human_team => human_side,
            Some(_) => other,
            None => BattleSide::Defender,
        };
        if let Ok(rep) = self.campaign.resolve_battle(winner) {
            self.report = Some(rep);
        }
    }

    /// Scripted state for screenshots and demos: play `rounds` rounds with a
    /// simple human policy, then select a front-line army; with `battle`, open
    /// the battle dialog for an attack.
    pub fn demo(&mut self, defs: &Defs, rounds: u32, battle: bool) {
        let c = &mut self.campaign;
        for _ in 0..rounds {
            if c.status != CampaignStatus::Ongoing {
                break;
            }
            // reinforce and attack from the strongest front-line province
            let front: Vec<ProvinceId> =
                c.provinces_of(HUMAN).filter(|&p| cmap::province(p).adj.iter().any(|&q| c.owner(q) != HUMAN)).collect();
            if let Some(&p) = front.iter().max_by_key(|&&p| c.army_at(p).filter(|a| a.owner == HUMAN).map_or(0, |a| a.troops.total())) {
                for _ in 0..12 {
                    let role = [Role::Infantry, Role::Ranged, Role::Infantry, Role::Cavalry][c.turn as usize % 4];
                    let role = if role_available(defs, role, c.era) { role } else { Role::Infantry };
                    if c.buy_troops(defs, p, role, 1).is_err() {
                        break;
                    }
                }
                if let Some(a) = c.army_at(p).filter(|a| a.owner == HUMAN).copied() {
                    let best = c
                        .legal_moves(a.id)
                        .into_iter()
                        .filter(|&q| c.owner(q) != HUMAN)
                        .map(|q| (cbattle::predict_attack(c, a.troops, q), q))
                        .max_by(|x, y| x.0.total_cmp(&y.0));
                    if let Some((odds, q)) = best {
                        if odds > 0.6 && c.move_army(defs, a.id, q, None).is_ok() {
                            let _ = c.auto_resolve(defs);
                        }
                    }
                }
            }
            if c.end_turn(defs).is_err() {
                break;
            }
            while c.pending.is_some() {
                let _ = c.auto_resolve(defs);
                c.advance(defs);
            }
        }
        // pick a front-line army
        let front = c
            .armies_of(HUMAN)
            .filter(|a| cmap::province(a.province).adj.iter().any(|&q| c.owner(q) != HUMAN))
            .max_by_key(|a| a.troops.total())
            .copied();
        if let Some(a) = front {
            self.selected = Some(a.province);
            if battle {
                for card in [Card::Veterans, Card::Fortify] {
                    let _ = c.buy_card(card);
                }
                let target = c
                    .legal_moves(a.id)
                    .into_iter()
                    .filter(|&q| c.owner(q) != HUMAN)
                    .max_by(|&x, &y| cbattle::predict_attack(c, a.troops, x).total_cmp(&cbattle::predict_attack(c, a.troops, y)));
                if let Some(q) = target {
                    let _ = c.move_army(defs, a.id, q, None);
                }
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, defs: &Defs) -> Option<CampaignAction> {
        ctx.root_ui(|ui| self.show_ui(ui, defs))
    }

    pub fn show_ui(&mut self, ui: &mut egui::Ui, defs: &Defs) -> Option<CampaignAction> {
        self.time = ui.input(|i| i.time);
        // Let the AI empires continue their turns once nothing waits on the
        // player. Derived from the campaign state (not a flag) so a campaign
        // saved mid-round, e.g. while a battle report was open, resumes too.
        if self.report.is_none() && !self.in_battle && self.campaign.pending.is_none() && self.campaign.status == CampaignStatus::Ongoing && !self.campaign.is_human_turn() {
            self.campaign.advance(defs);
        }
        let mut intents: Vec<Intent> = Vec::new();

        let top_frame = egui::Frame::new().fill(Color32::from_rgb(16, 19, 26)).inner_margin(egui::Margin::symmetric(12, 7));
        egui::Panel::top("campaign-top").frame(top_frame).show(ui, |ui| self.top_bar(ui, defs, &mut intents));
        let side_frame = egui::Frame::new().fill(Color32::from_rgb(20, 24, 32)).inner_margin(egui::Margin::same(12));
        egui::Panel::right("campaign-side").exact_size(350.0).resizable(false).frame(side_frame).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("campaign-side-scroll").show(ui, |ui| self.side_panel(ui, defs, &mut intents));
        });
        let log_frame = egui::Frame::new().fill(Color32::from_rgb(14, 17, 23)).inner_margin(egui::Margin::symmetric(10, 6));
        egui::Panel::bottom("campaign-log").exact_size(138.0).resizable(false).frame(log_frame).show(ui, |ui| {
            egui::Panel::right("campaign-standings").exact_size(410.0).resizable(false).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2))).show(ui, |ui| self.standings(ui));
            egui::CentralPanel::no_frame().show(ui, |ui| self.log_panel(ui));
        });
        egui::CentralPanel::no_frame().show(ui, |ui| self.map_view(ui, defs, &mut intents));

        let ctx = ui.ctx().clone();
        self.dialogs(&ctx, defs, &mut intents);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            intents.push(Intent::Select(None));
        }
        self.apply(defs, intents)
    }

    // ----- intents -------------------------------------------------------------

    fn apply(&mut self, defs: &Defs, intents: Vec<Intent>) -> Option<CampaignAction> {
        let mut action = None;
        for it in intents {
            let res: Result<(), String> = match it {
                Intent::Select(p) => {
                    if self.selected != p {
                        self.send_half = false;
                    }
                    self.selected = p;
                    Ok(())
                }
                Intent::SendHalf(h) => {
                    self.send_half = h;
                    Ok(())
                }
                Intent::Move { army, to, half } => {
                    let troops = self.campaign.army(army).map(|a| if half { a.troops.half() } else { a.troops });
                    match self.campaign.move_army(defs, army, to, troops) {
                        Ok(MoveResult::Battle) => Ok(()),
                        Ok(_) => {
                            self.selected = Some(to);
                            Ok(())
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                Intent::Buy(p, role, n) => self.campaign.buy_troops(defs, p, role, n).map_err(|e| e.to_string()),
                Intent::BuyFort(p) => self.campaign.buy_fort(p).map_err(|e| e.to_string()),
                Intent::BuyCard(c) => self.campaign.buy_card(c).map_err(|e| e.to_string()),
                Intent::ToggleCard(card) => {
                    if let Some(i) = self.picked_cards.iter().position(|&c| c == card) {
                        self.picked_cards.remove(i);
                    } else if self.picked_cards.len() < MAX_CARDS_PER_BATTLE {
                        self.picked_cards.push(card);
                    }
                    self.campaign.set_battle_cards(self.picked_cards.clone()).map_err(|e| e.to_string())
                }
                Intent::EndTurn => {
                    self.send_half = false;
                    self.campaign.end_turn(defs).map_err(|e| e.to_string())
                }
                Intent::Fight => {
                    action = self.start_pending_battle(defs);
                    Ok(())
                }
                Intent::AutoResolve => match self.campaign.auto_resolve(defs) {
                    Ok(rep) => {
                        self.report = Some(rep);
                        Ok(())
                    }
                    Err(e) => Err(e.to_string()),
                },
                Intent::CallOff => self.campaign.cancel_attack().map_err(|e| e.to_string()),
                Intent::DismissReport => {
                    // the AI round (if one was interrupted) resumes next frame in `show_ui`
                    self.report = None;
                    Ok(())
                }
                Intent::Notice(msg) => Err(msg),
                Intent::SaveExit => {
                    action = Some(CampaignAction::ExitToMenu);
                    Ok(())
                }
            };
            if let Err(msg) = res {
                self.toast = Some((msg, self.time));
            }
        }
        action
    }

    // ----- top bar -------------------------------------------------------------

    fn top_bar(&self, ui: &mut egui::Ui, defs: &Defs, intents: &mut Vec<Intent>) {
        let c = &self.campaign;
        ui.horizontal(|ui| {
            ui.label(RichText::new("GRAND CAMPAIGN").strong().size(17.0).color(GOLD));
            ui.label(RichText::new(format!("· {}", title_case(cmap::CONTINENT_NAME))).size(15.0).color(Color32::from_rgb(200, 190, 165)));
            ui.add_space(24.0);
            ui.label(RichText::new(format!("Turn {}", c.turn)).size(15.0).strong());
            ui.label(RichText::new(era_name(defs, c.era)).size(15.0).color(Color32::from_rgb(140, 200, 230)));
            if let Some(t) = c.next_era_turn(defs) {
                ui.label(RichText::new(format!("(next era on turn {t})")).size(12.0).color(DIM));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_exit = ui.add(egui::Button::new(RichText::new("Save & Exit").size(14.0))).on_hover_text("Save the campaign and return to the menu");
                crate::ui::style::tag(ui.ctx(), "campaign-save-exit", save_exit.rect);
                if save_exit.clicked() {
                    intents.push(Intent::SaveExit);
                }
                ui.add_space(6.0);
                let can_end = self.can_act();
                let btn = egui::Button::new(RichText::new("  End Turn  ").size(15.0).strong().color(Color32::from_rgb(30, 22, 8))).fill(GOLD);
                if ui.add_enabled(can_end, btn).on_hover_text("Let the other empires move (Enter)").clicked() {
                    intents.push(Intent::EndTurn);
                }
                if can_end && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    intents.push(Intent::EndTurn);
                }
            });
        });
    }

    // ----- side panel ----------------------------------------------------------

    fn side_panel(&self, ui: &mut egui::Ui, defs: &Defs, intents: &mut Vec<Intent>) {
        let c = &self.campaign;
        let me = c.human();
        let can_act = self.can_act();

        // realm header
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 22.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(3), c32(me.color));
            ui.label(RichText::new(&me.name).size(18.0).strong());
        });
        if let Some(nd) = defs.nation_id(&me.nation).map(|id| defs.nation(id)) {
            ui.label(RichText::new(format!("Nation: {}", nd.name)).color(DIM));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}", me.treasury)).size(22.0).strong().color(GOLD));
            ui.label(RichText::new("tribute").color(DIM));
            ui.label(RichText::new(format!("+{} / turn", c.income(HUMAN))).color(MARCH));
        });
        ui.label(
            RichText::new(format!(
                "{} provinces ({} to win) · {} troops",
                c.province_count_of(HUMAN),
                (c.provinces.len() as f32 * sovereign_sim::campaign::WIN_FRACTION).ceil() as u32,
                c.armies_of(HUMAN).map(|a| a.troops.total()).sum::<u32>(),
            ))
            .size(12.0)
            .color(DIM),
        )
        .on_hover_text("Hold that many provinces, or every capital, to win the campaign.");

        // cards held
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Cards:").color(DIM));
            let mut any = false;
            for card in Card::ALL {
                let n = me.card_count(card);
                if n > 0 {
                    any = true;
                    card_chip(ui, card, n).on_hover_text(card.desc());
                }
            }
            if !any {
                ui.label(RichText::new("none").italics().color(DIM));
            }
        });

        ui.separator();
        self.province_section(ui, defs, intents, can_act);

        ui.separator();
        egui::CollapsingHeader::new(RichText::new("Bonus cards").strong()).default_open(false).show(ui, |ui| {
            ui.label(RichText::new(format!("Play up to {MAX_CARDS_PER_BATTLE} per battle; each is used up when played.")).size(12.0).color(DIM));
            egui::Grid::new("card-shop").num_columns(3).spacing([8.0, 4.0]).striped(true).show(ui, |ui| {
                for card in Card::ALL {
                    ui.label(RichText::new(card.name()).strong()).on_hover_text(card.desc());
                    ui.label(RichText::new(format!("{}", card.cost())).color(GOLD));
                    let ok = can_act && me.treasury >= card.cost();
                    let label = if me.card_count(card) > 0 { format!("Buy (have {})", me.card_count(card)) } else { "Buy".to_string() };
                    if ui.add_enabled(ok, egui::Button::new(label).small()).on_hover_text(card.desc()).clicked() {
                        intents.push(Intent::BuyCard(card));
                    }
                    ui.end_row();
                }
            });
        });

    }

    /// Empire standings: share of the map, armies, capital status.
    fn standings(&self, ui: &mut egui::Ui) {
        let c = &self.campaign;
        let total = c.provinces.len().max(1) as f32;
        egui::Grid::new("empires").num_columns(3).spacing([10.0, 3.0]).show(ui, |ui| {
            for (i, e) in c.empires.iter().enumerate() {
                let id = i as u8;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, 13.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(2), if e.alive { c32(e.color) } else { Color32::from_gray(70) });
                    let mut t = RichText::new(&e.name).size(12.5);
                    if !e.alive {
                        t = t.strikethrough().color(Color32::from_gray(110));
                    } else if id == HUMAN {
                        t = t.strong().color(GOLD);
                    }
                    ui.label(t);
                });
                let n = c.province_count_of(id);
                let (r, _) = ui.allocate_exact_size(Vec2::new(64.0, 9.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(2), Color32::from_gray(38));
                let w = r.width() * n as f32 / total;
                ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(w, r.height())), CornerRadius::same(2), c32(e.color));
                if e.alive {
                    let troops: u32 = c.armies_of(id).map(|a| a.troops.total()).sum();
                    let cap = if c.owner(e.capital) == id { "" } else { " · capital lost" };
                    ui.label(RichText::new(format!("{n} prov · {troops} troops{cap}")).size(12.0).color(DIM));
                } else {
                    ui.label(RichText::new("destroyed").size(12.0).color(Color32::from_gray(110)));
                }
                ui.end_row();
            }
        });
    }

    fn province_section(&self, ui: &mut egui::Ui, defs: &Defs, intents: &mut Vec<Intent>, can_act: bool) {
        let c = &self.campaign;
        let Some(p) = self.selected else {
            ui.label(RichText::new("Select a province on the map.").italics().color(DIM));
            return;
        };
        let d = cmap::province(p);
        let owner = c.owner(p);
        let oe = c.empire(owner);
        ui.horizontal(|ui| {
            ui.label(RichText::new(d.name).size(17.0).strong());
            if c.capital_of(p).is_some() {
                icon_label(ui, Icon::Star, RichText::new("Capital").color(GOLD));
            }
        });
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(2), c32(oe.color));
            ui.label(&oe.name);
        });
        ui.label(RichText::new(format!("{} — {}", d.terrain.name(), d.terrain.desc())).size(12.0).color(DIM));
        ui.label(format!("Tribute {} · Fort level {} · Battle map: {}", d.tribute + d.bonus.map_or(0, |b| b.tribute()), c.fort(p), d.terrain.map_kind().name()));
        if let Some(b) = d.bonus {
            let extra = match cmap::rare_index(defs.rares.len(), p) {
                Some(i) => format!(" ({})", defs.rares[i].name),
                None => String::new(),
            };
            icon_label(ui, Icon::Diamond, RichText::new(format!("{}{extra}: {}", b.name(), b.desc())).size(12.0).color(GOLD));
        }

        let army = c.army_at(p).copied();
        ui.add_space(4.0);
        match army {
            Some(a) => {
                let ae = c.empire(a.owner);
                ui.label(RichText::new(format!("Army of the {}: {} troops", ae.name, a.troops.total())).strong());
                troop_row(ui, a.troops);
            }
            None => {
                ui.label(RichText::new("No army.").color(DIM));
            }
        }
        if owner != HUMAN {
            let m = militia(p, c.fort(p));
            ui.label(RichText::new(format!("Local militia: {m}")).size(12.0).color(DIM));
            // odds from adjacent human armies
            for &q in d.adj {
                if let Some(h) = c.army_at(q).filter(|h| h.owner == HUMAN) {
                    let odds = cbattle::predict_attack(c, h.troops, p);
                    ui.label(RichText::new(format!("Attack from {}: {:.0}% to win", cmap::province(q).name, odds * 100.0)).size(12.0).color(odds_color(odds)));
                }
            }
            return;
        }

        // own army orders
        if let Some(a) = army.filter(|a| a.owner == HUMAN) {
            ui.add_space(4.0);
            if a.moved {
                ui.label(RichText::new("This army has already moved this turn.").italics().color(DIM));
            } else if can_act {
                ui.horizontal(|ui| {
                    ui.label("Send:");
                    let mut half = self.send_half;
                    ui.radio_value(&mut half, false, "whole army");
                    ui.radio_value(&mut half, true, format!("half ({})", a.troops.half().total()));
                    if half != self.send_half {
                        intents.push(Intent::SendHalf(half));
                    }
                });
                let moves = c.legal_moves(a.id);
                for q in moves {
                    let qd = cmap::province(q);
                    let sea = if cmap::is_sea_link(p, q) { " (by sea)" } else { "" };
                    let (text, col) = if c.owner(q) == HUMAN {
                        (format!("March to {}{sea}", qd.name), MARCH)
                    } else {
                        let send = if self.send_half { a.troops.half() } else { a.troops };
                        let odds = cbattle::predict_attack(c, send, q);
                        (format!("Attack {}{sea} — {:.0}%", qd.name, odds * 100.0), odds_color(odds))
                    };
                    if ui.add(egui::Button::new(RichText::new(text).color(col)).min_size(Vec2::new(300.0, 0.0))).clicked() {
                        intents.push(Intent::Move { army: a.id, to: q, half: self.send_half });
                    }
                }
                ui.label(RichText::new("Tip: right-click a neighbouring province on the map to march there.").size(11.0).color(DIM));
            }
        }

        // recruitment
        ui.add_space(6.0);
        ui.label(RichText::new("Recruit").strong());
        let treasury = c.human().treasury;
        egui::Grid::new("recruit").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            for role in Role::ALL {
                let avail = role_available(defs, role, c.era);
                ui.label(RichText::new(role.name()).color(if avail { LABEL } else { DIM }));
                ui.label(RichText::new(format!("{}", role.cost())).color(GOLD));
                for n in [1u16, 5] {
                    let ok = can_act && avail && treasury >= role.cost() * n as u32;
                    let mut r = ui.add_enabled(ok, egui::Button::new(format!("+{n}")).small());
                    if !avail {
                        let when = role_era(defs, role).map_or("never".to_string(), |e| format!("from the {}", era_name(defs, e)));
                        r = r.on_disabled_hover_text(format!("Not available yet — {when}."));
                    }
                    if r.clicked() {
                        intents.push(Intent::Buy(p, role, n));
                    }
                }
                ui.end_row();
            }
        });
        let lvl = c.fort(p);
        if lvl < MAX_FORT {
            let cost = FORT_COST[lvl as usize];
            let btn = egui::Button::new(format!("Fortify to level {} ({cost})", lvl + 1));
            if ui
                .add_enabled(can_act && treasury >= cost, btn)
                .on_hover_text("Forts strengthen the defence here and are raised beside your city in battles fought for this province.")
                .clicked()
            {
                intents.push(Intent::BuyFort(p));
            }
        } else {
            ui.label(RichText::new("Fortifications at their strongest.").size(12.0).color(DIM));
        }
    }

    // ----- log -------------------------------------------------------------------

    fn log_panel(&self, ui: &mut egui::Ui) {
        let c = &self.campaign;
        egui::ScrollArea::vertical().id_salt("campaign-log-scroll").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            let start = c.log.len().saturating_sub(120);
            for entry in &c.log[start..] {
                let col = match entry.kind {
                    LogKind::Turn => GOLD,
                    LogKind::Battle => Color32::from_rgb(230, 150, 120),
                    LogKind::Capture => Color32::from_rgb(240, 170, 80),
                    LogKind::Era => Color32::from_rgb(130, 200, 235),
                    LogKind::Elimination => Color32::from_rgb(200, 130, 220),
                    LogKind::Outcome => GOLD,
                    LogKind::Purchase | LogKind::Move => DIM,
                    LogKind::Info => LABEL,
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(Vec2::new(6.0, 12.0), Sense::hover());
                    if let Some(e) = entry.empire {
                        ui.painter().rect_filled(r, CornerRadius::same(1), c32(c.empire(e).color));
                    }
                    let text = RichText::new(&entry.text).size(12.5).color(col);
                    let text = if entry.kind == LogKind::Turn { text.strong() } else { text };
                    ui.add(egui::Label::new(text).truncate());
                });
            }
        });
    }

    // ----- map ---------------------------------------------------------------------

    fn map_view(&mut self, ui: &mut egui::Ui, defs: &Defs, intents: &mut Vec<Intent>) {
        let rect = ui.available_rect_before_wrap();
        // a tiny or collapsed window leaves no room: skip (dividing by a zero scale
        // would poison the view centre with NaN for good)
        if rect.width() < 16.0 || rect.height() < 16.0 {
            return;
        }
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let fit = (rect.width() / cmap::MAP_W).min(rect.height() / cmap::MAP_H) * 0.96;
        if !(self.center.0.is_finite() && self.center.1.is_finite() && self.zoom.is_finite()) {
            self.center = (cmap::MAP_W * 0.5, cmap::MAP_H * 0.5);
            self.zoom = MIN_ZOOM;
        }

        // pan: drag with any button, arrows/WASD (H = home); scrolling below
        if resp.dragged() {
            let d = resp.drag_delta();
            let s = fit * self.zoom;
            self.center.0 -= d.x / s;
            self.center.1 -= d.y / s;
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            let (dir, home, dt) = ui.input(|i| {
                let k = |a: egui::Key, b: egui::Key| (i.key_down(a) || i.key_down(b)) as i32 as f32;
                let dir = Vec2::new(k(egui::Key::ArrowRight, egui::Key::D) - k(egui::Key::ArrowLeft, egui::Key::A), k(egui::Key::ArrowDown, egui::Key::S) - k(egui::Key::ArrowUp, egui::Key::W));
                (dir, i.key_pressed(egui::Key::H) && i.modifiers.is_none(), i.stable_dt.min(0.1))
            });
            if dir != Vec2::ZERO {
                let speed = 420.0 / self.zoom;
                self.center.0 += dir.x * speed * dt;
                self.center.1 += dir.y * speed * dt;
                ui.ctx().request_repaint();
            }
            if home {
                let cap = self.campaign.human().capital;
                let owned = self.campaign.owner(cap) == HUMAN;
                let target = if owned { Some(cap) } else { self.campaign.armies_of(HUMAN).max_by_key(|a| a.troops.total()).map(|a| a.province) };
                if let Some(p) = target {
                    self.center = cmap::province(p).label;
                    intents.push(Intent::Select(Some(p)));
                }
            }
        }
        if resp.hovered() {
            let (scroll, pinch, source) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.scroll_source()));
            // macOS convention: two-finger trackpad scrolling (and its momentum) pans
            // and pinching zooms; a mouse wheel zooms (its horizontal axis pans)
            let finger = matches!(source, Some(egui::MouseWheelSource::Trackpad | egui::MouseWheelSource::Momentum));
            let pan = if finger { scroll } else { Vec2::new(scroll.x, 0.0) };
            if pan != Vec2::ZERO {
                self.center.0 -= pan.x / (fit * self.zoom);
                self.center.1 -= pan.y / (fit * self.zoom);
            }
            let wheel = if finger { 0.0 } else { scroll.y };
            let factor = pinch * (wheel * 0.0028).exp();
            if (factor - 1.0).abs() > 1e-4 {
                let old = self.zoom;
                self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
                if let Some(mp) = resp.hover_pos() {
                    // keep the point under the cursor fixed
                    let (s0, s1) = (fit * old, fit * self.zoom);
                    let off = mp - rect.center();
                    self.center.0 += off.x / s0 - off.x / s1;
                    self.center.1 += off.y / s0 - off.y / s1;
                }
            }
        }
        let s = fit * self.zoom;
        let half = (rect.width() * 0.5 / s, rect.height() * 0.5 / s);
        let clamp_axis = |v: f32, h: f32, max: f32| if h * 2.0 >= max { max * 0.5 } else { v.clamp(h, max - h) };
        self.center.0 = clamp_axis(self.center.0, half.0, cmap::MAP_W);
        self.center.1 = clamp_axis(self.center.1, half.1, cmap::MAP_H);
        let xf = Xf { origin: Pos2::new(rect.center().x - self.center.0 * s, rect.center().y - self.center.1 * s), s };

        let hovered = resp.hover_pos().and_then(|mp| {
            let q = xf.inv(mp);
            cmap::province_at(q.0, q.1)
        });
        if resp.clicked() {
            intents.push(Intent::Select(hovered));
        }
        let can_act = self.can_act();
        let c = &self.campaign;
        let mover = self.selected.and_then(|p| c.army_at(p)).filter(|a| a.owner == HUMAN && !a.moved && can_act);
        let legal: Vec<ProvinceId> = mover.map(|a| c.legal_moves(a.id)).unwrap_or_default();
        if resp.secondary_clicked() {
            match (mover, hovered) {
                (Some(a), Some(q)) if legal.contains(&q) => intents.push(Intent::Move { army: a.id, to: q, half: self.send_half }),
                (Some(a), Some(q)) if q != a.province => {
                    let why = if !cmap::are_adjacent(a.province, q) {
                        "Armies march one province per turn.".to_string()
                    } else {
                        format!("An army can hold at most {} troops.", sovereign_sim::campaign::MAX_STACK)
                    };
                    intents.push(Intent::Notice(why));
                }
                (None, Some(_)) if can_act && self.selected.and_then(|p| c.army_at(p)).is_some_and(|a| a.owner == HUMAN && a.moved) => {
                    intents.push(Intent::Notice("This army has already moved this turn.".into()));
                }
                _ => {}
            }
        }

        let painter = ui.painter_at(rect);
        draw_sea(&painter, rect, &xf, &self.geo.waves, self.time);
        self.draw_provinces(&painter, &xf, hovered, &legal);
        draw_cartography(&painter, &xf);
        self.draw_overlays(&painter, &xf, mover.map(|a| a.province), &legal);

        // hover tooltip
        if let Some(h) = hovered {
            let resp = resp.on_hover_ui_at_pointer(|ui| province_tooltip(ui, c, defs, h));
            if !legal.is_empty() && legal.contains(&h) {
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        }

        // legend + toast
        let legend = painter.layout_no_wrap(
            "Left-click: select · Right-click: march / attack · Drag / arrows: pan · Wheel / pinch: zoom · H: home".to_string(),
            FontId::proportional(12.0),
            alpha(LABEL, 0.75),
        );
        let lr = Rect::from_min_size(rect.left_bottom() + Vec2::new(8.0, -10.0 - legend.size().y - 6.0), legend.size() + Vec2::new(12.0, 6.0));
        painter.rect_filled(lr, CornerRadius::same(4), alpha(Color32::from_rgb(8, 14, 24), 0.55));
        painter.galley(lr.min + Vec2::new(6.0, 3.0), legend, LABEL);
        if let Some((msg, t0)) = &self.toast {
            let age = (self.time - t0) as f32;
            if age < 3.5 {
                let a = (3.5 - age).min(1.0);
                let pos = rect.center_top() + Vec2::new(0.0, 26.0);
                let galley = painter.layout_no_wrap(msg.clone(), FontId::proportional(15.0), alpha(LABEL, a));
                let r = Align2::CENTER_CENTER.anchor_size(pos, galley.size()).expand2(Vec2::new(14.0, 7.0));
                painter.rect_filled(r, CornerRadius::same(6), alpha(Color32::from_rgb(70, 24, 20), 0.9 * a));
                painter.galley(r.min + Vec2::new(14.0, 7.0), galley, LABEL);
            }
        }
    }

    fn draw_provinces(&self, painter: &egui::Painter, xf: &Xf, hovered: Option<ProvinceId>, legal: &[ProvinceId]) {
        let c = &self.campaign;
        let ps = cmap::provinces();
        let s = xf.s;
        // shallow-water halo around every coast (land fills cover the inland part)
        for p in ps {
            let pts: Vec<Pos2> = p.outline.iter().map(|&q| xf.p(q)).collect();
            painter.add(Shape::closed_line(pts.clone(), Stroke::new(16.0 * s, SHALLOW)));
            painter.add(Shape::closed_line(pts, Stroke::new(7.0 * s, SHALLOW_INNER)));
        }
        // fills
        for (i, p) in ps.iter().enumerate() {
            let id = i as ProvinceId;
            let owner = c.empire(c.owner(id));
            let base = mix(c32(owner.color), PARCHMENT, 0.4);
            let mut fill = terrain_tint(base, p.terrain, 0.95 + 0.08 * hash01(i as u32, 77));
            if legal.contains(&id) {
                fill = mix(fill, if c.owner(id) == HUMAN { MARCH } else { ATTACK }, 0.18);
            }
            if self.selected == Some(id) {
                fill = mix(fill, Color32::WHITE, 0.2);
            } else if hovered == Some(id) {
                fill = mix(fill, Color32::WHITE, 0.1);
            }
            let mut mesh = Mesh::default();
            for &q in p.outline {
                mesh.colored_vertex(xf.p(q), fill);
            }
            for t in &self.geo.provinces[i].tris {
                mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
            }
            painter.add(Shape::mesh(mesh));
            // terrain glyphs
            let gcol = alpha(shade(fill, 0.62), 0.85);
            let k = (5.5 * s).clamp(3.5, 14.0);
            for &g in &self.geo.provinces[i].glyphs {
                draw_glyph(painter, p.terrain, xf.p(g), k, gcol, fill, i as u32 ^ (g.0 as u32));
            }
        }
        // borders: coast, empire borders (thick), internal borders (thin)
        for (i, g) in self.geo.provinces.iter().enumerate() {
            for (nb, pts) in &g.runs {
                let pts_s: Vec<Pos2> = pts.iter().map(|&q| xf.p(q)).collect();
                match nb {
                    None => {
                        painter.add(Shape::line(pts_s, Stroke::new((1.6 * s).clamp(1.0, 3.0), COAST)));
                    }
                    Some(j) if (*j as usize) > i => {
                        let same = c.owner(*j) == c.owner(i as ProvinceId);
                        if same {
                            painter.add(Shape::line(pts_s, Stroke::new((0.9 * s).clamp(0.6, 1.6), alpha(BORDER, 0.45))));
                        } else {
                            painter.add(Shape::line(pts_s, Stroke::new((2.4 * s).clamp(1.5, 4.5), alpha(BORDER, 0.92))));
                        }
                    }
                    _ => {}
                }
            }
        }
        // selection outline
        if let Some(sel) = self.selected {
            let pts: Vec<Pos2> = ps[sel as usize].outline.iter().map(|&q| xf.p(q)).collect();
            let pulse = 0.75 + 0.25 * (self.time as f32 * 3.0).sin();
            painter.add(Shape::closed_line(pts, Stroke::new((2.6 * s).clamp(2.0, 4.0), alpha(GOLD, pulse))));
        }
        // sea lanes
        for &(a, b) in &self.geo.sea {
            let (pa, pb) = (xf.p(a), xf.p(b));
            for sh in Shape::dashed_line(&[pa, pb], Stroke::new((1.4 * s).clamp(1.0, 2.5), alpha(Color32::from_rgb(190, 215, 235), 0.6)), 6.0 * s, 4.0 * s) {
                painter.add(sh);
            }
            painter.circle_filled(pa, (2.2 * s).max(1.5), alpha(Color32::from_rgb(190, 215, 235), 0.8));
            painter.circle_filled(pb, (2.2 * s).max(1.5), alpha(Color32::from_rgb(190, 215, 235), 0.8));
        }
    }

    fn draw_overlays(&self, painter: &egui::Painter, xf: &Xf, mover: Option<ProvinceId>, legal: &[ProvinceId]) {
        let c = &self.campaign;
        let ps = cmap::provinces();
        let s = xf.s;
        let name_size = (11.5 * s.powf(0.6)).clamp(10.0, 19.0);

        // move arrows for the selected army
        if let (Some(from), Some(a)) = (mover, mover.and_then(|p| c.army_at(p))) {
            let send = if self.send_half { a.troops.half() } else { a.troops };
            for &q in legal {
                let attack = c.owner(q) != HUMAN;
                let col = if attack { ATTACK } else { MARCH };
                let (p0, p1) = (xf.p(ps[from as usize].label), xf.p(ps[q as usize].label));
                let label = attack.then(|| format!("{:.0}%", cbattle::predict_attack(c, send, q) * 100.0));
                draw_arrow(painter, p0, p1, col, (2.6 * s).clamp(2.0, 4.0), cmap::is_sea_link(from, q), label.as_deref().map(|t| (t, name_size)));
            }
        }
        // pending battle
        if let Some(b) = &c.pending {
            let (p0, p1) = (xf.p(ps[b.from as usize].label), xf.p(ps[b.province as usize].label));
            let pulse = 0.6 + 0.4 * (self.time as f32 * 5.0).sin().abs();
            draw_arrow(painter, p0, p1, alpha(ATTACK, pulse), (4.0 * s).clamp(3.0, 6.0), cmap::is_sea_link(b.from, b.province), None);
        }
        // battles since the player's last turn: this round's, plus those the other
        // empires fought after the player ended the previous round (they act after the player)
        for r in c.reports.iter().filter(|r| r.turn == c.turn || (r.turn + 1 == c.turn && r.attacker != HUMAN)) {
            let p = xf.p(ps[r.province as usize].label) + Vec2::new(0.0, -name_size * 1.9);
            draw_swords(painter, p, (7.0 * s.sqrt()).clamp(5.0, 11.0), if r.attacker_won() { ATTACK } else { Color32::from_rgb(220, 220, 220) });
        }

        // labels, capitals, forts, bonuses, armies
        for (i, p) in ps.iter().enumerate() {
            let id = i as ProvinceId;
            let lp = xf.p(p.label);
            let font = FontId::proportional(name_size);
            let halo = painter.layout_no_wrap(p.name.to_string(), font.clone(), alpha(Color32::BLACK, 0.55));
            let r = Align2::CENTER_CENTER.anchor_size(lp, halo.size());
            for off in [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0), Vec2::new(0.0, 1.6)] {
                painter.galley(r.min + off, halo.clone(), Color32::BLACK);
            }
            painter.text(lp, Align2::CENTER_CENTER, p.name, font, LABEL);
            if let Some(ce) = c.capital_of(id) {
                let sp = Pos2::new(r.center().x, r.top() - name_size * 0.55);
                draw_star(painter, sp, name_size * 0.62, GOLD, c32(c.empire(ce).color));
            }
            let mut x = r.right() + 4.0;
            if p.bonus.is_some() {
                draw_diamond(painter, Pos2::new(x + 3.5, r.center().y), name_size * 0.3, GOLD);
                x += name_size * 0.75;
            }
            for _ in 0..c.fort(id) {
                draw_fort(painter, Pos2::new(x + name_size * 0.32, r.center().y), name_size * 0.62);
                x += name_size * 0.75;
            }
            if let Some(a) = c.army_at(id) {
                let ap = Pos2::new(lp.x, r.bottom() + name_size * 0.85);
                let sel = self.selected == Some(id) && a.owner == HUMAN;
                draw_army(painter, ap, name_size, c32(c.empire(a.owner).color), a.troops.total(), a.moved && a.owner == HUMAN, sel);
            }
        }
    }

    // ----- dialogs ----------------------------------------------------------------

    fn dialogs(&mut self, ctx: &egui::Context, defs: &Defs, intents: &mut Vec<Intent>) {
        let c = &self.campaign;
        if let Some(rep) = &self.report {
            report_window(ctx, c, rep, intents);
            return;
        }
        if self.in_battle {
            egui::Window::new("Battle in progress")
                .frame(dialog_frame(ctx))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| ui.label("The battle is being fought…"));
            return;
        }
        if let Some(b) = &c.pending {
            if b.id != self.picked_for {
                // start from the cards already chosen for this battle (e.g. in a loaded save)
                self.picked_for = b.id;
                self.picked_cards = if b.attacker == HUMAN {
                    b.attacker_cards.clone()
                } else if b.defender == HUMAN {
                    b.defender_cards.clone()
                } else {
                    Vec::new()
                };
            }
            battle_window(ctx, defs, c, b, &self.picked_cards, intents);
            return;
        }
        if c.status != CampaignStatus::Ongoing {
            outcome_window(ctx, c, intents);
        }
    }
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

/// Opaque parchment-dark frame with a gold rim for campaign dialogs.
fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style())
        .fill(Color32::from_rgb(26, 28, 36))
        .stroke(Stroke::new(1.5, alpha(GOLD, 0.55)))
        .inner_margin(egui::Margin::same(14))
}

fn side_header(ui: &mut egui::Ui, c: &Campaign, e: u8, role: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(role).size(12.0).color(DIM));
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(2), c32(c.empire(e).color));
            let mut t = RichText::new(&c.empire(e).name).size(16.0).strong();
            if e == HUMAN {
                t = t.color(GOLD);
            }
            ui.label(t);
        });
    });
}

fn battle_window(ctx: &egui::Context, defs: &Defs, c: &Campaign, b: &sovereign_sim::campaign::Battle, picked: &[Card], intents: &mut Vec<Intent>) {
    let d = cmap::province(b.province);
    let human_attacks = b.attacker == HUMAN;
    let title = if human_attacks { format!("Battle for {}", d.name) } else { format!("{} is invaded!", d.name) };
    egui::Window::new(RichText::new(title).size(18.0).strong())
        .frame(dialog_frame(ctx))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [-175.0, -20.0])
        .default_width(470.0)
        .show(ctx, |ui| {
            ui.set_min_width(450.0);
            ui.horizontal(|ui| {
                side_header(ui, c, b.attacker, "ATTACKER");
                ui.add_space(30.0);
                ui.label(RichText::new("vs").size(18.0).color(DIM));
                ui.add_space(30.0);
                side_header(ui, c, b.defender, "DEFENDER");
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("{} · {} · fort level {} · battle map: {}", d.terrain.name(), era_name(defs, b.era), b.fort, d.terrain.map_kind().name()))
                    .size(12.0)
                    .color(DIM),
            );
            ui.separator();
            let (att, def) = cbattle::battle_troops(c, b);
            egui::Grid::new("battle-troops").num_columns(3).spacing([40.0, 3.0]).show(ui, |ui| {
                ui.label(RichText::new("Attacker").strong());
                ui.label("");
                ui.label(RichText::new("Defender").strong());
                ui.end_row();
                for role in Role::ALL {
                    ui.label(format!("{}", att.get(role)));
                    ui.label(RichText::new(role.name()).color(DIM));
                    ui.label(format!("{}", def.get(role)));
                    ui.end_row();
                }
                ui.label(RichText::new(format!("{}", att.total())).strong());
                ui.label(RichText::new("Total").color(DIM));
                ui.label(RichText::new(format!("{} (incl. {} militia)", def.total(), b.militia.total())).strong());
                ui.end_row();
            });

            // cards
            ui.separator();
            let me = c.human();
            ui.label(RichText::new(format!("Your cards (play up to {MAX_CARDS_PER_BATTLE}):")).strong());
            ui.horizontal_wrapped(|ui| {
                let mut any = false;
                for card in Card::ALL {
                    let n = me.card_count(card);
                    if n == 0 {
                        continue;
                    }
                    any = true;
                    let on = picked.contains(&card);
                    let full = picked.len() >= MAX_CARDS_PER_BATTLE && !on;
                    let label = RichText::new(format!("{} ×{n}", card.name())).color(if on { Color32::from_rgb(30, 22, 8) } else { GOLD });
                    let btn = egui::Button::new(label).frame(true).fill(if on { GOLD } else { Color32::from_rgb(52, 44, 26) }).stroke(Stroke::new(1.0, alpha(GOLD, 0.6)));
                    let r = ui.add_enabled(!full, btn).on_hover_text(card.desc());
                    if r.clicked() {
                        intents.push(Intent::ToggleCard(card));
                    }
                }
                if !any {
                    ui.label(RichText::new("You hold no cards. Buy them from the side panel before a battle.").italics().color(DIM));
                }
            });
            let enemy_cards = if human_attacks { &b.defender_cards } else { &b.attacker_cards };
            if !enemy_cards.is_empty() {
                let names: Vec<&str> = enemy_cards.iter().map(|c| c.name()).collect();
                ui.label(RichText::new(format!("The enemy plays: {}", names.join(", "))).color(ATTACK));
            }

            // odds
            ui.separator();
            let odds = cbattle::odds(defs, c, b);
            let mine = if human_attacks { odds } else { 1.0 - odds };
            ui.label(RichText::new(format!("Predicted chance of victory: {:.0}%", mine * 100.0)).strong().color(odds_color(mine)));
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
            let split = r.left() + r.width() * odds;
            ui.painter().rect_filled(Rect::from_min_max(r.min, Pos2::new(split, r.max.y)), CornerRadius::same(3), c32(c.empire(b.attacker).color));
            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(split, r.min.y), r.max), CornerRadius::same(3), c32(c.empire(b.defender).color));
            ui.painter().rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, Color32::from_gray(20)), StrokeKind::Outside);
            ui.label(
                RichText::new(if human_attacks {
                    "Fight it yourself in real time, or let your generals auto-resolve it."
                } else {
                    "Defend in real time from your fortified city, or auto-resolve."
                })
                .size(12.0)
                .color(DIM),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let fight = egui::Button::new(RichText::new(if human_attacks { "  Fight Battle  " } else { "  Defend  " }).size(15.0).strong().color(Color32::from_rgb(30, 22, 8)))
                    .fill(GOLD);
                let fight = ui.add(fight);
                crate::ui::style::tag(ui.ctx(), "campaign-fight", fight.rect);
                if fight.clicked() {
                    intents.push(Intent::Fight);
                }
                if ui.add(egui::Button::new(RichText::new("Auto-resolve").size(15.0))).clicked() {
                    intents.push(Intent::AutoResolve);
                }
                if human_attacks && ui.add(egui::Button::new(RichText::new("Call off").size(15.0))).clicked() {
                    intents.push(Intent::CallOff);
                }
            });
        });
}

fn report_window(ctx: &egui::Context, c: &Campaign, rep: &BattleReport, intents: &mut Vec<Intent>) {
    let human_attacker = rep.attacker == HUMAN;
    let involved = human_attacker || rep.defender == HUMAN;
    let won = (rep.attacker_won() && human_attacker) || (!rep.attacker_won() && rep.defender == HUMAN);
    let (title, col) = if !involved {
        ("Battle report", LABEL)
    } else if won {
        ("Victory!", GOLD)
    } else {
        ("Defeat", ATTACK)
    };
    let pname = cmap::province(rep.province).name;
    egui::Window::new(RichText::new(title).size(20.0).strong().color(col))
        .id(egui::Id::unique("campaign-report"))
        .frame(dialog_frame(ctx))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [-175.0, -20.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            let (a, d) = (&c.empire(rep.attacker).name, &c.empire(rep.defender).name);
            let line = if rep.attacker_won() { format!("The {a} conquers {pname} from the {d}.") } else { format!("The {d} holds {pname} against the {a}.") };
            ui.label(RichText::new(line).size(15.0));
            if rep.capital_taken {
                ui.label(RichText::new("A capital has changed hands!").color(GOLD));
            }
            if let Some(e) = rep.eliminated {
                ui.label(RichText::new(format!("The {} has been destroyed.", c.empire(e).name)).color(Color32::from_rgb(200, 130, 220)));
            }
            ui.add_space(4.0);
            egui::Grid::new("report-grid").num_columns(3).spacing([18.0, 3.0]).show(ui, |ui| {
                ui.label("");
                ui.label(RichText::new("Fielded").color(DIM));
                ui.label(RichText::new("Lost").color(DIM));
                ui.end_row();
                ui.label(RichText::new(a).strong());
                ui.label(format!("{}", rep.attacker_before.total()));
                ui.label(RichText::new(format!("{}", rep.attacker_losses.total())).color(ATTACK));
                ui.end_row();
                ui.label(RichText::new(d).strong());
                ui.label(format!("{}", rep.defender_before.total()));
                ui.label(RichText::new(format!("{}", rep.defender_losses.total())).color(ATTACK));
                ui.end_row();
            });
            ui.label(RichText::new(if rep.auto { "Auto-resolved by your generals." } else { "Fought on the field." }).size(12.0).color(DIM));
            ui.add_space(6.0);
            let cont = ui.add(egui::Button::new(RichText::new("  Continue  ").size(15.0).strong()));
            crate::ui::style::tag(ui.ctx(), "campaign-report-continue", cont.rect);
            if cont.clicked() {
                intents.push(Intent::DismissReport);
            }
        });
}

fn outcome_window(ctx: &egui::Context, c: &Campaign, intents: &mut Vec<Intent>) {
    let won = c.status == CampaignStatus::Won;
    egui::Window::new(RichText::new(if won { "The Expanse is yours" } else { "Your realm has fallen" }).size(22.0).strong().color(if won { GOLD } else { ATTACK }))
        .id(egui::Id::unique("campaign-outcome"))
        .frame(dialog_frame(ctx))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [-175.0, -20.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            let me = c.human();
            ui.label(RichText::new(if won {
                format!("After {} turns the {} rules {}.", c.turn, me.name, cmap::CONTINENT_NAME)
            } else {
                format!("After {} turns the {} is no more.", c.turn, me.name)
            }));
            ui.label(format!("Battles won: {} · lost: {}", me.battles_won, me.battles_lost));
            ui.label(format!("Provinces held: {} of {}", c.province_count_of(HUMAN), c.provinces.len()));
            ui.add_space(6.0);
            if ui.button(RichText::new("Return to Menu").size(15.0)).clicked() {
                intents.push(Intent::SaveExit);
            }
        });
}

fn province_tooltip(ui: &mut egui::Ui, c: &Campaign, defs: &Defs, p: ProvinceId) {
    let d = cmap::province(p);
    ui.label(RichText::new(d.name).strong());
    ui.label(format!("{} · {}", c.empire(c.owner(p)).name, d.terrain.name()));
    ui.label(format!("Tribute {}{}", d.tribute + d.bonus.map_or(0, |b| b.tribute()), if c.fort(p) > 0 { format!(" · fort {}", c.fort(p)) } else { String::new() }));
    if let Some(b) = d.bonus {
        let extra = cmap::rare_index(defs.rares.len(), p).map_or(String::new(), |i| format!(" ({})", defs.rares[i].name));
        icon_label(ui, Icon::Diamond, RichText::new(format!("{}{extra}", b.name())).color(GOLD));
    }
    if let Some(a) = c.army_at(p) {
        ui.label(format!("Army: {}", a.troops));
    }
}

// ---------------------------------------------------------------------------
// Small widgets and map glyphs
// ---------------------------------------------------------------------------

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn odds_color(p: f32) -> Color32 {
    if p >= 0.65 {
        MARCH
    } else if p >= 0.45 {
        GOLD
    } else {
        ATTACK
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Star,
    Diamond,
}

/// A label with a small painted icon (the default fonts lack these symbols).
fn icon_label(ui: &mut egui::Ui, icon: Icon, text: RichText) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(13.0, 13.0), Sense::hover());
        match icon {
            Icon::Star => draw_star(ui.painter(), r.center(), 6.5, GOLD, GOLD),
            Icon::Diamond => draw_diamond(ui.painter(), r.center(), 5.0, GOLD),
        }
        ui.label(text);
    });
}

fn card_chip(ui: &mut egui::Ui, card: Card, n: u8) -> egui::Response {
    let text = if n > 1 { format!("{} ×{n}", card.name()) } else { card.name().to_string() };
    egui::Frame::new()
        .fill(Color32::from_rgb(52, 44, 26))
        .stroke(Stroke::new(1.0, alpha(GOLD, 0.6)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| ui.label(RichText::new(text).size(12.0).color(GOLD)))
        .response
}

fn troop_row(ui: &mut egui::Ui, t: Troops) {
    ui.horizontal_wrapped(|ui| {
        for r in Role::ALL {
            let n = t.get(r);
            if n > 0 {
                ui.label(RichText::new(format!("{n} {}", r.name())).color(LABEL));
            }
        }
    });
}

fn draw_sea(painter: &egui::Painter, rect: Rect, xf: &Xf, waves: &[(f32, f32)], time: f64) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), SEA_TOP);
    mesh.colored_vertex(rect.right_top(), SEA_TOP);
    mesh.colored_vertex(rect.right_bottom(), SEA_BOTTOM);
    mesh.colored_vertex(rect.left_bottom(), SEA_BOTTOM);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    // gentle, slowly drifting wave marks
    let drift = (time as f32 * 0.6).sin() * 2.0;
    let k = (4.0 * xf.s).clamp(2.5, 10.0);
    let stroke = Stroke::new(1.0, SEA_WAVE);
    for &(x, y) in waves {
        let p = xf.p((x + drift, y));
        if rect.expand(10.0).contains(p) {
            let pts = vec![p + Vec2::new(-k, 0.0), p + Vec2::new(-k * 0.5, -k * 0.4), p, p + Vec2::new(k * 0.5, -k * 0.4), p + Vec2::new(k, 0.0)];
            painter.add(Shape::line(pts, stroke));
        }
    }
}

/// Map title cartouche and a compass rose, placed in open sea.
fn draw_cartography(painter: &egui::Painter, xf: &Xf) {
    let s = xf.s;
    // title
    let title = "T H E   V A R N   E X P A N S E";
    let size = (13.0 * s.powf(0.7)).clamp(11.0, 26.0);
    let c = xf.p((612.0, 30.0));
    let r = painter.text(c + Vec2::new(1.0, 1.0), Align2::CENTER_CENTER, title, FontId::proportional(size), alpha(Color32::BLACK, 0.6));
    painter.text(c, Align2::CENTER_CENTER, title, FontId::proportional(size), alpha(Color32::from_rgb(222, 206, 160), 0.9));
    let orn = Stroke::new(1.2, alpha(GOLD, 0.6));
    for side in [-1.0f32, 1.0] {
        let x0 = if side < 0.0 { r.left() - 8.0 } else { r.right() + 8.0 };
        let x1 = x0 + side * size * 3.0;
        painter.line_segment([Pos2::new(x0, r.center().y), Pos2::new(x1, r.center().y)], orn);
        draw_diamond(painter, Pos2::new(x1 + side * 4.0, r.center().y), 3.5, alpha(GOLD, 0.7));
    }
    // compass rose
    let o = xf.p((196.0, 646.0));
    let rr = (26.0 * s).clamp(18.0, 70.0);
    painter.circle_stroke(o, rr * 0.62, Stroke::new(1.0, alpha(Color32::from_rgb(222, 206, 160), 0.45)));
    let light = alpha(Color32::from_rgb(232, 218, 176), 0.9);
    let dark = alpha(Color32::from_rgb(120, 104, 70), 0.9);
    for (i, &(dx, dy)) in [(0.0f32, -1.0f32), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)].iter().enumerate() {
        let len = if i % 2 == 0 { rr } else { rr * 0.72 };
        let d = Vec2::new(dx, dy);
        let n = Vec2::new(-dy, dx) * rr * 0.16;
        let tip = o + d * len;
        painter.add(Shape::convex_polygon(vec![o, tip, o + n], light, Stroke::NONE));
        painter.add(Shape::convex_polygon(vec![o, o - n, tip], dark, Stroke::NONE));
    }
    painter.text(o + Vec2::new(0.0, -rr - 8.0), Align2::CENTER_CENTER, "N", FontId::proportional((rr * 0.42).clamp(10.0, 22.0)), light);
}

fn draw_glyph(painter: &egui::Painter, t: ProvinceTerrain, p: Pos2, k: f32, col: Color32, fill: Color32, seed: u32) {
    let st = Stroke::new((k * 0.16).clamp(0.8, 1.8), col);
    match t {
        ProvinceTerrain::Mountains => {
            let pts = vec![p + Vec2::new(-k, k * 0.55), p + Vec2::new(-k * 0.1, -k * 0.75), p + Vec2::new(k * 0.85, k * 0.55)];
            painter.add(Shape::convex_polygon(pts, shade(fill, 0.78), st));
            let cap = vec![p + Vec2::new(-k * 0.38, -k * 0.27), p + Vec2::new(-k * 0.1, -k * 0.75), p + Vec2::new(k * 0.2, -k * 0.27)];
            painter.add(Shape::convex_polygon(cap, Color32::from_rgb(236, 236, 240), Stroke::NONE));
        }
        ProvinceTerrain::Hills => {
            let mut pts = Vec::new();
            for i in 0..=6 {
                let a = std::f32::consts::PI * (i as f32 / 6.0);
                pts.push(p + Vec2::new(-a.cos() * k * 0.8, -a.sin() * k * 0.45 + k * 0.2));
            }
            painter.add(Shape::line(pts, st));
        }
        ProvinceTerrain::Forest => {
            for (dx, sc) in [(-0.45f32, 0.8f32), (0.4, 1.0)] {
                let c = p + Vec2::new(dx * k, 0.0);
                let pts = vec![c + Vec2::new(-k * 0.45 * sc, k * 0.45), c + Vec2::new(0.0, -k * 0.75 * sc), c + Vec2::new(k * 0.45 * sc, k * 0.45)];
                painter.add(Shape::convex_polygon(pts, alpha(shade(fill, 0.68), 0.9), Stroke::NONE));
            }
        }
        ProvinceTerrain::Desert => {
            let mut pts = Vec::new();
            for i in 0..=8 {
                let x = -1.0 + i as f32 / 4.0;
                pts.push(p + Vec2::new(x * k, (x * x - 1.0) * k * 0.3));
            }
            painter.add(Shape::line(pts, st));
        }
        ProvinceTerrain::Tundra => {
            for a in [0.0f32, 1.047, 2.094] {
                let d = Vec2::new(a.cos(), a.sin()) * k * 0.5;
                painter.line_segment([p - d, p + d], Stroke::new(st.width, alpha(Color32::from_rgb(240, 246, 255), 0.8)));
            }
        }
        ProvinceTerrain::Marsh => {
            painter.line_segment([p + Vec2::new(-k * 0.7, k * 0.4), p + Vec2::new(k * 0.7, k * 0.4)], st);
            for dx in [-0.4f32, 0.0, 0.4] {
                painter.line_segment([p + Vec2::new(dx * k, k * 0.4), p + Vec2::new(dx * k + k * 0.08, -k * 0.35)], st);
            }
        }
        ProvinceTerrain::Steppe | ProvinceTerrain::Plains => {
            for dx in [-0.45f32, 0.0, 0.45] {
                let b = p + Vec2::new(dx * k, k * 0.3);
                painter.line_segment([b, b + Vec2::new(-k * 0.15, -k * 0.45)], st);
                painter.line_segment([b, b + Vec2::new(k * 0.15, -k * 0.45)], st);
            }
        }
        ProvinceTerrain::River => {
            let mut pts = Vec::new();
            for i in 0..=8 {
                let x = -1.0 + i as f32 / 4.0;
                pts.push(p + Vec2::new(x * k, (x * 3.0).sin() * k * 0.25));
            }
            painter.add(Shape::line(pts, Stroke::new(st.width * 1.2, alpha(Color32::from_rgb(90, 140, 185), 0.85))));
        }
        ProvinceTerrain::Lakes => {
            if seed.is_multiple_of(2) {
                painter.circle_filled(p, k * 0.55, alpha(Color32::from_rgb(70, 120, 160), 0.9));
            } else {
                painter.circle_filled(p, k * 0.22, col);
            }
        }
        ProvinceTerrain::Coast | ProvinceTerrain::Isles => {
            painter.circle_filled(p, k * 0.14, col);
            painter.circle_filled(p + Vec2::new(k * 0.4, k * 0.15), k * 0.1, col);
        }
    }
}

/// Arrow between two map points; `label` is (text, font size) drawn on the shaft.
fn draw_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, col: Color32, width: f32, dashed: bool, label: Option<(&str, f32)>) {
    let d = to - from;
    let len = d.length();
    if len < 30.0 {
        return;
    }
    let dir = d / len;
    let a = from + dir * 16.0;
    let b = to - dir * 18.0;
    let head = (width * 3.6).max(9.0);
    let shaft_end = b - dir * head * 0.8;
    let outline = Stroke::new(width + 2.5, alpha(Color32::BLACK, 0.45));
    painter.line_segment([a, shaft_end], outline);
    if dashed {
        for sh in Shape::dashed_line(&[a, shaft_end], Stroke::new(width, col), 7.0, 5.0) {
            painter.add(sh);
        }
    } else {
        painter.line_segment([a, shaft_end], Stroke::new(width, col));
    }
    let n = Vec2::new(-dir.y, dir.x);
    let tri = vec![b, b - dir * head + n * head * 0.55, b - dir * head - n * head * 0.55];
    painter.add(Shape::convex_polygon(tri, col, Stroke::new(1.0, alpha(Color32::BLACK, 0.6))));
    // short arrows have no room for a tag (the side panel lists the odds)
    if let Some((text, font)) = label.filter(|_| (shaft_end - a).length() > 48.0) {
        let m = a + (shaft_end - a) * 0.55;
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(font * 0.9), Color32::WHITE);
        let r = Align2::CENTER_CENTER.anchor_size(m, galley.size()).expand2(Vec2::new(5.0, 2.0));
        painter.rect_filled(r, CornerRadius::same(4), alpha(Color32::from_rgb(20, 16, 14), 0.85));
        painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, col), StrokeKind::Inside);
        painter.galley(r.min + Vec2::new(5.0, 2.0), galley, Color32::WHITE);
    }
}

fn draw_star(painter: &egui::Painter, c: Pos2, r: f32, fill: Color32, inner: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, fill);
    let mut outline = Vec::with_capacity(10);
    for i in 0..10 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rr = if i % 2 == 0 { r } else { r * 0.45 };
        let p = c + Vec2::new(a.cos(), a.sin()) * rr;
        outline.push(p);
        mesh.colored_vertex(p, fill);
    }
    for i in 0..10u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
    }
    painter.add(Shape::closed_line(outline, Stroke::new(2.0, alpha(Color32::BLACK, 0.7))));
    painter.add(Shape::mesh(mesh));
    painter.circle_filled(c, r * 0.2, inner);
}

fn draw_diamond(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let pts = vec![c + Vec2::new(0.0, -r), c + Vec2::new(r * 0.75, 0.0), c + Vec2::new(0.0, r), c + Vec2::new(-r * 0.75, 0.0)];
    painter.add(Shape::convex_polygon(pts, col, Stroke::new(1.0, alpha(Color32::BLACK, 0.7))));
}

fn draw_fort(painter: &egui::Painter, c: Pos2, size: f32) {
    let w = size * 0.75;
    let h = size * 0.6;
    let body = Rect::from_center_size(c + Vec2::new(0.0, h * 0.1), Vec2::new(w, h));
    let col = Color32::from_rgb(205, 200, 190);
    painter.rect_filled(body, CornerRadius::ZERO, col);
    let m = w / 5.0;
    for i in [0.0f32, 2.0, 4.0] {
        painter.rect_filled(Rect::from_min_size(Pos2::new(body.left() + i * m, body.top() - m), Vec2::new(m, m)), CornerRadius::ZERO, col);
    }
    painter.rect_stroke(body, CornerRadius::ZERO, Stroke::new(1.0, alpha(Color32::BLACK, 0.7)), StrokeKind::Outside);
}

/// Crossed swords: blades from the lower corners to the upper ones, with cross-guards.
fn draw_swords(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let back = Stroke::new(4.0, alpha(Color32::BLACK, 0.7));
    let blade = Stroke::new(2.0, col);
    for sx in [-1.0f32, 1.0] {
        let hilt = c + Vec2::new(sx * r, r);
        let tip = c + Vec2::new(-sx * r, -r);
        let dir = (tip - hilt).normalized();
        let n = Vec2::new(-dir.y, dir.x);
        let guard = hilt + dir * r * 0.55;
        for st in [back, blade] {
            painter.line_segment([hilt, tip], st);
            painter.line_segment([guard - n * r * 0.4, guard + n * r * 0.4], st);
        }
    }
}

fn draw_army(painter: &egui::Painter, p: Pos2, font: f32, col: Color32, troops: u32, moved: bool, selected: bool) {
    let text = format!("{troops}");
    let fsz = font * 0.92;
    let galley = painter.layout_no_wrap(text, FontId::proportional(fsz), Color32::WHITE);
    let w = galley.size().x + fsz * 1.5;
    let h = fsz * 1.45;
    let r = Rect::from_center_size(p, Vec2::new(w.max(h * 1.6), h));
    let fill = if moved { mix(col, Color32::from_gray(60), 0.5) } else { col };
    painter.rect_filled(r.translate(Vec2::new(1.5, 2.0)), CornerRadius::same(4), alpha(Color32::BLACK, 0.5));
    painter.rect_filled(r, CornerRadius::same(4), shade(fill, 0.85));
    let border = if selected { Stroke::new(2.2, GOLD) } else { Stroke::new(1.3, alpha(Color32::WHITE, if moved { 0.4 } else { 0.85 })) };
    painter.rect_stroke(r, CornerRadius::same(4), border, StrokeKind::Inside);
    // little banner pole on the left
    let pole_x = r.left() + h * 0.42;
    painter.line_segment([Pos2::new(pole_x, r.top() + h * 0.2), Pos2::new(pole_x, r.bottom() - h * 0.2)], Stroke::new(1.4, alpha(Color32::WHITE, 0.9)));
    let flag = vec![
        Pos2::new(pole_x, r.top() + h * 0.2),
        Pos2::new(pole_x + h * 0.38, r.top() + h * 0.33),
        Pos2::new(pole_x, r.top() + h * 0.48),
    ];
    painter.add(Shape::convex_polygon(flag, alpha(Color32::WHITE, 0.9), Stroke::NONE));
    let tp = Pos2::new(r.right() - (r.width() - h * 0.7) * 0.5 - galley.size().x * 0.5, r.center().y - galley.size().y * 0.5);
    painter.galley(tp, galley, Color32::WHITE);
}
