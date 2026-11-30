//! Research and eras: advance the era as soon as `min_techs` and the cost allow
//! (saving resources for it beforehand), research the four tracks by need —
//! Commerce when gathering is capped, Martial when population is short, Civic for
//! cities and governments, Science for cheaper research — plus economy cap techs,
//! upgrades of the unit lines the army fields and useful military techs; adopt
//! a government whenever a new tier unlocks.

use super::budget::Cat;
use super::view::Ctx;
use super::AiBrain;
use crate::command::Command;
use crate::defs::{Track, UnitClass};
use crate::ids::*;
use crate::res::Resource;
use crate::setup::{Difficulty, Personality};
use crate::systems::{economy, production};

/// Minimum seconds between era advances (slower difficulties dawdle).
fn era_pacing(d: Difficulty) -> f32 {
    match d {
        Difficulty::Easiest => 540.0,
        Difficulty::Easy => 360.0,
        Difficulty::Moderate => 120.0,
        _ => 0.0,
    }
}

/// What stands between the player and the next era.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraGoal {
    /// Nothing to do (researching it, last era, or pacing).
    None,
    /// More techs are needed first (`min_techs`).
    Techs,
    /// Only the cost: saving for the advance.
    Advance,
}

pub fn era_goal(ctx: &Ctx, brain: &AiBrain) -> EraGoal {
    let p = ctx.p;
    let next = p.era as usize + 1;
    if p.era_researching || next >= ctx.defs.eras.len() || ctx.now - brain.era_time < era_pacing(ctx.prm.difficulty) {
        return EraGoal::None;
    }
    if p.non_upgrade_techs(ctx.defs) < ctx.defs.eras[next].min_techs as u32 {
        EraGoal::Techs
    } else {
        EraGoal::Advance
    }
}

/// Era advancement; holds the tech bank's funds while saving for it.
pub fn era(ctx: &mut Ctx, brain: &mut AiBrain) {
    let p = ctx.p;
    if p.era_researching {
        return;
    }
    let next = p.era as usize + 1;
    let Some(cost) = ctx.world.era_cost(ctx.defs, ctx.me) else { return };
    let need = ctx.defs.eras[next].min_techs as u32;
    let have = p.non_upgrade_techs(ctx.defs);
    if ctx.now - brain.era_time < era_pacing(ctx.prm.difficulty) {
        return;
    }
    if have < need {
        return;
    }
    // save for it; Builders save everything, others keep part of the income for the army
    let k = match ctx.prm.personality {
        Personality::Builder => 1.0,
        Personality::Rusher => 0.6,
        _ => 0.85,
    };
    // the advance is the most valuable purchase there is: once the stockpile
    // covers it, it may draw on the other banks too (not the army's under
    // attack, not an Expansionist's city savings)
    let mut others = vec![Cat::Eco];
    if !ctx.threatened {
        others.push(Cat::Mil);
    }
    if ctx.prm.personality != Personality::Expansionist {
        others.push(Cat::Grow);
    }
    let pooled = others.iter().fold(ctx.bank[Cat::Tech as usize] + ctx.free, |a, c| a + ctx.bank[*c as usize]);
    let own = ctx.can_buy_held(Cat::Tech, &cost);
    let planner = ctx.prm.difficulty >= Difficulty::Moderate;
    if !own && !(planner && super::view::affords(&pooled, &cost)) {
        ctx.hold[Cat::Tech as usize] = cost * k;
        ctx.want(Cat::Tech, cost);
        return;
    }
    let city = ctx
        .v
        .cities
        .iter()
        .copied()
        .filter(|&ci| !ctx.v.blds[ci].queue_has_era)
        .min_by_key(|&ci| (ctx.v.blds[ci].queue, ci));
    let Some(ci) = city else { return };
    if ctx.v.blds[ci].queue >= 2 {
        return; // wait for the queue to drain
    }
    let id = ctx.v.blds[ci].id;
    ctx.push(Command::AdvanceEra { building: id });
    ctx.v.blds[ci].queue += 1;
    ctx.v.blds[ci].queue_has_era = true;
    if own {
        ctx.buy(Cat::Tech, cost);
    } else {
        ctx.buy_from(Cat::Tech, cost, &others);
    }
    brain.era_time = ctx.now;
}

