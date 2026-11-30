//! Economy: per-resource gatherer targets driven by the per-minute gather caps,
//! idle-worker assignment, rebalancing between resources, training workers,
//! scholars, fishing boats and caravans, trade routes and rares, and market
//! rebalancing of surpluses.
//!
//! Targets: a resource gets `ceil(cap × 0.97 / per-worker rate)` gatherers (Food
//! minus what fishing boats bring in, Timber divided by the lumber camps'
//! forest efficiency), so workers are never piled onto a capped resource. The
//! sum is limited by the difficulty's per-era worker table and the economy's
//! share of the population; when it is, every resource is scaled down evenly.

use super::budget::Cat;
use crate::res::Res;
use super::view::{Ctx, Job};
use crate::command::Command;
use crate::defs::{DepositKind, UnitClass, UnitStat};
use crate::res::Resource;
use crate::systems::economy;
use glam::Vec2;

/// Resources gathered by workers.
pub const WORKER_RES: [Resource; 4] = [Resource::Food, Resource::Timber, Resource::Ore, Resource::Fuel];

#[derive(Clone, Debug, Default)]
pub struct Targets {
    /// Worker gatherers wanted per resource (index by `Resource::idx`).
    pub workers: [usize; 6],
    /// Gatherers to place (every worker owned is put to use).
    pub total_workers: usize,
    /// Workers to train up to (the era table and the economy's population
    /// share; never ratchets up with the workers already owned).
    pub train_workers: usize,
    pub scholars: usize,
    pub boats: usize,
    pub caravans: usize,
}

fn ceil_div(a: f32, b: f32) -> usize {
    if a <= 0.0 || b <= 0.0 {
        0
    } else {
        (a / b).ceil() as usize
    }
}

/// Can the player build oil wells now?
pub fn wells_possible(ctx: &Ctx) -> bool {
    let Some(w) = ctx.ids.well else { return false };
    let bd = ctx.defs.building(w);
    ctx.era() >= bd.era && ctx.defs.building_requires[w.idx()].is_none_or(|t| ctx.p.has_tech(t))
}

