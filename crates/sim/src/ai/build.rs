//! Construction: a prioritised wish list rebuilt every think (gather buildings
//! for resources whose gatherer target exceeds the worker slots, the academy,
//! military and tech buildings, the Capitol, towers guarding cities, wonders),
//! placement through `place::find_site`, builder selection (idle workers first,
//! then gatherers of over-staffed resources, nearest first), builders for
//! foundations that have none, and repairs of damaged buildings in peace.
//!
//! Destroyed economy buildings are rebuilt automatically: the wish list only
//! looks at what exists now.

use super::budget::Cat;
use super::place::{find_site, SiteKind, SiteReq};
use super::view::{Ctx, Job};
use super::AiBrain;
use crate::command::Command;
use crate::defs::{DepositKind, UnitClass};
use crate::ids::*;
use crate::map::Map;
use crate::res::Resource;
use crate::setup::Personality;
use crate::systems::{economy, production};
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BuildState {
    /// (building type, game time) until which placing that type is not retried.
    pub blocked: Vec<(BuildingTypeId, f32)>,
    /// No mine site inside our borders: a tower toward an ore vein is wanted.
    pub need_ore_border: bool,
    /// No oil-well site inside our borders: a tower toward an oil seep is wanted.
    #[serde(default)]
    pub need_oil_border: bool,
    /// No dock site inside our borders: a tower toward the coast is wanted.
    #[serde(default)]
    pub need_coast_border: bool,
}

#[derive(Clone, Copy, Debug)]
struct Wish {
    bt: BuildingTypeId,
    prio: f32,
    anchor: Vec2,
    kind: SiteKind,
    r_max: i32,
    builders: usize,
    /// Needed for workers to work: may borrow from other banks.
    critical: bool,
    /// May borrow from the other banks (but growth) even without idle workers.
    anybank: bool,
}

/// Worker-usable gather slots per resource (docks only take boats).
fn worker_slots(ctx: &Ctx, r: Resource) -> usize {
    ctx.v
        .blds
        .iter()
        .filter(|b| b.gather == Some(r))
        .filter(|b| ctx.defs.building(b.bt).gather.as_ref().is_some_and(|g| economy::class_can_gather(UnitClass::Worker, g)))
        .map(|b| b.capacity)
        .sum()
}

