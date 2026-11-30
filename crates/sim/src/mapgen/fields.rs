//! Continuous per-tile fields (elevation, ridges, climate, vegetation noise),
//! computed row-parallel as pure functions of (tile, seed, layout), so the
//! result does not depend on the number of threads.

use super::kinds::Params;
use super::layout::{seg_dist, Layout};
use super::noise::{smoothstep, Noise};
use crate::map::MapKind;
use glam::Vec2;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct Field {
    /// > 0 land, <= 0 water (roughly -1..1).
    pub elev: f32,
    /// Mountain-ness 0..1 (already suppressed near starts).
    pub ridge: f32,
    pub moist: f32,
    pub temp: f32,
    /// Forest cluster noise.
    pub forest: f32,
    /// Marsh / dune noise.
    pub marsh: f32,
    /// Small-scale noise -1..1.
    pub detail: f32,
    /// Separation zone between the starts' Voronoi cells (separated kinds):
    /// land here is cut to water wherever it would join two starts' islands.
    pub zone: bool,
}

/// Independent noise layers, all derived from the map seed.
#[derive(Clone, Copy, Debug)]
pub struct Seeds {
    pub elev: Noise,
    pub warp: Noise,
    pub coast: Noise,
    pub ridge: Noise,
    pub pass: Noise,
    pub range: Noise,
    pub moist: Noise,
    pub temp: Noise,
    pub forest: Noise,
    pub marsh: Noise,
    pub detail: Noise,
    pub shape: Noise,
    pub lake: Noise,
}

impl Seeds {
    pub fn new(rng: &mut crate::rng::Rng) -> Seeds {
        let mut s = || Noise::new(rng.next_u32());
        Seeds {
            elev: s(),
            warp: s(),
            coast: s(),
            ridge: s(),
            pass: s(),
            range: s(),
            moist: s(),
            temp: s(),
            forest: s(),
            marsh: s(),
            detail: s(),
            shape: s(),
            lake: s(),
        }
    }
}

struct Ctx<'a> {
    kind: MapKind,
    p: &'a Params,
    lay: &'a Layout,
    s: &'a Seeds,
    n: f32,
}

pub fn compute(kind: MapKind, p: &Params, lay: &Layout, s: &Seeds, n: u32) -> Vec<Field> {
    let ctx = Ctx { kind, p, lay, s, n: n as f32 };
    let w = n as usize;
    let mut out = vec![Field::default(); w * w];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, f) in row.iter_mut().enumerate() {
            *f = tile(&ctx, x as i32, y as i32);
        }
    });
    out
}