pub fn compute_targets(ctx: &mut Ctx) {
    let mods = &ctx.p.mods;
    let era = ctx.era();
    let mut tg = Targets::default();

    // fishing boats
    let boat_rate = ctx
        .line_unit(ctx.ids.boat)
        .map_or(0.4, |u| ctx.world.unit_type_stat(ctx.defs, ctx.me, u, UnitStat::GatherRate))
        * mods.gather_rate[Resource::Food.idx()]
        * 60.0;
    let fishing_docks = ctx.v.of_type(ctx.ids.dock).filter(|b| b.constructed && economy::building_efficiency(ctx.defs, ctx.world, b.id) > 0.0).count();
    tg.boats = (fishing_docks * 5).min(ceil_div(mods.gather_cap[0] * 0.5, boat_rate));
    // enemy warships off our docks sink new boats as fast as they are built:
    // no replacements (the dock trains warships instead) until they are gone
    let raided = ctx.v.foes.iter().any(|f| {
        f.fighter && f.domain == crate::defs::Domain::Water && ctx.v.of_type(ctx.ids.dock).any(|d| d.pos.distance(f.pos) < 25.0)
    });
    if raided {
        tg.boats = tg.boats.min(ctx.v.boats.len());
    }
    let boats_now = ctx.v.boats.len().min(tg.boats);

    let mut need = [0usize; 6];
    let food_left = mods.gather_cap[0] - boats_now as f32 * boat_rate;
    need[0] = ceil_div(food_left * 0.97, ctx.worker_rate(Resource::Food));
    let camps: Vec<f32> = ctx.v.of_type(ctx.ids.camp).filter(|b| b.constructed).map(|b| economy::building_efficiency(ctx.defs, ctx.world, b.id)).collect();
    let eff = if camps.is_empty() { 0.9 } else { (camps.iter().sum::<f32>() / camps.len() as f32).clamp(0.5, 1.0) };
    need[1] = ceil_div(mods.gather_cap[1] * 0.97, ctx.worker_rate(Resource::Timber) * eff);
    need[2] = ceil_div(mods.gather_cap[2] * 0.97, ctx.worker_rate(Resource::Ore));
    // oil only counts where a well can stand: in our land or near one of our cities
    let oil_near = ctx.map.oil_tiles.iter().any(|t| {
        let o = ctx.owner(*t);
        o == ctx.me || (o == crate::ids::NEUTRAL && ctx.v.cities.iter().any(|&c| ctx.v.blds[c].pos.distance(crate::map::Map::center(*t)) < 22.0))
    });
    if wells_possible(ctx) && oil_near {
        need[5] = ceil_div(mods.gather_cap[5] * 0.97, ctx.worker_rate(Resource::Fuel));
    }
    // ore matters little before the Iron Era: early units, farms and camps
    // cost none, only a few techs and towers do (the Feudal advance needs 200)
    let ore = ctx.p.res.ore;
    if era == 0 {
        need[2] = if ore >= 120.0 { 0 } else { need[2].min(2) };
    } else if era == 1 && ore > 250.0 {
        need[2] = need[2].min(2);
    }
    // big ore/fuel stockpiles need fewer gatherers (the market turns the rest into gold)
    let high = 400.0 + 200.0 * era as f32;
    for r in [Resource::Ore, Resource::Fuel] {
        let stock = ctx.p.res[r];
        if stock > high * 2.0 {
            need[r.idx()] /= 3;
        } else if stock > high {
            need[r.idx()] = need[r.idx()] * 2 / 3;
        }
    }
    for n in need.iter_mut() {
        *n = (*n as f32 * ctx.prm.cap_use).round() as usize;
    }
    let sum: usize = need.iter().sum();
    let cities = ctx.v.cities.len().max(1);
    let table = ctx.prm.worker_table(era) + 3.0 * (cities as f32 - 1.0);

    // scholars
    let scholar_ut = ctx.line_unit(ctx.ids.scholar);
    let mut srate = scholar_ut.map_or(0.25, |u| ctx.world.unit_type_stat(ctx.defs, ctx.me, u, UnitStat::GatherRate)) * mods.gather_rate[4] * 60.0;
    if mods.has_special("scholar_double") {
        srate *= economy::SCHOLAR_DOUBLE_MULT;
    }
    let academies = ctx.v.count(ctx.ids.academy);
    let mut sk = ceil_div(mods.gather_cap[4] * 0.97, srate);
    // knowledge only buys research, and research also needs the other
    // resources: a growing pile means fewer scholars
    if ctx.p.res.knowledge > 300.0 + 100.0 * era as f32 {
        sk /= 2;
    } else if ctx.p.res.knowledge > 150.0 + 75.0 * era as f32 {
        sk = sk * 3 / 4;
    }
    // knowledge is a minor share of most costs: a few scholars per era are enough
    let by_era = 2 + era as usize + era as usize / 2;
    tg.scholars = ((sk.min(by_era) as f32 * ctx.prm.worker_mult.min(1.0) + 0.49) as usize).min(academies * 8);
    // a big pile: no more scholars at all until research catches up
    if ctx.p.res.knowledge > 450.0 + 150.0 * era as f32 {
        tg.scholars = tg.scholars.min(ctx.v.scholars.len().min(2));
    }

    // caravans (gold): only once a market stands
    if ctx.v.count_built(ctx.ids.market) > 0 {
        let rares = ctx.map.rare_tiles.iter().filter(|(t, _)| ctx.owner(*t) == ctx.me).count().min(4);
        tg.caravans = ctx.prm.caravan_table(era) + rares + (cities - 1);
        // gold piling up: the population is better spent elsewhere
        if ctx.p.res.gold > 700.0 + 200.0 * era as f32 {
            tg.caravans /= 2;
        }
    }

    // population share of the economy
    // (late in the game the population goes to the army: caps are high by then)
    let share = ctx.prm.econ_share + if era <= 1 { 0.1 } else if era >= 5 { -0.06 } else { 0.0 };
    let econ_pop = (ctx.p.mods.pop_cap as f32 * share) as usize;
    let others = tg.scholars + tg.boats + tg.caravans;
    let limit = (table as usize).min(econ_pop.saturating_sub(others)).max(6);
    // workers we already own are always put to use (they are paid for)
    let total = sum.min(limit.max(ctx.v.workers.len()));
    tg.total_workers = total;
    tg.train_workers = sum.min(limit);
    if sum > 0 {
        // scaled down evenly, food weighted up: every purchase needs it
        let wt = |r: Resource| match r {
            Resource::Food => 1.4,
            Resource::Timber => 1.1,
            _ => 0.8,
        };
        let wsum: f32 = WORKER_RES.iter().map(|&r| need[r.idx()] as f32 * wt(r)).sum();
        let mut acc = 0usize;
        for r in WORKER_RES {
            let k = if total >= sum {
                need[r.idx()]
            } else {
                ((need[r.idx()] as f32 * wt(r) / wsum.max(1e-3) * total as f32) as usize).min(need[r.idx()])
            };
            tg.workers[r.idx()] = k;
            acc += k;
        }
        // hand out the rounding remainder in priority order
        let mut left = total.saturating_sub(acc);
        for r in [Resource::Food, Resource::Timber, Resource::Ore, Resource::Fuel] {
            if left == 0 {
                break;
            }
            if tg.workers[r.idx()] < need[r.idx()] {
                tg.workers[r.idx()] += 1;
                left -= 1;
            }
        }
    }
    ctx.tg = tg;
}

