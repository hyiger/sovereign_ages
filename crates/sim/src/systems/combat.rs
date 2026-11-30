//! Combat: target acquisition, attacks, projectiles, damage, death, capture,
//! healing, abilities and buffs.
//!
//! Public API (used by behavior and AI):
//! * `Projectile` — in-flight projectile, stored in `World::projectiles`.
//! * `update(defs, world)` — per tick: auto-acquire targets for idle/attack-move
//!   units and armed buildings, perform attacks for units whose `Entity::target`
//!   is in range, advance projectiles, apply damage, heal, tick buffs.
//! * `in_attack_range(defs, world, attacker, target) -> bool` — `min_range ≤ attack_distance ≤ range`,
//!   measured edge to edge (attacker body to target body/footprint).
//! * `can_attack(defs, world, attacker, target) -> bool` (target type allowed, enemy, visible)
//! * `damage_against(defs, world, attacker, target) -> f32`
//! * `use_ability(defs, world, unit, ability_index, target)`
//!
//! Additional helpers:
//! * `apply_damage(defs, world, victim, dmg, attacker, killer, fx) -> bool` — the single
//!   damage entry point (hp floor of constructed cities — foundations can be razed —,
//!   kill, loot from the victim's modified cost, UnderAttack throttle, combat timers).
//!   Capture progress also sends the throttled UnderAttack to the building's owner.
//! * `can_capture(defs, world, capturer_owner, building) -> bool`, `CAPTURE_REACH`
//!   (edge distance at which a capturer works), `transfer_building(defs, world, b, new_owner)`.
//! * `attack_fx(defs, world, attacker) -> AttackFx`, `attack_distance` (edge to edge:
//!   attacker body to target edge), `attack_range`.
//!
//! Tick order inside `update`: timers (cooldowns, buffs, ability cooldowns,
//! `since_combat`, `BuildingState::disabled` countdown) → capture → target
//! acquisition (parallel, read-only, applied in slot order) → projectiles →
//! attacks (intents computed in parallel, executed in slot order) → healing.
//!
//! Contracts with other systems:
//! * Behavior moves units; a unit only fires while its `vel` is ~0 (aircraft excepted).
//!   Combat sets `Entity::target` for `Order::Attack`, for auto-acquired targets
//!   (Idle / attack-move / Patrol / Attack-with-dead-target) and for `Order::Capture`
//!   targets above the capture threshold; an exploring Aggressive military unit gets
//!   targets within attack range + `DEFENSIVE_EXTRA_RANGE` only while it fights or
//!   within `EXPLORE_DEFEND_SECS` of being hit (it defends itself, never hunts); it
//!   clears it for other orders.
//! * Combat owns the countdown of `BuildingState::disabled` (sabotage); production only reads it.
//! * `Projectile::damage` is the attacker's *base* damage at fire time; bonuses and
//!   armor are resolved per victim at impact (`source_kind` identifies the attack).
//! * Healing amounts: `Ability::Heal/Supply::heal_per_sec` and `Ability::Regenerate::per_sec`
//!   are absolute hp per second; garrison/city_heal/cavalry_regen are fractions of max hp.

mod ability;
mod acquire;
mod attack;
mod capture;
mod damage;
mod heal;

pub use ability::use_ability;
pub use attack::attack_fx;
pub use capture::{can_capture, transfer_building};
pub use damage::apply_damage;

use crate::defs::{Ability, AttackDef, BuildingStat, Defs, Domain, Targets, UnitClass, UnitStat};
use crate::entity::{Entity, EntityKind};
use crate::events::AttackFx;
use crate::ids::*;
use crate::systems::fog;
use crate::world::World;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Edge distance (tiles) at which a capturer is "adjacent" to the building it captures.
pub const CAPTURE_REACH: f32 = 1.2;
/// Enemy military units within this many tiles of a building block its capture.
pub const CAPTURE_BLOCK_RADIUS: f32 = 6.0;
/// Minimum seconds between `UnderAttack` notifications for one player.
pub const UNDER_ATTACK_INTERVAL: f32 = 15.0;
/// Seconds without dealing/taking damage after which a unit is "out of combat".
pub const OUT_OF_COMBAT: f32 = 5.0;
/// A projectile hits when it is this close to its destination.
pub const PROJECTILE_HIT_RADIUS: f32 = 0.35;
/// Maximum projectiles per building volley (1 + garrison).
pub const MAX_VOLLEY: usize = 5;
/// Defensive stance engages enemies within attack range + this.
pub const DEFENSIVE_EXTRA_RANGE: f32 = 3.0;
/// An Aggressive military explorer acquires targets (within attack range +
/// `DEFENSIVE_EXTRA_RANGE`) only this long after it was last in combat.
pub const EXPLORE_DEFEND_SECS: f32 = 2.0;
/// Healing per second as a fraction of max hp.
pub const GARRISON_HEAL_FRAC: f32 = 0.02;
pub const CITY_HEAL_FRAC: f32 = 0.01;
pub const CAVALRY_REGEN_FRAC: f32 = 0.005;
/// Fraction of the victim's cost paid as Gold with the `loot_on_kill` special.
pub const LOOT_ON_KILL_FRAC: f32 = 0.25;
/// Sabotage reaches enemy buildings within this many tiles of the chosen point.
pub const SABOTAGE_RADIUS: f32 = 3.0;

