//! Active abilities (Rally, Forced March, Entrench, Sabotage) and per-tick timers.

use super::*;
use crate::entity::Buff;

/// Activate ability `index` of `unit`'s type. Active abilities with a cooldown:
/// * Rally / ForcedMarch / Entrench — buff every friendly unit within `radius`
///   (the user included) for `duration` seconds. Re-applying an identical buff
///   refreshes its duration instead of stacking.
/// * Sabotage — the nearest enemy building within `SABOTAGE_RADIUS` tiles of
///   `target` (or of the unit when `target` is None) and within the unit's sight
///   gets `BuildingState::disabled = duration`. Nothing happens (and no cooldown is
///   spent) if there is no such building.
///
/// Passive abilities and abilities on cooldown are ignored.
pub fn use_ability(defs: &Defs, world: &mut World, unit: EntityId, ability: usize, target: Option<Vec2>) {
    let Some(e) = world.entities.get(unit) else { return };
    if e.dead || !e.on_map() {
        return;
    }
    let Some(ut) = e.unit_type() else { return };
    let Some(ab) = defs.unit(ut).abilities.get(ability) else { return };
    if e.unit.as_ref().is_none_or(|u| u.ability_cooldown > 0.0) {
        return;
    }
    let (owner, pos) = (e.owner, e.pos);
    let sight = world.unit_stat(defs, e, UnitStat::Sight);
    let cooldown = match *ab {
        Ability::Rally { radius, damage_pct, duration, cooldown } => {
            buff_area(world, owner, pos, radius, Buff { damage_pct, speed_pct: 0.0, armor_add: 0.0, remaining: duration });
            cooldown
        }
        Ability::ForcedMarch { radius, speed_pct, duration, cooldown } => {
            buff_area(world, owner, pos, radius, Buff { damage_pct: 0.0, speed_pct, armor_add: 0.0, remaining: duration });
            cooldown
        }
        Ability::Entrench { radius, armor_add, duration, cooldown } => {
            buff_area(world, owner, pos, radius, Buff { damage_pct: 0.0, speed_pct: 0.0, armor_add, remaining: duration });
            cooldown
        }
        Ability::Sabotage { duration, cooldown } => {
            let center = target.unwrap_or(pos);
            let Some(b) = sabotage_target(defs, world, owner, pos, center, sight) else { return };
            let victim = world.entities.get(b).map(|e| e.owner);
            if let Some(bs) = world.entities.get_mut(b).and_then(|e| e.building.as_mut()) {
                bs.disabled = bs.disabled.max(duration);
            }
            if let Some(v) = victim {
                if v != NEUTRAL {
                    world.notice(v, "A building was sabotaged");
                }
            }
            cooldown
        }
        _ => return,
    };
    if let Some(u) = world.entities.get_mut(unit).and_then(|e| e.unit.as_mut()) {
        u.ability_cooldown = cooldown.max(0.0);
    }
}

/// Apply (or refresh) `buff` on every friendly on-map unit within `radius` of `pos`.
fn buff_area(world: &mut World, owner: PlayerId, pos: Vec2, radius: f32, buff: Buff) {
    if buff.remaining <= 0.0 {
        return;
    }
    let friendly: Vec<bool> = (0..world.players.len()).map(|p| world.is_friendly(owner, p as PlayerId)).collect();
    for e in world.entities.iter_mut() {
        if e.dead || !e.on_map() || e.pos.distance(pos) > radius {
            continue;
        }
        if !friendly.get(e.owner as usize).copied().unwrap_or(false) {
            continue;
        }
        let Some(u) = e.unit.as_mut() else { continue };
        let same = |b: &Buff| b.damage_pct == buff.damage_pct && b.speed_pct == buff.speed_pct && b.armor_add == buff.armor_add;
        match u.buffs.iter_mut().find(|b| same(b)) {
            Some(b) => b.remaining = b.remaining.max(buff.remaining),
            None => u.buffs.push(buff.clone()),
        }
    }
}

/// Nearest enemy building to `center` within `SABOTAGE_RADIUS`, also within `sight` of the saboteur.
fn sabotage_target(defs: &Defs, world: &World, owner: PlayerId, unit_pos: Vec2, center: Vec2, sight: f32) -> Option<EntityId> {
    let mut best: Option<(f32, u32, EntityId)> = None;
    for b in world.entities.iter() {
        if !b.is_building() || b.dead || !world.is_enemy(owner, b.owner) {
            continue;
        }
        let d = world.edge_distance(defs, center, b);
        if d > SABOTAGE_RADIUS || world.edge_distance(defs, unit_pos, b) > sight.max(SABOTAGE_RADIUS) {
            continue;
        }
        let key = (d, b.id.index, b.id);
        if best.is_none_or(|(bd, bi, _)| d.total_cmp(&bd).then(b.id.index.cmp(&bi)).is_lt()) {
            best = Some(key);
        }
    }
    best.map(|(_, _, id)| id)
}

/// Per-tick countdowns: attack cooldown, `since_combat`, ability cooldown, buffs,
/// and sabotage (`BuildingState::disabled`).
pub(super) fn tick_timers(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    for e in world.entities.iter_mut() {
        if e.dead {
            continue;
        }
        if e.attack_cooldown > 0.0 {
            // may go slightly negative; the remainder carries into the next cooldown
            e.attack_cooldown -= dt;
        }
        if let Some(u) = e.unit.as_mut() {
            u.since_combat = (u.since_combat + dt).min(1.0e6);
            if u.ability_cooldown > 0.0 {
                u.ability_cooldown = (u.ability_cooldown - dt).max(0.0);
            }
            if !u.buffs.is_empty() {
                for b in &mut u.buffs {
                    b.remaining -= dt;
                }
                u.buffs.retain(|b| b.remaining > 1e-4);
            }
        }
        if let Some(b) = e.building.as_mut() {
            if b.disabled > 0.0 {
                b.disabled = (b.disabled - dt).max(0.0);
            }
        }
    }
}
