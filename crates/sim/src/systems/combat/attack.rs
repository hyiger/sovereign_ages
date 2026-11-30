//! Attack execution, projectile flight and attack effect selection.

use super::damage::resolve_hit;
use super::*;
use crate::defs::UnitDef;
use crate::events::GameEvent;
use rayon::prelude::*;

/// Era index from which buildings and generic ranged units fire bullets instead of arrows.
const GUNPOWDER_ERA: u8 = 4;

/// Visual/sound effect class of an entity's attack.
///
/// Bombers → Bomb, submarines → Torpedo, rocket/missile models → Rocket, melee
/// (instant, short range) → Melee, bow/crossbow/sling models → Arrow,
/// musket/rifle/mg models → Bullet, siege/artillery/armor/ships → Shell,
/// remaining ranged units and buildings → Arrow before the gunpowder era, Bullet after.
pub fn attack_fx(defs: &Defs, world: &World, e: &Entity) -> AttackFx {
    match e.kind {
        EntityKind::Unit(u) => unit_fx(defs.unit(u)),
        EntityKind::Building(b) => {
            let bd = defs.building(b);
            let Some(a) = &bd.attack else { return AttackFx::Melee };
            if a.projectile_speed <= 0.0 && a.range <= 1.5 {
                return AttackFx::Melee;
            }
            if let Some(fx) = model_fx(&bd.model) {
                return fx;
            }
            let era = if e.owner == NEUTRAL { 0 } else { world.players.get(e.owner as usize).map_or(0, |p| p.era) };
            if era >= GUNPOWDER_ERA {
                AttackFx::Bullet
            } else {
                AttackFx::Arrow
            }
        }
    }
}

fn model_fx(model: &str) -> Option<AttackFx> {
    let mut fx = None;
    for tok in model.split(|c: char| !c.is_ascii_alphanumeric()) {
        let t = tok.to_ascii_lowercase();
        match t.as_str() {
            "rocket" | "rockets" | "rocketeer" | "missile" | "missiles" | "sam" | "launcher" => return Some(AttackFx::Rocket),
            "bow" | "bows" | "bowman" | "bowmen" | "longbow" | "longbowman" | "crossbow" | "crossbowman" | "crossbowmen" | "sling"
            | "slinger" | "slingers" | "archer" | "archers" | "arrow" | "arrows" | "javelin" | "javelineer" => fx = fx.or(Some(AttackFx::Arrow)),
            "musket" | "musketeer" | "musketeers" | "rifle" | "rifles" | "rifleman" | "riflemen" | "mg" | "gun" | "gunner"
            | "gunners" | "machinegun" | "machinegunner" | "gatling" | "pistol" | "carbine" | "smg" | "arquebus" | "arquebusier" => {
                fx = fx.or(Some(AttackFx::Bullet))
            }
            _ => {}
        }
    }
    fx
}

fn unit_fx(u: &UnitDef) -> AttackFx {
    let Some(a) = &u.attack else { return AttackFx::Melee };
    match u.class {
        UnitClass::Bomber => return AttackFx::Bomb,
        UnitClass::Submarine => return AttackFx::Torpedo,
        _ => {}
    }
    // an empty model means "by class"; then the id is the best hint we have
    let model_hint = if u.model.is_empty() { model_fx(&u.id) } else { model_fx(&u.model) };
    if model_hint == Some(AttackFx::Rocket) {
        return AttackFx::Rocket;
    }
    if a.projectile_speed <= 0.0 && a.range <= 1.5 {
        return AttackFx::Melee;
    }
    if let Some(fx) = model_hint {
        return fx;
    }
    match u.class {
        UnitClass::Siege | UnitClass::Artillery | UnitClass::Armor | UnitClass::LightShip | UnitClass::HeavyShip => AttackFx::Shell,
        UnitClass::Helicopter => AttackFx::Rocket,
        UnitClass::Fighter | UnitClass::AntiAir => AttackFx::Bullet,
        _ => {
            if u.era >= GUNPOWDER_ERA {
                AttackFx::Bullet
            } else {
                AttackFx::Arrow
            }
        }
    }
}

/// Visual arc height for a projectile.
fn arc_height(defs: &Defs, kind: EntityKind, fx: AttackFx, dist: f32) -> f32 {
    let lobbed = matches!(kind, EntityKind::Unit(u) if matches!(defs.unit(u).class, UnitClass::Siege | UnitClass::Artillery));
    match fx {
        AttackFx::Arrow => (dist * 0.2).min(3.0),
        AttackFx::Shell if lobbed => (dist * 0.3).min(5.0),
        AttackFx::Shell => (dist * 0.06).min(1.0),
        AttackFx::Rocket => (dist * 0.05).min(1.0),
        _ => 0.0,
    }
}

