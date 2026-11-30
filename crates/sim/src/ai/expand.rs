//! Expansion: found new cities up to the city limit at good sites — at least
//! `min_city_distance` from every city, in own or unclaimed land, on the home
//! landmass (or any landmass once we have a dock), with forest, ore, farmland,
//! fish and rares nearby, not too far from home and away from enemies. The
//! site search scans a coarse lattice around own cities using the map
//! summed-area tables and is cached; the chosen site is re-validated with
//! `production::can_place` before builders are sent. New cities get a tower
//! (see `build`) and, at Hard+, a small escort (see `military`).

use super::build::pick_builders;
use super::budget::Cat;
use super::view::Ctx;
use super::AiBrain;
use crate::command::Command;
use crate::entity::EntityKind;
use crate::ids::*;
use crate::map::Map;
use crate::systems::{movement, production};
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ExpandState {
    /// Cached best site (origin) and when it was computed.
    pub site: Option<IVec2>,
    pub site_time: f32,
    /// Sites that failed placement recently (origin, retry time).
    pub bad: Vec<(IVec2, f32)>,
    /// Last time a city foundation was placed.
    pub placed_at: f32,
    /// Where the last foundation was placed (escort target).
    pub last_site: Option<Vec2>,
}

struct SiteInput<'a> {
    homes: &'a [Vec2],
    foes: &'a [Vec2],
    /// Every city (and foundation) on the map.
    cities: &'a [Vec2],
    region: u16,
    embark: bool,
    min_d: f32,
}

fn site_score(ctx: &Ctx, o: IVec2, fp: (u8, u8), inp: &SiteInput) -> Option<f32> {
    let map = &ctx.world.map;
    let (homes, foes, region, embark, min_d) = (inp.homes, inp.foes, inp.region, inp.embark, inp.min_d);
    for y in o.y..o.y + fp.1 as i32 {
        for x in o.x..o.x + fp.0 as i32 {
            if !map.in_bounds(x, y) {
                return None;
            }
            let t = map.tile(x, y);
            if !t.terrain.buildable() || t.forest > 0 || t.deposit.is_some() || map.is_occupied(x, y) {
                return None;
            }
            let ow = ctx.owner(IVec2::new(x, y));
            if ow != NEUTRAL && ow != ctx.me {
                return None;
            }
        }
    }
    let c = Map::footprint_center(o, fp);
    if inp.cities.iter().any(|p| p.distance(c) < min_d) {
        return None;
    }
    let r = ctx.map.region_near(Map::tile_of(c));
    if r == 0 || (r != region && !embark) {
        return None;
    }
    // room for farms (small islands make do with less)
    let min_open = if ctx.map.water_frac > 0.25 { 40.0 } else { 110.0 };
    let open = ctx.map.open.around(o, fp, 7) as f32;
    if open < min_open {
        return None;
    }
    let forest = ctx.map.forest.around(o, fp, 11).min(70) as f32;
    let ore = ctx.map.ore.around(o, fp, 13).min(8) as f32;
    let fish = ctx.map.fish.around(o, fp, 12).min(6) as f32;
    let rares = ctx.map.rare_tiles.iter().filter(|(t, _)| Map::center(*t).distance(c) < 16.0).count() as f32;
    let d_home = homes.iter().map(|h| h.distance(c)).fold(f32::INFINITY, f32::min);
    let d_foe = foes.iter().map(|f| f.distance(c)).fold(f32::INFINITY, f32::min);
    let mut s = forest * 0.25 + ore * 2.5 + fish * 1.0 + rares * 4.0 + (open - min_open).min(80.0) * 0.05;
    if forest < 16.0 {
        s -= 10.0;
    }
    if ore < 1.0 {
        s -= 6.0;
    }
    s -= (d_home - 24.0).abs() * 0.9;
    if d_foe < 34.0 {
        s -= (34.0 - d_foe) * 1.5;
    }
    if r != region {
        s -= 15.0;
    }
    Some(s)
}

fn search(ctx: &Ctx, brain: &AiBrain) -> Option<IVec2> {
    let city = ctx.ids.city?;
    let fp = ctx.defs.building(city).footprint;
    let homes: Vec<Vec2> = ctx.v.cities.iter().chain(ctx.v.city_sites.iter()).map(|i| ctx.v.blds[*i].pos).collect();
    let anchors: Vec<Vec2> = if homes.is_empty() {
        // no city left: settle where the workers are
        let w: Vec<Vec2> = ctx.v.workers.iter().map(|i| ctx.v.units[*i].pos).collect();
        if w.is_empty() {
            return None;
        }
        vec![w.iter().copied().sum::<Vec2>() / w.len() as f32]
    } else {
        homes.clone()
    };
    let mut foes: Vec<Vec2> = brain.mem.cities.iter().map(|c| c.pos).collect();
    foes.extend(ctx.v.foes.iter().filter(|f| f.kind_is_building()).map(|f| f.pos));
    let region = ctx.map.region_near(Map::tile_of(anchors[0]));
    let embark = movement::can_embark(ctx.defs, ctx.world, ctx.me);
    // over water (transported builders) other islands may lie further out
    let (r_lo, r_hi) = if homes.is_empty() {
        (0.0, 14.0)
    } else if embark && ctx.map.water_frac > 0.25 {
        (20.0, 48.0)
    } else {
        (20.0, 34.0)
    };
    let cities: Vec<Vec2> = ctx
        .world
        .entities
        .iter()
        .filter(|e| !e.dead && matches!(e.kind, EntityKind::Building(b) if ctx.defs.building(b).is_city))
        .map(|e| e.pos)
        .collect();
    let inp = SiteInput {
        homes: if homes.is_empty() { &anchors } else { &homes },
        foes: &foes,
        cities: &cities,
        region,
        embark,
        min_d: ctx.defs.building(city).placement.min_city_distance.unwrap_or(20.0) + 0.5,
    };
    let mut cands: Vec<(f32, IVec2)> = Vec::new();
    let now = ctx.now;
    for a in &anchors {
        let at = Map::tile_of(*a);
        let r = r_hi as i32;
        let mut dy = -r;
        while dy <= r {
            let mut dx = -r;
            while dx <= r {
                let o = at + IVec2::new(dx, dy) - IVec2::new(fp.0 as i32 / 2, fp.1 as i32 / 2);
                let d = Map::footprint_center(o, fp).distance(*a);
                if d >= r_lo && d <= r_hi && !brain.expand.bad.iter().any(|(b, t)| *b == o && *t > now) {
                    if let Some(s) = site_score(ctx, o, fp, &inp) {
                        cands.push((s, o));
                    }
                }
                dx += 2;
            }
            dy += 2;
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.x.cmp(&b.1.x)).then(a.1.y.cmp(&b.1.y)));
    cands.dedup_by(|a, b| a.1 == b.1);
    cands.into_iter().take(5).map(|(_, o)| o).find(|o| production::can_place(ctx.defs, ctx.world, ctx.me, city, *o).is_ok())
}

