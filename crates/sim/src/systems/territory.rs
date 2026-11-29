//! Territory (national borders) and attrition.
//!
//! Public API:
//! * `Territory` — per-tile owner map, stored in `World::territory`.
//! * `update(defs, world)` — rebuild ownership when `dirty` (throttled by
//!   `rules.territory_interval`), update `PlayerState::territory_frac`, and apply
//!   attrition to enemy military units inside a player's territory.
//! * `owner_at(world, tile)`.

use crate::defs::Defs;
use crate::ids::*;
use crate::world::World;
use glam::IVec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Territory {
    pub w: u32,
    pub h: u32,
    /// Owner per tile (`NEUTRAL` when unclaimed).
    pub owner: Vec<PlayerId>,
    /// Needs rebuild (set whenever an influence-projecting building appears/disappears/changes owner).
    pub dirty: bool,
    /// Seconds since last rebuild.
    pub timer: f32,
    /// Bumped on every rebuild (renderer re-uploads the border texture).
    pub version: u64,
}

impl Territory {
    pub fn new(w: u32, h: u32) -> Self {
        Territory { w, h, owner: vec![NEUTRAL; (w * h) as usize], dirty: true, timer: 0.0, version: 0 }
    }
}

pub fn owner_at(world: &World, t: IVec2) -> PlayerId {
    if !world.map.in_bounds(t.x, t.y) {
        return NEUTRAL;
    }
    world.territory.owner[world.map.idx(t.x, t.y)]
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(territory): implement influence, ownership, territory_frac and attrition.
}