/// Pick up to `n` builders for a site at `pos`: idle workers, then gatherers of
/// resources above target, then other gatherers (never the last few on Food).
pub fn pick_builders(ctx: &mut Ctx, pos: Vec2, n: usize) -> Vec<EntityId> {
    let mut cands: Vec<(f32, usize)> = Vec::new();
    for &ui in &ctx.v.workers {
        if ctx.is_busy(ui) {
            continue;
        }
        let u = &ctx.v.units[ui];
        let penalty = match u.job {
            Job::Idle | Job::Moving => 0.0,
            Job::Gather(b) => {
                let r = ctx.v.bld_index(b).and_then(|i| ctx.v.blds[i].gather);
                match r {
                    Some(r) if ctx.v.res_workers[r.idx()] > ctx.tg.workers[r.idx()] => 6.0,
                    Some(Resource::Food) | Some(Resource::Timber) => 14.0,
                    _ => 18.0,
                }
            }
            Job::Build(_) => 40.0,
            _ => continue,
        };
        if u.hp < 0.4 {
            continue;
        }
        cands.push((u.pos.distance(pos) + penalty, ui));
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out = Vec::new();
    for &(_, ui) in cands.iter().take(n) {
        if let Job::Gather(b) = ctx.v.units[ui].job {
            if let Some(bi) = ctx.v.bld_index(b) {
                ctx.v.blds[bi].assigned = ctx.v.blds[bi].assigned.saturating_sub(1);
                if let Some(r) = ctx.v.blds[bi].gather {
                    ctx.v.res_workers[r.idx()] = ctx.v.res_workers[r.idx()].saturating_sub(1);
                }
            }
        }
        ctx.v.units[ui].job = Job::Other;
        ctx.mark(ui);
        out.push(ctx.v.units[ui].id);
    }
    out
}

/// Which bank pays for a building.
pub fn bcat(ctx: &Ctx, bt: BuildingTypeId) -> Cat {
    use crate::defs::BuildingCategory as C;
    let bd = ctx.defs.building(bt);
    let ids = &ctx.ids;
    if bd.is_city || bd.category == C::Wonder || bd.government_seat {
        return Cat::Grow;
    }
    if Some(bt) == ids.dock {
        return Cat::Eco;
    }
    // the cap-tech buildings are economy: they must not eat the research savings
    if [ids.granary, ids.mill, ids.foundry].contains(&Some(bt)) {
        return Cat::Eco;
    }
    match bd.category {
        C::Economy | C::City => Cat::Eco,
        C::Research | C::Government => Cat::Tech,
        C::Military | C::Defense => Cat::Mil,
        C::Wonder => Cat::Grow,
    }
}

fn blocked(brain: &AiBrain, bt: BuildingTypeId, now: f32) -> bool {
    brain.build.blocked.iter().any(|(b, t)| *b == bt && *t > now)
}

/// Point between `from` and the nearest known enemy city, `dist` tiles out.
pub fn toward_enemy(ctx: &Ctx, brain: &AiBrain, from: Vec2, dist: f32) -> Vec2 {
    let target = brain.mem.cities.iter().map(|c| c.pos).min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
    let dir = match target {
        Some(t) if t.distance(from) > 1.0 => (t - from).normalize(),
        _ => {
            let c = Vec2::new(ctx.world.map.w as f32 * 0.5, ctx.world.map.h as f32 * 0.5);
            if c.distance(from) > 1.0 {
                (c - from).normalize()
            } else {
                Vec2::X
            }
        }
    };
    ctx.world.map.clamp_pos(from + dir * dist)
}

fn wishes(ctx: &Ctx, brain: &AiBrain) -> Vec<Wish> {
    let ids = ctx.ids.clone();
    let era = ctx.era();
    let now = ctx.now;
    let mut out: Vec<Wish> = Vec::new();
    let Some(home) = ctx.v.home(ctx.p) else { return out };
    let home_pos = home.pos;
    let has = |bt: Option<BuildingTypeId>| ctx.v.count(bt) > 0;
    let generic = |bt: BuildingTypeId, prio: f32, builders: usize| Wish {
        bt,
        prio,
        anchor: home_pos,
        kind: SiteKind::Generic,
        r_max: 18,
        builders,
        critical: false,
        anybank: false,
    };
    let workers = ctx.v.workers.len();

    // --- gather capacity -------------------------------------------------
    if let Some(farm) = ids.farm {
        let deficit = ctx.tg.workers[0] as i64 - worker_slots(ctx, Resource::Food) as i64;
        if deficit > 0 {
            // the city with the fewest farms gets the next one
            let max = ctx.defs.building(farm).placement.max_per_city.unwrap_or(5) as usize;
            let city = ctx
                .v
                .cities
                .iter()
                .map(|&ci| {
                    let c = &ctx.v.blds[ci];
                    (ctx.v.of_type(Some(farm)).filter(|f| f.city == Some(c.id)).count(), ci)
                })
                .filter(|(n, _)| *n < max)
                .min_by_key(|(n, ci)| (*n, *ci));
            if let Some((_, ci)) = city {
                out.push(Wish {
                    bt: farm,
                    prio: 9.5,
                    anchor: ctx.v.blds[ci].pos,
                    kind: SiteKind::Farm,
                    r_max: 10,
                    builders: 1,
                    critical: true,
                    anybank: false,
                });
            }
        }
    }
    let deposit_wish = |bt: Option<BuildingTypeId>, r: Resource, kind: SiteKind, prio: f32, out: &mut Vec<Wish>| {
        let Some(bt) = bt else { return };
        let bd = ctx.defs.building(bt);
        if era < bd.era || ctx.defs.building_requires[bt.idx()].is_some_and(|t| !ctx.p.has_tech(t)) {
            return;
        }
        let deficit = ctx.tg.workers[r.idx()] as i64 - worker_slots(ctx, r) as i64;
        if deficit <= 0 {
            return;
        }
        // try every city in turn (nearest-to-home first)
        for &ci in &ctx.v.cities {
            out.push(Wish { bt, prio, anchor: ctx.v.blds[ci].pos, kind, r_max: 18, builders: 1, critical: true, anybank: false });
        }
    };
    deposit_wish(ids.camp, Resource::Timber, SiteKind::Camp, 9.3, &mut out);
    if workers >= 6 || era > 0 {
        deposit_wish(ids.mine, Resource::Ore, SiteKind::Deposit(DepositKind::Ore), 8.6, &mut out);
    }
    deposit_wish(ids.well, Resource::Fuel, SiteKind::Deposit(DepositKind::Oil), 8.0, &mut out);

    // --- core buildings ----------------------------------------------------
    if let Some(a) = ids.academy {
        let n = ctx.v.count(Some(a));
        if n == 0 && workers >= 6 {
            out.push(Wish { critical: true, anybank: true, ..generic(a, 8.8, 2) });
        } else if n == 1 && ((era >= 2 && ctx.tg.scholars >= 8) || (era >= 1 && ctx.prm.difficulty >= crate::setup::Difficulty::Hard && workers >= 18)) {
            // a second academy doubles track research throughput
            out.push(generic(a, 4.5, 2));
        }
    }
    let naval_map = ctx.map.water_frac > 0.08;
    if let Some(dock) = ids.dock {
        let docks = ctx.v.count(Some(dock));
        let want = if naval_map && (workers >= 9 || era > 0) { 1 + (ctx.prm.personality == Personality::Admiral && era >= 1) as usize } else { 0 };
        let island = brain.army.needs_water;
        let want = if island { want.max(1) } else { want };
        if docks < want {
            // across water the dock is the way to every enemy (and to new land)
            let prio = if island { 9.1 } else { 6.0 };
            for &ci in &ctx.v.cities {
                out.push(Wish { bt: dock, prio, anchor: ctx.v.blds[ci].pos, kind: SiteKind::Dock(!island), r_max: 22, builders: 1, critical: island, anybank: false });
            }
        }
    }
    let rusher = ctx.prm.personality == Personality::Rusher;
    let early_mil = if rusher { 90.0 } else { 200.0 };
    if let Some(b) = ids.barracks {
        if !has(Some(b)) && (now > early_mil || ctx.threatened) && workers >= 7 {
            // right after the first gather buildings and the academy: an army
            // that cannot be trained cannot defend or grow
            // (the army's bank is small this early: it may borrow)
            let planner = ctx.prm.difficulty >= crate::setup::Difficulty::Moderate;
            out.push(Wish { anybank: planner, ..generic(b, if rusher || ctx.threatened { 9.0 } else { 8.65 }, 2) });
        }
    }
    if let Some(r) = ids.range {
        if !has(Some(r)) && has(ids.barracks) && now > early_mil + 60.0 {
            out.push(generic(r, 6.0, 1));
        }
    }
    // a surplus to trade (or gold to spend) makes the market urgent
    let res = ctx.p.res;
    // gold to spend or a surplus to trade makes the market urgent: timber is
    // short all through the early eras and the market turns gold into it
    let surplus = res.food.max(res.timber).max(res.ore) > 400.0 || res.gold > 220.0;
    let market_prio = if surplus { 8.9 } else { 7.6 };
    for (bt, min_era, prio) in [(ids.market, 1u8, market_prio), (ids.stable, 1, 5.5), (ids.workshop, 1, 5.2)] {
        let Some(bt) = bt else { continue };
        if era >= min_era.max(ctx.defs.building(bt).era) && !has(Some(bt)) {
            out.push(generic(bt, prio, 2));
        }
    }
    // tech buildings for the cap techs, once the resource is at its cap (or later in the game)
    for (bt, r) in [(ids.granary, Resource::Food), (ids.mill, Resource::Timber), (ids.foundry, Resource::Ore)] {
        let Some(bt) = bt else { continue };
        if !has(Some(bt)) && (economy::at_cap(ctx.world, ctx.me, r) || era >= 2) && workers >= 10 {
            out.push(generic(bt, 5.0, 1));
        }
    }
    if let Some(c) = ids.capitol {
        if !has(Some(c)) && era >= ctx.defs.building(c).era && ctx.p.mods.gov_tier >= 1 {
            out.push(generic(c, 8.0, 2));
        }
    }
    if let Some(t) = ids.temple {
        if era >= 2.max(ctx.defs.building(t).era) && !has(Some(t)) {
            out.push(generic(t, 3.5, 1));
        }
    }
    for (bt, prio) in [(ids.factory, 5.5), (ids.airfield, 4.5)] {
        let Some(bt) = bt else { continue };
        if era >= ctx.defs.building(bt).era && !has(Some(bt)) {
            out.push(generic(bt, prio, 2));
        }
    }
    // lines the army wants that we cannot train yet (once the army matters)
    let army_time = now > early_mil || ctx.threatened || era >= 1;
    for &(line, w) in brain.army.ideal.iter().filter(|_| army_time) {
        if w < 0.08 {
            continue;
        }
        let trains = ctx.defs.building_trains.iter().position(|ls| ls.contains(&line));
        if let Some(bi) = trains {
            let bt = BuildingTypeId(bi as u16);
            if !has(Some(bt)) && era >= ctx.defs.building(bt).era && ctx.defs.building(bt).category == crate::defs::BuildingCategory::Military {
                if Some(bt) == ids.dock {
                    continue; // docks need the coastal search above
                }
                out.push(generic(bt, 6.2, 2));
            }
        }
    }
    // more production when rich
    let bank = ctx.avail;
    if era >= 2 && bank.food + bank.timber + bank.ore + bank.gold > 1800.0 + 600.0 * era as f32 {
        for bt in [ids.barracks, ids.range, ids.stable].into_iter().flatten() {
            if ctx.v.count(Some(bt)) == 1 && era >= ctx.defs.building(bt).era {
                out.push(generic(bt, 3.0, 2));
                break;
            }
        }
    }

    // --- defence -----------------------------------------------------------
    if let Some(tower) = ids.tower {
        for &ci in &ctx.v.cities {
            let c = &ctx.v.blds[ci];
            let is_capital = Some(c.id) == ctx.p.capital;
            if is_capital && era < 1 {
                continue;
            }
            let guarded = ctx
                .v
                .blds
                .iter()
                .any(|b| (Some(b.bt) == ids.tower || Some(b.bt) == ids.fort) && b.pos.distance(c.pos) < 13.0);
            if !guarded && (ctx.v.cities.len() > 1 || ctx.threatened || era >= 2) {
                let anchor = toward_enemy(ctx, brain, c.pos, 8.0);
                out.push(Wish { bt: tower, prio: if is_capital { 3.8 } else { 5.8 }, anchor, kind: SiteKind::Guard, r_max: 6, builders: 1, critical: false, anybank: false });
                break;
            }
        }
        if brain.build.need_coast_border && ctx.v.count(Some(tower)) < 4 && ctx.v.count(ctx.ids.dock) == 0 {
            // push borders toward the nearest large body of water
            let ht = Map::tile_of(home_pos);
            let mut best: Option<(f32, Vec2)> = None;
            for dy in (-26..=26).step_by(2) {
                for dx in (-26..=26).step_by(2) {
                    let t = ht + glam::IVec2::new(dx, dy);
                    let b = ctx.map.water_at(t);
                    if b == 0 || ctx.map.water_size.get(b as usize).copied().unwrap_or(0) < 24 || ctx.owner(t) == ctx.me {
                        continue;
                    }
                    let p = Map::center(t);
                    let d = p.distance(home_pos);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, p));
                    }
                }
            }
            if let Some((_, coast)) = best {
                let anchor = home_pos + (coast - home_pos) * 0.75;
                out.push(Wish { bt: tower, prio: 7.5, anchor, kind: SiteKind::Guard, r_max: 7, builders: 1, critical: brain.army.needs_water, anybank: false });
            }
        }
        // push borders toward the nearest ore vein / oil seep outside our land
        for (flag, tiles, max_towers) in [
            (brain.build.need_ore_border, &ctx.map.ore_tiles, 3usize),
            (brain.build.need_oil_border, &ctx.map.oil_tiles, 5),
        ] {
            if !flag || ctx.v.count(Some(tower)) >= max_towers {
                continue;
            }
            let near = ctx.v.cities.iter().map(|&c| ctx.v.blds[c].pos).flat_map(|c| tiles.iter().map(move |t| (c, *t)));
            if let Some((c, t)) = near
                .filter(|(c, t)| ctx.owner(*t) == NEUTRAL && Map::center(*t).distance(*c) < 26.0)
                .min_by(|a, b| Map::center(a.1).distance(a.0).total_cmp(&Map::center(b.1).distance(b.0)))
            {
                let anchor = c + (Map::center(t) - c) * 0.8;
                out.push(Wish { bt: tower, prio: 7.0, anchor, kind: SiteKind::Guard, r_max: 7, builders: 1, critical: false, anybank: false });
            }
        }
    }
    if let Some(fort) = ids.fort {
        if era >= ctx.defs.building(fort).era.max(3) && ctx.v.count(Some(fort)) < ctx.v.cities.len().min(2) {
            let frontier = ctx.v.cities.iter().map(|&ci| ctx.v.blds[ci].pos).min_by(|a, b| {
                let d = |p: &Vec2| brain.mem.cities.iter().map(|c| c.pos.distance(*p)).fold(1e9f32, f32::min);
                d(a).total_cmp(&d(b))
            });
            if let Some(f) = frontier {
                let anchor = toward_enemy(ctx, brain, f, 10.0);
                out.push(Wish { bt: fort, prio: 3.2, anchor, kind: SiteKind::Guard, r_max: 8, builders: 2, critical: false, anybank: false });
            }
        }
    }

    // --- wonders -----------------------------------------------------------
    let rich = bank.food + bank.timber + bank.ore + bank.gold > 4000.0 + 800.0 * era as f32;
    if (ctx.prm.wonders && era >= 1) || rich {
        let mine_count = ids.wonders.iter().map(|w| ctx.v.count(Some(*w))).sum::<usize>();
        let building = ids.wonders.iter().any(|w| ctx.v.of_type(Some(*w)).any(|b| !b.constructed));
        if !building && mine_count < 4 {
            let pick = ids
                .wonders
                .iter()
                .copied()
                .filter(|w| ctx.defs.building(*w).era <= era && ctx.v.count(Some(*w)) == 0)
                .filter(|w| !ctx.world.entities.iter().any(|e| !e.dead && e.building_type() == Some(*w)))
                .min_by(|a, b| {
                    let c = |w: &BuildingTypeId| ctx.world.building_cost(ctx.defs, ctx.me, *w).total();
                    c(a).total_cmp(&c(b)).then(a.cmp(b))
                });
            if let Some(w) = pick {
                out.push(Wish { bt: w, prio: if ctx.prm.wonders { 4.2 } else { 2.5 }, anchor: home_pos, kind: SiteKind::Generic, r_max: 20, builders: 4, critical: false, anybank: false });
            }
        }
    }
    out.retain(|w| !blocked(brain, w.bt, now));
    out.sort_by(|a, b| b.prio.total_cmp(&a.prio));
    out
}