/// Nearest gather building of `res` with a free slot (constructed, working).
fn free_building(ctx: &Ctx, res: Resource, near: Vec2, class: UnitClass) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (i, b) in ctx.v.blds.iter().enumerate() {
        if b.gather != Some(res) || !b.constructed || b.assigned >= b.capacity {
            continue;
        }
        let bd = ctx.defs.building(b.bt);
        let Some(g) = bd.gather.as_ref() else { continue };
        if !economy::class_can_gather(class, g) {
            continue;
        }
        if matches!(g.needs, Some(DepositKind::Forest) | Some(DepositKind::Fish)) && economy::building_efficiency(ctx.defs, ctx.world, b.id) <= 0.0 {
            continue;
        }
        let d = b.pos.distance(near);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}

/// A foundation of a gather building for `res` that wants more builders.
fn gather_foundation(ctx: &Ctx, res: Resource, near: Vec2) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (i, b) in ctx.v.blds.iter().enumerate() {
        if b.gather != Some(res) || b.constructed || b.builders >= 2 {
            continue;
        }
        let d = b.pos.distance(near);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Resource of a worker's current gather job.
fn job_res(ctx: &Ctx, ui: usize) -> Option<Resource> {
    match ctx.v.units[ui].job {
        Job::Gather(b) => ctx.v.bld_index(b).and_then(|i| ctx.v.blds[i].gather),
        _ => None,
    }
}

/// Send idle workers to the resource with the largest deficit.
pub fn assign_idle_workers(ctx: &mut Ctx) {
    let idle: Vec<usize> = ctx.v.workers.iter().copied().filter(|&i| ctx.v.units[i].job == Job::Idle && !ctx.is_busy(i)).collect();
    for ui in idle {
        let pos = ctx.v.units[ui].pos;
        let mut order: Vec<(i64, Resource)> =
            WORKER_RES.iter().map(|&r| (ctx.tg.workers[r.idx()] as i64 - ctx.v.res_workers[r.idx()] as i64, r)).collect();
        order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut done = false;
        for &(deficit, r) in &order {
            if deficit <= 0 {
                break;
            }
            if let Some(bi) = free_building(ctx, r, pos, UnitClass::Worker) {
                gather(ctx, ui, bi, r);
                done = true;
                break;
            }
            if let Some(bi) = gather_foundation(ctx, r, pos) {
                let target = ctx.v.blds[bi].id;
                ctx.v.blds[bi].builders += 1;
                let id = ctx.v.units[ui].id;
                ctx.push(Command::Repair { units: vec![id], target, queue: false });
                ctx.mark(ui);
                done = true;
                break;
            }
        }
        if !done {
            // every target met (or no room): help build anything, else take any free slot
            if let Some(bi) = ctx.v.blds.iter().position(|b| !b.constructed && b.builders < 3 && b.pos.distance(pos) < 40.0) {
                let target = ctx.v.blds[bi].id;
                ctx.v.blds[bi].builders += 1;
                let id = ctx.v.units[ui].id;
                ctx.push(Command::Repair { units: vec![id], target, queue: false });
                ctx.mark(ui);
            } else if let Some(&(_, r)) = order.iter().find(|(_, r)| free_building(ctx, *r, pos, UnitClass::Worker).is_some() && *r != Resource::Fuel) {
                let bi = free_building(ctx, r, pos, UnitClass::Worker).unwrap();
                // only into resources that are not at their cap
                if !economy::at_cap(ctx.world, ctx.me, r) {
                    gather(ctx, ui, bi, r);
                }
            }
        }
    }
}

fn gather(ctx: &mut Ctx, ui: usize, bi: usize, r: Resource) {
    let (id, b) = (ctx.v.units[ui].id, ctx.v.blds[bi].id);
    ctx.push(Command::Gather { units: vec![id], building: b, queue: false });
    if let Some(old) = job_res(ctx, ui) {
        ctx.v.res_workers[old.idx()] = ctx.v.res_workers[old.idx()].saturating_sub(1);
        if let Job::Gather(ob) = ctx.v.units[ui].job {
            if let Some(oi) = ctx.v.bld_index(ob) {
                ctx.v.blds[oi].assigned = ctx.v.blds[oi].assigned.saturating_sub(1);
            }
        }
    }
    ctx.v.blds[bi].assigned += 1;
    ctx.v.res_workers[r.idx()] += 1;
    ctx.v.units[ui].job = Job::Gather(b);
    ctx.mark(ui);
}

/// Move workers from resources over their target to ones under it.
pub fn rebalance(ctx: &mut Ctx) {
    for _ in 0..ctx.prm.rebalance {
        let over = WORKER_RES
            .iter()
            .copied()
            .filter(|r| {
                let have = ctx.v.res_workers[r.idx()];
                let want = ctx.tg.workers[r.idx()];
                have >= want + 2 || (want == 0 && have > 0)
            })
            .max_by_key(|r| ctx.v.res_workers[r.idx()] as i64 - ctx.tg.workers[r.idx()] as i64);
        let Some(from) = over else { return };
        let under = WORKER_RES
            .iter()
            .copied()
            .filter(|r| ctx.v.res_workers[r.idx()] < ctx.tg.workers[r.idx()])
            .max_by_key(|r| ctx.tg.workers[r.idx()] as i64 - ctx.v.res_workers[r.idx()] as i64);
        let Some(to) = under else { return };
        // a gatherer of `from` with somewhere to go
        let cand = ctx.v.workers.iter().copied().find(|&ui| !ctx.is_busy(ui) && job_res(ctx, ui) == Some(from));
        let Some(ui) = cand else { return };
        let pos = ctx.v.units[ui].pos;
        let Some(bi) = free_building(ctx, to, pos, UnitClass::Worker) else { return };
        gather(ctx, ui, bi, to);
    }
}

/// Scholars to the academy, boats to docks.
pub fn assign_specialists(ctx: &mut Ctx) {
    for (list, res, class) in [(ctx.v.scholars.clone(), Resource::Knowledge, UnitClass::Scholar), (ctx.v.boats.clone(), Resource::Food, UnitClass::FishingBoat)] {
        for ui in list {
            if ctx.v.units[ui].job != Job::Idle || ctx.is_busy(ui) {
                continue;
            }
            let pos = ctx.v.units[ui].pos;
            if let Some(bi) = free_building(ctx, res, pos, class) {
                let (id, b) = (ctx.v.units[ui].id, ctx.v.blds[bi].id);
                ctx.push(Command::Gather { units: vec![id], building: b, queue: false });
                ctx.v.blds[bi].assigned += 1;
                ctx.mark(ui);
            }
        }
    }
}

/// Train workers, scholars, boats and caravans toward their targets. The class
/// furthest below its target goes first, so caravans (gold) and scholars are
/// not starved by an endless queue of workers.
pub fn train_civilians(ctx: &mut Ctx) {
    struct Class {
        line: crate::ids::UnitLineId,
        sites: Vec<usize>,
        target: usize,
        have: usize,
        weight: f32,
        worker: bool,
        blocked: bool,
    }
    let mut classes: Vec<Class> = Vec::new();
    if let Some(line) = ctx.ids.worker {
        // gatherers + a couple of builders
        let builders = 2 + ctx.v.city_sites.len() * 2;
        let have = ctx.v.workers.len() + ctx.queued(Some(line));
        // workers standing idle with nowhere to work (gather buildings lost, no
        // timber to rebuild) are not joined by more
        let idle = ctx.v.workers.iter().filter(|&&i| ctx.v.units[i].job == Job::Idle).count();
        let target = if idle >= 4 { 0 } else { ctx.tg.train_workers + builders };
        classes.push(Class { line, sites: ctx.v.cities.clone(), target, have, weight: 1.0, worker: true, blocked: false });
    }
    let gold_short = ctx.p.res.gold < 150.0 + 50.0 * ctx.era() as f32;
    for (line, bt, target, have, weight) in [
        (ctx.ids.scholar, ctx.ids.academy, ctx.tg.scholars, ctx.v.scholars.len(), 0.8),
        (ctx.ids.boat, ctx.ids.dock, ctx.tg.boats, ctx.v.boats.len(), 1.0),
        (ctx.ids.caravan, ctx.ids.market, ctx.tg.caravans, ctx.v.caravans.len(), if gold_short { 1.2 } else { 0.8 }),
    ] {
        let (Some(line), Some(bt)) = (line, bt) else { continue };
        let have = have + ctx.queued(Some(line));
        classes.push(Class { line, sites: ctx.v.by_type[bt.idx()].clone(), target, have, weight, worker: false, blocked: false });
    }
    for _ in 0..6 {
        let pick = classes
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.blocked && c.have < c.target)
            .min_by(|(_, a), (_, b)| {
                let f = |c: &Class| c.have as f32 / c.target.max(1) as f32 / c.weight;
                f(a).total_cmp(&f(b))
            })
            .map(|(i, _)| i);
        let Some(ci) = pick else { break };
        let line = classes[ci].line;
        let Some((_, cost, pop)) = ctx.line_cost(line) else {
            classes[ci].blocked = true;
            continue;
        };
        if ctx.pop_room < pop as i32 {
            break;
        }
        let worker = classes[ci].worker;
        let site = classes[ci].sites.iter().copied().find(|&bi| {
            let b = &ctx.v.blds[bi];
            if worker {
                b.queue < 2 && !b.queue_has_era
            } else {
                b.constructed
                    && b.queue < 2
                    && (Some(b.bt) != ctx.ids.dock || economy::building_efficiency(ctx.defs, ctx.world, b.id) > 0.0)
            }
        });
        let Some(bi) = site else {
            classes[ci].blocked = true;
            continue;
        };
        // a minimal workforce is always rebuilt; beyond it workers respect the savings
        if ctx.can_buy(Cat::Eco, &cost) {
            ctx.train(Cat::Eco, bi, line, cost, pop);
        } else if worker && ctx.v.workers.len() < 8 && ctx.can_buy_any(&cost) {
            ctx.buy_any(Cat::Eco, cost);
            ctx.train(Cat::Eco, bi, line, Res::ZERO, pop);
        } else {
            ctx.want(Cat::Eco, cost);
            classes[ci].blocked = true;
            continue;
        }
        classes[ci].have += 1;
    }
}

