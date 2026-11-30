//! Target maintenance and automatic acquisition.
//!
//! Decisions are computed in parallel against a read-only world and applied in
//! slot order. Each decision only concerns its own entity, so the result does
//! not depend on thread scheduling.
//!
//! Priority tiers (lower first): military units & leaders → armed buildings and
//! cities → other buildings → support units → civilians; then nearest, then
//! lowest slot index. A still-valid current target is kept unless a strictly
//! higher-priority tier becomes available (hysteresis).

use super::*;
use crate::entity::{Order, Stance};
use rayon::prelude::*;

/// Extra distance a kept target may drift beyond the acquisition radius before it is dropped.
const KEEP_MARGIN: f32 = 1.0;
/// Units without a target rescan every N ticks (staggered by slot); with a target, every M ticks.
const SCAN_IDLE_EVERY: usize = 2;
const SCAN_BUSY_EVERY: usize = 8;

/// Target priority tier of a potential victim (lower = more important).
pub(super) fn priority_tier(defs: &Defs, e: &Entity) -> u8 {
    match e.kind {
        EntityKind::Unit(u) => {
            let c = defs.unit(u).class;
            if is_fighter(c) {
                0
            } else if c.is_support() {
                3
            } else {
                4
            }
        }
        EntityKind::Building(b) => {
            let bd = defs.building(b);
            if bd.attack.is_some() || bd.is_city {
                1
            } else {
                2
            }
        }
    }
}

pub(super) fn update(defs: &Defs, world: &mut World, ctx: &Ctx) {
    let decisions: Vec<(usize, Option<EntityId>)> = {
        let w: &World = world;
        w.entities
            .slots()
            .par_iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let e = s.as_ref()?;
                let want = decide(defs, w, ctx, i, e)?;
                (want != e.target).then_some((i, want))
            })
            .collect()
    };
    for (i, t) in decisions {
        if let Some(e) = world.entities.by_index_mut(i) {
            e.target = t;
        }
    }
}

/// What `e.target` should be after this tick. `None` = leave unchanged.
fn decide(defs: &Defs, w: &World, ctx: &Ctx, i: usize, e: &Entity) -> Option<Option<EntityId>> {
    if e.dead {
        return None;
    }
    if !e.on_map() {
        return Some(None);
    }
    let Some(atk) = attack_def(defs, e) else { return Some(None) };
    match e.kind {
        EntityKind::Building(_) => {
            if !e.is_constructed() {
                return Some(None);
            }
            let range = attack_range(defs, w, e);
            Some(acquire(defs, w, ctx, i, e, atk, range, 0.0))
        }
        EntityKind::Unit(_) => {
            let Some(u) = e.unit.as_ref() else { return Some(None) };
            if u.embarked {
                return Some(None);
            }
            match &u.order {
                Order::Attack { target } => match w.entities.get(*target) {
                    Some(t) if !t.dead => Some(can_attack(defs, w, e, t).then_some(*target)),
                    // ordered target is gone: fall back to automatic engagement
                    _ => Some(auto(defs, w, ctx, i, e, atk)),
                },
                // the capture phase manages targets of capturers
                Order::Capture { .. } => None,
                Order::Idle | Order::Patrol { .. } | Order::Move { attack_move: true, .. } => Some(auto(defs, w, ctx, i, e, atk)),
                // explorers never hunt (also on the way home); an Aggressive military one
                // defends itself
                Order::Explore { .. } => {
                    let fighter = e.unit_type().is_some_and(|ut| defs.unit(ut).class.is_military()) && u.stance == Stance::Aggressive;
                    if fighter && (e.target.is_some() || u.since_combat < EXPLORE_DEFEND_SECS) {
                        Some(acquire(defs, w, ctx, i, e, atk, attack_range(defs, w, e) + DEFENSIVE_EXTRA_RANGE, KEEP_MARGIN))
                    } else {
                        Some(None)
                    }
                }
                _ => Some(None),
            }
        }
    }
}

/// Stance-based automatic engagement for a unit.
fn auto(defs: &Defs, w: &World, ctx: &Ctx, i: usize, e: &Entity, atk: &AttackDef) -> Option<EntityId> {
    let (radius, margin) = match e.unit.as_ref()?.stance {
        Stance::Passive => return None,
        Stance::Aggressive => (w.unit_stat(defs, e, UnitStat::Sight), KEEP_MARGIN),
        Stance::Defensive => (attack_range(defs, w, e) + DEFENSIVE_EXTRA_RANGE, KEEP_MARGIN),
        Stance::StandGround => (attack_range(defs, w, e), 0.0),
    };
    acquire(defs, w, ctx, i, e, atk, radius, margin)
}

/// Distance to `t` if it is a valid automatic target for `e` within `radius`.
fn candidate_distance(defs: &Defs, w: &World, ctx: &Ctx, e: &Entity, atk: &AttackDef, t: &Entity, radius: f32) -> Option<f32> {
    if t.dead || !t.on_map() || t.id == e.id || !ctx.enemy(e.owner, t.owner) || !targets_allow(defs, &atk.targets, t) {
        return None;
    }
    let d = attack_distance(defs, w, e, t);
    if d > radius || d < atk.min_range {
        return None;
    }
    if !fog::is_entity_visible(defs, w, e.owner, t) {
        return None;
    }
    Some(d)
}

#[allow(clippy::too_many_arguments)]
fn acquire(defs: &Defs, w: &World, ctx: &Ctx, i: usize, e: &Entity, atk: &AttackDef, radius: f32, margin: f32) -> Option<EntityId> {
    let current = e
        .target
        .and_then(|t| w.entities.get(t))
        .filter(|t| candidate_distance(defs, w, ctx, e, atk, t, radius + margin).is_some());
    let phase = (w.tick as usize).wrapping_add(i);
    let rescan = if current.is_some() { phase.is_multiple_of(SCAN_BUSY_EVERY) } else { phase.is_multiple_of(SCAN_IDLE_EVERY) || e.is_building() };
    if !rescan {
        return current.map(|t| t.id);
    }
    let best = scan(defs, w, ctx, e, atk, radius);
    match (current, best) {
        (Some(c), Some((tier, id))) => Some(if tier < priority_tier(defs, c) { id } else { c.id }),
        (Some(c), None) => Some(c.id),
        (None, b) => b.map(|(_, id)| id),
    }
}

/// Best target within `radius`: (tier, distance, slot) minimal.
fn scan(defs: &Defs, w: &World, ctx: &Ctx, e: &Entity, atk: &AttackDef, radius: f32) -> Option<(u8, EntityId)> {
    let reach = radius + if e.is_building() { w.radius(defs, e) } else { 0.0 } + 1.5;
    let mut best: Option<(u8, f32, usize, EntityId)> = None;
    w.spatial.query(e.pos, reach, |j| {
        let Some(t) = w.entities.by_index(j) else { return };
        let Some(d) = candidate_distance(defs, w, ctx, e, atk, t, radius) else { return };
        let tier = priority_tier(defs, t);
        let better = match &best {
            None => true,
            Some((bt, bd, bj, _)) => tier.cmp(bt).then(d.total_cmp(bd)).then(j.cmp(bj)).is_lt(),
        };
        if better {
            best = Some((tier, d, j, t.id));
        }
    });
    best.map(|(tier, _, _, id)| (tier, id))
}
