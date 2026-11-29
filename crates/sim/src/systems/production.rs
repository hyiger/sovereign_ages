//! Production: construction, placement validation, training queues, research,
//! era advancement, governments, unit-line upgrades, population.
//!
//! Public API:
//! * `update(defs, world)` — advance construction (by builders, see behavior)
//!   and production queues; spawn trained units at rally points.
//! * `can_place(defs, world, player, building_type, origin) -> Result<(), String>`
//! * `place_foundation(defs, world, player, building_type, origin) -> Result<EntityId, CommandError>` (pays cost)
//! * `queue_train / queue_research / queue_era / cancel_queue` -> Result<(), CommandError>
//! * `choose_government(defs, world, player, gov) -> Result<(), CommandError>`
//! * `add_build_progress(defs, world, building, builder_rate_per_sec * dt)` — called by behavior for builders.
//! * `available_techs(defs, world, player, building) -> Vec<TechId>`
//! * `trainable_lines(defs, world, player, building) -> Vec<UnitLineId>`

use crate::command::CommandError;
use crate::defs::Defs;
use crate::ids::*;
use crate::world::World;
use glam::IVec2;

pub fn can_place(_defs: &Defs, _world: &World, _player: PlayerId, _bt: BuildingTypeId, _origin: IVec2) -> Result<(), String> {
    Err("not implemented".into())
}

pub fn place_foundation(_defs: &Defs, _world: &mut World, _player: PlayerId, _bt: BuildingTypeId, _origin: IVec2) -> Result<EntityId, CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

pub fn queue_train(_defs: &Defs, _world: &mut World, _player: PlayerId, _building: EntityId, _line: UnitLineId, _count: u8) -> Result<(), CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

pub fn queue_research(_defs: &Defs, _world: &mut World, _player: PlayerId, _building: EntityId, _tech: TechId) -> Result<(), CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

pub fn queue_era(_defs: &Defs, _world: &mut World, _player: PlayerId, _building: EntityId) -> Result<(), CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

pub fn cancel_queue(_defs: &Defs, _world: &mut World, _player: PlayerId, _building: EntityId, _index: usize) -> Result<(), CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

pub fn choose_government(_defs: &Defs, _world: &mut World, _player: PlayerId, _gov: GovernmentId) -> Result<(), CommandError> {
    Err(CommandError::NotAvailable("not implemented".into()))
}

/// Add construction/repair work to a building. `amount` is build points
/// (builder build_rate × dt). Returns true when the building is complete/fully repaired.
pub fn add_build_progress(_defs: &Defs, _world: &mut World, _building: EntityId, _amount: f32) -> bool {
    false
}

pub fn available_techs(_defs: &Defs, _world: &World, _player: PlayerId, _building: EntityId) -> Vec<TechId> {
    vec![]
}

pub fn trainable_lines(_defs: &Defs, _world: &World, _player: PlayerId, _building: EntityId) -> Vec<UnitLineId> {
    vec![]
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(production)
}
