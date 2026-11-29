//! Movement: path following, steering, separation, terrain speed, embarking.
//!
//! Public API:
//! * `set_destination(world, unit, goal)` — request a path to `goal` (computed in
//!   the next `update` batch, in parallel).
//! * `update(defs, world)` — resolve pending path requests in parallel, advance
//!   units along paths, separate overlapping units, update facing and `vel`.
//! * `arrived(world, unit, radius) -> bool`

use crate::defs::Defs;
use crate::ids::EntityId;
use crate::world::World;
use glam::Vec2;

pub fn set_destination(world: &mut World, unit: EntityId, goal: Vec2) {
    if let Some(e) = world.entities.get_mut(unit) {
        if let Some(u) = e.unit.as_mut() {
            u.path = vec![goal];
            u.path_idx = 0;
            u.path_goal = Some(goal);
        }
    }
}

pub fn stop(world: &mut World, unit: EntityId) {
    if let Some(e) = world.entities.get_mut(unit) {
        if let Some(u) = e.unit.as_mut() {
            u.path.clear();
            u.path_idx = 0;
            u.path_goal = None;
            u.vel = Vec2::ZERO;
        }
    }
}

pub fn arrived(world: &World, unit: EntityId, radius: f32) -> bool {
    world.entities.get(unit).map_or(true, |e| match e.unit.as_ref().and_then(|u| u.path_goal) {
        None => true,
        Some(g) => e.pos.distance(g) <= radius,
    })
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(movement)
}
