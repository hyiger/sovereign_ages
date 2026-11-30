//! Bottom-right command card: context buttons with hotkeys for the current
//! selection — build menu by category for workers, train/research/era buttons
//! for buildings, orders/stances/abilities for units.
//!
//! Hotkeys are assigned per page from each button's name, skipping letters
//! reserved for global commands (W A S D Q E H P T B X). `B` cycles pages.

use super::describe;
use super::style::{self, pal, CmdGlyph};
use crate::client::Session;
use crate::input::{self, Targeting};
use egui::{Align2, Color32, CornerRadius, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};

pub const COLS: usize = 4;
pub const ROWS: usize = 3;
const BTN: Vec2 = Vec2::new(64.0, 50.0);
const PAD: f32 = 4.0;
const RESERVED: &str = "WASDQEHPTBX";

#[derive(Default)]
pub struct CardState {
    pub page: usize,
    key: u64,
}

#[derive(Clone, Copy)]
enum Glyph {
    Unit(UnitClass),
    Building(BuildingTypeId),
    Cmd(CmdGlyph),
}

#[derive(Clone)]
enum Act {
    Place(BuildingTypeId),
    Train(UnitLineId),
    Research(TechId),
    Era,
    Gov,
    Market,
    Stance(Stance),
    AttackMove,
    Patrol,
    Explore,
    Stop,
    Garrison,
    Ungarrison,
    Delete,
    Ability(usize, bool, String),
    Rally,
}

struct Btn {
    glyph: Glyph,
    label: String,
    /// Fixed hotkey label (handled elsewhere), e.g. "A" for attack-move.
    fixed_key: Option<&'static str>,
    hotkey: Option<Key>,
    enabled: bool,
    affordable: bool,
    active: bool,
    badge: Option<String>,
    /// Fraction of a cooldown/progress overlay (0..1).
    progress: Option<f32>,
    title: String,
    cost: Option<Res>,
    time: Option<f32>,
    lines: Vec<(String, Color32)>,
    reason: Option<String>,
    hint: Option<&'static str>,
    act: Act,
}

impl Btn {
    fn new(glyph: Glyph, title: impl Into<String>, act: Act) -> Btn {
        let title = title.into();
        Btn {
            glyph,
            label: title.clone(),
            fixed_key: None,
            hotkey: None,
            enabled: true,
            affordable: true,
            active: false,
            badge: None,
            progress: None,
            title,
            cost: None,
            time: None,
            lines: Vec::new(),
            reason: None,
            hint: None,
            act,
        }
    }
    fn line(mut self, text: impl Into<String>, c: Color32) -> Btn {
        self.lines.push((text.into(), c));
        self
    }
    fn reason(mut self, r: Option<String>) -> Btn {
        if r.is_some() {
            self.enabled = false;
            self.reason = r;
        }
        self
    }
}

fn key_for(c: char) -> Option<Key> {
    Key::from_name(&c.to_ascii_uppercase().to_string())
}

fn assign_hotkeys(btns: &mut [Btn]) {
    let mut used: Vec<char> = RESERVED.chars().collect();
    for b in btns.iter_mut() {
        if b.fixed_key.is_some() {
            continue;
        }
        let pick = b.title.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).find(|c| !used.contains(c)).or_else(|| ('A'..='Z').find(|c| !used.contains(c)));
        if let Some(c) = pick {
            used.push(c);
            b.hotkey = key_for(c);
        }
    }
}

fn era_name(defs: &Defs, era: u8) -> String {
    defs.eras.get(era as usize).map_or_else(|| format!("era {era}"), |e| e.name.clone())
}

// ---------------------------------------------------------------------------
// Button builders
// ---------------------------------------------------------------------------

/// Why `viewer` cannot place any `bt` right now, independent of the site: the
/// availability part of `production::can_place` (era, research, city limit,
/// one-per-match wonders, per-player limits), in the same order, with
/// player-facing wording. Site rules (terrain, territory, distances) are shown
/// on the placement ghost instead.
pub fn building_block(defs: &Defs, w: &World, viewer: PlayerId, bt: BuildingTypeId) -> Option<String> {
    let bd = defs.building(bt);
    let p = w.player(viewer);
    if bd.era > p.era {
        return Some(format!("Requires the {}", era_name(defs, bd.era)));
    }
    if let Some(t) = defs.building_requires[bt.idx()].filter(|t| !p.has_tech(*t)) {
        return Some(format!("Requires research: {}", defs.tech(t).name));
    }
    if bd.is_city && p.city_count >= p.mods.city_limit {
        return Some(format!("City limit reached ({}/{}) — research Civic to found more", p.city_count, p.mods.city_limit));
    }
    if bd.category == BuildingCategory::Wonder {
        // one of each per match, built or under construction (the rule is public,
        // so a rival's site is named only once it is completed)
        if let Some(o) = w.entities.iter().find(|e| !e.dead && e.kind == EntityKind::Building(bt)) {
            return Some(match (o.owner == viewer, o.is_constructed()) {
                (true, true) => "You own this wonder — one per match".to_string(),
                (true, false) => "You are already building this wonder".to_string(),
                (false, false) => "Another nation is already building this wonder".to_string(),
                (false, true) => {
                    let who = w.players.get(o.owner as usize).map_or("a rival".into(), |p| p.name.clone());
                    format!("Already completed by {who} — one per match")
                }
            });
        }
    }
    if let Some(maxn) = bd.placement.max_per_player {
        let n = w.owned(viewer).filter(|e| e.kind == EntityKind::Building(bt)).count();
        if n >= maxn as usize {
            return Some(format!("Limit of {maxn} per player reached"));
        }
    }
    None
}

/// Footprint origin of `bt` centred on `pos` (used to price a building near the builders).
fn origin_near(defs: &Defs, bt: BuildingTypeId, pos: glam::Vec2) -> IVec2 {
    Map::footprint_origin(pos, defs.building(bt).footprint)
}