/// Units moving faster than this (tiles/s) do not attack (behavior stops them first).
const STATIONARY_SPEED: f32 = 0.3;
/// Attack is ready when the cooldown is at or below this.
const COOLDOWN_EPS: f32 = 1e-4;
/// Projectiles that have not hit after this many seconds are discarded.
const PROJECTILE_MAX_AGE: f32 = 10.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Projectile {
    pub owner: PlayerId,
    pub source: EntityId,
    pub target: Option<EntityId>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub start: Vec2,
    pub speed: f32,
    /// Base damage of the attack at fire time (before bonuses and armor).
    pub damage: f32,
    pub splash: f32,
    pub fx: AttackFx,
    /// Visual arc height (renderer only).
    pub arc: f32,
    /// Kind of the firing entity (resolves `bonus_vs`, `Demolish` and splash targets at impact).
    #[serde(default)]
    pub source_kind: Option<EntityKind>,
    /// Seconds in flight.
    #[serde(default)]
    pub age: f32,
}

// ---------------------------------------------------------------------------
// Public queries
// ---------------------------------------------------------------------------

pub fn in_attack_range(defs: &Defs, world: &World, attacker: &Entity, target: &Entity) -> bool {
    let Some(atk) = attack_def(defs, attacker) else { return false };
    let d = attack_distance(defs, world, attacker, target);
    d <= attack_range(defs, world, attacker) && d >= atk.min_range
}

pub fn can_attack(defs: &Defs, world: &World, attacker: &Entity, target: &Entity) -> bool {
    if attacker.dead || target.dead || !attacker.on_map() || !target.on_map() || attacker.id == target.id {
        return false;
    }
    if !world.is_enemy(attacker.owner, target.owner) {
        return false;
    }
    let Some(atk) = attack_def(defs, attacker) else { return false };
    if attacker.unit.as_ref().is_some_and(|u| u.embarked) {
        return false;
    }
    if !targets_allow(defs, &atk.targets, target) {
        return false;
    }
    fog::is_entity_visible(defs, world, attacker.owner, target)
}

pub fn damage_against(defs: &Defs, world: &World, attacker: &Entity, target: &Entity) -> f32 {
    if attack_def(defs, attacker).is_none() {
        return 0.0;
    }
    damage_vs(defs, world, Some(attacker.kind), attack_damage(defs, world, attacker), target)
}

pub fn update(defs: &Defs, world: &mut World) {
    let ctx = Ctx::new(world);
    ability::tick_timers(defs, world);
    capture::update(defs, world, &ctx);
    acquire::update(defs, world, &ctx);
    attack::update_projectiles(defs, world);
    attack::update(defs, world);
    heal::update(defs, world, &ctx);
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// The attack definition of an entity's type, if it is armed.
pub fn attack_def<'a>(defs: &'a Defs, e: &Entity) -> Option<&'a AttackDef> {
    kind_attack_def(defs, e.kind)
}

fn kind_attack_def(defs: &Defs, kind: EntityKind) -> Option<&AttackDef> {
    match kind {
        EntityKind::Unit(u) => defs.unit(u).attack.as_ref(),
        EntityKind::Building(b) => defs.building(b).attack.as_ref(),
    }
}

/// Effective attack range (modifiers applied).
pub fn attack_range(defs: &Defs, world: &World, e: &Entity) -> f32 {
    match e.kind {
        EntityKind::Unit(_) => world.unit_stat(defs, e, UnitStat::Range),
        EntityKind::Building(b) => world.building_type_stat(defs, e.owner, b, BuildingStat::Range),
    }
}

/// Effective base damage per hit (modifiers and buffs applied).
fn attack_damage(defs: &Defs, world: &World, e: &Entity) -> f32 {
    match e.kind {
        EntityKind::Unit(_) => world.unit_stat(defs, e, UnitStat::Damage),
        EntityKind::Building(b) => world.building_type_stat(defs, e.owner, b, BuildingStat::Damage),
    }
}

