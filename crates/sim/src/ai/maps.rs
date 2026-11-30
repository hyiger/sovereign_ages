//! Static map analysis shared by the AI modules, computed once per brain
//! (lazily, not serialized): summed-area tables of forest / open land / ore /
//! fish / water tiles, land and water connectivity regions, and deposit lists.
//! Terrain, forests and deposits never change during a match, so the cache is
//! valid for the whole game; building occupancy is always read live from the map.

use crate::defs::DepositKind;
use crate::map::Map;
use glam::IVec2;
use std::collections::VecDeque;

/// Summed-area table over a boolean tile predicate.
#[derive(Clone, Default)]
pub struct Integral {
    w: i32,
    h: i32,
    s: Vec<u32>,
}

impl Integral {
    fn build(map: &Map, f: impl Fn(i32, i32) -> bool) -> Integral {
        let (w, h) = (map.w as i32, map.h as i32);
        let mut s = vec![0u32; ((w + 1) * (h + 1)) as usize];
        for y in 0..h {
            let mut row = 0u32;
            for x in 0..w {
                row += f(x, y) as u32;
                let i = ((y + 1) * (w + 1) + x + 1) as usize;
                s[i] = s[i - (w + 1) as usize] + row;
            }
        }
        Integral { w, h, s }
    }

    /// Count of tiles in the half-open rectangle [x0, x1) × [y0, y1) (clamped to the map).
    pub fn rect(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> u32 {
        let (x0, y0) = (x0.clamp(0, self.w), y0.clamp(0, self.h));
        let (x1, y1) = (x1.clamp(0, self.w), y1.clamp(0, self.h));
        if x1 <= x0 || y1 <= y0 || self.s.is_empty() {
            return 0;
        }
        let at = |x: i32, y: i32| self.s[(y * (self.w + 1) + x) as usize];
        at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)
    }

    /// Count in the square of half-size `r` around a footprint (origin, size).
    pub fn around(&self, origin: IVec2, size: (u8, u8), r: i32) -> u32 {
        self.rect(origin.x - r, origin.y - r, origin.x + size.0 as i32 + r, origin.y + size.1 as i32 + r)
    }
}

#[derive(Clone, Default)]
pub struct MapCache {
    pub ready: bool,
    pub w: i32,
    pub h: i32,
    pub forest: Integral,
    /// Buildable terrain without forest or deposits.
    pub open: Integral,
    pub ore: Integral,
    pub fish: Integral,
    pub water: Integral,
    /// Land connectivity region per tile (0 = not walkable land).
    pub land_region: Vec<u16>,
    /// Water body per tile (0 = not water).
    pub water_region: Vec<u16>,
    pub water_size: Vec<u32>,
    pub ore_tiles: Vec<IVec2>,
    pub oil_tiles: Vec<IVec2>,
    pub fish_tiles: Vec<IVec2>,
    pub rare_tiles: Vec<(IVec2, u8)>,
    /// Fraction of the map that is water.
    pub water_frac: f32,
}

impl std::fmt::Debug for MapCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MapCache {{ ready: {}, {}x{}, ore: {}, rares: {} }}", self.ready, self.w, self.h, self.ore_tiles.len(), self.rare_tiles.len())
    }
}

fn label(map: &Map, pass: impl Fn(i32, i32) -> bool) -> (Vec<u16>, Vec<u32>) {
    let (w, h) = (map.w as i32, map.h as i32);
    let mut lab = vec![0u16; (w * h) as usize];
    let mut sizes = vec![0u32];
    let mut q = VecDeque::new();
    for sy in 0..h {
        for sx in 0..w {
            let si = (sy * w + sx) as usize;
            if lab[si] != 0 || !pass(sx, sy) {
                continue;
            }
            let id = sizes.len().min(u16::MAX as usize) as u16;
            sizes.push(0);
            lab[si] = id;
            q.push_back((sx, sy));
            while let Some((x, y)) = q.pop_front() {
                sizes[id as usize] += 1;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let ni = (ny * w + nx) as usize;
                    if lab[ni] == 0 && pass(nx, ny) {
                        lab[ni] = id;
                        q.push_back((nx, ny));
                    }
                }
            }
        }
    }
    (lab, sizes)
}

impl MapCache {
    pub fn ensure(&mut self, map: &Map) {
        if self.ready && self.w == map.w as i32 && self.h == map.h as i32 {
            return;
        }
        let t = |x: i32, y: i32| map.tile(x, y);
        self.w = map.w as i32;
        self.h = map.h as i32;
        self.forest = Integral::build(map, |x, y| t(x, y).forest > 0);
        self.open = Integral::build(map, |x, y| {
            let tl = t(x, y);
            tl.terrain.buildable() && tl.forest == 0 && tl.deposit.is_none()
        });
        self.ore = Integral::build(map, |x, y| t(x, y).deposit == Some(DepositKind::Ore));
        self.fish = Integral::build(map, |x, y| t(x, y).deposit == Some(DepositKind::Fish));
        self.water = Integral::build(map, |x, y| t(x, y).terrain.is_water());
        self.land_region = label(map, |x, y| t(x, y).terrain.land_passable()).0;
        let (wr, ws) = label(map, |x, y| t(x, y).terrain.is_water());
        self.water_region = wr;
        self.water_size = ws;
        self.ore_tiles.clear();
        self.oil_tiles.clear();
        self.fish_tiles.clear();
        self.rare_tiles.clear();
        let mut water = 0u32;
        for y in 0..self.h {
            for x in 0..self.w {
                let tl = t(x, y);
                if tl.terrain.is_water() {
                    water += 1;
                }
                match tl.deposit {
                    Some(DepositKind::Ore) => self.ore_tiles.push(IVec2::new(x, y)),
                    Some(DepositKind::Oil) => self.oil_tiles.push(IVec2::new(x, y)),
                    Some(DepositKind::Fish) => self.fish_tiles.push(IVec2::new(x, y)),
                    Some(DepositKind::Rare(r)) => self.rare_tiles.push((IVec2::new(x, y), r)),
                    _ => {}
                }
            }
        }
        self.water_frac = water as f32 / (self.w * self.h).max(1) as f32;
        self.ready = true;
    }

    #[inline]
    fn idx(&self, t: IVec2) -> Option<usize> {
        (t.x >= 0 && t.y >= 0 && t.x < self.w && t.y < self.h).then(|| (t.y * self.w + t.x) as usize)
    }

    /// Land region of a tile, or of the nearest land tile within 3 tiles (0 = none).
    pub fn region_near(&self, t: IVec2) -> u16 {
        for r in 0..=3i32 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    if let Some(i) = self.idx(t + IVec2::new(dx, dy)) {
                        if self.land_region[i] != 0 {
                            return self.land_region[i];
                        }
                    }
                }
            }
        }
        0
    }

    /// Water body of a tile (0 = not water).
    pub fn water_at(&self, t: IVec2) -> u16 {
        self.idx(t).map_or(0, |i| self.water_region[i])
    }
}
