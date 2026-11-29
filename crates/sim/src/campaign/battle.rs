//! Campaign battles: the strategic strength model (auto-resolve and odds),
//! real-time `MatchSetup` construction, and the scenario hook that fortifies
//! cities in campaign battles.

use super::map::{self, ProvinceId, ProvinceTerrain};
use super::{class_line, militia, role_line, Battle, BattleSide, Campaign, Card, CardUnits, EmpireId, Role, Troops, HUMAN};
use crate::defs::{BuildingCategory, Defs};
use crate::ids::{BuildingTypeId, PlayerId, UnitLineId};
use crate::map::{Map, MapSize};
use crate::res::Res;
use crate::setup::{Controller, MatchSetup, PlayerSetup, StartResources, VictorySettings};
use crate::world::World;
use glam::{IVec2, Vec2};

/// Flat strength of the defender's city itself.
const CITY_STRENGTH: f32 = 3.0;
/// Lanchester-style exponent turning strength ratios into win chances.
const ODDS_EXPONENT: f32 = 2.2;
/// Cap on the starting resources province bonuses add to one battle (per resource).
const BONUS_RES_CAP: f32 = 400.0;

/// Strength of one side in the strategic model.
pub fn side_strength(troops: Troops, cards: &[Card], terrain: ProvinceTerrain, attacking: bool, fort: u8, enemy_siege: u16) -> f32 {
    let mut t = troops;
    for c in cards {
        t = t.plus(c.troops());
    }
    let ranged = if attacking { 0.95 } else { 1.15 };
    let siege = if attacking { 1.25 } else { 0.6 };
    let mut s = t.get(Role::Infantry) as f32
        + t.get(Role::Ranged) as f32 * ranged
        + t.get(Role::Cavalry) as f32 * 1.5 * terrain.cavalry()
        + t.get(Role::Siege) as f32 * siege;
    for c in cards {
        s *= c.strength_mult(attacking);
    }
    if !attacking {
        // siege engines negate part of the fortifications
        let f = fort as f32;
        let breach = if fort > 0 { (enemy_siege as f32 / (3.0 * f)).min(1.0) * 0.6 } else { 0.0 };
        let fort_eff = f * (1.0 - breach);
        s = (s + CITY_STRENGTH + 2.0 * fort_eff) * terrain.defense() * (1.0 + 0.15 * fort_eff);
    }
    s
}

/// Attacker's chance to win given both strengths.
pub fn win_probability(attacker: f32, defender: f32) -> f32 {
    let a = attacker.max(0.01).powf(ODDS_EXPONENT);
    let d = defender.max(0.01).powf(ODDS_EXPONENT);
    a / (a + d)
}

fn siege_of(troops: Troops, cards: &[Card]) -> u16 {
    cards.iter().fold(troops.get(Role::Siege), |s, c| s + c.troops().get(Role::Siege))
}

/// Current troops of both sides of a battle (live armies, defender incl. militia).
pub fn battle_troops(c: &Campaign, b: &Battle) -> (Troops, Troops) {
    let att = c.army(b.army).map_or(b.attacker_troops, |a| a.troops);
    let def = b.defender_army.and_then(|id| c.army(id)).map_or(b.defender_troops, |a| a.troops).plus(b.militia);
    (att, def)
}

/// (attacker, defender) strengths of a battle.
pub fn strengths(c: &Campaign, b: &Battle) -> (f32, f32) {
    let terrain = map::province(b.province).terrain;
    let (att, def) = battle_troops(c, b);
    let sa = side_strength(att, &b.attacker_cards, terrain, true, 0, 0);
    let sd = side_strength(def, &b.defender_cards, terrain, false, b.fort, siege_of(att, &b.attacker_cards));
    (sa, sd)
}

/// Attacker's chance to win a battle if auto-resolved.
pub fn odds(_defs: &Defs, c: &Campaign, b: &Battle) -> f32 {
    let (sa, sd) = strengths(c, b);
    win_probability(sa, sd)
}

/// Predicted chance that `troops` (no cards) take province `q` from its current holder.
pub fn predict_attack(c: &Campaign, troops: Troops, q: ProvinceId) -> f32 {
    let owner = c.owner(q);
    let def = c.armies.iter().filter(|a| a.province == q && a.owner == owner).fold(Troops::ZERO, |t, a| t.plus(a.troops));
    let fort = c.fort(q);
    let terrain = map::province(q).terrain;
    let sa = side_strength(troops, &[], terrain, true, 0, 0);
    let sd = side_strength(def.plus(militia(q, fort)), &[], terrain, false, fort, troops.get(Role::Siege));
    win_probability(sa, sd)
}

/// The human's player slot in a battle's `MatchSetup`.
pub fn human_slot(b: &Battle) -> PlayerId {
    if b.attacker == HUMAN {
        0
    } else {
        1
    }
}