/// Effective seconds between attacks.
fn attack_cooldown(defs: &Defs, world: &World, e: &Entity) -> f32 {
    match e.kind {
        EntityKind::Unit(_) => world.unit_stat(defs, e, UnitStat::AttackSpeed),
        EntityKind::Building(b) => defs.building(b).attack.as_ref().map_or(1.0, |a| a.cooldown),
    }
    .max(0.05)
}

/// Distance used for range checks: edge to edge, i.e. from the attacker's body
/// (units: its collision radius; buildings: half the larger footprint side) to the
/// target's edge (`World::edge_distance`). Measuring from the attacker's edge keeps
/// melee reachable for large units whose radius exceeds their attack range — they
/// can never get their centre closer than their own radius to the target.
pub fn attack_distance(defs: &Defs, world: &World, attacker: &Entity, target: &Entity) -> f32 {
    (world.edge_distance(defs, attacker.pos, target) - world.radius(defs, attacker)).max(0.0)
}

/// Effective movement domain of a unit for targeting (embarked land units count as on water).
fn target_domain(defs: &Defs, e: &Entity) -> Option<Domain> {
    let ut = e.unit_type()?;
    if e.unit.as_ref().is_some_and(|u| u.embarked) {
        return Some(Domain::Water);
    }
    Some(defs.unit(ut).domain)
}

fn targets_allow(defs: &Defs, t: &Targets, target: &Entity) -> bool {
    match target.kind {
        EntityKind::Building(_) => t.buildings,
        EntityKind::Unit(_) => match target_domain(defs, target) {
            Some(Domain::Land) => t.land,
            Some(Domain::Water) => t.water,
            Some(Domain::Air) => t.air,
            None => false,
        },
    }
}

/// Damage of an attack of `kind` with base damage `base` against `target`:
/// `base × bonus_vs[class] × Demolish × (1 − armor)`, at least 1.
fn damage_vs(defs: &Defs, world: &World, kind: Option<EntityKind>, base: f32, target: &Entity) -> f32 {
    let class = world.armor_class(defs, target);
    let mut mult = 1.0f32;
    if let Some(atk) = kind.and_then(|k| kind_attack_def(defs, k)) {
        for (c, m) in &atk.bonus_vs {
            if *c == class {
                mult *= *m;
            }
        }
    }
    if target.is_building() {
        if let Some(EntityKind::Unit(ut)) = kind {
            for a in &defs.unit(ut).abilities {
                if let Ability::Demolish { pct } = a {
                    mult *= 1.0 + *pct;
                }
            }
        }
    }
    let armor = world.armor(defs, target).clamp(0.0, 0.9);
    (base * mult * (1.0 - armor)).max(1.0)
}

/// Does this unit class count as cavalry (for `cavalry_regen`)?
fn is_cavalry(c: UnitClass) -> bool {
    matches!(c, UnitClass::LightCavalry | UnitClass::HeavyCavalry | UnitClass::RangedCavalry)
}

/// Combat-relevant unit: military classes plus leaders (heroes fight and block captures).
fn is_fighter(c: UnitClass) -> bool {
    c.is_military() || c == UnitClass::Leader
}

/// Per-update cached relations and player flags (avoids string lookups in hot loops).
pub(crate) struct Ctx {
    enemy: [[bool; MAX_PLAYERS]; MAX_PLAYERS],
    city_heal: [bool; MAX_PLAYERS],
    cavalry_regen: [bool; MAX_PLAYERS],
    fast_capture: [bool; MAX_PLAYERS],
}

impl Ctx {
    fn new(world: &World) -> Ctx {
        let n = world.players.len().min(MAX_PLAYERS);
        let mut c = Ctx {
            enemy: [[false; MAX_PLAYERS]; MAX_PLAYERS],
            city_heal: [false; MAX_PLAYERS],
            cavalry_regen: [false; MAX_PLAYERS],
            fast_capture: [false; MAX_PLAYERS],
        };
        for a in 0..n {
            for b in 0..n {
                c.enemy[a][b] = world.is_enemy(a as PlayerId, b as PlayerId);
            }
            let m = &world.players[a].mods;
            c.city_heal[a] = m.has_special("city_heal");
            c.cavalry_regen[a] = m.has_special("cavalry_regen");
            c.fast_capture[a] = m.has_special("fast_capture");
        }
        c
    }

    #[inline]
    fn enemy(&self, a: PlayerId, b: PlayerId) -> bool {
        (a as usize) < MAX_PLAYERS && (b as usize) < MAX_PLAYERS && self.enemy[a as usize][b as usize]
    }

    #[inline]
    fn flag(arr: &[bool; MAX_PLAYERS], p: PlayerId) -> bool {
        (p as usize) < MAX_PLAYERS && arr[p as usize]
    }
}
