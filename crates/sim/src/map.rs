//! Tile map: terrain, elevation, deposits and static passability.
//!
//! Coordinates: tile (x, y) covers world area [x, x+1) × [y, y+1). Entity
//! positions are `glam::Vec2` in the same units; the centre of tile (x, y) is
//! (x + 0.5, y + 0.5).

use crate::defs::DepositKind;
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Terrain {
    DeepWater,
    ShallowWater,
    Sand,
    #[default]
    Grass,
    Plains,
    Desert,
    Tundra,
    Snow,
    Hills,
    Mountain,
    Marsh,
}

impl Terrain {
    pub fn is_water(self) -> bool {
        matches!(self, Terrain::DeepWater | Terrain::ShallowWater)
    }
    /// Can land units walk here (ignoring buildings/forest)?
    pub fn land_passable(self) -> bool {
        !self.is_water() && self != Terrain::Mountain
    }
    /// Can buildings be placed here (ignoring forest/deposits)?
    pub fn buildable(self) -> bool {
        matches!(self, Terrain::Sand | Terrain::Grass | Terrain::Plains | Terrain::Desert | Terrain::Tundra | Terrain::Snow | Terrain::Hills)
    }
    /// Movement speed multiplier for land units.
    pub fn land_speed(self) -> f32 {
        match self {
            Terrain::Hills => 0.8,
            Terrain::Marsh => 0.6,
            Terrain::Snow => 0.85,
            Terrain::Sand => 0.95,
            _ => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Tile {
    pub terrain: Terrain,
    /// Elevation in world units (renderer only; ~0 at sea level, mountains up to ~6).
    pub height: f32,
    /// Forest density 0 = none, 1..=3 = sparse..dense. Forest tiles are passable
    /// but slow and unbuildable; they are the timber deposit.
    pub forest: u8,
    pub deposit: Option<DepositKind>,
}

/// Map-type presets understood by the map generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MapKind {
    #[default]
    Continental,
    Highlands,
    Islands,
    Lakes,
    Steppe,
    Desert,
    Tundra,
    Archipelago,
    Peninsula,
    Rivers,
}

impl MapKind {
    pub const ALL: [MapKind; 10] = [
        MapKind::Continental,
        MapKind::Highlands,
        MapKind::Islands,
        MapKind::Lakes,
        MapKind::Steppe,
        MapKind::Desert,
        MapKind::Tundra,
        MapKind::Archipelago,
        MapKind::Peninsula,
        MapKind::Rivers,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MapKind::Continental => "Continental",
            MapKind::Highlands => "Highlands",
            MapKind::Islands => "Islands",
            MapKind::Lakes => "Great Lakes",
            MapKind::Steppe => "Steppe",
            MapKind::Desert => "Desert",
            MapKind::Tundra => "Tundra",
            MapKind::Archipelago => "Archipelago",
            MapKind::Peninsula => "Peninsula",
            MapKind::Rivers => "River Valleys",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MapSize {
    Tiny,
    Small,
    #[default]
    Medium,
    Large,
    Huge,
}

impl MapSize {
    pub const ALL: [MapSize; 5] = [MapSize::Tiny, MapSize::Small, MapSize::Medium, MapSize::Large, MapSize::Huge];
    /// Edge length in tiles.
    pub fn tiles(self) -> u32 {
        match self {
            MapSize::Tiny => 128,
            MapSize::Small => 160,
            MapSize::Medium => 192,
            MapSize::Large => 240,
            MapSize::Huge => 288,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            MapSize::Tiny => "Tiny",
            MapSize::Small => "Small",
            MapSize::Medium => "Medium",
            MapSize::Large => "Large",
            MapSize::Huge => "Huge",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Map {
    pub w: u32,
    pub h: u32,
    pub tiles: Vec<Tile>,
    /// Per-tile building occupancy (entity index + 1, 0 = free). Maintained by
    /// `World::occupy`/`World::vacate`; used by pathfinding and placement.
    pub occupied: Vec<u32>,
    /// Bumped whenever passability changes (building placed/destroyed) so
    /// pathfinding caches can invalidate.
    pub passability_version: u64,
}

impl Map {
    pub fn new(w: u32, h: u32) -> Map {
        let n = (w * h) as usize;
        Map { w, h, tiles: vec![Tile::default(); n], occupied: vec![0; n], passability_version: 0 }
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h
    }

    #[inline]
    pub fn idx(&self, x: i32, y: i32) -> usize {
        (y as u32 * self.w + x as u32) as usize
    }

    #[inline]
    pub fn tile(&self, x: i32, y: i32) -> &Tile {
        &self.tiles[self.idx(x, y)]
    }

    #[inline]
    pub fn tile_mut(&mut self, x: i32, y: i32) -> &mut Tile {
        let i = self.idx(x, y);
        &mut self.tiles[i]
    }

    /// Tile containing a world position (may be out of bounds).
    #[inline]
    pub fn tile_of(p: Vec2) -> IVec2 {
        IVec2::new(p.x.floor() as i32, p.y.floor() as i32)
    }

    #[inline]
    pub fn center(t: IVec2) -> Vec2 {
        Vec2::new(t.x as f32 + 0.5, t.y as f32 + 0.5)
    }

    pub fn clamp_pos(&self, p: Vec2) -> Vec2 {
        Vec2::new(p.x.clamp(0.01, self.w as f32 - 0.01), p.y.clamp(0.01, self.h as f32 - 0.01))
    }

    #[inline]
    pub fn is_occupied(&self, x: i32, y: i32) -> bool {
        self.occupied[self.idx(x, y)] != 0
    }

    /// Land-walkable (in bounds, passable terrain, no building).
    pub fn land_walkable(&self, x: i32, y: i32) -> bool {
        self.in_bounds(x, y) && self.tile(x, y).terrain.land_passable() && !self.is_occupied(x, y)
    }

    /// Ship-navigable (in bounds, water, no building — docks occupy shore tiles).
    pub fn water_navigable(&self, x: i32, y: i32) -> bool {
        self.in_bounds(x, y) && self.tile(x, y).terrain.is_water() && !self.is_occupied(x, y)
    }

    /// Movement cost multiplier for land units on a tile (>= 1.0; forests and rough terrain cost more).
    pub fn land_cost(&self, x: i32, y: i32) -> f32 {
        let t = self.tile(x, y);
        let forest = match t.forest {
            0 => 1.0,
            1 => 1.25,
            2 => 1.5,
            _ => 1.8,
        };
        forest / t.terrain.land_speed()
    }

    /// Interpolated ground height at a world position (for rendering).
    pub fn height_at(&self, p: Vec2) -> f32 {
        let fx = (p.x - 0.5).clamp(0.0, self.w as f32 - 1.001);
        let fy = (p.y - 0.5).clamp(0.0, self.h as f32 - 1.001);
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let h = |x: i32, y: i32| {
            let x = x.clamp(0, self.w as i32 - 1);
            let y = y.clamp(0, self.h as i32 - 1);
            self.tile(x, y).height
        };
        let a = h(x0, y0) * (1.0 - tx) + h(x0 + 1, y0) * tx;
        let b = h(x0, y0 + 1) * (1.0 - tx) + h(x0 + 1, y0 + 1) * tx;
        a * (1.0 - ty) + b * ty
    }

    /// Iterate tiles of a rectangular footprint with origin (top-left) `o`.
    pub fn footprint_tiles(o: IVec2, size: (u8, u8)) -> impl Iterator<Item = IVec2> {
        let (w, h) = (size.0 as i32, size.1 as i32);
        (0..h).flat_map(move |dy| (0..w).map(move |dx| IVec2::new(o.x + dx, o.y + dy)))
    }

    /// World-space centre of a footprint whose origin tile is `o`.
    pub fn footprint_center(o: IVec2, size: (u8, u8)) -> Vec2 {
        Vec2::new(o.x as f32 + size.0 as f32 * 0.5, o.y as f32 + size.1 as f32 * 0.5)
    }

    /// Origin tile for a footprint centred on world position `c`.
    pub fn footprint_origin(c: Vec2, size: (u8, u8)) -> IVec2 {
        IVec2::new((c.x - size.0 as f32 * 0.5).round() as i32, (c.y - size.1 as f32 * 0.5).round() as i32)
    }
}