/// Map a real-time `Outcome::winning_team` back to a battle side (team 0 = attacker).
/// A draw or timeout counts as a successful defence.
pub fn winner_from_team(winning_team: Option<u8>) -> BattleSide {
    match winning_team {
        Some(0) => BattleSide::Attacker,
        _ => BattleSide::Defender,
    }
}

/// Starting resources an empire receives in every battle from its bonus provinces.
pub fn province_bonus_res(c: &Campaign, e: EmpireId) -> Res {
    let mut r = Res::ZERO;
    for p in c.provinces_of(e) {
        if let Some(b) = map::province(p).bonus {
            r += b.battle_res();
        }
    }
    Res::from_array(r.to_array().map(|v| v.min(BONUS_RES_CAP)))
}

pub(super) fn match_setup(defs: &Defs, c: &Campaign, b: &Battle) -> MatchSetup {
    let terrain = map::province(b.province).terrain;
    let (att, def) = battle_troops(c, b);
    let card_troops = |cards: &[Card]| cards.iter().fold(Troops::ZERO, |t, c| t.plus(c.troops()));
    let total = att.total() + def.total() + card_troops(&b.attacker_cards).total() + card_troops(&b.defender_cards).total();
    let map_size = if total <= 40 { MapSize::Small } else { MapSize::Medium };
    let max_era = defs.era_count().saturating_sub(1);

    let mut scen = BattleScenario { towers: [0, 2], forts: [0, b.fort], head_start: [false; 2] };
    for (slot, cards) in [&b.attacker_cards, &b.defender_cards].into_iter().enumerate() {
        if cards.contains(&Card::Fortify) {
            scen.forts[slot] += 1;
        }
        if cards.contains(&Card::HeadStart) {
            scen.head_start[slot] = true;
        }
    }

    let sides = [(b.attacker, att, &b.attacker_cards), (b.defender, def, &b.defender_cards)];
    let players = sides
        .iter()
        .enumerate()
        .map(|(slot, &(e, troops, cards))| {
            let emp = c.empire(e);
            let mut units: Vec<(String, u8)> = Vec::new();
            let mut push = |line: Option<UnitLineId>, n: u32| {
                let Some(l) = line else { return };
                if n == 0 {
                    return;
                }
                let id = &defs.line(l).id;
                if let Some(entry) = units.iter_mut().find(|(s, _)| s == id) {
                    entry.1 = (entry.1 as u32 + n).min(255) as u8;
                } else {
                    units.push((id.clone(), n.min(255) as u8));
                }
            };
            for r in Role::ALL {
                push(role_line(defs, r), troops.get(r) as u32);
            }
            let mut res = province_bonus_res(c, e);
            for card in cards.iter() {
                res += card.battle_res();
                for u in card.battle_units() {
                    match *u {
                        CardUnits::Role(r, n) => push(role_line(defs, r), n as u32),
                        CardUnits::Class(cls, n) => push(class_line(defs, &[cls]), n as u32),
                    }
                }
            }
            let nation = (!emp.nation.is_empty() && defs.nation_id(&emp.nation).is_some()).then(|| emp.nation.clone());
            PlayerSetup {
                name: emp.name.clone(),
                nation,
                team: slot as u8,
                color: emp.color,
                controller: if emp.human { Controller::Human } else { Controller::Ai { difficulty: c.setup.difficulty, personality: emp.personality } },
                bonus_res: res,
                bonus_units: units,
            }
        })
        .collect();

    MatchSetup {
        seed: b.seed,
        map_kind: terrain.map_kind(),
        map_size,
        players,
        start_res: StartResources::Standard,
        start_era: b.era.min(max_era),
        end_era: max_era,
        victory: VictorySettings { conquest: true, capital_loss: true, territory_frac: None, territory_hold: 0.0, wonder_points: None, time_limit: None },
        reveal_map: false,
        attrition: true,
        scenario: Some(scen.encode()),
    }
}

// ---------------------------------------------------------------------------
// Scenario: fortified cities and head starts
// ---------------------------------------------------------------------------

/// Extra set-up for a campaign battle, encoded in `MatchSetup::scenario`.
/// Index 0 = attacker slot, 1 = defender slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BattleScenario {
    /// Forts raised near the player's capital.
    pub forts: [u8; 2],
    /// Towers raised near the player's capital.
    pub towers: [u8; 2],
    /// Start one era later than the match.
    pub head_start: [bool; 2],
}

impl BattleScenario {
    pub const TAG: &'static str = "campaign";

    pub fn encode(&self) -> String {
        format!(
            "{};forts={},{};towers={},{};headstart={},{}",
            Self::TAG,
            self.forts[0],
            self.forts[1],
            self.towers[0],
            self.towers[1],
            self.head_start[0] as u8,
            self.head_start[1] as u8
        )
    }