/// Population is (nearly) at the cap and more is still wanted.
fn pop_capped(ctx: &Ctx) -> bool {
    let p = ctx.p;
    p.pop + 4 >= p.mods.pop_cap && p.mods.pop_cap < ctx.defs.rules.max_pop_cap
}

/// Population the plan needs (gatherers by the era table, specialists, the
/// army a wave needs) over the current cap: above 1 the cap holds the whole
/// economy back long before the population actually hits it.
fn pop_pressure(ctx: &Ctx) -> f32 {
    let p = ctx.p;
    if p.mods.pop_cap >= ctx.defs.rules.max_pop_cap {
        return 0.0;
    }
    let tg = &ctx.tg;
    let workers = ctx.prm.worker_table(ctx.era()) + 3.0 * (ctx.v.cities.len().max(1) as f32 - 1.0);
    // the army the next eras call for (small at first: the economy comes first)
    let army = (8.0 + 5.0 * ctx.era() as f32) * ctx.prm.army_mult.max(0.8);
    (workers + (tg.scholars + tg.caravans + tg.boats) as f32 + army) / p.mods.pop_cap.max(1) as f32
}

fn pop_tech(ctx: &Ctx, t: TechId) -> bool {
    let td = ctx.defs.tech(t);
    td.track == Some(Track::Martial) || td.effects.iter().any(|e| matches!(e, crate::defs::Effect::PopCap(_)))
}

/// Pop-cap techs are urgent when the population is capped: they may use savings.
fn urgent(ctx: &Ctx, t: TechId) -> bool {
    pop_tech(ctx, t) && (pop_capped(ctx) || pop_pressure(ctx) > 1.25)
}

/// Line upgrades and military techs are paid from the army bank.
fn tech_cat(ctx: &Ctx, t: TechId) -> Cat {
    let td = ctx.defs.tech(t);
    if td.upgrade_to.is_some_and(|u| ctx.defs.unit(u).class.is_military()) {
        return Cat::Mil;
    }
    let mil_building = ctx.defs.tech_building.get(t.idx()).is_some_and(|b| {
        let bd = ctx.defs.building(*b);
        matches!(bd.category, crate::defs::BuildingCategory::Military | crate::defs::BuildingCategory::Defense)
    });
    if mil_building && td.track.is_none() {
        Cat::Mil
    } else {
        Cat::Tech
    }
}

/// Number of own units (and queued units) of a line.
fn fielded(ctx: &Ctx, line: UnitLineId) -> usize {
    let n = ctx.v.units.iter().filter(|u| ctx.defs.unit_line[u.ut.idx()] == line).count();
    n + ctx.queued(Some(line))
}

