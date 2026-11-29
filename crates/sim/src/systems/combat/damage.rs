//! Damage application, death, loot, splash resolution and UnderAttack throttling.

use super::*;
use crate::events::GameEvent;
use crate::res::Res;

/// Apply `dmg` to `victim`. Constructed City Centers never drop below 1 hp from
/// damage (they must be captured); city *foundations* are destroyed like any other
/// unfinished building, otherwise an enemy foundation could be neither destroyed
/// nor captured. At hp ≤ 0 the victim is killed (credited to `killer`), loot is paid
/// and the attacker's kill count increases. Resets `since_combat` for victim and
/// attacker and sends a throttled `UnderAttack` notice to the victim's owner.
/// Non-positive or non-finite `dmg` is ignored. Returns true if the victim died.
pub fn apply_damage(
    defs: &Defs,
    world: &mut World,
    victim: EntityId,
    dmg: f32,
    attacker: Option<EntityId>,
    killer: Option<PlayerId>,
    fx: AttackFx,
) -> bool {
    let Some(v) = world.entities.get_mut(victim) else { return false };
    if v.dead || !(dmg > 0.0 && dmg.is_finite()) {
        return false;
    }
    let is_city = v.is_constructed() && matches!(v.kind, EntityKind::Building(b) if defs.building(b).is_city);
    v.hp -= dmg;
    if is_city && v.hp < 1.0 {
        v.hp = 1.0;
    }
    if let Some(u) = v.unit.as_mut() {
        u.since_combat = 0.0;
    }
    let (pos, owner, kind, died) = (v.pos, v.owner, v.kind, v.hp <= 0.0);
    world.push_event(GameEvent::Hit { target: victim, pos, damage: dmg, fx });
    if let Some(a) = attacker {
        if let Some(u) = world.entities.get_mut(a).and_then(|ae| ae.unit.as_mut()) {
            u.since_combat = 0.0;
        }
    }
    notify_under_attack(world, owner, pos);
    if died {
        world.kill(victim, killer);
        if let Some(k) = killer {
            if k != NEUTRAL && k != owner && (k as usize) < world.players.len() {
                credit_loot(defs, world, k, owner, kind);
            }
        }
        if let Some(u) = attacker.and_then(|a| world.entities.get_mut(a)).and_then(|ae| ae.unit.as_mut()) {
            u.kills = u.kills.saturating_add(1);
        }
    }
    died
}

/// Send `UnderAttack` to `player` unless one was sent less than `UNDER_ATTACK_INTERVAL` ago.
pub(super) fn notify_under_attack(world: &mut World, player: PlayerId, pos: Vec2) {
    if player == NEUTRAL || player as usize >= world.players.len() {
        return;
    }
    let now = world.time;
    let p = &mut world.players[player as usize];
    if p.last_under_attack.is_none_or(|t| now - t >= UNDER_ATTACK_INTERVAL || now < t) {
        p.last_under_attack = Some(now);
        world.push_event(GameEvent::UnderAttack { player, pos });
    }
}

/// Loot for killing an entity of `kind` owned by `victim_owner`: `mods.loot` × victim
/// cost (same resources), plus `loot_on_kill` (units only): 25 % of the victim's total
/// cost as Gold. The cost is what the victim's owner pays (`World::unit_cost` /
/// `World::building_cost`, modifiers applied); neutral victims use the base cost.
fn credit_loot(defs: &Defs, world: &mut World, killer: PlayerId, victim_owner: PlayerId, kind: EntityKind) {
    let owned = victim_owner != NEUTRAL && (victim_owner as usize) < world.players.len();
    let (cost, is_unit) = match kind {
        EntityKind::Unit(u) if owned => (world.unit_cost(defs, victim_owner, u), true),
        EntityKind::Unit(u) => (defs.unit(u).cost, true),
        EntityKind::Building(b) if owned => (world.building_cost(defs, victim_owner, b), false),
        EntityKind::Building(b) => (defs.building(b).cost, false),
    };
    let p = &mut world.players[killer as usize];
    let mut gain = Res::ZERO;
    if p.mods.loot > 0.0 {
        gain += cost * p.mods.loot;
    }
    if is_unit && p.mods.has_special("loot_on_kill") {
        gain.gold += cost.total() * LOOT_ON_KILL_FRAC;
    }
    if !gain.is_zero() {
        p.res += gain;
    }
}

/// Resolve a hit at `point` from an attack of `kind` with base damage `base` owned by
/// `owner`: full damage to `primary` (if it is still a valid enemy), and, with
/// `splash > 0`, falloff damage (100 % at the centre → 50 % at the edge) to every
/// other enemy the attack can target within `splash` of `point`.
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_hit(
    defs: &Defs,
    world: &mut World,
    owner: PlayerId,
    source: Option<EntityId>,
    kind: Option<EntityKind>,
    base: f32,
    primary: Option<EntityId>,
    point: Vec2,
    splash: f32,
    fx: AttackFx,
) {
    // Attacker credit only while the source still exists.
    let source = source.filter(|s| world.entities.contains(*s));
    let mut primary_hit = None;
    if let Some(pid) = primary {
        if let Some(t) = world.entities.get(pid) {
            if !t.dead && t.on_map() && world.is_enemy(owner, t.owner) {
                primary_hit = Some((pid, damage_vs(defs, world, kind, base, t)));
            }
        }
    }
    if let Some((pid, dmg)) = primary_hit {
        apply_damage(defs, world, pid, dmg, source, Some(owner), fx);
    }
    if splash <= 0.0 {
        return;
    }
    let targets = kind.and_then(|k| kind_attack_def(defs, k)).map(|a| a.targets.clone());
    let mut victims: Vec<(EntityId, f32)> = Vec::new();
    {
        let w: &World = world;
        for j in w.spatial.query_unique(point, splash + 1.5) {
            let Some(t) = w.entities.by_index(j) else { continue };
            if t.dead || !t.on_map() || Some(t.id) == primary || !w.is_enemy(owner, t.owner) {
                continue;
            }
            if let Some(tg) = &targets {
                if !targets_allow(defs, tg, t) {
                    continue;
                }
            }
            let d = w.edge_distance(defs, point, t);
            if d > splash {
                continue;
            }
            let falloff = 1.0 - 0.5 * (d / splash).clamp(0.0, 1.0);
            let dmg = (damage_vs(defs, w, kind, base, t) * falloff).max(1.0);
            victims.push((t.id, dmg));
        }
    }
    for (id, dmg) in victims {
        apply_damage(defs, world, id, dmg, source, Some(owner), fx);
    }
}