    pub fn parse(s: &str) -> Option<BattleScenario> {
        let mut parts = s.split(';');
        if parts.next()? != Self::TAG {
            return None;
        }
        let mut out = BattleScenario::default();
        for kv in parts {
            let Some((k, v)) = kv.split_once('=') else { continue };
            let vals: Vec<u8> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if vals.len() != 2 {
                continue;
            }
            match k.trim() {
                "forts" => out.forts = [vals[0].min(4), vals[1].min(4)],
                "towers" => out.towers = [vals[0].min(6), vals[1].min(6)],
                "headstart" => out.head_start = [vals[0] != 0, vals[1] != 0],
                _ => {}
            }
        }
        Some(out)
    }
}

/// Pick a defensive building type: the fort (strong) or the watch tower (light).
fn defense_building(defs: &Defs, strong: bool) -> Option<BuildingTypeId> {
    let by_id = defs.building_id(if strong { "fort" } else { "tower" });
    if by_id.is_some() {
        return by_id;
    }
    let cands = defs.buildings.iter().enumerate().filter(|(_, b)| b.category == BuildingCategory::Defense && b.attack.is_some());
    let pick = if strong {
        cands.max_by(|a, b| a.1.hp.partial_cmp(&b.1.hp).unwrap_or(std::cmp::Ordering::Equal).then(b.0.cmp(&a.0)))
    } else {
        cands.min_by(|a, b| a.1.hp.partial_cmp(&b.1.hp).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)))
    };
    pick.map(|(i, _)| BuildingTypeId(i as u16))
}

fn footprint_free(world: &World, origin: IVec2, fp: (u8, u8)) -> bool {
    // the footprint must be clear buildable land; a one-tile margin must be free of buildings
    for dy in -1..=fp.1 as i32 {
        for dx in -1..=fp.0 as i32 {
            let (x, y) = (origin.x + dx, origin.y + dy);
            if !world.map.in_bounds(x, y) {
                return false;
            }
            if world.map.is_occupied(x, y) {
                return false;
            }
            let inner = dx >= 0 && dy >= 0 && dx < fp.0 as i32 && dy < fp.1 as i32;
            if inner {
                let t = world.map.tile(x, y);
                if !t.terrain.buildable() || t.forest > 0 || t.deposit.is_some() {
                    return false;
                }
            }
        }
    }
    true
}

/// Rotation offsets (cos, sin) fanning out around the facing direction.
const FAN: [(f32, f32); 7] = [
    (1.0, 0.0),
    (0.764_842, 0.644_218),
    (0.764_842, -0.644_218),
    (0.169_967, 0.985_450),
    (0.169_967, -0.985_450),
    (0.955_336, 0.295_520),
    (0.955_336, -0.295_520),
];

/// Apply a campaign battle's scenario (see `BattleScenario`) to a freshly
/// created world: era head starts and forts/towers beside each capital, placed
/// toward the map centre. Returns false when the match is not a campaign battle.
pub fn apply_battle_scenario(defs: &Defs, world: &mut World) -> bool {
    let Some(scen) = world.setup.scenario.as_deref().and_then(BattleScenario::parse) else { return false };
    let max_era = defs.era_count().saturating_sub(1);
    let n = world.players.len().min(2);
    for slot in 0..n {
        if scen.head_start[slot] {
            let p = &mut world.players[slot];
            p.era = (p.era + 1).min(max_era);
            p.mods_dirty = true;
        }
    }
    let fort = defense_building(defs, true);
    let tower = defense_building(defs, false);
    let centre = Vec2::new(world.map.w as f32 * 0.5, world.map.h as f32 * 0.5);
    for slot in 0..n {
        let Some(cap) = world.players[slot].capital.and_then(|id| world.entities.get(id)).map(|e| e.pos) else { continue };
        let mut plan: Vec<BuildingTypeId> = Vec::new();
        plan.extend(std::iter::repeat_n(fort, scen.forts[slot] as usize).flatten());
        plan.extend(std::iter::repeat_n(tower, scen.towers[slot] as usize).flatten());
        let to_centre = centre - cap;
        let dir = if to_centre.length_squared() > 1.0 { to_centre.normalize() } else { Vec2::X };
        let mut used = [false; FAN.len()];
        for bt in plan {
            let fp = defs.building(bt).footprint;
            'search: for radius in [11.0f32, 12.5, 14.0, 15.5, 17.0, 9.5] {
                for (k, &(cs, sn)) in FAN.iter().enumerate() {
                    if used[k] && radius < 17.0 {
                        continue;
                    }
                    let d = Vec2::new(dir.x * cs - dir.y * sn, dir.x * sn + dir.y * cs);
                    let origin = Map::footprint_origin(cap + d * radius, fp);
                    if footprint_free(world, origin, fp) {
                        world.spawn_building(defs, slot as PlayerId, bt, origin, true);
                        used[k] = true;
                        break 'search;
                    }
                }
            }
        }
    }
    world.territory.dirty = true;
    world.refresh_mods(defs);
    true
}