fn tech_score(ctx: &Ctx, brain: &AiBrain, t: TechId, era_blocked: bool) -> f32 {
    let defs = ctx.defs;
    let td = defs.tech(t);
    let era = ctx.era() as f32;
    let pers = ctx.prm.personality;
    let capped = [Resource::Food, Resource::Timber, Resource::Ore, Resource::Knowledge]
        .iter()
        .filter(|r| economy::at_cap(ctx.world, ctx.me, **r))
        .count() as f32;
    let pressure = pop_pressure(ctx);
    let pop_tight = ctx.p.pop + 8 >= ctx.p.mods.pop_cap || pressure > 1.0;
    let pop_capped = pop_capped(ctx) || pressure > 1.25;
    let want_city = ctx.p.city_count >= ctx.p.mods.city_limit;
    let mut s = if let Some(track) = td.track {
        let mut s = match track {
            Track::Commerce => 9.0 + 5.0 * capped,
            Track::Martial => 6.0 + if pop_capped { 30.0 } else if pop_tight { 11.0 } else { 0.0 },
            Track::Civic => 6.5 + if want_city { 5.0 } else { 0.0 } + if td.level % 2 == 1 { 2.0 } else { 0.0 },
            Track::Science => 6.0 + 1.2 * era,
        };
        s += match (pers, track) {
            (Personality::Rusher, Track::Martial) => 4.0,
            (Personality::Builder, Track::Science) | (Personality::Builder, Track::Commerce) => 2.5,
            (Personality::Expansionist, Track::Civic) => 5.0,
            (Personality::Admiral, Track::Commerce) => 1.0,
            _ => 0.0,
        };
        // the first level of every track is cheap and counts toward the era requirement
        if td.level == 1 {
            s += 3.0;
        }
        s
    } else if let Some(u) = td.upgrade_to {
        let line = defs.unit_line[u.idx()];
        let n = fielded(ctx, line);
        let wanted = brain.army.wanted.iter().any(|(l, w)| *l == line && *w > 0.1);
        let civ = defs.line(line).class.is_civilian() || defs.line(line).class == UnitClass::Scout;
        if civ {
            // better workers/scholars/caravans/boats are worth it when there are many
            if n >= 6 {
                4.0 + n as f32 * 0.15
            } else {
                0.0
            }
        } else if n >= 3 || wanted {
            // the line's current tier is obsolete: the gap is worth ~45 % power per era
            let cur = ctx.p.line_unit(defs, line).map_or(0, |c| defs.unit(c).era);
            let gap = defs.unit(u).era.saturating_sub(cur) as f32;
            8.0 + (n as f32 * 0.8).min(10.0) + gap * 4.0 + if ctx.era() > cur + 1 { 6.0 } else { 0.0 }
        } else {
            0.0
        }
    } else {
        let id = td.id.as_str();
        let capb = |r: Resource| if economy::at_cap(ctx.world, ctx.me, r) { 7.0 } else { 2.0 };
        match id {
            "irrigation" | "crop_rotation" | "seed_drill" | "fertilizer" => 3.0 + capb(Resource::Food),
            "axe_forging" | "sawpits" | "water_saws" | "power_saws" => 3.0 + capb(Resource::Timber),
            "ore_smelting" | "blast_furnace" | "deep_shafts" | "pneumatic_drills" => 3.0 + capb(Resource::Ore),
            "refining" => {
                if super::economy::wells_possible(ctx) {
                    6.0
                } else {
                    0.0
                }
            }
            "coinage" | "banking" | "joint_stock" => 5.0,
            "royal_census" => 4.0 + if pop_capped { 20.0 } else if pop_tight { 8.0 } else { 0.0 },
            "drill" | "fletching" | "stirrups" | "siege_engineering" => 4.0,
            "conscription" | "combined_arms" | "rifling" | "ballistics" | "remounts" => 3.0,
            "town_watch" | "arrow_slits" | "bastion_walls" | "rifled_guns" => 2.0 + if brain.army.alarm_until > ctx.now { 4.0 } else { 0.0 },
            "cartography" | "hull_plating" => {
                if brain.army.navy_wanted {
                    5.0
                } else {
                    1.0
                }
            }
            "herbal_lore" | "pilgrim_roads" | "field_hospitals" => 2.0,
            "assembly_line" | "composite_armor" | "radar" | "precision_munitions" => 3.0,
            _ => 2.0,
        }
    };
    if s <= 0.0 {
        return 0.0;
    }
    let cost = ctx.world.tech_cost(defs, ctx.me, t);
    if era_blocked && td.upgrade_to.is_none() {
        s += 8.0 * (1.0 - cost.total() / 700.0).max(0.0);
    }
    // gold and knowledge are the scarce currencies
    let weighted = cost.food + cost.timber + cost.ore * 1.1 + cost.gold * 1.6 + cost.knowledge * 1.4 + cost.fuel * 1.3;
    s / (weighted / 160.0).sqrt().max(0.6)
}