fn build_button(defs: &Defs, w: &World, viewer: PlayerId, bt: BuildingTypeId, near: Option<glam::Vec2>) -> Btn {
    let bd = defs.building(bt);
    let p = w.player(viewer);
    // what `place_foundation` would charge near the builders (first farms may be free)
    let cost = match near {
        Some(pos) => production::placement_cost(defs, w, viewer, bt, origin_near(defs, bt, pos)),
        None => w.building_cost(defs, viewer, bt),
    };
    let reason = building_block(defs, w, viewer, bt);
    let mut b = Btn::new(Glyph::Building(bt), bd.name.clone(), Act::Place(bt));
    b.cost = Some(cost);
    b.time = Some(w.build_time(defs, viewer, bt));
    b.affordable = p.res.covers(&cost);
    if cost.is_zero() && !w.building_cost(defs, viewer, bt).is_zero() {
        b = b.line("Free here: the first one of this city costs nothing", pal::GOLD);
    }
    if !bd.desc.is_empty() {
        b = b.line(bd.desc.clone(), pal::TEXT);
    }
    for e in &bd.effects {
        b = b.line(describe::effect(defs, e), pal::GREEN);
    }
    if let Some(g) = &bd.gather {
        if let Some(r) = g.resource {
            if g.max_workers > 0 {
                b = b.line(format!("Gathers {} · up to {} workers", r.name(), g.max_workers), pal::TEXT_DIM);
            } else {
                b = b.line(format!("Gathers {}", r.name()), pal::TEXT_DIM);
            }
        }
    }
    let pl = &bd.placement;
    let mut rules = Vec::new();
    if pl.own_territory {
        rules.push("inside your territory".to_string());
    }
    if let Some(d) = pl.near_city {
        rules.push(format!("within {d:.0} tiles of a city"));
    }
    if let Some(d) = pl.on_deposit {
        rules.push(format!(
            "on {}",
            match d {
                DepositKind::Forest => "forest".to_string(),
                DepositKind::Ore => "an ore deposit".to_string(),
                DepositKind::Oil => "an oil seep".to_string(),
                DepositKind::Fish => "fish".to_string(),
                DepositKind::Rare(_) => "a rare resource".to_string(),
            }
        ));
    }
    if let Some(DepositKind::Forest) = bd.gather.as_ref().and_then(|g| g.needs) {
        rules.push("near forest".into());
    }
    if pl.coastal {
        rules.push("on the coast".into());
    }
    if let Some(n) = pl.max_per_city {
        rules.push(format!("max {n} per city"));
    }
    if let Some(d) = pl.min_city_distance {
        rules.push(format!("{d:.0}+ tiles from other cities"));
    }
    if !rules.is_empty() {
        b = b.line(format!("Place {}. Footprint {}×{}.", rules.join(", "), bd.footprint.0, bd.footprint.1), pal::TEXT_DIM);
    }
    if bd.wonder_points > 0 {
        b = b.line(format!("{} wonder points while standing", bd.wonder_points), pal::GOLD);
    }
    b.hint = Some("Click, then left-click to place. Shift keeps placing.");
    b.reason(reason)
}

fn unit_lines(defs: &Defs, w: &World, owner: PlayerId, ut: UnitTypeId) -> Vec<(String, Color32)> {
    let ud = defs.unit(ut);
    let mut v = Vec::new();
    let mut st = vec![format!("HP {:.0}", w.unit_type_stat(defs, owner, ut, UnitStat::Hp))];
    if let Some(a) = &ud.attack {
        st.push(format!("Attack {:.0}", w.unit_type_stat(defs, owner, ut, UnitStat::Damage)));
        let r = w.unit_type_stat(defs, owner, ut, UnitStat::Range);
        st.push(if r < 1.0 { "melee".into() } else { format!("range {r:.0}") });
        if !a.bonus_vs.is_empty() {
            let bonus: Vec<String> = a.bonus_vs.iter().map(|(c, k)| format!("×{k} vs {}", describe::armor_name(*c))).collect();
            v.push((bonus.join(", "), pal::GREEN));
        }
    }
    st.push(format!("armor {:.0}%", w.unit_type_stat(defs, owner, ut, UnitStat::Armor) * 100.0));
    st.push(format!("speed {:.1}", w.unit_type_stat(defs, owner, ut, UnitStat::Speed)));
    v.insert(0, (st.join(" · "), pal::TEXT_DIM));
    for a in &ud.abilities {
        let (n, d, _) = describe::ability(a);
        v.push((format!("{n}: {d}"), pal::BRONZE));
    }
    v
}

fn train_button(defs: &Defs, w: &World, viewer: PlayerId, bld: &Entity, line: UnitLineId, trainable: &[UnitLineId]) -> Btn {
    let p = w.player(viewer);
    let ld = defs.line(line);
    let ut = p.line_unit(defs, line);
    let bs = bld.b();
    let queued = bs.queue.iter().filter(|q| **q == ProdItem::Train(line)).count();
    let Some(ut) = ut else {
        let first_era = p.line_tiers[line.idx()].first().map_or(0, |u| defs.unit(*u).era);
        let mut b = Btn::new(Glyph::Unit(ld.class), ld.name.clone(), Act::Train(line));
        b = b.reason(Some(format!("Available in the {}", era_name(defs, first_era))));
        return b;
    };
    let ud = defs.unit(ut);
    // the price `queue_train` charges (nation specials such as cheaper ships included)
    let cost = production::train_cost(defs, w, viewer, ut);
    let mut b = Btn::new(Glyph::Unit(ud.class), ud.name.clone(), Act::Train(line));
    b.cost = Some(cost);
    b.time = Some(w.train_time(defs, viewer, ut));
    b.affordable = p.res.covers(&cost);
    if queued > 0 {
        b.badge = Some(queued.to_string());
        if bs.queue.front() == Some(&ProdItem::Train(line)) {
            b.progress = Some(production::queue_progress(defs, w, bld.id));
        }
    }
    if !ud.desc.is_empty() {
        b = b.line(ud.desc.clone(), pal::TEXT);
    } else if !ld.desc.is_empty() {
        b = b.line(ld.desc.clone(), pal::TEXT);
    }
    for l in unit_lines(defs, w, viewer, ut) {
        b.lines.push(l);
    }
    b = b.line(format!("Population {}", ud.pop), pal::TEXT_DIM);
    if bs.disabled > 0.0 {
        // queueing still works; production resumes when the sabotage wears off
        b = b.line(format!("Sabotaged: production halted for {}", style::fmt_secs(bs.disabled)), pal::AMBER);
    }
    b.hint = Some("Click: train 1 · Shift-click: train 5 · Right-click: cancel one");
    // the same checks, in the same order, as `production::queue_train`
    let reason = if !bs.constructed {
        Some("Building under construction".to_string())
    } else if !trainable.contains(&line) {
        Some("Not available here".to_string())
    } else if bs.queue.len() >= (defs.rules.queue_limit as usize).max(1) {
        Some("Production queue full".to_string())
    } else if ud.pop > 0 && p.pop + ud.pop as u32 > p.mods.pop_cap {
        Some(format!("Population cap reached ({}/{}) — research Martial", p.pop, p.mods.pop_cap))
    } else {
        None
    };
    b.reason(reason)
}