pub fn run(ctx: &mut Ctx, brain: &mut AiBrain) {
    let now = ctx.now;
    brain.build.blocked.retain(|(_, t)| *t > now);
    // long-running city and wonder foundations do not hold up ordinary construction
    let projects = ctx
        .v
        .blds
        .iter()
        .filter(|b| !b.constructed && !ctx.defs.building(b.bt).is_city && ctx.defs.building(b.bt).category != crate::defs::BuildingCategory::Wonder)
        .count();
    let max_projects = ctx.prm.max_projects + ctx.era() as usize / 3;
    let per_think = if ctx.prm.max_projects >= 3 { 2 } else { 1 };
    let list = wishes(ctx, brain);
    let mut tried: Vec<BuildingTypeId> = Vec::new();
    let mut started = 0usize;
    let mut saving: Vec<usize> = Vec::new();
    for w in list {
        if started >= per_think || projects + started >= max_projects {
            break;
        }
        if ctx.v.workers.is_empty() {
            break;
        }
        let cost = ctx.world.building_cost(ctx.defs, ctx.me, w.bt);
        let cat = bcat(ctx, w.bt);
        if saving.contains(&(cat as usize)) {
            continue;
        }
        let idle = ctx.v.workers.iter().any(|&i| ctx.v.units[i].job == Job::Idle);
        // a gather building for a resource with no income may use every bank:
        // otherwise savings for a city could wait forever for timber nobody cuts
        let recover = w.critical && ctx.starved(&cost) && ctx.can_buy_all(&cost);
        if !(ctx.can_buy(cat, &cost) || ((w.anybank || (w.critical && idle)) && ctx.can_buy_any(&cost)) || recover) {
            // save this category's bank for it rather than buying lesser buildings
            // (growth projects — Capitol, wonders — always save: nothing else uses that bank)
            if w.prio >= 5.0 || cat == Cat::Grow {
                saving.push(cat as usize);
                ctx.want(cat, cost);
                // the first land production building: units (ships) must not eat its savings
                let land_prod = [ctx.ids.barracks, ctx.ids.range, ctx.ids.stable].iter().any(|b| ctx.v.count(*b) > 0);
                if cat == Cat::Mil && !land_prod && Some(w.bt) == ctx.ids.barracks && !ctx.threatened {
                    let h = &mut ctx.hold[Cat::Mil as usize];
                    for r in Resource::ALL {
                        h[r] = h[r].max(cost[r]);
                    }
                }
            }
            continue;
        }
        let site = find_site(ctx, SiteReq { bt: w.bt, anchor: w.anchor, r_max: w.r_max, kind: w.kind });
        let Some(origin) = site else {
            // several wishes of one type differ only by anchor: block after the last
            if !tried.contains(&w.bt) {
                tried.push(w.bt);
            }
            if Some(w.bt) == ctx.ids.mine {
                brain.build.need_ore_border = true;
            }
            if Some(w.bt) == ctx.ids.dock {
                brain.build.need_coast_border = true;
            }
            if Some(w.bt) == ctx.ids.well {
                brain.build.need_oil_border = true;
            }
            continue;
        };
        if Some(w.bt) == ctx.ids.well {
            brain.build.need_oil_border = false;
        }
        if Some(w.bt) == ctx.ids.mine {
            brain.build.need_ore_border = false;
        }
        if Some(w.bt) == ctx.ids.dock {
            brain.build.need_coast_border = false;
        }
        let fp = ctx.defs.building(w.bt).footprint;
        let center = Map::footprint_center(origin, fp);
        let units = pick_builders(ctx, center, w.builders);
        if units.is_empty() {
            break;
        }
        let real_cost = production::placement_cost(ctx.defs, ctx.world, ctx.me, w.bt, origin);
        ctx.push(Command::Build { units, building: w.bt, origin, queue: false });
        if ctx.can_buy(cat, &real_cost) {
            ctx.buy(cat, real_cost);
        } else if ctx.can_buy_any(&real_cost) {
            ctx.buy_any(cat, real_cost);
        } else {
            ctx.buy_all(cat, real_cost);
        }
        ctx.planned.push((origin, fp));
        started += 1;
        ctx.new_projects += 1;
        tried.retain(|b| *b != w.bt);
        // a planned gather building adds slots for this think's accounting
        if let Some(g) = ctx.defs.building(w.bt).gather.as_ref() {
            if let Some(r) = g.resource {
                ctx.v.res_slots[r.idx()] += g.max_workers as usize;
            }
        }
    }
    for bt in tried {
        brain.build.blocked.push((bt, now + 25.0));
    }
    staff_foundations(ctx);
    repairs(ctx);
}