pub fn research(ctx: &mut Ctx, brain: &mut AiBrain) {
    let defs = ctx.defs;
    // tech research and army techs (line upgrades, military techs) have separate slots
    let mut busy = [0usize; 2];
    for (i, r) in ctx.p.researching.iter().enumerate() {
        if *r {
            busy[(tech_cat(ctx, TechId(i as u16)) == Cat::Mil) as usize] += 1;
        }
    }
    let slots = [ctx.prm.research_slots + ctx.era() as usize / 3, ctx.prm.research_slots.min(2) + ctx.era() as usize / 2];
    if busy[0] >= slots[0] && busy[1] >= slots[1] {
        return;
    }
    let next = ctx.p.era as usize + 1;
    let era_blocked = next < defs.eras.len() && ctx.p.non_upgrade_techs(defs) < defs.eras[next].min_techs as u32;
    // one candidate building per type (shortest queue)
    let mut seen_types: Vec<BuildingTypeId> = Vec::new();
    let mut options: Vec<(f32, usize, TechId)> = Vec::new();
    let mut order: Vec<usize> = (0..ctx.v.blds.len()).filter(|&i| ctx.v.blds[i].constructed).collect();
    order.sort_by_key(|&i| (ctx.v.blds[i].queue, i));
    for bi in order {
        let b = &ctx.v.blds[bi];
        if seen_types.contains(&b.bt) || b.has_research || defs.building_techs[b.bt.idx()].is_empty() {
            continue;
        }
        let is_academy = Some(b.bt) == ctx.ids.academy;
        let max_q = if is_academy { 1 } else { 2 };
        if b.queue > max_q {
            continue;
        }
        seen_types.push(b.bt);
        for t in production::available_techs(defs, ctx.world, ctx.me, b.id) {
            if options.iter().any(|o| o.2 == t) {
                continue;
            }
            let s = tech_score(ctx, brain, t, era_blocked);
            if s > 0.0 {
                options.push((s, bi, t));
            }
        }
    }
    options.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)));
    let mut used: Vec<usize> = Vec::new();
    let mut saving: Vec<usize> = Vec::new();
    for (score, bi, t) in options {
        if used.contains(&bi) {
            continue;
        }
        let cost = ctx.world.tech_cost(defs, ctx.me, t);
        let cat = tech_cat(ctx, t);
        let k = (cat == Cat::Mil) as usize;
        if busy[k] >= slots[k] {
            continue;
        }
        if saving.contains(&(cat as usize)) {
            continue;
        }
        let affordable = if urgent(ctx, t) { ctx.can_buy_held(cat, &cost) } else { ctx.can_buy(cat, &cost) };
        if !affordable {
            // save for the best tech of the category instead of buying filler —
            // unless it waits on a resource nobody gathers (knowledge before
            // the first scholars): then the next tech may go first
            let funds = ctx.funds(cat);
            let hopeless = Resource::ALL.iter().any(|&r| cost[r] > funds[r] + 1e-3 && ctx.p.income_rate[r] < 3.0);
            if score > 4.0 && !hopeless {
                saving.push(cat as usize);
                ctx.want(cat, cost);
                // an important army tech (an obsolete line's upgrade) is not eaten by unit training
                if cat == Cat::Mil && score > 8.0 && ctx.hold[Cat::Mil as usize].is_zero() && !super::military::below_floor(ctx) {
                    ctx.hold[Cat::Mil as usize] = cost * 0.5;
                }
            }
            continue;
        }
        let id = ctx.v.blds[bi].id;
        ctx.push(Command::Research { building: id, tech: t });
        ctx.buy(cat, cost);
        ctx.v.blds[bi].queue += 1;
        ctx.v.blds[bi].has_research = true;
        used.push(bi);
        busy[k] += 1;
    }
}

/// Adopt the personality's government of the highest unlocked tier.
pub fn government(ctx: &mut Ctx) {
    let defs = ctx.defs;
    let Some(cap) = ctx.ids.capitol else { return };
    if ctx.v.count_built(Some(cap)) == 0 {
        return;
    }
    let tier = ctx.p.mods.gov_tier;
    let cur = ctx.p.government.map_or(0, |g| defs.government(g).tier);
    if tier <= cur {
        return;
    }
    let pref: &[&str] = match ctx.prm.personality {
        Personality::Rusher => &["warhost", "high_throne", "directorate"],
        Personality::Builder => &["council", "trade_league", "assembly"],
        Personality::Expansionist => &["council", "trade_league", "assembly"],
        Personality::Admiral => &["warhost", "trade_league", "directorate"],
        Personality::Balanced => &["council", "trade_league", "directorate"],
    };
    let options: Vec<GovernmentId> =
        (0..defs.governments.len()).map(|i| GovernmentId(i as u16)).filter(|g| defs.government(*g).tier == tier).collect();
    let pick = options.iter().copied().find(|g| pref.contains(&defs.government(*g).id.as_str())).or_else(|| options.first().copied());
    if let Some(g) = pick {
        if ctx.p.government != Some(g) {
            ctx.push(Command::ChooseGovernment { government: g });
        }
    }
}