/// Fire for every entity whose target is valid, in range, stationary and off cooldown.
pub(super) fn update(defs: &Defs, world: &mut World) {
    let intents: Vec<(usize, EntityId)> = {
        let w: &World = world;
        w.entities
            .slots()
            .par_iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let e = s.as_ref()?;
                let t = e.target?;
                if e.dead || !e.on_map() || e.attack_cooldown > COOLDOWN_EPS || !e.is_constructed() {
                    return None;
                }
                if let (Some(u), Some(ut)) = (&e.unit, e.unit_type()) {
                    if defs.unit(ut).domain != Domain::Air && u.vel.length_squared() > STATIONARY_SPEED * STATIONARY_SPEED {
                        return None;
                    }
                }
                let te = w.entities.get(t)?;
                (can_attack(defs, w, e, te) && in_attack_range(defs, w, e, te)).then_some((i, t))
            })
            .collect()
    };
    for (i, t) in intents {
        execute(defs, world, i, t);
    }
}

/// Perform one attack (volley for buildings). Re-validates liveness because
/// earlier instant hits in this tick may have killed attacker or target.
fn execute(defs: &Defs, world: &mut World, i: usize, t: EntityId) {
    let Some(e) = world.entities.by_index(i) else { return };
    let Some(te) = world.entities.get(t) else { return };
    if e.dead || te.dead || !te.on_map() {
        return;
    }
    let Some(atk) = attack_def(defs, e) else { return };
    let (speed, splash) = (atk.projectile_speed, atk.splash);
    let base = attack_damage(defs, world, e);
    let cooldown = attack_cooldown(defs, world, e);
    let fx = attack_fx(defs, world, e);
    let shots = match &e.building {
        Some(b) => (1 + b.garrison.len()).min(MAX_VOLLEY),
        None => 1,
    };
    let (id, owner, kind, from, to) = (e.id, e.owner, e.kind, e.pos, te.pos);

    let e = world.entities.by_index_mut(i).unwrap();
    e.attack_cooldown = cooldown + e.attack_cooldown.min(0.0);
    if let Some(u) = e.unit.as_mut() {
        u.since_combat = 0.0;
        let dir = to - from;
        if dir.length_squared() > 1e-6 {
            e.facing = dir.y.atan2(dir.x);
        }
    }
    world.push_event(GameEvent::Attack { attacker: id, target: t, from, to, fx });

    if speed > 0.0 {
        let arc = arc_height(defs, kind, fx, from.distance(to));
        for s in 0..shots {
            // spread extra arrows of a volley slightly around the muzzle
            let start = if s == 0 {
                from
            } else {
                let a = s as f32 * 2.399;
                from + Vec2::new(a.cos(), a.sin()) * 0.35
            };
            world.projectiles.push(Projectile {
                owner,
                source: id,
                target: Some(t),
                pos: start,
                dest: to,
                start,
                speed,
                damage: base,
                splash,
                fx,
                arc,
                source_kind: Some(kind),
                age: 0.0,
            });
        }
    } else {
        for _ in 0..shots {
            resolve_hit(defs, world, owner, Some(id), Some(kind), base, Some(t), to, splash, fx);
        }
    }
}

/// Advance projectiles (homing while their target lives) and resolve hits.
pub(super) fn update_projectiles(defs: &Defs, world: &mut World) {
    if world.projectiles.is_empty() {
        return;
    }
    let dt = world.dt(defs);
    let mut projs = std::mem::take(&mut world.projectiles);
    projs.retain_mut(|p| {
        p.age += dt;
        if let Some(t) = p.target {
            if let Some(te) = world.entities.get(t) {
                if !te.dead && te.on_map() {
                    p.dest = te.pos;
                }
            }
        }
        let to = p.dest - p.pos;
        let dist = to.length();
        let step = p.speed * dt;
        if dist <= step || dist <= 1e-6 {
            p.pos = p.dest;
        } else {
            p.pos += to * (step / dist);
        }
        if p.pos.distance(p.dest) <= PROJECTILE_HIT_RADIUS {
            resolve_hit(defs, world, p.owner, Some(p.source), p.source_kind, p.damage, p.target, p.dest, p.splash, p.fx);
            return false;
        }
        p.age < PROJECTILE_MAX_AGE
    });
    // keep anything spawned while resolving hits (none today, but stay safe)
    projs.append(&mut world.projectiles);
    world.projectiles = projs;
}