/// The last site search found nothing (and is still fresh): don't save for a city.
pub fn no_site(ctx: &Ctx, brain: &AiBrain) -> bool {
    brain.expand.site.is_none() && brain.expand.site_time > 0.0 && ctx.now - brain.expand.site_time <= 30.0
}

impl super::view::Foe {
    pub fn kind_is_building(&self) -> bool {
        matches!(self.kind, EntityKind::Building(_))
    }
}

pub fn run(ctx: &mut Ctx, brain: &mut AiBrain) {
    let Some(city) = ctx.ids.city else { return };
    let p = ctx.p;
    let owned = ctx.v.cities.len() + ctx.v.city_sites.len();
    if owned as u32 >= p.mods.city_limit || p.city_count >= p.mods.city_limit {
        return;
    }
    let homeless = ctx.v.cities.is_empty();
    if !homeless {
        if ctx.now < ctx.prm.expand_time || !ctx.v.city_sites.is_empty() {
            return;
        }
        // a working economy first
        if ctx.v.workers.len() < 10 {
            return;
        }
        // a serious incursion postpones settling
        let threat: f32 = ctx.v.foes.iter().filter(|f| f.fighter && f.intruder).map(|f| f.power).sum();
        if ctx.threatened && (threat > ctx.v.mil_power * 0.3 || ctx.prm.difficulty < crate::setup::Difficulty::Moderate) {
            return;
        }
    } else if !ctx.v.city_sites.is_empty() || ctx.v.workers.is_empty() {
        return;
    }
    if ctx.now - brain.expand.placed_at < 20.0 {
        return;
    }
    // find (or re-validate) a site before saving for it: on crowded maps there
    // may be none, and savings for a city nobody can found would lock up timber
    let now = ctx.now;
    brain.expand.bad.retain(|(_, t)| *t > now);
    let stale = now - brain.expand.site_time > 30.0;
    let site = match brain.expand.site {
        Some(o) if !stale && production::can_place(ctx.defs, ctx.world, ctx.me, city, o).is_ok() => Some(o),
        // the last search found nothing: wait before scanning again
        None if !stale && brain.expand.site_time > 0.0 => return,
        _ => {
            let s = search(ctx, brain);
            brain.expand.site = s;
            brain.expand.site_time = now;
            if s.is_none() {
                brain.stats.site_failures += 1;
            }
            s
        }
    };
    let Some(origin) = site else { return };
    let cost = ctx.world.building_cost(ctx.defs, ctx.me, city);
    // the first expansion is worth as much as an era: once the stockpile covers
    // it, it may draw on every bank (the army's only in peace)
    let mut others = vec![Cat::Eco, Cat::Tech];
    if !ctx.threatened {
        others.push(Cat::Mil);
    }
    let first = ctx.v.cities.len() == 1 && ctx.prm.difficulty >= crate::setup::Difficulty::Moderate;
    let pooled = others.iter().fold(ctx.bank[Cat::Grow as usize] + ctx.free, |a, c| a + ctx.bank[*c as usize]);
    let own = ctx.can_buy(Cat::Grow, &cost);
    let ok = own || (homeless && ctx.can_buy_any(&cost)) || (first && super::view::affords(&pooled, &cost));
    if !ok {
        // the growth bank is saving for it; wonders wait
        ctx.hold[Cat::Grow as usize] = cost;
        ctx.want(Cat::Grow, cost);
        return;
    }
    let fp = ctx.defs.building(city).footprint;
    let center = Map::footprint_center(origin, fp);
    let units = pick_builders(ctx, center, ctx.prm.city_builders);
    if units.is_empty() {
        return;
    }
    ctx.push(Command::Build { units, building: city, origin, queue: false });
    if own {
        ctx.buy(Cat::Grow, cost);
    } else if homeless {
        ctx.buy_any(Cat::Grow, cost);
    } else {
        ctx.buy_from(Cat::Grow, cost, &others);
    }
    ctx.planned.push((origin, fp));
    brain.expand.placed_at = now;
    brain.stats.cities_placed += 1;
    brain.expand.last_site = Some(center);
    // if the foundation never appears, try elsewhere next time
    brain.expand.bad.push((origin, now + 60.0));
    brain.expand.site = None;
}
