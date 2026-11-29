//! Victory, defeat, elimination and scoring.
//!
//! Public API:
//! * `update(defs, world)` — score, elimination (no cities and no units that can
//!   found one), conquest/territory/wonder/time-limit victories; sets `world.outcome`.
//! * `score(defs, world, player) -> f32`

use crate::defs::Defs;
use crate::ids::PlayerId;
use crate::world::World;

pub fn score(_defs: &Defs, _world: &World, _player: PlayerId) -> f32 {
    0.0
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(victory)
}