/// The unit a line-upgrade tech actually produces for this player (nation-unique
/// units replace the standard tier at the same position in the line).
pub fn upgrade_unit(defs: &Defs, p: &PlayerState, u: UnitTypeId) -> UnitTypeId {
    let line = defs.unit_line[u.idx()];
    let Some(i) = defs.line_tiers[line.idx()].iter().position(|x| *x == u) else { return u };
    p.line_tiers.get(line.idx()).and_then(|t| t.get(i)).copied().unwrap_or(u)
}

fn tech_button(defs: &Defs, w: &World, viewer: PlayerId, bld: &Entity, t: TechId) -> Btn {
    let p = w.player(viewer);
    let td = defs.tech(t);
    let cost = w.tech_cost(defs, viewer, t);
    let upgrade = td.upgrade_to.map(|u| upgrade_unit(defs, p, u));
    let glyph = match upgrade {
        Some(u) => Glyph::Unit(defs.unit(u).class),
        None => Glyph::Cmd(CmdGlyph::Research),
    };
    let title = match upgrade {
        Some(u) => format!("Upgrade to {}", defs.unit(u).name),
        None => td.name.clone(),
    };
    let mut b = Btn::new(glyph, title, Act::Research(t));
    if let Some(u) = upgrade {
        b.label = format!("↑ {}", defs.unit(u).name);
        if defs.unit(u).nation.is_some() {
            b = b.line("Nation-unique unit", pal::BRONZE);
        }
    }
    b.cost = Some(cost);
    b.time = Some(w.tech_time(defs, viewer, t));
    b.affordable = p.res.covers(&cost);
    b.hint = Some("Click: research · Right-click: cancel");
    if let Some(tr) = td.track {
        b = b.line(format!("{} track, level {}", describe::track_name(tr), td.level), pal::BRONZE);
    }
    if !td.desc.is_empty() {
        b = b.line(td.desc.clone(), pal::TEXT);
    }
    for e in &td.effects {
        b = b.line(describe::effect(defs, e), pal::GREEN);
    }
    if let Some(u) = upgrade {
        for l in unit_lines(defs, w, viewer, u) {
            b.lines.push(l);
        }
        b = b.line("Existing units of the line are upgraded too.", pal::TEXT_DIM);
    }
    let researching = p.researching.get(t.idx()).copied().unwrap_or(false);
    b.active = researching;
    if researching && bld.b().queue.front() == Some(&ProdItem::Research(t)) {
        b.progress = Some(production::queue_progress(defs, w, bld.id));
    }
    // `production::queue_research`: availability, then queue space (instant upgrades skip the queue)
    let instant = td.upgrade_to.is_some() && p.mods.has_special("instant_upgrade");
    let reason = match production::tech_status(defs, w, viewer, t) {
        Err(_) if researching => Some("Being researched".to_string()),
        Err(e) => Some(e),
        Ok(()) if !instant && bld.b().queue.len() >= (defs.rules.queue_limit as usize).max(1) => Some("Production queue full".to_string()),
        Ok(()) => None,
    };
    b.reason(reason)
}

fn era_button(defs: &Defs, w: &World, viewer: PlayerId, bld: &Entity) -> Option<Btn> {
    let p = w.player(viewer);
    let next = p.era as usize + 1;
    let ed = defs.eras.get(next)?;
    let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Era), format!("Advance to the {}", ed.name), Act::Era);
    b.label = ed.name.split_whitespace().next().unwrap_or("Advance").to_string();
    // the checks of `production::queue_era`, in order
    let reason = match w.era_cost(defs, viewer) {
        None => Some("Final era for this match".to_string()),
        Some(cost) => {
            b.cost = Some(cost);
            b.time = Some(w.era_time(defs, viewer));
            b.affordable = p.res.covers(&cost);
            b.hint = Some("Click: advance · Right-click: cancel");
            let have = p.non_upgrade_techs(defs);
            if p.era_researching {
                b.active = true;
                if bld.b().queue.front() == Some(&ProdItem::AdvanceEra) {
                    b.progress = Some(production::queue_progress(defs, w, bld.id));
                }
                Some("Already advancing".to_string())
            } else if have < ed.min_techs as u32 {
                Some(format!("Research {} more techs first ({have}/{})", ed.min_techs as u32 - have, ed.min_techs))
            } else if bld.b().queue.len() >= (defs.rules.queue_limit as usize).max(1) {
                Some("Production queue full".to_string())
            } else {
                None
            }
        }
    };
    if !ed.desc.is_empty() {
        b = b.line(ed.desc.clone(), pal::TEXT);
    }
    b = b.line(format!("Requires {} researched techs (not counting unit upgrades).", ed.min_techs), pal::TEXT_DIM);
    b = b.line("New units, buildings and higher gather caps await.", pal::TEXT_DIM);
    Some(b.reason(reason))
}

// ---------------------------------------------------------------------------
// Page assembly
// ---------------------------------------------------------------------------

struct Page {
    title: &'static str,
    btns: Vec<Btn>,
}

fn chunk(title: &'static str, btns: Vec<Btn>, out: &mut Vec<Page>) {
    let per = COLS * ROWS;
    let mut it = btns.into_iter().peekable();
    while it.peek().is_some() {
        let v: Vec<Btn> = it.by_ref().take(per).collect();
        out.push(Page { title, btns: v });
    }
}

