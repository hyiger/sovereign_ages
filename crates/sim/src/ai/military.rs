//! Military: army composition that counters what has been seen of the enemy,
//! training at military buildings, defence of own land, attack waves with siege
//! and supply against the closest/weakest known enemy city (capturing it),
//! retreat and regrouping, Rusher raids on enemy workers, the navy on water
//! maps, scouting and the government leader.
//!
//! Composition: each available line gets `base × (1 − a + a × duel)` where
//! `duel` is the average equal-cost Lanchester ratio of the line's current unit
//! against the enemy unit types seen (`Memory::seen`, weighted) and `a` the
//! difficulty's counter accuracy. Siege and supply wagons are kept at fixed
//! counts relative to the army.
//!
//! Waves: Gather at a staging point inside our border → March (attack-move,
//! regrouping laggards, supply wagons following the centroid) → Assault (fight
//! defenders, then `Capture` the city with capture-capable infantry while siege
//! and the rest batter it) → next city or home. A wave that has lost most of its
//! power retreats.

use super::budget::Cat;
use super::build::toward_enemy;
use super::view::{affords, Ctx, Job};
use super::AiBrain;
use crate::command::Command;
use crate::defs::{Domain, UnitClass, UnitStat};
use crate::entity::EntityKind;
use crate::ids::*;
use crate::map::Map;
use crate::res::Res;
use crate::setup::{Difficulty, Personality};
use crate::systems::{movement, production};
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Stage {
    #[default]
    Gather,
    March,
    Assault,
    Retreat,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wave {
    pub units: Vec<EntityId>,
    pub target: EntityId,
    pub target_pos: Vec2,
    pub stage: Stage,
    pub stage_since: f32,
    pub started: f32,
    pub start_power: f32,
    pub rally: Vec2,
    pub raid: bool,
    pub last_regroup: f32,
    pub last_reinforce: f32,
    pub captures: u32,
    /// Regroup point short of the target (set when the front gets close) and when it was set.
    #[serde(default)]
    pub stage_point: Option<Vec2>,
    #[serde(default)]
    pub staged_since: f32,
    /// The regroup before the assault is done.
    #[serde(default)]
    pub staged: bool,
    /// Strongest enemy force met near the wave.
    #[serde(default)]
    pub max_enemy: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ArmyState {
    pub wave: Option<Wave>,
    pub raid: Option<Wave>,
    pub last_wave_end: f32,
    pub last_raid_end: f32,
    pub waves: u32,
    pub raids: u32,
    /// Game time of the first wave launched (milestone).
    pub first_wave: Option<f32>,
    /// Consecutive waves that ended without a capture.
    #[serde(default)]
    pub failed_waves: u32,
    /// Enemy fighters were seen in our land until this time.
    pub alarm_until: f32,
    /// Desired composition weights per military line among the lines our
    /// buildings can train now (sum 1).
    pub wanted: Vec<(UnitLineId, f32)>,
    /// The same over every line of the era (drives which military buildings to add).
    #[serde(default)]
    pub ideal: Vec<(UnitLineId, f32)>,
    pub wanted_time: f32,
    /// A fleet is worth building on this map.
    pub navy_wanted: bool,
    /// Enemies live on other landmasses (armies must cross water).
    pub needs_water: bool,
    pub geo_done: bool,
    pub scout_plan: Vec<Vec2>,
    pub scout_i: usize,
    pub last_scout_train: f32,
    /// Game time the scout was last sent exploring on its own (`Command::Explore`).
    #[serde(default)]
    pub explore_at: Option<f32>,
    pub rally: Option<Vec2>,
    /// Military buildings whose rally point was set to `rally`.
    pub rallied: Vec<EntityId>,
    pub escorted: Option<Vec2>,
    /// Units sent to fight intruders.
    pub defenders: Vec<EntityId>,
}

/// Equal-cost Lanchester ratio of unit `a` (ours) against enemy unit `e`.
fn duel(ctx: &Ctx, a: UnitTypeId, e: UnitTypeId) -> f32 {
    let defs = ctx.defs;
    let ed = defs.unit(e);
    let stat = |ut: UnitTypeId, owner: PlayerId, s: UnitStat| ctx.world.unit_type_stat(defs, owner, ut, s);
    let dps = |x: UnitTypeId, xo: PlayerId, y: UnitTypeId, yo: PlayerId| -> f32 {
        let xd = defs.unit(x);
        let yd = defs.unit(y);
        let Some(atk) = xd.attack.as_ref() else { return 0.0 };
        let ok = match yd.domain {
            Domain::Land => atk.targets.land,
            Domain::Water => atk.targets.water,
            Domain::Air => atk.targets.air,
        };
        if !ok {
            return 0.0;
        }
        let mut m = 1.0;
        for (c, k) in &atk.bonus_vs {
            if *c == yd.armor_class {
                m *= k;
            }
        }
        let armor = (stat(y, yo, UnitStat::Armor)).clamp(0.0, 0.9);
        let mut v = stat(x, xo, UnitStat::Damage) * m * (1.0 - armor) / stat(x, xo, UnitStat::AttackSpeed).max(0.1);
        let ranged = |d: &crate::defs::UnitDef| d.attack.as_ref().is_some_and(|a| a.range >= 2.0);
        if ranged(xd) && !ranged(yd) {
            v *= 1.35;
        }
        v
    };
    let me = ctx.me;
    let cost_a = production::train_cost(defs, ctx.world, me, a).total().max(10.0);
    let cost_e = ed.cost.total().max(10.0);
    let ra = dps(a, me, e, NEUTRAL) * stat(a, me, UnitStat::Hp) / (cost_a * cost_a);
    let re = dps(e, NEUTRAL, a, me) * ed.hp / (cost_e * cost_e);
    if re <= 1e-9 {
        return if ra > 0.0 { 4.0 } else { 1.0 };
    }
    if ra <= 1e-9 {
        return 0.1;
    }
    (ra / re).clamp(0.1, 4.0)
}

fn base_weight(class: UnitClass, pers: Personality, enemy_air: bool) -> f32 {
    let w = match class {
        UnitClass::LightInfantry => 0.6,
        UnitClass::HeavyInfantry => 1.0,
        UnitClass::RangedInfantry => 1.0,
        UnitClass::LightCavalry => 0.55,
        UnitClass::HeavyCavalry => 0.7,
        UnitClass::RangedCavalry => 0.35,
        UnitClass::Armor => 1.4,
        UnitClass::AntiAir => {
            if enemy_air {
                0.8
            } else {
                0.0
            }
        }
        UnitClass::Fighter => {
            if enemy_air {
                0.8
            } else {
                0.15
            }
        }
        UnitClass::Bomber => 0.35,
        UnitClass::Helicopter => 0.35,
        UnitClass::LightShip => 1.0,
        UnitClass::HeavyShip => 0.8,
        UnitClass::Submarine => 0.4,
        _ => 0.0,
    };
    let k = match (pers, class) {
        (Personality::Rusher, UnitClass::LightInfantry) => 1.7,
        (Personality::Rusher, UnitClass::LightCavalry) => 1.4,
        (Personality::Builder, UnitClass::RangedInfantry) => 1.2,
        (Personality::Expansionist, UnitClass::LightCavalry) => 1.2,
        _ => 1.0,
    };
    w * k
}

fn is_naval(c: UnitClass) -> bool {
    matches!(c, UnitClass::LightShip | UnitClass::HeavyShip | UnitClass::Submarine)
}

/// Recompute the wanted composition (every ~10 s).
pub fn plan_composition(ctx: &Ctx, brain: &mut AiBrain) {
    if ctx.now - brain.army.wanted_time < 10.0 && !brain.army.wanted.is_empty() {
        return;
    }
    brain.army.wanted_time = ctx.now;
    let defs = ctx.defs;
    let era = ctx.era();
    let enemy_air = brain.mem.enemy_air > 5.0;
    let seen = &brain.mem.seen;
    let seen_total: f32 = seen.iter().filter(|(ut, _)| !is_naval(defs.unit(*ut).class)).map(|s| s.1).sum();
    let seen_naval: f32 = seen.iter().filter(|(ut, _)| is_naval(defs.unit(*ut).class)).map(|s| s.1).sum();
    let acc = ctx.prm.counter_accuracy;
    let mut land: Vec<(UnitLineId, f32)> = Vec::new();
    let mut navy: Vec<(UnitLineId, f32)> = Vec::new();
    for (li, ld) in defs.unit_lines.iter().enumerate() {
        let line = UnitLineId(li as u16);
        if !ld.class.is_military() || matches!(ld.class, UnitClass::Siege | UnitClass::Artillery) {
            continue;
        }
        let Some(ut) = ctx.p.line_unit(defs, line) else { continue };
        // trained somewhere we can build in this era
        let trainable = defs
            .building_trains
            .iter()
            .enumerate()
            .any(|(bi, ls)| ls.contains(&line) && defs.buildings[bi].era <= era && defs.building_requires[bi].is_none_or(|t| ctx.p.has_tech(t)));
        if !trainable {
            continue;
        }
        let naval = is_naval(ld.class);
        let base = base_weight(ld.class, ctx.prm.personality, enemy_air);
        if base <= 0.0 {
            continue;
        }
        let (pool, total) = if naval { (seen_naval, seen_naval) } else { (seen_total, seen_total) };
        let eff = if pool > 0.5 {
            let mut s = 0.0;
            for (e, w) in seen.iter() {
                if is_naval(defs.unit(*e).class) != naval {
                    continue;
                }
                s += w * duel(ctx, ut, *e);
            }
            s / total
        } else {
            1.0
        };
        let w = base * (1.0 - acc + acc * eff.clamp(0.1, 4.0));
        if naval {
            navy.push((line, w));
        } else {
            land.push((line, w));
        }
    }
    // keep the composition focused: drop lines far below the best
    let norm = |v: &mut Vec<(UnitLineId, f32)>, share: f32| {
        let max = v.iter().map(|x| x.1).fold(0.0f32, f32::max);
        v.retain(|x| x.1 >= max * 0.25);
        let s: f32 = v.iter().map(|x| x.1).sum();
        if s > 0.0 {
            for x in v.iter_mut() {
                x.1 = x.1 / s * share;
            }
        }
    };
    // ships only once a dock stands (some coasts have no site inside our borders)
    let has_dock = ctx.v.count_built(ctx.ids.dock) > 0;
    // an enemy fleet stronger than ours (it bombards our shores and sinks
    // our boats) calls for warships whatever the personality
    let our_navy: f32 = ctx.v.military.iter().map(|&i| &ctx.v.units[i]).filter(|u| u.domain == Domain::Water).map(|u| u.power).sum();
    let outsailed = brain.mem.enemy_navy > 40.0 && brain.mem.enemy_navy > our_navy * 1.2;
    let navy_share = if (brain.army.navy_wanted || outsailed) && has_dock {
        let base = ctx.prm.navy_share.max(if brain.army.needs_water { 0.3 } else { 0.0 });
        // over land and against an enemy without ships a big fleet idles
        let base = if !brain.army.needs_water && brain.mem.enemy_navy < 20.0 { base.min(0.2) } else { base };
        if outsailed {
            base.max(0.45)
        } else {
            base
        }
    } else {
        0.0
    };
    let (raw_land, raw_navy) = (land.clone(), navy.clone());
    norm(&mut land, 1.0 - navy_share);
    norm(&mut navy, navy_share);
    land.extend(navy);
    land.retain(|x| x.1 > 1e-4);
    brain.army.ideal = land;
    // what we can train now: the same weights restricted to lines of our buildings
    let mut can: Vec<bool> = vec![false; defs.unit_lines.len()];
    for b in ctx.v.blds.iter().filter(|b| b.constructed) {
        for l in &defs.building_trains[b.bt.idx()] {
            can[l.idx()] = true;
        }
    }
    let mut land: Vec<(UnitLineId, f32)> = raw_land.into_iter().filter(|x| can[x.0.idx()]).collect();
    let mut navy: Vec<(UnitLineId, f32)> = raw_navy.into_iter().filter(|x| can[x.0.idx()]).collect();
    // with only a dock to train from, ships are the whole army only if a navy
    // is wanted at all (a fishing dock is no reason to build warships)
    let navy_share = if land.is_empty() && navy_share > 0.0 { 1.0 } else { navy_share };
    norm(&mut land, 1.0 - navy_share);
    norm(&mut navy, navy_share);
    land.extend(navy);
    land.retain(|x| x.1 > 1e-4);
    brain.army.wanted = land;
}

/// Geography (once): do enemies live across water? Is a navy worthwhile?
fn geography(ctx: &Ctx, brain: &mut AiBrain) {
    if brain.army.geo_done {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p) else { return };
    let region = ctx.map.region_near(Map::tile_of(home.pos));
    let mut any = false;
    let mut across = true;
    for (pi, p) in ctx.world.players.iter().enumerate() {
        if !p.alive || !ctx.world.is_enemy(ctx.me, pi as PlayerId) {
            continue;
        }
        if let Some(c) = p.capital.and_then(|c| ctx.world.entities.get(c)) {
            any = true;
            if ctx.map.region_near(Map::tile_of(c.pos)) == region {
                across = false;
            }
        }
    }
    brain.army.needs_water = any && across;
    brain.army.navy_wanted =
        // (the Admiral's heavy navy is for water maps; on land maps it plays balanced)
        ctx.map.water_frac > 0.08
            && (brain.army.needs_water || (ctx.prm.personality == Personality::Admiral && ctx.map.water_frac > 0.18) || ctx.map.water_frac > 0.3);
    brain.army.geo_done = true;
}

/// Military pop to keep free for workers that are still wanted.
fn worker_pop_hold(ctx: &Ctx) -> i32 {
    let want = ctx.tg.train_workers + 2;
    if (ctx.v.workers.len() as f32) >= want as f32 * 0.7 || below_floor(ctx) {
        return 0;
    }
    (want as i32 - ctx.v.workers.len() as i32).clamp(0, 3)
}

/// Military population the AI wants at least by now: it ramps from zero
/// (shortly after the start) to the first wave's size at `first_attack`.
fn military_floor(ctx: &Ctx) -> u32 {
    let t0 = if ctx.prm.personality == Personality::Rusher { 60.0 } else { 150.0 };
    if ctx.now <= t0 {
        return 0;
    }
    // a small guard in the Founding Era (the economy and the first era come
    // first), growing with every era; the Rusher arms from the start
    let era = ctx.era() as f32;
    let base = if ctx.prm.personality == Personality::Rusher { 14.0 + 3.0 * era } else { 9.0 + 4.0 * era };
    let goal = base * ctx.prm.army_mult;
    let per_sec = goal / (ctx.prm.first_attack.clamp(420.0, 720.0) - t0).max(60.0);
    let cap = ctx.p.mods.pop_cap as f32 * 0.45;
    ((ctx.now - t0) * per_sec).min(cap).min(goal * 1.5) as u32
}

pub fn below_floor(ctx: &Ctx) -> bool {
    ctx.v.mil_pop < military_floor(ctx)
}

/// The army is comfortably above what the next wave needs (and no wave is out).
pub fn army_full(ctx: &Ctx, brain: &AiBrain) -> bool {
    let goal = (ctx.prm.attack_pop + 2 * ctx.era() as u32) as f32 * ctx.prm.army_mult.max(0.8);
    brain.army.wave.is_none() && ctx.v.mil_pop as f32 >= goal * 1.6
}

/// Spending budget of the army: everything when threatened, otherwise the army bank.
fn budget(ctx: &Ctx) -> Res {
    if ctx.threatened {
        ctx.war_funds()
    } else {
        ctx.funds(Cat::Mil)
    }
}

pub fn train(ctx: &mut Ctx, brain: &mut AiBrain) {
    let defs = ctx.defs;
    let era = ctx.era();
    let mut counts: Vec<usize> = vec![0; defs.unit_lines.len()];
    let mut mil_total = 0usize;
    for u in &ctx.v.units {
        let l = defs.unit_line[u.ut.idx()];
        counts[l.idx()] += 1;
        if u.class.is_military() {
            mil_total += 1;
        }
    }
    for b in &ctx.v.blds {
        for l in &b.train {
            counts[l.idx()] += 1;
            if defs.line(*l).class.is_military() {
                mil_total += 1;
            }
        }
    }
    let late_game = ctx.now > ctx.prm.first_attack - 150.0 || ctx.threatened;
    let siege_line = defs.unit_lines.iter().position(|l| l.class == UnitClass::Siege).map(|i| UnitLineId(i as u16));
    let siege_target = if era >= 1 && late_game { (mil_total / 5).clamp(2, 3 + era as usize / 2) } else { 0 };
    let supply_target = if era >= 1 && late_game && ctx.world.setup.attrition { (mil_total / 9).clamp(1, 3) } else { 0 };
    let hold = worker_pop_hold(ctx);
    // the standing army is limited to a difficulty-scaled share of the population
    let ceiling = (ctx.p.mods.pop_cap as f32 * 0.5 * ctx.prm.army_mult * if ctx.threatened { 1.3 } else { 1.0 }) as u32;
    let mut mil_pop = ctx.v.mil_pop + ctx.v.blds.iter().flat_map(|b| b.train.iter()).filter(|l| defs.line(**l).class.is_military()).count() as u32;
    let mut bis: Vec<usize> = (0..ctx.v.blds.len())
        .filter(|&i| {
            let b = &ctx.v.blds[i];
            b.constructed && !defs.building(b.bt).is_city && defs.building_trains[b.bt.idx()].iter().any(|l| {
                let c = defs.line(*l).class;
                c.is_military() || c == UnitClass::Supply
            })
        })
        .collect();
    bis.sort_by_key(|&i| (ctx.v.blds[i].queue, i));
    for bi in bis {
        while ctx.v.blds[bi].queue < ctx.prm.mil_queue {
            let id = ctx.v.blds[bi].id;
            let lines = production::trainable_lines(defs, ctx.world, ctx.me, id);
            let mut cands: Vec<(f32, UnitLineId)> = Vec::new();
            for l in lines {
                let class = defs.line(l).class;
                let have = counts[l.idx()] as f32;
                let deficit = if Some(l) == siege_line {
                    siege_target as f32 - have
                } else if class == UnitClass::Supply {
                    supply_target as f32 - have
                } else if class.is_military() {
                    let w = brain.army.wanted.iter().find(|x| x.0 == l).map_or(0.0, |x| x.1);
                    if w <= 0.0 {
                        continue;
                    }
                    w * (mil_total as f32 + 1.0) - have
                } else {
                    continue;
                };
                if deficit > 0.0 {
                    cands.push((deficit, l));
                }
            }
            // the most wanted line we can pay for now (surplus resources get used)
            cands.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            let bud = budget(ctx);
            let pick = cands.iter().find_map(|&(d, l)| {
                let (_, cost, pop) = ctx.line_cost(l)?;
                (d > 0.0 && affords(&bud, &cost) && ctx.pop_room - hold >= pop as i32).then_some((l, cost, pop))
            });
            if mil_pop >= ceiling {
                break;
            }
            let Some((line, cost, pop)) = pick else {
                // save for the most wanted unit
                if let Some((_, cost, pop)) = cands.first().and_then(|&(_, l)| ctx.line_cost(l)) {
                    if ctx.pop_room - hold >= pop as i32 {
                        ctx.want(Cat::Mil, cost);
                    }
                }
                break;
            };
            if ctx.threatened {
                ctx.buy_war(cost);
                ctx.train(Cat::Mil, bi, line, Res::ZERO, pop);
            } else {
                ctx.train(Cat::Mil, bi, line, cost, pop);
            }
            counts[line.idx()] += 1;
            if defs.line(line).class.is_military() {
                mil_total += 1;
                mil_pop += pop as u32;
            }
        }
    }
    // a replacement scout while the enemy is still unknown
    let unscouted = brain.mem.cities.is_empty() || brain.mem.cities.iter().all(|c| !c.scouted(ctx.now, 600.0));
    if ctx.prm.difficulty >= Difficulty::Moderate
        && ctx.v.scouts.is_empty()
        && unscouted
        && ctx.now - brain.army.last_scout_train > 240.0
        && ctx.now < 2400.0
    {
        if let (Some(line), Some(&ci)) = (ctx.ids.scout, ctx.v.cities.first()) {
            if let Some((_, cost, pop)) = ctx.line_cost(line) {
                if ctx.pop_room > pop as i32 && affords(&budget(ctx), &cost) && ctx.v.blds[ci].queue < 2 {
                    ctx.train(Cat::Mil, ci, line, cost, pop);
                    brain.army.last_scout_train = ctx.now;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Unit control
// ---------------------------------------------------------------------------

fn centroid(ctx: &Ctx, idx: &[usize]) -> Option<Vec2> {
    if idx.is_empty() {
        return None;
    }
    Some(idx.iter().map(|i| ctx.v.units[*i].pos).sum::<Vec2>() / idx.len() as f32)
}

/// Move a set of units unless they are already heading there (or fighting).
fn order_move(ctx: &mut Ctx, idx: &[usize], target: Vec2, attack: bool, tol: f32) {
    let mut ids = Vec::new();
    for &i in idx {
        if ctx.is_busy(i) {
            continue;
        }
        let u = &ctx.v.units[i];
        let ok = match u.job {
            Job::Moving => u.goal.is_some_and(|g| g.distance(target) <= tol),
            Job::Fight => attack,
            _ => false,
        };
        if ok || u.pos.distance(target) <= tol * 0.5 {
            continue;
        }
        ids.push(u.id);
        ctx.mark(i);
    }
    if !ids.is_empty() {
        ctx.push(Command::Move { units: ids, target, queue: false, attack_move: attack });
    }
}

/// A point at most `dist` tiles from `from` toward `to` that we own (or `from`).
fn staging_point(ctx: &Ctx, from: Vec2, to: Vec2, dist: f32) -> Vec2 {
    let d = to - from;
    let len = d.length();
    if len < 1.0 {
        return from;
    }
    let dir = d / len;
    let mut best = from;
    let mut s = 3.0;
    while s <= dist.min(len) {
        let p = from + dir * s;
        if ctx.owner(Map::tile_of(p)) == ctx.me && ctx.world.map.land_walkable(p.x as i32, p.y as i32) {
            best = p;
        }
        s += 1.0;
    }
    best
}

fn home_rally(ctx: &Ctx, brain: &AiBrain) -> Option<Vec2> {
    let home = ctx.v.home(ctx.p)?;
    let toward = toward_enemy(ctx, brain, home.pos, 30.0);
    Some(staging_point(ctx, home.pos, toward, 9.0))
}

/// Indices of units belonging to the wave / raid.
fn members(ctx: &Ctx, w: &Wave) -> Vec<usize> {
    w.units.iter().filter_map(|id| ctx.v.unit_index(*id)).collect()
}

fn in_any_group(brain: &AiBrain, id: EntityId) -> bool {
    brain.army.wave.as_ref().is_some_and(|w| w.units.contains(&id)) || brain.army.raid.as_ref().is_some_and(|w| w.units.contains(&id))
}

/// Military units at home (not in a wave or raid), by domain filter.
fn home_units(ctx: &Ctx, brain: &AiBrain, water: bool) -> Vec<usize> {
    ctx.v
        .military
        .iter()
        .copied()
        .filter(|&i| {
            let u = &ctx.v.units[i];
            (u.domain == Domain::Water) == water && !matches!(u.job, Job::Garrisoned(_)) && !in_any_group(brain, u.id)
        })
        .collect()
}

/// Can a land army of ours reach `pos`?
fn reachable(ctx: &Ctx, pos: Vec2) -> bool {
    let Some(home) = ctx.v.home(ctx.p) else { return false };
    let a = ctx.map.region_near(Map::tile_of(home.pos));
    let b = ctx.map.region_near(Map::tile_of(pos));
    (a != 0 && a == b) || movement::can_embark(ctx.defs, ctx.world, ctx.me)
}

/// Is `pos` on our home landmass (no water crossing)?
fn same_land(ctx: &Ctx, pos: Vec2) -> bool {
    let Some(home) = ctx.v.home(ctx.p) else { return false };
    let a = ctx.map.region_near(Map::tile_of(home.pos));
    a != 0 && a == ctx.map.region_near(Map::tile_of(pos))
}

/// Our fleet is at least a match for the enemy ships seen (crossing water
/// under enemy guns sinks the army before it lands).
fn sea_control(ctx: &Ctx, brain: &AiBrain) -> bool {
    let ours: f32 = ctx.v.military.iter().map(|&i| &ctx.v.units[i]).filter(|u| u.domain == Domain::Water).map(|u| u.power).sum();
    ours >= brain.mem.enemy_navy * 0.9
}

/// Best enemy city to attack from `from`: close, weak, reachable.
fn pick_target(ctx: &Ctx, brain: &AiBrain, from: Vec2) -> Option<(EntityId, Vec2)> {
    brain
        .mem
        .cities
        .iter()
        .filter(|c| reachable(ctx, c.pos))
        .map(|c| {
            let near_def: f32 = ctx.v.foes.iter().filter(|f| f.fighter && f.pos.distance(c.pos) < 15.0).map(|f| f.power).sum();
            (c.pos.distance(from) + c.hp * 25.0 + near_def * 0.3, c)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)))
        .map(|(_, c)| (c.id, c.pos))
}

/// Defence: send home units at intruders; workers near them take cover.
/// Sheltered civilians come out of a building as soon as no enemy fighter is
/// near it (a fleet off another coast must not keep the scholars locked up).
fn release_shelters(ctx: &mut Ctx, brain: &AiBrain) {
    let mut done: Vec<EntityId> = Vec::new();
    for u in ctx.v.units.iter().filter(|u| u.class.is_civilian()) {
        let Job::Garrisoned(b) = u.job else { continue };
        if done.contains(&b) {
            continue;
        }
        done.push(b);
        let Some(bi) = ctx.v.bld_index(b) else { continue };
        let pos = ctx.v.blds[bi].pos;
        let calm = !ctx.v.foes.iter().any(|f| f.fighter && f.pos.distance(pos) < 14.0);
        let recent = ctx.p.last_under_attack.is_some_and(|t| ctx.now - t < 6.0) && ctx.now < brain.army.alarm_until;
        if calm && !recent {
            ctx.cmds.push(Command::Ungarrison { building: b });
        }
    }
}

pub fn defend(ctx: &mut Ctx, brain: &mut AiBrain) {
    release_shelters(ctx, brain);
    let intr: Vec<usize> = (0..ctx.v.foes.len()).filter(|&i| ctx.v.foes[i].fighter && ctx.v.foes[i].intruder).collect();
    brain.army.defenders.retain(|id| ctx.v.unit_index(*id).is_some());
    if intr.is_empty() {
        // attacked by something we cannot see (an UnderAttack notice, civilians being hit
        // in our land): send a few home units to look
        let recent = ctx.p.last_under_attack.is_some_and(|t| ctx.now - t < 4.0);
        let hit = ctx
            .v
            .units
            .iter()
            .filter(|u| u.class.is_civilian() && u.since_combat < 2.0 && ctx.owner(Map::tile_of(u.pos)) == ctx.me)
            .map(|u| u.pos)
            .next();
        if let (true, Some(spot)) = (recent || hit.is_some(), hit) {
            let mut pool = home_units(ctx, brain, false);
            pool.retain(|&i| !ctx.is_busy(i) && ctx.v.units[i].job == Job::Idle && ctx.v.units[i].pos.distance(spot) < 50.0);
            pool.sort_by(|&a, &b| ctx.v.units[a].pos.distance(spot).total_cmp(&ctx.v.units[b].pos.distance(spot)).then(a.cmp(&b)));
            pool.truncate(4);
            order_move(ctx, &pool, spot, true, 4.0);
            brain.army.alarm_until = ctx.now + 10.0;
            return;
        }
        if ctx.now > brain.army.alarm_until {
            // all clear: defenders go home (shelters empty in `release_shelters`)
            brain.army.defenders.clear();
        }
        return;
    }
    brain.army.alarm_until = ctx.now + 20.0;
    // cluster intruders
    let mut clusters: Vec<(Vec2, f32, usize, Vec<usize>)> = Vec::new(); // centroid, power, naval count, members
    for &fi in &intr {
        let f = &ctx.v.foes[fi];
        match clusters.iter_mut().find(|c| c.0.distance(f.pos) < 14.0) {
            Some(c) => {
                let n = c.3.len() as f32;
                c.0 = (c.0 * n + f.pos) / (n + 1.0);
                c.1 += f.power;
                c.2 += (f.domain == Domain::Water) as usize;
                c.3.push(fi);
            }
            None => clusters.push((f.pos, f.power, (f.domain == Domain::Water) as usize, vec![fi])),
        }
    }
    clusters.sort_by(|a, b| b.1.total_cmp(&a.1));
    let capital = ctx.v.home(ctx.p).map(|b| b.pos);
    for (pos, power, naval, list) in clusters {
        let water = naval * 2 > list.len();
        let mut pool = home_units(ctx, brain, water);
        if water {
            // ships fight ships; land units cannot reach them, so those on the
            // shore pull back under the nearest city's arrows
            if let Some(c) = ctx.v.nearest_city(pos).map(|c| c.pos) {
                let shore: Vec<usize> = home_units(ctx, brain, false)
                    .into_iter()
                    .filter(|&i| !ctx.is_busy(i) && ctx.v.units[i].pos.distance(pos) < 12.0 && ctx.v.units[i].pos.distance(c) > 6.0)
                    .collect();
                order_move(ctx, &shore, c, false, 4.0);
            }
        } else {
            // land threats are also met by the leader
            if let Some(li) = ctx.v.leader {
                pool.push(li);
            }
        }
        pool.retain(|&i| !ctx.is_busy(i) && ctx.v.units[i].pos.distance(pos) < 70.0);
        pool.sort_by(|&a, &b| ctx.v.units[a].pos.distance(pos).total_cmp(&ctx.v.units[b].pos.distance(pos)).then(a.cmp(&b)));
        // our armed buildings near the fight shoot too
        let forts: f32 = ctx
            .v
            .blds
            .iter()
            .filter(|b| b.constructed && b.pos.distance(pos) < 12.0 && ctx.defs.building(b.bt).attack.is_some())
            .map(|b| {
                let hp = b.hp * ctx.world.building_type_stat(ctx.defs, ctx.me, b.bt, crate::defs::BuildingStat::Hp);
                super::view::structure_power(ctx.defs, ctx.world, ctx.me, b.bt, hp, b.garrison)
            })
            .sum();
        let total: f32 = pool.iter().map(|&i| ctx.v.units[i].power.max(1.0)).sum();
        // concentrate: everything nearby goes in (defenders idle at the rally
        // point are worth nothing); only far-off units stay out of a small fight
        let need = (power * 2.0 + 1.0 - forts * 0.5).max(power + 1.0);
        let mut got = 0.0;
        let mut send = Vec::new();
        for i in pool {
            let near = ctx.v.units[i].pos.distance(pos) < 25.0;
            if got >= need && !near {
                break;
            }
            got += ctx.v.units[i].power.max(1.0);
            send.push(i);
        }
        for &i in &send {
            let id = ctx.v.units[i].id;
            if !brain.army.defenders.contains(&id) {
                brain.army.defenders.push(id);
            }
        }
        let city = ctx.v.nearest_city(pos).map(|c| c.pos);
        let fall_back = !water && total + forts < power * 1.1 && city.is_some_and(|c| c.distance(pos) > 6.0 && c.distance(pos) < 40.0);
        if fall_back {
            // outmatched in the open: fight under the city's arrows instead
            let c = city.unwrap();
            let away: Vec<usize> = send.iter().copied().filter(|&i| ctx.v.units[i].pos.distance(c) > 5.0).collect();
            order_move(ctx, &away, c, false, 4.0);
        } else {
            // engaged units keep fighting; the rest attack-move in
            let fresh: Vec<usize> = send.iter().copied().filter(|&i| !(ctx.v.units[i].has_target && ctx.v.units[i].pos.distance(pos) < 10.0)).collect();
            order_move(ctx, &fresh, pos, true, 5.0);
        }
        // outmatched: call the wave home when the heartland is at stake
        let near_capital = capital.is_some_and(|c| c.distance(pos) < 22.0);
        if got < need * 0.7 && !water {
            let recall = brain.army.wave.as_ref().is_some_and(|w| {
                w.stage != Stage::Retreat && (near_capital || power > w.start_power * 0.4) && w.target_pos.distance(pos) > 35.0
            });
            if recall {
                let w = brain.army.wave.take().unwrap();
                let idx = members(ctx, &w);
                order_move(ctx, &idx, pos, true, 5.0);
                brain.army.last_wave_end = ctx.now;
            }
        }
        // workers near the fighting take cover
        if ctx.prm.micro {
            shelter_workers(ctx, &list);
        }
    }
}

fn shelter_workers(ctx: &mut Ctx, foes: &[usize]) {
    let threat: Vec<Vec2> = foes.iter().map(|&f| ctx.v.foes[f].pos).collect();
    let mut room: Vec<(usize, usize)> = ctx
        .v
        .blds
        .iter()
        .enumerate()
        .filter(|(_, b)| b.constructed && b.garrison_cap > b.garrison)
        .map(|(i, b)| (i, b.garrison_cap - b.garrison))
        .collect();
    let civ: Vec<usize> = ctx.v.workers.iter().chain(ctx.v.scholars.iter()).copied().collect();
    for ui in civ {
        let u = &ctx.v.units[ui];
        if matches!(u.job, Job::Garrisoned(_)) || ctx.is_busy(ui) {
            continue;
        }
        if !threat.iter().any(|t| t.distance(u.pos) < 8.0) {
            continue;
        }
        let pos = u.pos;
        let best = room
            .iter_mut()
            .filter(|(_, n)| *n > 0)
            .min_by(|a, b| ctx.v.blds[a.0].pos.distance(pos).total_cmp(&ctx.v.blds[b.0].pos.distance(pos)));
        if let Some((bi, n)) = best {
            if ctx.v.blds[*bi].pos.distance(pos) < 18.0 {
                *n -= 1;
                let target = ctx.v.blds[*bi].id;
                let id = ctx.v.units[ui].id;
                ctx.push(Command::Garrison { units: vec![id], target });
                ctx.mark(ui);
            }
        }
    }
}

/// Estimated defence of a target city: the remembered army of its owner (units
/// seen recently), at least the fighters seen near it, plus its armed buildings.
fn defence_estimate(ctx: &Ctx, brain: &AiBrain, target: EntityId, pos: Vec2, owner: PlayerId) -> f32 {
    let near: f32 = ctx.v.foes.iter().filter(|f| f.fighter && f.pos.distance(pos) < 18.0).map(|f| f.power).sum();
    // an enemy whose army we have never seen is assumed to keep a standing army
    // of its era's usual size (not "as strong as ours": that estimate grows with
    // our own army and a passive enemy would never be attacked)
    let army = if brain.mem.knows_army(owner) {
        brain.mem.army_power(owner)
    } else {
        match brain.mem.cities.iter().find(|c| c.id == target) {
            // scouted recently and no army anywhere: what stood at the city
            Some(c) if c.scouted(ctx.now, 240.0) => c.guards,
            _ => {
                let per_pop = if ctx.v.land_pop > 0 { ctx.v.land_power / ctx.v.land_pop as f32 } else { 12.0 };
                let era = ctx.world.players.get(owner as usize).map_or(ctx.era(), |p| p.era) as f32;
                ((12.0 + 3.0 * era) * per_pop).min(ctx.v.land_power * 0.8)
            }
        }
    };
    let towers: f32 = ctx
        .v
        .foes
        .iter()
        .filter(|f| matches!(f.kind, EntityKind::Building(_)) && f.power > 0.0 && f.pos.distance(pos) < 14.0)
        .map(|f| f.power)
        .sum();
    // structures out of sight: as remembered, at least the city's own arrows
    let remembered = brain.mem.cities.iter().find(|c| c.id == target).map_or(0.0, |c| c.forts);
    let city = ctx.ids.city.map_or(0.0, |bt| {
        let hp = ctx.world.building_type_stat(ctx.defs, owner, bt, crate::defs::BuildingStat::Hp);
        super::view::structure_power(ctx.defs, ctx.world, owner, bt, hp, 0)
    });
    army.max(near).max(brain.mem.defence_at(target)) + towers.max(remembered).max(city)
}

/// Centroid of the units nearest the target (the front of a wave; stragglers
/// and reinforcements on the road do not drag it back).
fn front(ctx: &Ctx, idx: &[usize], target: Vec2) -> Vec2 {
    let mut v: Vec<(f32, usize)> = idx.iter().map(|&i| (ctx.v.units[i].pos.distance(target), i)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let k = (v.len() * 6).div_ceil(10).max(1);
    v[..k].iter().map(|(_, i)| ctx.v.units[*i].pos).sum::<Vec2>() / k as f32
}

pub fn waves(ctx: &mut Ctx, brain: &mut AiBrain) {
    if brain.army.wave.is_some() {
        step_wave(ctx, brain, false);
        reinforce(ctx, brain);
        return;
    }
    if ctx.now < ctx.prm.first_attack || ctx.now - brain.army.last_wave_end < ctx.prm.wave_cooldown || ctx.threatened {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p).map(|b| b.pos) else { return };
    let Some((target, tpos)) = pick_target(ctx, brain, home) else { return };
    if !same_land(ctx, tpos) && !sea_control(ctx, brain) {
        return;
    }
    let mut pool: Vec<usize> = home_units(ctx, brain, false);
    pool.retain(|&i| ctx.v.units[i].hp > 0.45);
    let pop: u32 = pool.iter().map(|&i| ctx.v.units[i].pop as u32).sum();
    let mut need = (ctx.prm.attack_pop + 2 * ctx.era() as u32).min(44);
    // a fleet takes part of the military population: the land wave is smaller
    if ctx.v.mil_pop > 0 && ctx.v.land_pop < ctx.v.mil_pop {
        need = ((need * ctx.v.land_pop).div_ceil(ctx.v.mil_pop)).max(need / 2);
    }
    let power: f32 = pool.iter().map(|&i| ctx.v.units[i].power).sum();
    let owner = ctx.world.entities.get(target).map_or(NEUTRAL, |e| e.owner);
    let est = defence_estimate(ctx, brain, target, tpos, owner);
    // every failed wave asks for a bigger margin next time
    let ratio = ctx.prm.attack_ratio * (1.0 + 0.2 * brain.army.failed_waves.min(4) as f32);
    // the pop cap may simply not allow more: then attack with what we have;
    // a target scouted as nearly undefended does not need a full wave either
    let near_cap = ctx.p.pop + 4 >= ctx.p.mods.pop_cap;
    let scouted = brain.mem.cities.iter().any(|c| c.id == target && c.scouted(ctx.now, 240.0));
    let crushing = power >= est * ratio * if scouted { 1.2 } else { 2.0 } && pop >= (need / 2).max(6);
    if pop < need && !(near_cap && pop >= need * 2 / 3) && !crushing {
        return;
    }
    if power < est * ratio && !(near_cap && power >= est) {
        return;
    }
    // keep a home guard (the units nearest home)
    pool.sort_by(|&a, &b| ctx.v.units[a].pos.distance(home).total_cmp(&ctx.v.units[b].pos.distance(home)).then(a.cmp(&b)));
    let guard = (pool.len() as f32 * ctx.prm.home_guard) as usize;
    let mut units: Vec<usize> = pool[guard..].to_vec();
    // siege and supply go along
    units.extend(ctx.v.supply.iter().copied().filter(|&i| !ctx.is_busy(i)));
    let start_power: f32 = units.iter().map(|&i| ctx.v.units[i].power).sum();
    let staging_from = ctx.v.nearest_city(tpos).map_or(home, |c| c.pos);
    let rally = staging_point(ctx, staging_from, tpos, 12.0);
    let w = Wave {
        units: units.iter().map(|&i| ctx.v.units[i].id).collect(),
        target,
        target_pos: tpos,
        stage: Stage::Gather,
        stage_since: ctx.now,
        started: ctx.now,
        start_power,
        rally,
        raid: false,
        last_regroup: ctx.now,
        last_reinforce: ctx.now,
        captures: 0,
        stage_point: None,
        staged_since: 0.0,
        staged: false,
        max_enemy: 0.0,
    };
    order_move(ctx, &units, rally, true, 6.0);
    brain.army.waves += 1;
    brain.army.first_wave.get_or_insert(ctx.now);
    brain.army.wave = Some(w);
}

/// Send fresh home units after a wave that is already fighting.
fn reinforce(ctx: &mut Ctx, brain: &mut AiBrain) {
    let Some(w) = brain.army.wave.as_ref() else { return };
    if ctx.threatened || !matches!(w.stage, Stage::March | Stage::Assault) || ctx.now - w.last_reinforce < 30.0 {
        return;
    }
    let mut pool = home_units(ctx, brain, false);
    pool.retain(|&i| ctx.v.units[i].hp > 0.6 && !ctx.is_busy(i));
    let guard = (pool.len() as f32 * ctx.prm.home_guard).ceil() as usize + 2;
    if pool.len() < guard + 6 {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p).map(|b| b.pos) else { return };
    pool.sort_by(|&a, &b| ctx.v.units[a].pos.distance(home).total_cmp(&ctx.v.units[b].pos.distance(home)).then(a.cmp(&b)));
    let send: Vec<usize> = pool[guard..].to_vec();
    let target = w.target_pos;
    order_move(ctx, &send, target, true, 6.0);
    let w = brain.army.wave.as_mut().unwrap();
    w.units.extend(send.iter().map(|&i| ctx.v.units[i].id));
    w.last_reinforce = ctx.now;
    w.start_power += send.iter().map(|&i| ctx.v.units[i].power).sum::<f32>() * 0.7;
}

/// Advance a wave (or a raid) one think.
fn step_wave(ctx: &mut Ctx, brain: &mut AiBrain, raid: bool) {
    let slot = if raid { &mut brain.army.raid } else { &mut brain.army.wave };
    let Some(mut w) = slot.take() else { return };
    w.units.retain(|id| ctx.v.unit_index(*id).is_some());
    let idx = members(ctx, &w);
    let fighters: Vec<usize> = idx.iter().copied().filter(|&i| ctx.v.units[i].class.is_military() && ctx.v.units[i].class != UnitClass::Siege).collect();
    let siege: Vec<usize> = idx.iter().copied().filter(|&i| ctx.v.units[i].class == UnitClass::Siege).collect();
    let support: Vec<usize> = idx.iter().copied().filter(|&i| ctx.v.units[i].class == UnitClass::Supply).collect();
    let end = |ctx: &mut Ctx, brain: &mut AiBrain, w: &Wave| {
        if w.raid {
            brain.army.last_raid_end = ctx.now;
        } else {
            brain.army.last_wave_end = ctx.now;
            brain.mem.record_defence(w.target, w.max_enemy);
            if w.captures == 0 {
                brain.army.failed_waves += 1;
            } else {
                brain.army.failed_waves = 0;
            }
        }
    };
    if fighters.is_empty() {
        let back = members(ctx, &w);
        order_move(ctx, &back, w.rally, false, 6.0);
        end(ctx, brain, &w);
        return;
    }
    let c = if w.stage == Stage::Gather { centroid(ctx, &fighters).unwrap() } else { front(ctx, &fighters, w.target_pos) };
    let power: f32 = fighters.iter().chain(siege.iter()).map(|&i| ctx.v.units[i].power).sum();

    // target still hostile?
    let valid = ctx.world.entities.get(w.target).is_some_and(|e| !e.dead && ctx.world.is_enemy(ctx.me, e.owner));
    if !valid {
        if ctx.world.entities.get(w.target).is_some_and(|e| e.owner == ctx.me) {
            w.captures += 1;
        }
        match pick_target(ctx, brain, c) {
            Some((t, p)) if power > w.start_power * 0.45 && p.distance(c) < 90.0 => {
                w.target = t;
                w.target_pos = p;
                w.stage = Stage::March;
                w.stage_since = ctx.now;
                w.staged = false;
                w.stage_point = None;
                w.staged_since = 0.0;
                order_move(ctx, &fighters, p, true, 6.0);
            }
            _ => {
                // done: hold the conquest, the rest heads home
                end(ctx, brain, &w);
                return;
            }
        }
    } else if let Some(e) = ctx.world.entities.get(w.target) {
        w.target_pos = e.pos;
    }

    // retreat?
    let enemy_near: f32 = ctx.v.foes.iter().filter(|f| f.fighter && f.pos.distance(c) < 16.0).map(|f| f.power).sum();
    // armed buildings shooting at the wave count when deciding to give up
    let forts_near: f32 = ctx.v.foes.iter().filter(|f| f.kind_is_building() && f.power > 0.0 && f.pos.distance(c) < 11.0).map(|f| f.power).sum();
    w.max_enemy = w.max_enemy.max(enemy_near + forts_near);
    let beaten = power < w.start_power * if raid { 0.45 } else { 0.33 } && enemy_near + forts_near > power * 0.7;
    // a wave that cannot get to its target within minutes is stuck (or being worn down)
    let too_long = ctx.now - w.stage_since > if raid { 240.0 } else { 360.0 } && matches!(w.stage, Stage::Gather | Stage::March);
    let raid_outmatched = raid && enemy_near + forts_near > power * 1.1;
    // arriving into a defence far stronger than expected: pull back before the wave is wasted
    let outmatched = !raid && matches!(w.stage, Stage::March | Stage::Assault) && enemy_near + forts_near > power * 1.8 && power < w.start_power * 0.9;
    if w.stage != Stage::Retreat && (beaten || too_long || raid_outmatched || outmatched) {
        w.stage = Stage::Retreat;
        w.stage_since = ctx.now;
    }

    // micro: badly hurt units fall back
    if ctx.prm.micro && ctx.prm.difficulty >= Difficulty::Hard && w.stage != Stage::Retreat {
        let hurt: Vec<usize> = fighters.iter().copied().filter(|&i| ctx.v.units[i].hp < 0.18 && ctx.v.units[i].since_combat < 3.0).collect();
        if !hurt.is_empty() && hurt.len() * 3 < fighters.len() {
            let ids: Vec<EntityId> = hurt.iter().map(|&i| ctx.v.units[i].id).collect();
            order_move(ctx, &hurt, w.rally, false, 6.0);
            w.units.retain(|id| !ids.contains(id));
        }
    }

    let tpos = w.target_pos;
    match w.stage {
        Stage::Gather => {
            let near = fighters.iter().filter(|&&i| ctx.v.units[i].pos.distance(w.rally) < 12.0).count();
            if near * 4 >= fighters.len() * 3 || ctx.now - w.stage_since > 45.0 {
                w.stage = Stage::March;
                w.stage_since = ctx.now;
                order_move(ctx, &fighters, tpos, true, 6.0);
            } else {
                order_move(ctx, &fighters, w.rally, true, 8.0);
            }
            order_move(ctx, &siege, w.rally, false, 8.0);
            order_move(ctx, &support, w.rally, false, 8.0);
        }
        Stage::March if !w.staged && c.distance(tpos) < 34.0 => {
            // regroup short of the enemy city so the assault goes in together
            let sp = *w.stage_point.get_or_insert(c);
            if w.staged_since == 0.0 {
                w.staged_since = ctx.now;
            }
            let near = fighters.iter().filter(|&&i| ctx.v.units[i].pos.distance(sp) < 10.0).count();
            if near * 4 >= fighters.len() * 3 || ctx.now - w.staged_since > 25.0 {
                w.staged = true;
                order_move(ctx, &fighters, tpos, true, 6.0);
            } else {
                let far: Vec<usize> = fighters.iter().copied().filter(|&i| ctx.v.units[i].pos.distance(sp) >= 6.0).collect();
                order_move(ctx, &far, sp, true, 4.0);
            }
            order_move(ctx, &siege, sp, false, 4.0);
            order_move(ctx, &support, sp, false, 3.0);
        }
        Stage::March => {
            if c.distance(tpos) < if raid { 14.0 } else { 18.0 } {
                w.stage = Stage::Assault;
                w.stage_since = ctx.now;
            } else {
                // the body of the wave is what is near its front; reinforcements
                // still on the road catch up on their own and do not hold it back
                let (core, late): (Vec<usize>, Vec<usize>) = fighters.iter().copied().partition(|&i| ctx.v.units[i].pos.distance(c) < 28.0);
                order_move(ctx, &late, c, true, 8.0);
                let close = core.iter().filter(|&&i| ctx.v.units[i].pos.distance(c) < 14.0).count();
                if close * 10 < core.len() * 6 && ctx.now - w.last_regroup > 15.0 {
                    // regroup on the centroid, then carry on
                    w.last_regroup = ctx.now;
                    let ahead = c + (tpos - c).normalize_or_zero() * 3.0;
                    order_move(ctx, &core, ahead, true, 4.0);
                } else if ctx.now - w.last_regroup > 6.0 {
                    // march as one body: fast units that pulled well ahead of the
                    // front wait for it instead of arriving alone
                    let cd = c.distance(tpos);
                    let (ahead, rest): (Vec<usize>, Vec<usize>) = core
                        .iter()
                        .copied()
                        .filter(|&i| matches!(ctx.v.units[i].job, Job::Idle | Job::Moving))
                        .partition(|&i| ctx.v.units[i].pos.distance(tpos) < cd - 6.0);
                    let wait: Vec<EntityId> = ahead
                        .iter()
                        .copied()
                        .filter(|&i| !ctx.is_busy(i) && ctx.v.units[i].job == Job::Moving && !ctx.v.units[i].has_target)
                        .map(|i| ctx.v.units[i].id)
                        .collect();
                    for &i in &ahead {
                        ctx.mark(i);
                    }
                    if !wait.is_empty() {
                        ctx.push(Command::Stop { units: wait });
                    }
                    order_move(ctx, &rest, tpos, true, 6.0);
                }
            }
            order_move(ctx, &siege, c, true, 4.0);
            order_move(ctx, &support, c, false, 3.0);
            leader_follow(ctx, c, true);
        }
        Stage::Assault => {
            assault(ctx, &mut w, &fighters, &siege, c);
            order_move(ctx, &support, c, false, 3.0);
            leader_follow(ctx, c, false);
        }
        Stage::Retreat => {
            let all = members(ctx, &w);
            order_move(ctx, &all, w.rally, false, 6.0);
            if c.distance(w.rally) < 12.0 || ctx.now - w.stage_since > 75.0 {
                end(ctx, brain, &w);
                return;
            }
        }
    }
    let slot = if raid { &mut brain.army.raid } else { &mut brain.army.wave };
    *slot = Some(w);
}

fn assault(ctx: &mut Ctx, w: &mut Wave, fighters: &[usize], siege: &[usize], c: Vec2) {
    let tpos = w.target_pos;
    let defenders: Vec<usize> = (0..ctx.v.foes.len())
        .filter(|&i| {
            let f = &ctx.v.foes[i];
            f.fighter && f.domain != Domain::Air && (f.pos.distance(tpos) < 16.0 || f.pos.distance(c) < 12.0)
        })
        .collect();
    if w.raid {
        // raids hunt civilians, then soft buildings
        let civ: Vec<usize> = (0..ctx.v.foes.len())
            .filter(|&i| ctx.v.foes[i].class.is_some_and(|k| k.is_civilian()) && ctx.v.foes[i].pos.distance(c) < 16.0)
            .collect();
        let soft: Vec<usize> = (0..ctx.v.foes.len())
            .filter(|&i| {
                let f = &ctx.v.foes[i];
                matches!(f.kind, EntityKind::Building(bt) if ctx.defs.building(bt).attack.is_none() && !ctx.defs.building(bt).is_city)
                    && f.pos.distance(c) < 16.0
            })
            .collect();
        let list = if !civ.is_empty() { civ } else { soft };
        if list.is_empty() {
            if ctx.now - w.stage_since > 40.0 {
                w.stage = Stage::Retreat;
                w.stage_since = ctx.now;
            } else {
                order_move(ctx, fighters, tpos, true, 5.0);
            }
            return;
        }
        for &i in fighters {
            if ctx.is_busy(i) || (ctx.v.units[i].job == Job::Fight && ctx.v.units[i].victim.is_some_and(|v| ctx.world.entities.alive(v))) {
                continue;
            }
            let pos = ctx.v.units[i].pos;
            let f = list.iter().min_by(|&&a, &&b| ctx.v.foes[a].pos.distance(pos).total_cmp(&ctx.v.foes[b].pos.distance(pos))).copied();
            if let Some(f) = f {
                let target = ctx.v.foes[f].id;
                let id = ctx.v.units[i].id;
                ctx.push(Command::Attack { units: vec![id], target, queue: false });
                ctx.mark(i);
            }
        }
        return;
    }
    if !defenders.is_empty() {
        // beat the defenders first: everyone not already fighting a unit (including
        // units still battering or capturing the city) turns on them
        let dc = defenders.iter().map(|&i| ctx.v.foes[i].pos).sum::<Vec2>() / defenders.len() as f32;
        let on_building = |ctx: &Ctx, i: usize| {
            ctx.v.units[i].victim.is_some_and(|v| ctx.world.entities.get(v).is_some_and(|e| e.is_building()))
        };
        let free: Vec<usize> = fighters.iter().copied().filter(|&i| !ctx.v.units[i].has_target || on_building(ctx, i)).collect();
        for &i in &free {
            if on_building(ctx, i) {
                // a Move order replaces the Capture/Attack order
                ctx.v.units[i].job = Job::Idle;
            }
        }
        order_move(ctx, &free, dc, true, 4.0);
    } else {
        // take the city: capturers capture (they batter it below the threshold first)
        let target = w.target;
        let mut cap = Vec::new();
        let mut hit = Vec::new();
        for &i in fighters {
            if ctx.is_busy(i) {
                continue;
            }
            let u = &ctx.v.units[i];
            if u.victim == Some(target) {
                continue;
            }
            if u.can_capture {
                cap.push(u.id);
            } else if ctx.defs.unit(u.ut).attack.as_ref().is_some_and(|a| a.targets.buildings) {
                hit.push(u.id);
            } else {
                continue;
            }
            ctx.mark(i);
        }
        if !cap.is_empty() {
            ctx.push(Command::Capture { units: cap, target });
        }
        if !hit.is_empty() {
            ctx.push(Command::Attack { units: hit, target, queue: false });
        }
    }
    // siege: towers and forts near the city first, then the city itself
    let structures: Vec<usize> = (0..ctx.v.foes.len())
        .filter(|&i| {
            let f = &ctx.v.foes[i];
            matches!(f.kind, EntityKind::Building(bt) if ctx.defs.building(bt).attack.is_some()) && f.pos.distance(tpos) < 16.0
        })
        .collect();
    for &i in siege {
        if ctx.is_busy(i) {
            continue;
        }
        let u = &ctx.v.units[i];
        if u.victim.is_some_and(|v| ctx.world.entities.alive(v)) {
            continue;
        }
        let pos = u.pos;
        let pick = structures
            .iter()
            .filter(|&&f| !matches!(ctx.v.foes[f].kind, EntityKind::Building(bt) if ctx.defs.building(bt).is_city) || structures.len() == 1)
            .min_by(|&&a, &&b| ctx.v.foes[a].pos.distance(pos).total_cmp(&ctx.v.foes[b].pos.distance(pos)))
            .map(|&f| ctx.v.foes[f].id)
            .unwrap_or(w.target);
        let id = u.id;
        ctx.push(Command::Attack { units: vec![id], target: pick, queue: false });
        ctx.mark(i);
    }
}

fn leader_follow(ctx: &mut Ctx, c: Vec2, marching: bool) {
    let Some(li) = ctx.v.leader else { return };
    if ctx.is_busy(li) {
        return;
    }
    order_move(ctx, &[li], c, true, 5.0);
    if marching && ctx.prm.micro && ctx.v.units[li].ability_ready {
        // Forced March while far from the target
        let ut = ctx.v.units[li].ut;
        if matches!(ctx.defs.unit(ut).abilities.first(), Some(crate::defs::Ability::ForcedMarch { .. })) {
            let id = ctx.v.units[li].id;
            ctx.push(Command::UseAbility { units: vec![id], ability: 0, target: None });
        }
    }
}

/// Leader: fire the active ability when a fight starts around it.
pub fn leader(ctx: &mut Ctx, brain: &AiBrain) {
    let Some(li) = ctx.v.leader else { return };
    let u = &ctx.v.units[li];
    if !ctx.prm.micro || !u.ability_ready {
        return;
    }
    let pos = u.pos;
    let id = u.id;
    let ut = u.ut;
    let foes = ctx.v.foes.iter().filter(|f| f.fighter && f.pos.distance(pos) < 10.0).count();
    let friends = ctx.v.military.iter().filter(|&&i| ctx.v.units[i].pos.distance(pos) < 8.0).count();
    let offensive = matches!(
        ctx.defs.unit(ut).abilities.first(),
        Some(crate::defs::Ability::Rally { .. }) | Some(crate::defs::Ability::Entrench { .. })
    );
    if offensive && foes >= 3 && friends >= 4 {
        ctx.push(Command::UseAbility { units: vec![id], ability: 0, target: None });
        ctx.mark(li);
        return;
    }
    // idle leader stays with the home army
    if brain.army.wave.is_none() && ctx.v.units[li].job == Job::Idle {
        if let Some(r) = brain.army.rally {
            if ctx.v.units[li].pos.distance(r) > 10.0 {
                order_move(ctx, &[li], r, true, 5.0);
            }
        }
    }
}

/// Rusher raids on enemy workers with fast cheap units.
pub fn raids(ctx: &mut Ctx, brain: &mut AiBrain) {
    if brain.army.raid.is_some() {
        step_wave(ctx, brain, true);
        return;
    }
    if !ctx.prm.raids || ctx.now < 150.0 || ctx.now > 1100.0 || ctx.now - brain.army.last_raid_end < 120.0 || ctx.threatened {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p).map(|b| b.pos) else { return };
    let Some((target, tpos)) = pick_target(ctx, brain, home) else { return };
    // raids are quick strikes over land, not amphibious landings
    if !same_land(ctx, tpos) {
        return;
    }
    let mut pool: Vec<usize> = home_units(ctx, brain, false)
        .into_iter()
        .filter(|&i| {
            let u = &ctx.v.units[i];
            u.hp > 0.6 && matches!(u.class, UnitClass::LightInfantry | UnitClass::LightCavalry | UnitClass::RangedCavalry | UnitClass::RangedInfantry)
        })
        .collect();
    if pool.len() < 5 {
        return;
    }
    pool.truncate(10);
    let start_power: f32 = pool.iter().map(|&i| ctx.v.units[i].power).sum();
    // approach from the side: aim at the enemy's farm ring
    let off = (tpos - home).perp().normalize_or_zero() * 7.0;
    let aim = ctx.world.map.clamp_pos(tpos + off);
    order_move(ctx, &pool, aim, true, 6.0);
    brain.army.raids += 1;
    brain.army.raid = Some(Wave {
        units: pool.iter().map(|&i| ctx.v.units[i].id).collect(),
        target,
        target_pos: aim,
        stage: Stage::March,
        stage_since: ctx.now,
        started: ctx.now,
        start_power,
        rally: home,
        raid: true,
        last_regroup: ctx.now,
        last_reinforce: ctx.now,
        captures: 0,
        stage_point: None,
        staged_since: 0.0,
        staged: true,
        max_enemy: 0.0,
    });
}

/// Home army: idle units gather at the rally point; military buildings rally there.
pub fn home_army(ctx: &mut Ctx, brain: &mut AiBrain) {
    let Some(r) = home_rally(ctx, brain) else { return };
    if brain.army.rally.is_none_or(|old| old.distance(r) > 4.0) {
        brain.army.rally = Some(r);
        brain.army.rallied.clear();
    }
    let defs = ctx.defs;
    let mil_blds: Vec<(usize, EntityId)> = ctx
        .v
        .blds
        .iter()
        .enumerate()
        .filter(|(_, b)| b.constructed && defs.building(b.bt).category == crate::defs::BuildingCategory::Military && Some(b.bt) != ctx.ids.dock)
        .map(|(i, b)| (i, b.id))
        .collect();
    brain.army.rallied.retain(|id| ctx.v.bld_index(*id).is_some());
    for (_, id) in mil_blds {
        if !brain.army.rallied.contains(&id) {
            ctx.push(Command::SetRally { building: id, pos: r });
            brain.army.rallied.push(id);
        }
    }
    if ctx.threatened {
        return;
    }
    let idle: Vec<usize> = home_units(ctx, brain, false)
        .into_iter()
        .chain(ctx.v.supply.iter().copied().filter(|&i| !in_any_group(brain, ctx.v.units[i].id)))
        .filter(|&i| ctx.v.units[i].job == Job::Idle && ctx.v.units[i].pos.distance(r) > 10.0)
        .collect();
    order_move(ctx, &idle, r, true, 6.0);
    // escort a new city site (Hard+)
    if ctx.prm.difficulty >= Difficulty::Hard {
        if let Some(site) = brain.expand.last_site {
            if brain.army.escorted != Some(site) && ctx.v.city_sites.iter().any(|&i| ctx.v.blds[i].pos.distance(site) < 3.0) {
                let mut pool = home_units(ctx, brain, false);
                pool.retain(|&i| !ctx.is_busy(i));
                pool.sort_by(|&a, &b| ctx.v.units[a].pos.distance(site).total_cmp(&ctx.v.units[b].pos.distance(site)).then(a.cmp(&b)));
                pool.truncate(2);
                if !pool.is_empty() {
                    order_move(ctx, &pool, site, true, 4.0);
                    brain.army.escorted = Some(site);
                }
            }
        }
    }
}

/// Navy: meet enemy ships near home, otherwise sail on the target city's coast
/// and hunt fishing boats.
pub fn navy(ctx: &mut Ctx, brain: &mut AiBrain) {
    let ships = home_units(ctx, brain, true);
    if ships.is_empty() {
        return;
    }
    // naval intruders are handled by `defend`; enemy boats in sight are fair game
    let boats: Vec<usize> =
        (0..ctx.v.foes.len()).filter(|&i| ctx.v.foes[i].domain == Domain::Water && ctx.v.foes[i].class.is_some()).collect();
    let fc = centroid(ctx, &ships).unwrap();
    if let Some(&f) = boats.iter().min_by(|&&a, &&b| ctx.v.foes[a].pos.distance(fc).total_cmp(&ctx.v.foes[b].pos.distance(fc))) {
        if ctx.v.foes[f].pos.distance(fc) < 30.0 {
            let p = ctx.v.foes[f].pos;
            order_move(ctx, &ships, p, true, 5.0);
            return;
        }
    }
    let power: f32 = ships.iter().map(|&i| ctx.v.units[i].power).sum();
    if ships.len() < 4 || power < brain.mem.enemy_navy * 1.1 {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p).map(|b| b.pos) else { return };
    let Some((_, tpos)) = brain.mem.cities.iter().map(|c| (c.id, c.pos)).min_by(|a, b| a.1.distance(home).total_cmp(&b.1.distance(home))) else {
        return;
    };
    // a navigable tile near the target in the fleet's water body
    let body = ctx.map.water_at(Map::tile_of(fc));
    if body == 0 {
        return;
    }
    let t = Map::tile_of(tpos);
    let mut best: Option<(f32, Vec2)> = None;
    for dy in -12..=12 {
        for dx in -12..=12 {
            let q = t + glam::IVec2::new(dx, dy);
            if ctx.map.water_at(q) == body && ctx.world.map.water_navigable(q.x, q.y) {
                let p = Map::center(q);
                let d = p.distance(tpos);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        }
    }
    if let Some((_, p)) = best {
        order_move(ctx, &ships, p, true, 6.0);
    }
}

/// Scouting: a ring around home, then far points, then exploring on its own
/// (`Command::Explore`: it comes home when nothing reachable is left; asked again
/// at most every `EXPLORE_RETRY` s). An exploring scout is still sent home when hurt
/// and to look at stale enemy cities.
pub fn scout(ctx: &mut Ctx, brain: &mut AiBrain) {
    let Some(&si) = ctx.v.scouts.first() else { return };
    let u = &ctx.v.units[si];
    let exploring = u.job == Job::Explore;
    if ctx.is_busy(si) || !(u.job == Job::Idle || exploring) {
        return;
    }
    let Some(home) = ctx.v.home(ctx.p).map(|b| b.pos) else { return };
    if u.hp < 0.5 {
        if u.pos.distance(home) > 8.0 {
            order_move(ctx, &[si], home, false, 4.0);
        }
        return;
    }
    if brain.army.scout_plan.is_empty() {
        let (w, h) = (ctx.world.map.w as f32, ctx.world.map.h as f32);
        let mut plan = Vec::new();
        for (r, n) in [(26.0f32, 6), (52.0, 8)] {
            for k in 0..n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                let p = home + Vec2::new(a.cos(), a.sin()) * r;
                plan.push(Vec2::new(p.x.clamp(4.0, w - 4.0), p.y.clamp(4.0, h - 4.0)));
            }
        }
        plan.push(Vec2::new(w * 0.5, h * 0.5));
        brain.army.scout_plan = plan;
        brain.army.scout_i = 0;
    }
    let id = u.id;
    // before an attack (or once the first ring is done), look at the nearest
    // enemy city we know only from reports or have not seen for a while
    if ctx.now > ctx.prm.first_attack - 240.0 || brain.army.scout_i >= 6 {
        let stale = brain
            .mem
            .cities
            .iter()
            .filter(|c| !c.scouted(ctx.now, 300.0))
            .min_by(|a, b| a.pos.distance(home).total_cmp(&b.pos.distance(home)).then(a.id.cmp(&b.id)));
        if let Some(c) = stale {
            // stand off outside the city's arrows (scouts see far)
            let p = c.pos + (home - c.pos).normalize_or_zero() * 10.0;
            order_move(ctx, &[si], ctx.world.map.clamp_pos(p), false, 3.0);
            return;
        }
    }
    if exploring {
        return;
    }
    while brain.army.scout_i < brain.army.scout_plan.len() {
        let p = brain.army.scout_plan[brain.army.scout_i];
        brain.army.scout_i += 1;
        if !ctx.world.fog.explored_pos(ctx.me, p) {
            order_move(ctx, &[si], p, false, 3.0);
            return;
        }
    }
    // the plan is done: explore on its own (it avoids known towers and comes home
    // when everything it can reach is seen; that is final, so it is asked rarely)
    if brain.army.explore_at.is_none_or(|t| ctx.now - t >= EXPLORE_RETRY) {
        brain.army.explore_at = Some(ctx.now);
        ctx.mark(si);
        ctx.push(Command::Explore { units: vec![id], queue: false });
    }
}

/// Seconds between explore orders to the scout (after one ended, nothing new is
/// usually left: the next order would only confirm it).
const EXPLORE_RETRY: f32 = 180.0;

/// Home units that chased raiders into enemy land come back before the enemy's
/// towers and army pick them off one by one (waves and raids are exempt).
fn leash(ctx: &mut Ctx, brain: &AiBrain) {
    let Some(r) = brain.army.rally.or_else(|| ctx.v.home(ctx.p).map(|b| b.pos)) else { return };
    let strays: Vec<usize> = ctx
        .v
        .military
        .iter()
        .copied()
        .filter(|&i| {
            let u = &ctx.v.units[i];
            if ctx.is_busy(i) || u.domain != Domain::Land || !matches!(u.job, Job::Fight | Job::Moving) || in_any_group(brain, u.id) {
                return false;
            }
            let o = ctx.owner(Map::tile_of(u.pos));
            o != ctx.me && o != NEUTRAL && ctx.world.is_enemy(ctx.me, o)
        })
        .collect();
    order_move(ctx, &strays, r, false, 6.0);
}

pub fn run(ctx: &mut Ctx, brain: &mut AiBrain, attention: bool) {
    geography(ctx, brain);
    defend(ctx, brain);
    leash(ctx, brain);
    if attention || brain.army.wave.is_some() {
        waves(ctx, brain);
    }
    raids(ctx, brain);
    leader(ctx, brain);
    if attention {
        home_army(ctx, brain);
        navy(ctx, brain);
        scout(ctx, brain);
    }
}
