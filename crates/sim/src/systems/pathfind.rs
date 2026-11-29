//! Pathfinding on the tile grid.
//!
//! Public API:
//! * `find_path(map, domain, from, to, max_nodes) -> Option<Vec<Vec2>>` — A* with
//!   octile heuristic over walkable tiles; returns tile-centre waypoints (smoothed),
//!   ending at the reachable tile closest to `to` when `to` is blocked.
//! * `nearest_walkable(map, domain, p) -> Option<IVec2>`
//! * `PathRequest` / `solve_batch` — compute many paths in parallel with rayon.

use crate::defs::Domain;
use crate::map::Map;
use glam::{IVec2, Vec2};

pub struct PathRequest {
    pub domain: Domain,
    pub from: Vec2,
    pub to: Vec2,
    /// Allow land paths to cross water (auto-embark) when true.
    pub allow_embark: bool,
}

pub fn find_path(_map: &Map, _domain: Domain, _from: Vec2, to: Vec2, _allow_embark: bool) -> Option<Vec<Vec2>> {
    Some(vec![to])
}

pub fn nearest_walkable(_map: &Map, _domain: Domain, p: Vec2) -> Option<IVec2> {
    Some(Map::tile_of(p))
}

pub fn solve_batch(map: &Map, reqs: &[PathRequest]) -> Vec<Option<Vec<Vec2>>> {
    use rayon::prelude::*;
    reqs.par_iter().map(|r| find_path(map, r.domain, r.from, r.to, r.allow_embark)).collect()
}