fn unit_orders(defs: &Defs, w: &World, units: &[EntityId], military: bool) -> Vec<Btn> {
    let mut v = Vec::new();
    let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Stop), "Stop", Act::Stop);
    b.fixed_key = Some("S");
    b = b.line("Cancel all orders.", pal::TEXT_DIM);
    v.push(b);
    if military {
        let mut b = Btn::new(Glyph::Cmd(CmdGlyph::AttackMove), "Attack-move", Act::AttackMove);
        b.fixed_key = Some("A");
        b = b.line("Move to a point, engaging enemies on the way. Click an enemy to attack it.", pal::TEXT_DIM);
        v.push(b);
        v.push(Btn::new(Glyph::Cmd(CmdGlyph::Patrol), "Patrol", Act::Patrol).line("Walk back and forth between here and a point, engaging enemies.", pal::TEXT_DIM));
    }
    let mobile = units.iter().any(|u| w.entities.get(*u).is_some_and(|e| w.unit_stat(defs, e, UnitStat::Speed) > 0.0));
    if mobile {
        let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Explore), "Explore", Act::Explore)
            .line("Scout unexplored land on its own; returns home when nothing reachable is left.", pal::TEXT)
            .line("Keeps out of the range of known towers, forts, cities and armies. Never chases enemies.", pal::TEXT_DIM);
        b.fixed_key = Some("X");
        b.hint = Some("Shift: explore after the current orders");
        b.active = units.iter().all(|u| w.entities.get(*u).and_then(|e| e.unit.as_ref()).is_some_and(|us| matches!(us.order, Order::Explore { .. })));
        v.push(b);
    }
    v.push(Btn::new(Glyph::Cmd(CmdGlyph::Garrison), "Garrison", Act::Garrison).line("Enter a friendly building (Alt + right-click). Garrisoned units are protected and add arrows.", pal::TEXT_DIM));
    if military {
        let current: Vec<Stance> = units.iter().filter_map(|u| w.entities.get(*u).and_then(|e| e.unit.as_ref()).map(|u| u.stance)).collect();
        for (st, g) in [(Stance::Aggressive, CmdGlyph::Aggressive), (Stance::Defensive, CmdGlyph::Defensive), (Stance::StandGround, CmdGlyph::StandGround), (Stance::Passive, CmdGlyph::Passive)] {
            let mut b = Btn::new(Glyph::Cmd(g), describe::stance_name(st), Act::Stance(st)).line(describe::stance_desc(st), pal::TEXT_DIM);
            b.active = !current.is_empty() && current.iter().all(|c| *c == st);
            v.push(b);
        }
    }
    // active abilities (from the first unit of each type; big selections hold few types)
    let mut seen: Vec<String> = Vec::new();
    let mut types: Vec<UnitTypeId> = Vec::new();
    for u in units {
        let Some(e) = w.entities.get(*u) else { continue };
        let Some(ut) = e.unit_type() else { continue };
        if types.contains(&ut) {
            continue;
        }
        types.push(ut);
        for (i, a) in defs.unit(ut).abilities.iter().enumerate() {
            let (name, desc, cd) = describe::ability(a);
            let Some(cd) = cd else { continue };
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            let targeted = matches!(a, Ability::Sabotage { .. });
            // usable while any selected unit with this ability is ready (`use_ability` skips the others)
            let remain = units
                .iter()
                .filter_map(|u| w.entities.get(*u))
                .filter(|o| o.unit_type().is_some_and(|t| defs.unit(t).abilities.iter().any(|x| describe::ability(x).0 == name)))
                .map(|o| o.u().ability_cooldown)
                .fold(f32::MAX, f32::min);
            let remain = if remain == f32::MAX { 0.0 } else { remain };
            let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Ability), name.clone(), Act::Ability(i, targeted, name.clone())).line(desc, pal::TEXT).line(format!("Cooldown {}", style::fmt_secs(cd)), pal::TEXT_DIM);
            if remain > 0.0 {
                b.progress = Some(1.0 - (remain / cd).clamp(0.0, 1.0));
                b.badge = Some(style::fmt_secs(remain));
                b = b.reason(Some(format!("Recharging: {}", style::fmt_secs(remain))));
            }
            v.push(b);
        }
    }
    let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Delete), "Delete", Act::Delete).line("Remove the selected units.", pal::TEXT_DIM);
    b.fixed_key = Some("Del");
    v.push(b);
    v
}

fn build_pages(defs: &Defs, w: &World, viewer: PlayerId, near: Option<glam::Vec2>) -> Vec<Page> {
    let groups: [(&'static str, &[BuildingCategory]); 4] = [
        ("Economy", &[BuildingCategory::City, BuildingCategory::Economy]),
        ("Military", &[BuildingCategory::Military, BuildingCategory::Defense]),
        ("Civic", &[BuildingCategory::Research, BuildingCategory::Government]),
        ("Wonders", &[BuildingCategory::Wonder]),
    ];
    let mut out = Vec::new();
    for (title, cats) in groups {
        let mut btns: Vec<(u8, Btn)> = defs
            .buildings
            .iter()
            .enumerate()
            .filter(|(_, b)| cats.contains(&b.category))
            .map(|(i, b)| (b.era, build_button(defs, w, viewer, BuildingTypeId(i as u16), near)))
            .collect();
        btns.sort_by_key(|(e, _)| *e);
        chunk(title, btns.into_iter().map(|(_, b)| b).collect(), &mut out);
    }
    out
}

/// The selected building that production commands go to: the constructed one
/// with the shortest queue (the first on ties).
fn primary_building<'a>(w: &'a World, blds: &[EntityId]) -> Option<&'a Entity> {
    let all: Vec<&Entity> = blds.iter().filter_map(|id| w.entities.get(*id)).collect();
    all.iter().filter(|e| e.is_constructed()).min_by_key(|e| e.b().queue.len()).or(all.first()).copied()
}