/// Foundations nobody is building get builders.
fn staff_foundations(ctx: &mut Ctx) {
    let sites: Vec<usize> = (0..ctx.v.blds.len()).filter(|&i| !ctx.v.blds[i].constructed).collect();
    for bi in sites {
        let b = &ctx.v.blds[bi];
        let bd = ctx.defs.building(b.bt);
        let want = if bd.is_city {
            ctx.prm.city_builders
        } else if bd.category == crate::defs::BuildingCategory::Wonder {
            4
        } else {
            1
        };
        if b.builders >= want {
            continue;
        }
        // don't feed builders into a site the enemy is standing on
        if ctx.v.foes.iter().any(|f| f.fighter && f.pos.distance(b.pos) < 8.0) {
            continue;
        }
        let (pos, id) = (b.pos, b.id);
        let n = want - b.builders;
        let units = pick_builders(ctx, pos, n.min(2));
        if !units.is_empty() {
            ctx.v.blds[bi].builders += units.len();
            ctx.push(Command::Repair { units, target: id, queue: false });
        }
    }
}

/// Repair one damaged building per think when no enemy is near.
fn repairs(ctx: &mut Ctx) {
    let cand = (0..ctx.v.blds.len()).find(|&i| {
        let b = &ctx.v.blds[i];
        b.constructed && b.hp < 0.6 && b.builders == 0 && !ctx.v.foes.iter().any(|f| f.fighter && f.pos.distance(b.pos) < 14.0)
    });
    if let Some(bi) = cand {
        let (pos, id) = (ctx.v.blds[bi].pos, ctx.v.blds[bi].id);
        let n = if ctx.defs.building(ctx.v.blds[bi].bt).is_city { 2 } else { 1 };
        let units = pick_builders(ctx, pos, n);
        if !units.is_empty() {
            ctx.v.blds[bi].builders += units.len();
            ctx.push(Command::Repair { units, target: id, queue: false });
        }
    }
}
