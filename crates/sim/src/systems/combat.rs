//! Combat: target acquisition, attacks, projectiles, damage, death, capture,
//! healing, abilities and buffs.
//!
//! Public API (used by behavior and AI):
//! * `Projectile` — in-flight projectile, stored in `World::projectiles`.
//! * `update(defs, world)` — per tick: auto-acquire targets for idle/attack-move
//!   units and armed buildings, perform attacks for units whose `Entity::target`
//!   is in range, advance projectiles, apply damage, heal, tick buffs.
//! * `in_attack_range(defs, world, attacker, target) -> bool`
//! * `can_attack(defs, world, attacker, target) -> bool` (target type allowed, enemy, visible)
//! * `damage_against(defs, world, attacker, target) -> f32`
//! * `use_ability(defs, world, unit, ability_index, target)`

use crate::defs::Defs;
use crate::entity::Entity;
use crate::events::AttackFx;
use crate::ids::*;
use crate::world::World;
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Projectile {
    pub owner: PlayerId,
    pub source: EntityId,
    pub target: Option<EntityId>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub start: Vec2,
    pub speed: f32,
    pub damage: f32,
    pub splash: f32,
    pub fx: AttackFx,
    /// Visual arc height (renderer only).
    pub arc: f32,
}

pub fn in_attack_range(_defs: &Defs, _world: &World, _attacker: &Entity, _target: &Entity) -> bool {
    false
}

pub fn can_attack(_defs: &Defs, _world: &World, _attacker: &Entity, _target: &Entity) -> bool {
    false
}

pub fn damage_against(_defs: &Defs, _world: &World, _attacker: &Entity, _target: &Entity) -> f32 {
    0.0
}

pub fn use_ability(_defs: &Defs, _world: &mut World, _unit: EntityId, _ability: usize, _target: Option<Vec2>) {}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(combat)
}