fn building_pages(defs: &Defs, w: &World, viewer: PlayerId, blds: &[EntityId]) -> Vec<Page> {
    let Some(first) = primary_building(w, blds) else { return Vec::new() };
    let bt = first.building_type().unwrap();
    let bd = defs.building(bt);
    let mut train = Vec::new();
    let mut research = Vec::new();
    let mut util = Vec::new();
    if first.is_constructed() {
        let trainable = production::trainable_lines(defs, w, viewer, first.id);
        for &line in &defs.building_trains[bt.idx()] {
            train.push(train_button(defs, w, viewer, first, line, &trainable));
        }
        if bd.advances_era {
            if let Some(b) = era_button(defs, w, viewer, first) {
                research.push(b);
            }
        }
        let p = w.player(viewer);
        for &t in &defs.building_techs[bt.idx()] {
            if p.has_tech(t) {
                continue;
            }
            // hide chained techs until their predecessors are done (keeps the card short)
            if defs.tech_requires[t.idx()].iter().any(|r| !p.has_tech(*r) && !p.researching.get(r.idx()).copied().unwrap_or(false)) {
                continue;
            }
            // line upgrades already reached (later start eras grant them)
            if let Some(u) = defs.tech(t).upgrade_to {
                if p.line_unit(defs, defs.unit_line[u.idx()]).is_some_and(|cur| defs.unit(cur).era >= defs.unit(u).era) {
                    continue;
                }
            }
            research.push(tech_button(defs, w, viewer, first, t));
        }
        if bd.government_seat {
            let gov = p.government.map(|g| defs.government(g).name.clone());
            let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Government), "Government", Act::Gov)
                .line("Choose a government. Each grants bonuses and a heroic leader.", pal::TEXT)
                .line(format!("Current: {}", gov.unwrap_or_else(|| "none".into())), pal::TEXT_DIM)
                .line(format!("Unlocked tier: {} (Civic research unlocks more)", p.mods.gov_tier), pal::TEXT_DIM);
            // `production::choose_government` needs a completed seat and an unlocked tier
            if production::government_seat(defs, w, viewer).is_none() {
                b = b.reason(Some("Requires a completed government seat".into()));
            } else if !defs.governments.iter().enumerate().any(|(i, g)| g.tier <= p.mods.gov_tier && p.government != Some(GovernmentId(i as u16))) {
                b = b.reason(Some(if p.mods.gov_tier == 0 { "Research Civic I to unlock governments".into() } else { "Research more Civic levels to unlock other governments".into() }));
            }
            research.insert(0, b);
        }
        if defs.building_id("market") == Some(bt) {
            let mut b = Btn::new(Glyph::Cmd(CmdGlyph::Market), "Trade", Act::Market).line("Buy and sell resources for Gold in lots of 100.", pal::TEXT);
            if !economy::has_market(defs, w, viewer) {
                b = b.reason(Some("Requires a completed Market".into()));
            }
            util.push(b);
        }
        if !defs.building_trains[bt.idx()].is_empty() {
            util.push(Btn::new(Glyph::Cmd(CmdGlyph::Rally), "Rally point", Act::Rally).line("Set where new units gather (or right-click the ground).", pal::TEXT_DIM));
        }
    }
    let garrisoned: usize = blds.iter().filter_map(|id| w.entities.get(*id)).map(|e| e.b().garrison.len()).sum();
    if garrisoned > 0 {
        util.push(Btn::new(Glyph::Cmd(CmdGlyph::Ungarrison), "Ungarrison", Act::Ungarrison).line(format!("Eject {garrisoned} garrisoned units."), pal::TEXT_DIM));
    }
    let mut del = Btn::new(Glyph::Cmd(CmdGlyph::Delete), "Delete", Act::Delete).line("Demolish the selected building.", pal::TEXT_DIM);
    del.fixed_key = Some("Del");
    util.push(del);

    let mut out = Vec::new();
    if train.len() + research.len() + util.len() <= COLS * ROWS {
        let mut all = train;
        all.extend(research);
        all.extend(util);
        out.push(Page { title: "Commands", btns: all });
    } else {
        let mut first_page = train;
        first_page.extend(util);
        chunk("Units", first_page, &mut out);
        chunk("Research", research, &mut out);
    }
    out
}

/// Selection context: (own units, own buildings, workers present, military present).
fn context(defs: &Defs, s: &Session) -> (Vec<EntityId>, Vec<EntityId>, bool, bool) {
    let w = &s.game.world;
    let units = input::own_units(w, s.viewer, &s.selection);
    let blds: Vec<EntityId> = s.selection.iter().copied().filter(|id| w.entities.get(*id).is_some_and(|e| e.owner == s.viewer && e.is_building())).collect();
    let workers = units.iter().any(|u| w.entities.get(*u).is_some_and(|e| input::is_worker(defs, e)));
    let mil = units.iter().any(|u| w.entities.get(*u).is_some_and(|e| input::is_military(defs, e)));
    (units, blds, workers, mil)
}

pub fn show(ui: &mut Ui, s: &mut Session, defs: &Defs, blocked: bool) {
    if s.spectating() {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.label(RichText::new("Spectating").color(pal::GOLD));
            ui.label(RichText::new("Computer players issue their own orders").color(pal::TEXT_FAINT).small());
        });
        return;
    }
    let (units, blds, workers, mil) = context(defs, s);
    let w = &s.game.world;
    let viewer = s.viewer;
    let mut pages: Vec<Page> = Vec::new();
    if !units.is_empty() {
        if workers {
            let builders: Vec<EntityId> = units.iter().copied().filter(|u| w.entities.get(*u).is_some_and(|e| input::is_worker(defs, e))).collect();
            pages.extend(build_pages(defs, w, viewer, input::centroid(w, &builders)));
        }
        chunk("Orders", unit_orders(defs, w, &units, mil), &mut pages);
    } else if !blds.is_empty() {
        // all selected buildings of the first one's type
        let bt = w.entities.get(blds[0]).and_then(|e| e.building_type());
        let same: Vec<EntityId> = blds.iter().copied().filter(|id| w.entities.get(*id).and_then(|e| e.building_type()) == bt).collect();
        pages = building_pages(defs, w, viewer, &same);
    }
    if pages.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            let txt = if s.selection.is_empty() { "No selection" } else { "No commands available" };
            ui.label(RichText::new(txt).color(pal::TEXT_FAINT));
        });
        return;
    }
    // reset page when the selection context changes
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for id in units.iter().chain(blds.iter()) {
            match w.entities.get(*id).map(|e| e.kind) {
                Some(EntityKind::Unit(u)) => (0u8, u.0).hash(&mut h),
                Some(EntityKind::Building(b)) => (1u8, b.0).hash(&mut h),
                None => {}
            }
        }
        h.finish()
    };
    if key != s.hud.card.key {
        s.hud.card.key = key;
        s.hud.card.page = 0;
    }
    let page_idx = s.hud.card.page.min(pages.len() - 1);
    for p in pages.iter_mut() {
        assign_hotkeys(&mut p.btns);
    }

    // tabs
    let mut new_page = None;
    if pages.len() > 1 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tab_w = ((COLS as f32 * (BTN.x + PAD) - PAD + 2.0) / pages.len() as f32 - 2.0).min(80.0);
            for (i, p) in pages.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(tab_w, 20.0), Sense::click());
                style::tag(ui.ctx(), &format!("card-tab:{}", p.title), r);
                let sel = i == page_idx;
                let painter = ui.painter();
                painter.rect(
                    r,
                    CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
                    if sel { pal::BUTTON_ACTIVE } else if resp.hovered() { pal::BUTTON_HOVER } else { pal::BUTTON },
                    Stroke::new(1.0, if sel { pal::GOLD } else { pal::BRONZE_DARK }),
                    StrokeKind::Inside,
                );
                painter.text(r.center(), Align2::CENTER_CENTER, p.title, FontId::proportional(if pages.len() > 4 { 10.5 } else { 11.5 }), if sel { Color32::WHITE } else { pal::TEXT_DIM });
                if resp.on_hover_text(format!("{} (B cycles pages)", p.title)).clicked() {
                    new_page = Some(i);
                }
            }
        });
        ui.add_space(2.0);
    } else {
        ui.label(RichText::new(pages[0].title.to_uppercase()).size(11.0).color(pal::BRONZE));
    }

    // grid
    let mut fired: Option<(Act, bool, bool)> = None; // (action, shift, right-click)
    let page = &pages[page_idx];
    let origin = ui.cursor().min;
    let (grid_rect, _) = ui.allocate_exact_size(Vec2::new(COLS as f32 * (BTN.x + PAD) - PAD, ROWS as f32 * (BTN.y + PAD) - PAD), Sense::hover());
    let _ = grid_rect;
    let res = w.player(viewer).res;
    for (i, b) in page.btns.iter().enumerate() {
        let (cx, cy) = (i % COLS, i / COLS);
        let r = Rect::from_min_size(origin + Vec2::new(cx as f32 * (BTN.x + PAD), cy as f32 * (BTN.y + PAD)), BTN);
        let resp = ui.interact(r, egui::Id::unique(("card-btn", page_idx, i)), Sense::click());
        style::tag(ui.ctx(), &act_tag(defs, &b.act), r);
        paint_button(ui, r, b, defs, resp.hovered());
        let resp = resp.on_hover_ui(|ui| tooltip(ui, b, &res));
        let (left, right) = (input::primary_clicked(ui, &resp), input::secondary_clicked(ui, &resp));
        // right-click only ever cancels queued production (also on a button that is
        // disabled because the item is already in progress)
        let cancellable = matches!(b.act, Act::Train(_) | Act::Research(_) | Act::Era);
        if !blocked && left {
            crate::audio::cue(if b.enabled { crate::audio::Cue::Click } else { crate::audio::Cue::Denied });
        }
        if !blocked {
            if left && b.enabled {
                fired = Some((b.act.clone(), ui.input(|i| i.modifiers.shift), false));
            } else if right && cancellable {
                fired = Some((b.act.clone(), false, true));
            }
        }
    }
    // hotkeys
    if !blocked && !ui.ctx().text_edit_focused() {
        if pages.len() > 1 && input::take_key(ui.ctx(), Key::B).is_some() {
            new_page = Some((page_idx + 1) % pages.len());
        }
        for b in &page.btns {
            if let Some(k) = b.hotkey {
                if let Some(m) = input::take_key(ui.ctx(), k) {
                    if b.enabled {
                        fired = Some((b.act.clone(), m.shift, false));
                    }
                }
            }
        }
    }
    if let Some(p) = new_page {
        s.hud.card.page = p;
    }
    if let Some((act, shift, right)) = fired {
        let now = ui.input(|i| i.time);
        run(defs, s, act, shift, right, &units, &blds, now);
    }
}