/// Idle caravans: work unworked rares in our land first, then the least
/// crowded long trade route.
pub fn caravans(ctx: &mut Ctx) {
    let idle: Vec<usize> = ctx.v.caravans.iter().copied().filter(|&i| ctx.v.units[i].job == Job::Idle && !ctx.is_busy(i)).collect();
    if idle.is_empty() {
        return;
    }
    let posts: Vec<usize> = ctx
        .v
        .blds
        .iter()
        .enumerate()
        .filter(|(_, b)| b.constructed && (ctx.defs.building(b.bt).is_city || Some(b.bt) == ctx.ids.market))
        .map(|(i, _)| i)
        .collect();
    let mut worked: Vec<glam::IVec2> = ctx
        .v
        .caravans
        .iter()
        .filter_map(|&i| match ctx.v.units[i].job {
            Job::Rare(t) => Some(t),
            _ => None,
        })
        .collect();
    let mut routes: Vec<(usize, usize, usize)> = Vec::new(); // (a, b, caravans)
    for (x, &a) in posts.iter().enumerate() {
        for &b in &posts[x + 1..] {
            let (ia, ib) = (ctx.v.blds[a].id, ctx.v.blds[b].id);
            let n = ctx.v.caravans.iter().filter(|&&i| matches!(ctx.v.units[i].job, Job::Trade(f, t) if (f == ia && t == ib) || (f == ib && t == ia))).count();
            routes.push((a, b, n));
        }
    }
    for ui in idle {
        let pos = ctx.v.units[ui].pos;
        let id = ctx.v.units[ui].id;
        let rare = ctx
            .map
            .rare_tiles
            .iter()
            .filter(|(t, _)| ctx.owner(*t) == ctx.me && !worked.contains(t))
            .min_by(|a, b| crate::map::Map::center(a.0).distance(pos).total_cmp(&crate::map::Map::center(b.0).distance(pos)))
            .map(|(t, _)| *t);
        if let Some(t) = rare {
            worked.push(t);
            ctx.push(Command::WorkRare { units: vec![id], tile: t });
            ctx.mark(ui);
            continue;
        }
        let best = routes
            .iter_mut()
            .filter(|r| ctx.v.blds[r.0].pos.distance(ctx.v.blds[r.1].pos) >= 6.0)
            .max_by(|x, y| {
                let s = |r: &(usize, usize, usize)| ctx.v.blds[r.0].pos.distance(ctx.v.blds[r.1].pos).min(60.0) / (1.0 + r.2 as f32 * 1.5);
                s(x).total_cmp(&s(y))
            });
        if let Some(r) = best {
            r.2 += 1;
            // start at the nearer end
            let (a, b) = (ctx.v.blds[r.0].clone(), ctx.v.blds[r.1].clone());
            let (from, to) = if a.pos.distance(pos) <= b.pos.distance(pos) { (a.id, b.id) } else { (b.id, a.id) };
            ctx.push(Command::Trade { units: vec![id], from, to });
            ctx.mark(ui);
        }
    }
}

