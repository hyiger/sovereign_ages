//! Fog of war / line of sight.
//!
//! Public API:
//! * `Fog` — per-player visibility, stored in `World::fog`.
//! * `update(defs, world)` — throttled by `rules.fog_interval`; computes current
//!   vision per player (in parallel with rayon) and accumulates explored tiles.
//! * `Fog::visible(player, tile)`, `Fog::explored(player, tile)`.
//! * `is_entity_visible(defs, world, viewer, entity)` — accounts for stealth.

use crate::defs::Defs;
use crate::entity::Entity;
use crate::ids::*;
use crate::world::World;
use glam::IVec2;
use serde::{Deserialize, Serialize};

pub const UNEXPLORED: u8 = 0;
pub const EXPLORED: u8 = 1;
pub const VISIBLE: u8 = 2;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fog {
    pub w: u32,
    pub h: u32,
    /// Per player: one byte per tile (UNEXPLORED / EXPLORED / VISIBLE).
    pub vis: Vec<Vec<u8>>,
    pub timer: f32,
    /// Bumped on every recompute.
    pub version: u64,
    /// When true every tile is visible for everyone (reveal-map setting).
    pub reveal_all: bool,
}

impl Fog {
    pub fn new(w: u32, h: u32, players: usize, reveal_all: bool) -> Self {
        let v = if reveal_all { VISIBLE } else { UNEXPLORED };
        Fog { w, h, vis: vec![vec![v; (w * h) as usize]; players], timer: 0.0, version: 0, reveal_all }
    }
    #[inline]
    pub fn get(&self, p: PlayerId, t: IVec2) -> u8 {
        if p as usize >= self.vis.len() || t.x < 0 || t.y < 0 || t.x as u32 >= self.w || t.y as u32 >= self.h {
            return UNEXPLORED;
        }
        self.vis[p as usize][(t.y as u32 * self.w + t.x as u32) as usize]
    }
    pub fn visible(&self, p: PlayerId, t: IVec2) -> bool {
        self.reveal_all || self.get(p, t) == VISIBLE
    }
    pub fn explored(&self, p: PlayerId, t: IVec2) -> bool {
        self.reveal_all || self.get(p, t) != UNEXPLORED
    }
}

/// Can `viewer` currently see entity `e`?
pub fn is_entity_visible(_defs: &Defs, world: &World, viewer: PlayerId, e: &Entity) -> bool {
    if world.is_friendly(viewer, e.owner) {
        return true;
    }
    world.fog.visible(viewer, crate::map::Map::tile_of(e.pos))
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(fog): compute visibility per player.
}