/// Stable name of a command-card action (widget tags for scripted flows).
fn act_tag(defs: &Defs, a: &Act) -> String {
    match a {
        Act::Place(bt) => format!("card:place:{}", defs.building(*bt).id),
        Act::Train(l) => format!("card:train:{}", defs.line(*l).id),
        Act::Research(t) => format!("card:research:{}", defs.tech(*t).id),
        Act::Era => "card:era".into(),
        Act::Gov => "card:gov".into(),
        Act::Market => "card:market".into(),
        Act::Stance(s) => format!("card:stance:{s:?}"),
        Act::AttackMove => "card:attack-move".into(),
        Act::Patrol => "card:patrol".into(),
        Act::Explore => "card:explore".into(),
        Act::Stop => "card:stop".into(),
        Act::Garrison => "card:garrison".into(),
        Act::Ungarrison => "card:ungarrison".into(),
        Act::Delete => "card:delete".into(),
        Act::Ability(i, _, name) => format!("card:ability:{i}:{name}"),
        Act::Rally => "card:rally".into(),
    }
}

fn paint_button(ui: &Ui, r: Rect, b: &Btn, defs: &Defs, hovered: bool) {
    let p = ui.painter();
    let fill = if !b.enabled {
        Color32::from_rgb(30, 26, 22)
    } else if hovered {
        pal::BUTTON_HOVER
    } else {
        pal::BUTTON
    };
    let stroke = if b.active {
        Stroke::new(1.5, pal::GOLD)
    } else if hovered && b.enabled {
        Stroke::new(1.0, pal::BRONZE)
    } else {
        Stroke::new(1.0, pal::BRONZE_DARK)
    };
    p.rect(r, CornerRadius::same(4), fill, stroke, StrokeKind::Inside);
    if b.enabled {
        let mut top = r.shrink(1.0);
        top.max.y = r.center().y;
        p.rect_filled(top, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, Color32::from_white_alpha(8));
    }
    let gcol = if !b.enabled {
        pal::TEXT_FAINT
    } else if !b.affordable {
        Color32::from_rgb(200, 150, 140)
    } else {
        pal::TEXT
    };
    let g = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 18.0), Vec2::splat(26.0));
    match b.glyph {
        Glyph::Unit(c) => style::paint_unit_glyph(p, g, c, gcol),
        Glyph::Building(bt) => style::paint_building_glyph(p, g, defs.building(bt), gcol),
        Glyph::Cmd(c) => style::paint_cmd_glyph(p, g, c, gcol),
    }
    // label (truncated to fit)
    let mut label = b.label.clone();
    let font = FontId::proportional(10.5);
    let lc = if !b.enabled {
        pal::TEXT_FAINT
    } else if !b.affordable {
        pal::RED
    } else {
        pal::TEXT_DIM
    };
    let maxw = r.width() - 6.0;
    let mut galley = p.layout_no_wrap(label.clone(), font.clone(), lc);
    while galley.size().x > maxw && label.chars().count() > 3 {
        label.pop();
        galley = p.layout_no_wrap(format!("{}…", label.trim_end()), font.clone(), lc);
    }
    p.galley(Pos2::new(r.center().x - galley.size().x * 0.5, r.bottom() - galley.size().y - 3.0), galley, lc);
    // hotkey
    let hk = b.fixed_key.map(|s| s.to_string()).or_else(|| b.hotkey.map(|k| k.name().to_string()));
    if let Some(hk) = hk {
        p.text(r.left_top() + Vec2::new(4.0, 2.0), Align2::LEFT_TOP, hk, FontId::proportional(10.0), if b.enabled { pal::GOLD } else { pal::TEXT_FAINT });
    }
    if let Some(f) = b.progress {
        let br = Rect::from_min_max(Pos2::new(r.left() + 3.0, r.bottom() - 4.0), Pos2::new(r.right() - 3.0, r.bottom() - 2.0));
        p.rect_filled(br, 1.0, pal::INSET);
        let mut fr = br;
        fr.max.x = br.left() + br.width() * f;
        p.rect_filled(fr, 1.0, pal::GOLD);
    }
    if let Some(badge) = &b.badge {
        let gw = p.layout_no_wrap(badge.clone(), FontId::proportional(10.5), Color32::BLACK).size().x;
        let br = Rect::from_min_size(Pos2::new(r.right() - gw - 9.0, r.top() + 2.0), Vec2::new(gw + 7.0, 14.0));
        p.rect_filled(br, CornerRadius::same(6), pal::GOLD);
        p.text(br.center(), Align2::CENTER_CENTER, badge, FontId::proportional(10.5), Color32::BLACK);
    }
}