/// Sell big surpluses, buy what the banks are short of with spare gold.
pub fn market(ctx: &mut Ctx, think: u32) {
    if ctx.v.count_built(ctx.ids.market) == 0 {
        return;
    }
    // a big gold reserve trades every think, otherwise every other think
    let rich_gold = ctx.avail.gold > 600.0 + 150.0 * ctx.era() as f32;
    if think % 2 != 0 && !rich_gold {
        return;
    }
    let era = ctx.era() as f32;
    let res = ctx.avail;
    let tradeable = [Resource::Food, Resource::Timber, Resource::Ore, Resource::Fuel];
    let m = &ctx.world.market;
    // what the categories are saving for this think (and what they hold)
    let wanted = ctx.goal.iter().fold(crate::res::Res::ZERO, |a, b| a + *b);
    let held = ctx.hold.iter().fold(crate::res::Res::ZERO, |a, b| a + *b);
    let need = |r: Resource| wanted[r].max(held[r]);
    let surplus = 200.0 + 100.0 * era;
    let short = 150.0 + 60.0 * era;
    // something the banks wait for is short: trade a moderate excess for it
    let starved = tradeable.iter().any(|r| (*r != Resource::Fuel || ctx.era() >= 5) && res[*r] + 1.0 < need(*r));
    let spare = |r: Resource| res[r] - need(r) - if starved { 150.0 + 75.0 * era } else { surplus + 100.0 };
    let rich = tradeable
        .iter()
        .copied()
        .filter(|r| spare(*r) > 0.0 && res[*r] - need(*r) >= 100.0)
        .max_by(|a, b| spare(*a).total_cmp(&spare(*b)));
    if let Some(r) = rich {
        if m.sell_price(r) >= 45.0 {
            ctx.push(Command::MarketSell { res: r, amount: 100.0 });
            ctx.avail[r] -= 100.0;
            return;
        }
    }
    let lacking = tradeable
        .iter()
        .copied()
        .filter(|r| *r != Resource::Fuel || ctx.era() >= 5)
        .filter(|r| res[*r] < need(*r) || res[*r] < short)
        .min_by(|a, b| (res[*a] - need(*a).max(short)).total_cmp(&(res[*b] - need(*b).max(short))));
    if let Some(r) = lacking {
        let price = m.buy_price(r) / ctx.p.mods.market_bonus.max(0.1);
        let gold_spare = res.gold - need(Resource::Gold) - (100.0 + 50.0 * era);
        if price <= 220.0 && gold_spare >= price {
            ctx.push(Command::MarketBuy { res: r, amount: 100.0 });
            ctx.avail.gold -= price;
            ctx.avail[r] += 100.0;
        }
    }
}