fn tile(c: &Ctx, x: i32, y: i32) -> Field {
    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
    let n = c.n;
    let s = c.s;
    let de = p.x.min(p.y).min(n - p.x).min(n - p.y);
    let ds = c.lay.starts.iter().map(|q| q.distance(p)).fold(f32::INFINITY, f32::min);
    let wp = s.warp.warp(p, 60.0, 18.0);
    let detail = s.detail.fbm(p, 6.0, 2);
    let mut zone = false;
    let mut moist_bonus = 0.0f32;

    let mut elev = match c.kind {
        MapKind::Continental => {
            // coastline on a warped edge distance: bays, capes and offshore isles
            let cw = c.lay.coast_w;
            let q = s.coast.warp(p, 45.0, cw * 0.7);
            let dew = q.x.min(q.y).min(n - q.x).min(n - q.y);
            // deep bays and capes away from the starts; a steady coast ~12–20 tiles from each start
            let wild = smoothstep(26.0, 55.0, ds);
            let amp = 0.3 + 1.2 * wild;
            let local = cw * (1.0 + amp * s.coast.fbm(p, 70.0, 3) + 0.2 * s.coast.fbm(p, 10.0, 2));
            let local = local.clamp(3.0, cw + 1.0 + wild * cw * 2.0);
            let coast = ((dew - local) * 0.06).min((de - 3.0) * 0.1);
            let lake = smoothstep(0.5, 0.7, s.lake.fbm(wp, 22.0, 3));
            let interior = 0.35 + 0.4 * s.elev.fbm(wp, n * 0.3, 4) - lake * 0.9;
            coast.min(interior)
        }
        MapKind::Highlands => {
            let tarn = smoothstep(0.55, 0.72, s.lake.fbm(p, 16.0, 3));
            0.45 + 0.3 * s.elev.fbm(wp, 45.0, 4) - tarn * 0.9
        }
        MapKind::Islands | MapKind::Archipelago => {
            let archi = c.kind == MapKind::Archipelago;
            let shape = s.shape.fbm(p, if archi { 9.0 } else { 18.0 }, 3);
            // warped distances (warp proportional to island size) give bays,
            // capes and lobes instead of discs
            let wv = s.shape.warp(p, if archi { 12.0 } else { 26.0 }, 1.0) - p;
            let mut e: f32 = if archi { -0.45 + 0.2 * s.lake.fbm(p, 30.0, 3) } else { -0.7 };
            for b in &c.lay.islands {
                let d0 = b.c.distance(p);
                if d0 > b.r * 2.0 + 4.0 {
                    continue;
                }
                let d = b.c.distance(p + wv * (b.r * 0.45));
                let rr = b.r * (0.82 + 0.4 * shape);
                let mut v = (1.0 - d / rr) * 1.1;
                if d0 < b.core {
                    v = v.max(0.3);
                }
                e = e.max(v);
            }
            // starts' Voronoi cells are separated by a zone of open water where needed
            if c.lay.starts.len() >= 2 {
                let (mut d1, mut d2) = (f32::INFINITY, f32::INFINITY);
                for q in &c.lay.starts {
                    let d = q.distance(p);
                    if d < d1 {
                        d2 = d1;
                        d1 = d;
                    } else if d < d2 {
                        d2 = d;
                    }
                }
                zone = d2 - d1 < c.lay.gap;
            }
            e.min((de - 6.0) * 0.1)
        }
        MapKind::Lakes => {
            let mut e = 0.45 + 0.25 * s.elev.fbm(wp, 40.0, 4);
            let shape = s.shape.fbm(p, 12.0, 3);
            let lp = s.warp.warp(p, 30.0, 6.0);
            for b in &c.lay.lakes {
                let d = b.c.distance(lp);
                if d > b.r * 1.6 + 2.0 {
                    continue;
                }
                let rr = b.r * (0.8 + 0.35 * shape);
                e = e.min((d / rr - 1.0) * 1.2);
                if d < b.core {
                    e = e.min(-0.5);
                }
            }
            e
        }
        MapKind::Steppe => {
            let pond = smoothstep(0.62, 0.75, s.lake.fbm(p, 14.0, 3));
            0.4 + 0.3 * s.elev.fbm(wp, 50.0, 4) - pond * 0.9
        }
        MapKind::Desert => {
            let mut e = 0.4 + 0.25 * s.elev.fbm(wp, 50.0, 4);
            let shape = s.shape.fbm(p, 6.0, 2);
            for b in &c.lay.lakes {
                let d = b.c.distance(p);
                if d > b.r + 12.0 {
                    continue;
                }
                let rr = b.r * (0.9 + 0.2 * shape);
                e = e.min((d / rr - 1.0) * 0.6);
                moist_bonus = moist_bonus.max(0.75 * (1.0 - smoothstep(b.r + 1.0, b.r + 8.0, d)));
            }
            e
        }
        MapKind::Tundra => {
            let lake = smoothstep(0.5, 0.66, s.lake.fbm(wp, 20.0, 3));
            0.4 + 0.3 * s.elev.fbm(wp, 45.0, 4) - lake * 0.9
        }
        MapKind::Peninsula => {
            let cp = s.warp.warp(p, 50.0, 15.0);
            let (mut d1, mut d2) = (f32::INFINITY, f32::INFINITY);
            for q in &c.lay.sites {
                let d = q.distance(cp);
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                } else if d < d2 {
                    d2 = d;
                }
            }
            let bw = c.lay.gap * (0.5 + 1.0 * s.coast.fbm01(p, 30.0, 3));
            let cell = if d2.is_finite() { (d2 - d1 - bw) * 0.08 } else { 1.0 };
            let local = c.lay.coast_w * (1.0 + 0.5 * s.coast.fbm(p + Vec2::splat(300.0), 26.0, 3));
            let edge = (de - local) * 0.06;
            let interior = 0.35 + 0.3 * s.elev.fbm(wp, 50.0, 4);
            let mut e = cell.min(edge).min(interior);
            for &(a, b, hw) in &c.lay.bridges {
                if seg_dist(p, a, b) < hw * (0.85 + 0.3 * detail) {
                    e = e.max(0.12);
                }
            }
            e
        }
        MapKind::Rivers => 0.45 + 0.25 * s.elev.fbm(wp, 45.0, 4),
    };
    // land around every start
    if ds < 14.0 {
        elev = elev.max(0.25 * (1.0 - smoothstep(11.0, 14.0, ds)));
    }

    // climate is needed everywhere (water may be turned into land later)
    let moist = c.p.moist.0 + c.p.moist.1 * s.moist.fbm(p, 70.0, 3) + moist_bonus;
    let temp = c.p.temp.0 + c.p.temp.1 * (p.y / n - 0.5) + 0.08 * s.temp.fbm(p, 50.0, 2);
    // relief and vegetation only matter on (or right next to) land
    if elev < -0.15 {
        return Field { elev, ridge: 0.0, moist, temp, forest: -1.0, marsh: -1.0, detail, zone };
    }
    let mut ridge = s.ridge.ridged(wp, c.p.ridge_scale, 4);
    if c.p.range_mask > 0.0 {
        let mask = smoothstep(-0.25, 0.35, s.range.fbm(p, n * 0.35, 2));
        ridge *= 1.0 - c.p.range_mask + c.p.range_mask * mask;
    }
    if c.kind == MapKind::Highlands {
        ridge *= 1.0 - 0.45 * smoothstep(0.25, 0.55, s.pass.fbm(p, 24.0, 3));
    }
    ridge *= smoothstep(9.0, 17.0, ds);
    let forest = s.forest.fbm(p, c.p.forest_scale, 4) + 0.2 * detail;
    let marsh = s.marsh.fbm(p, 11.0, 3);
    Field { elev, ridge, moist, temp, forest, marsh, detail, zone }
}