fn tooltip(ui: &mut Ui, b: &Btn, have: &Res) {
    ui.set_max_width(320.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&b.title).size(15.0).color(pal::GOLD).strong());
        let hk = b.fixed_key.map(|s| s.to_string()).or_else(|| b.hotkey.map(|k| k.name().to_string()));
        if let Some(hk) = hk {
            ui.label(RichText::new(format!("[{hk}]")).color(pal::BRONZE));
        }
    });
    if b.cost.is_some() || b.time.is_some() {
        ui.horizontal(|ui| {
            if let Some(c) = &b.cost {
                style::cost_row(ui, c, Some(have));
            }
            if let Some(t) = b.time {
                ui.add_space(4.0);
                style::icon(ui, 14.0, |p, r| style::paint_clock(p, r, pal::TEXT_DIM));
                ui.label(RichText::new(style::fmt_secs(t)).color(pal::TEXT_DIM));
            }
        });
    }
    for (l, c) in &b.lines {
        ui.label(RichText::new(l).color(*c));
    }
    if let Some(r) = &b.reason {
        ui.label(RichText::new(r).color(pal::RED));
    } else if !b.affordable {
        ui.label(RichText::new("Not enough resources").color(pal::RED));
    }
    if let Some(h) = b.hint {
        ui.label(RichText::new(h).small().color(pal::TEXT_FAINT));
    }
}

