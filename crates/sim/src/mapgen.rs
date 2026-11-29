//! Procedural map generation.
//!
//! Public API:
//! * `generate(defs, kind, size, players, seed) -> GeneratedMap` — terrain,
//!   heights, forests, ore/oil/fish/rare deposits, and one start position per
//!   player (fair spacing, each with buildable land for a city, nearby forest,
//!   ore, farmland, and on water maps a coast).

use crate::defs::{DepositKind, Defs};
use crate::map::{Map, MapKind, MapSize, Terrain};
use crate::rng::Rng;
use glam::Vec2;

pub struct GeneratedMap {
    pub map: Map,
    /// Start position (centre of the capital footprint) per player slot.
    pub starts: Vec<Vec2>,
}

/// Placeholder generator: flat grass with a lake, forests and ore near each start.
pub fn generate(_defs: &Defs, _kind: MapKind, size: MapSize, players: usize, seed: u64) -> GeneratedMap {
    let n = size.tiles();
    let mut map = Map::new(n, n);
    let mut rng = Rng::new(seed);
    let c = n as f32 * 0.5;
    let mut starts = Vec::new();
    for i in 0..players {
        let a = i as f32 / players.max(1) as f32 * std::f32::consts::TAU + 0.6;
        starts.push(Vec2::new(c + a.cos() * c * 0.62, c + a.sin() * c * 0.62));
    }
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let d = p.distance(Vec2::splat(c));
            let t = map.tile_mut(x, y);
            if d < n as f32 * 0.08 {
                t.terrain = Terrain::ShallowWater;
                t.height = -0.4;
            } else {
                t.terrain = Terrain::Grass;
                t.height = 0.3;
            }
        }
    }
    for s in &starts {
        for k in 0..60 {
            let a = rng.range_f32(0.0, std::f32::consts::TAU);
            let r = rng.range_f32(9.0, 16.0);
            let p = *s + Vec2::new(a.cos(), a.sin()) * r;
            let t = Map::tile_of(p);
            if map.in_bounds(t.x, t.y) {
                let tile = map.tile_mut(t.x, t.y);
                if k < 50 {
                    tile.forest = 2;
                } else {
                    tile.deposit = Some(DepositKind::Ore);
                }
            }
        }
    }
    GeneratedMap { map, starts }
}