#[allow(clippy::too_many_arguments)]
fn run(defs: &Defs, s: &mut Session, act: Act, shift: bool, right: bool, units: &[EntityId], blds: &[EntityId], now: f64) {
    let viewer = s.viewer;
    let w = &s.game.world;
    if right {
        // cancel the last queued instance of this item among the selected buildings
        let item = match act {
            Act::Train(line) => ProdItem::Train(line),
            Act::Research(t) => ProdItem::Research(t),
            Act::Era => ProdItem::AdvanceEra,
            _ => return,
        };
        let mut best: Option<(EntityId, usize)> = None;
        for e in blds.iter().filter_map(|id| w.entities.get(*id)) {
            if let Some(i) = e.building.as_ref().and_then(|b| b.queue.iter().rposition(|q| *q == item)) {
                best = Some((e.id, i));
            }
        }
        if let Some((b, i)) = best {
            s.game.command(viewer, Command::CancelQueue { building: b, index: i });
        }
        return;
    }
    match act {
        Act::Place(bt) => s.input.targeting = Targeting::Place(bt),
        Act::Train(line) => {
            // the selected building of this type with the shortest queue
            let cands: Vec<&Entity> = blds.iter().filter_map(|id| w.entities.get(*id)).filter(|e| e.building_type().is_some_and(|b| defs.building_trains[b.idx()].contains(&line))).collect();
            if let Some(b) = cands.iter().min_by_key(|e| e.b().queue.len()).map(|e| e.id) {
                s.game.command(viewer, Command::Train { building: b, line, count: if shift { 5 } else { 1 } });
            }
        }
        Act::Research(t) => {
            if let Some(b) = primary_building(w, blds).map(|e| e.id) {
                s.game.command(viewer, Command::Research { building: b, tech: t });
            }
        }
        Act::Era => {
            if let Some(b) = primary_building(w, blds).filter(|e| e.building_type().is_some_and(|bt| defs.building(bt).advances_era)).map(|e| e.id) {
                s.game.command(viewer, Command::AdvanceEra { building: b });
            }
        }
        Act::Gov => s.hud.gov_dialog = true,
        Act::Market => s.hud.market_open = true,
        Act::Stance(st) => s.game.command(viewer, Command::SetStance { units: units.to_vec(), stance: st }),
        Act::AttackMove => s.input.targeting = Targeting::AttackMove,
        Act::Patrol => s.input.targeting = Targeting::Patrol,
        Act::Explore => {
            input::order_explore(defs, s, shift, now);
        }
        Act::Garrison => s.input.targeting = Targeting::Garrison,
        Act::Rally => s.input.targeting = Targeting::Rally,
        Act::Stop => s.game.command(viewer, Command::Stop { units: units.to_vec() }),
        Act::Ungarrison => {
            let full: Vec<EntityId> = blds.iter().copied().filter(|b| w.entities.get(*b).is_some_and(|e| !e.b().garrison.is_empty())).collect();
            for b in full {
                s.game.command(viewer, Command::Ungarrison { building: b });
            }
        }
        Act::Delete => {
            let ents: Vec<EntityId> = units.iter().chain(blds.iter()).copied().collect();
            s.game.command(viewer, Command::Delete { entities: ents });
            s.selection.clear();
        }
        Act::Ability(i, targeted, name) => {
            // only units whose ability at this index is the same ability
            let users: Vec<EntityId> = units
                .iter()
                .copied()
                .filter(|u| w.entities.get(*u).and_then(|e| e.unit_type()).and_then(|t| defs.unit(t).abilities.get(i)).is_some_and(|a| describe::ability(a).0 == name))
                .collect();
            if targeted {
                s.selection = users;
                s.input.targeting = Targeting::Ability(i);
            } else {
                // every selected unit with this ability, one command per ability index
                // (different unit types may list it at different positions)
                let mut by_index: Vec<(usize, Vec<EntityId>)> = Vec::new();
                for u in units {
                    let Some(k) = w.entities.get(*u).and_then(|e| e.unit_type()).and_then(|t| defs.unit(t).abilities.iter().position(|a| describe::ability(a).0 == name)) else { continue };
                    match by_index.iter_mut().find(|(j, _)| *j == k) {
                        Some((_, v)) => v.push(*u),
                        None => by_index.push((k, vec![*u])),
                    }
                }
                let cmds: Vec<Command> = by_index
                    .into_iter()
                    .map(|(k, us)| {
                        let at = input::centroid(w, &us);
                        Command::UseAbility { units: us, ability: k, target: at }
                    })
                    .collect();
                for c in cmds {
                    s.game.command(viewer, c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `production::can_place` checks availability before the site, so an
    /// out-of-bounds origin fails with "Out of bounds" exactly when the building
    /// type itself is available.
    fn sim_available(defs: &Defs, w: &World, p: PlayerId, bt: BuildingTypeId) -> bool {
        production::can_place(defs, w, p, bt, IVec2::new(-100, -100)) == Err("Out of bounds".to_string())
    }

    fn assert_card_matches_sim(defs: &Defs, w: &World, p: PlayerId, what: &str) {
        for bi in 0..defs.buildings.len() {
            let bt = BuildingTypeId(bi as u16);
            let card = build_button(defs, w, p, bt, None);
            assert_eq!(card.reason.is_none(), sim_available(defs, w, p, bt), "{what}: {} card={:?} sim={:?}", defs.building(bt).name, card.reason, production::can_place(defs, w, p, bt, IVec2::new(-100, -100)));
        }
    }

    #[test]
    fn build_buttons_agree_with_the_simulation() {
        let defs = sovereign_sim::data::load_embedded();
        let mut w = World::new_flat(&defs, 96, 96, 2);
        let city = defs.city_building().unwrap();
        w.spawn_building(&defs, 0, city, IVec2::new(20, 20), true);
        w.refresh_mods(&defs);
        assert_card_matches_sim(&defs, &w, 0, "founding");
        for era in [1u8, 3, 7] {
            w.player_mut(0).era = era;
            for t in 0..defs.techs.len() {
                w.player_mut(0).techs[t] = defs.techs[t].era <= era;
            }
            w.player_mut(0).mods_dirty = true;
            w.refresh_mods(&defs);
            assert_card_matches_sim(&defs, &w, 0, &format!("era {era}"));
        }
        // a wonder: a rival's unfinished site blocks it too (one per match), then completion
        let Some(bi) = defs.buildings.iter().position(|b| b.category == BuildingCategory::Wonder) else { return };
        let bt = BuildingTypeId(bi as u16);
        let site = w.spawn_building(&defs, 1, bt, IVec2::new(60, 60), false);
        assert_eq!(build_button(&defs, &w, 0, bt, None).reason.as_deref(), Some("Another nation is already building this wonder"));
        assert_card_matches_sim(&defs, &w, 0, "rival wonder site");
        w.entities.get_mut(site).unwrap().b_mut().constructed = true;
        assert!(build_button(&defs, &w, 0, bt, None).reason.unwrap().starts_with("Already completed by"));
        // per-player limits (Capitol) and the city limit
        if let Some(cap) = defs.buildings.iter().position(|b| b.government_seat) {
            w.spawn_building(&defs, 0, BuildingTypeId(cap as u16), IVec2::new(30, 20), false);
            assert_card_matches_sim(&defs, &w, 0, "capitol placed");
        }
        w.spawn_building(&defs, 0, city, IVec2::new(20, 60), true);
        w.spawn_building(&defs, 0, city, IVec2::new(60, 20), true);
        w.player_mut(0).mods_dirty = true;
        w.refresh_mods(&defs);
        assert_card_matches_sim(&defs, &w, 0, "three cities");
    }

    #[test]
    fn ability_button_is_ready_while_any_user_is() {
        let defs = sovereign_sim::data::load_embedded();
        let mut w = World::new_flat(&defs, 64, 64, 2);
        // a unit type with an active (cooldown) ability, e.g. a government leader
        let Some(ut) = (0..defs.units.len()).map(|i| UnitTypeId(i as u16)).find(|u| defs.unit(*u).abilities.iter().any(|a| describe::ability(a).2.is_some())) else { return };
        let a = w.spawn_unit(&defs, 0, ut, glam::Vec2::new(20.0, 20.0));
        let b = w.spawn_unit(&defs, 0, ut, glam::Vec2::new(22.0, 20.0));
        let ability_btn = |w: &World| unit_orders(&defs, w, &[a, b], true).into_iter().find(|x| matches!(x.act, Act::Ability(..))).expect("ability button");
        w.entities.get_mut(a).unwrap().u_mut().ability_cooldown = 12.0;
        assert!(ability_btn(&w).enabled, "one unit is still ready");
        w.entities.get_mut(b).unwrap().u_mut().ability_cooldown = 5.0;
        let btn = ability_btn(&w);
        assert!(!btn.enabled && btn.reason.as_deref().is_some_and(|r| r.starts_with("Recharging")), "all recharging: {:?}", btn.reason);
    }

    #[test]
    fn production_buttons_follow_queue_rules() {
        let defs = sovereign_sim::data::load_embedded();
        let mut w = World::new_flat(&defs, 64, 64, 2);
        let city = defs.city_building().unwrap();
        let c = w.spawn_building(&defs, 0, city, IVec2::new(20, 20), true);
        w.refresh_mods(&defs);
        let worker = defs.line_id("worker").unwrap();
        let trainable = production::trainable_lines(&defs, &w, 0, c);
        assert!(trainable.contains(&worker));
        let e = w.entities.get(c).unwrap().clone();
        assert_eq!(train_button(&defs, &w, 0, &e, worker, &trainable).reason, None);
        // a full queue disables training, as `queue_train` would reject it
        w.player_mut(0).res = Res::splat(10_000.0);
        for _ in 0..defs.rules.queue_limit {
            production::queue_train(&defs, &mut w, 0, c, worker, 1).unwrap();
        }
        let e = w.entities.get(c).unwrap().clone();
        assert_eq!(train_button(&defs, &w, 0, &e, worker, &trainable).reason.as_deref(), Some("Production queue full"));
        assert!(production::queue_train(&defs, &mut w, 0, c, worker, 1).is_err());
        // era button: min techs first
        let era = era_button(&defs, &w, 0, &e).unwrap();
        assert!(era.reason.is_some());
        // research buttons take their reasons from `tech_status`
        for &t in &defs.building_techs[e.building_type().unwrap().idx()] {
            let b = tech_button(&defs, &w, 0, &e, t);
            if let Err(why) = production::tech_status(&defs, &w, 0, t) {
                assert_eq!(b.reason.as_deref(), Some(why.as_str()));
            }
        }
    }
}
