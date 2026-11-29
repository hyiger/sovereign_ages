//! Discrete terrain from the continuous fields, cleanup of slivers and
//! mountain-locked pockets, land connectivity, and render heights.

use super::grid::{self, bfs_dist, N4, N8};
use super::kinds::biome;
use super::noise::{lerp, smoothstep};
use super::Gen;
use crate::defs::DepositKind;
use crate::map::{Map, MapKind, Terrain};
use glam::Vec2;
use rayon::prelude::*;

/// Value at fraction `q` (0..1) of a list (order statistic; deterministic).
fn quantile(mut v: Vec<f32>, q: f32) -> f32 {
    if v.is_empty() {
        return 1.0;
    }
    let k = ((v.len() as f32 * q) as usize).min(v.len() - 1);
    let (_, x, _) = v.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
    *x
}

#[inline]
pub fn is_border(n: i32, x: i32, y: i32) -> bool {
    x < 2 || y < 2 || x >= n - 2 || y >= n - 2
}

/// Natural flat land for a tile from its climate.
pub fn natural_land(g: &Gen, i: usize) -> Terrain {
    let f = &g.f[i];
    biome(f.temp, f.moist)
}

pub fn set_land(g: &mut Gen, i: usize, t: Terrain) {
    let tile = &mut g.map.tiles[i];
    tile.terrain = t;
    if matches!(tile.deposit, Some(DepositKind::Fish) | Some(DepositKind::Oil)) {
        tile.deposit = None;
    }
    if t == Terrain::Mountain || t == Terrain::Sand {
        tile.forest = 0;
    }
}

pub fn set_water(g: &mut Gen, i: usize, t: Terrain) {
    let tile = &mut g.map.tiles[i];
    tile.terrain = t;
    tile.forest = 0;
    if tile.deposit != Some(DepositKind::Fish) {
        tile.deposit = None;
    }
}

fn rasterize_rivers(g: &Gen) -> Vec<u8> {
    let n = g.n;
    let mut mask = vec![0u8; (n * n) as usize];
    let stamp = |mask: &mut Vec<u8>, c: Vec2, r: f32, val: u8, only: Option<u8>| {
        let x0 = ((c.x - r).floor() as i32).max(0);
        let y0 = ((c.y - r).floor() as i32).max(0);
        let x1 = ((c.x + r).ceil() as i32).min(n - 1);
        let y1 = ((c.y + r).ceil() as i32).min(n - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if grid::tile_dist(c, x, y) <= r {
                    let i = (y * n + x) as usize;
                    if only.is_none_or(|o| mask[i] == o) {
                        mask[i] = val;
                    }
                }
            }
        }
    };
    for r in &g.lay.rivers {
        for (k, p) in r.pts.iter().enumerate() {
            stamp(&mut mask, *p, r.radius[k], 1, None);
        }
    }
    for r in &g.lay.rivers {
        for &k in &r.fords {
            stamp(&mut mask, r.pts[k], r.radius[k] + 1.2, 2, Some(1));
        }
    }
    mask
}

/// Fields → terrain and forests.
pub fn terrain(g: &mut Gen) {
    let n = g.n;
    let nn = (n * n) as usize;
    let water_border = g.p.traits.water_border;
    g.river = rasterize_rivers(g);
    let mut water: Vec<bool> = (0..nn).map(|i| g.river[i] == 1 || (g.f[i].elev <= 0.0 && g.river[i] != 2)).collect();
    for y in 0..n {
        for x in 0..n {
            if is_border(n, x, y) {
                water[(y * n + x) as usize] = water_border;
            }
        }
    }
    if g.p.traits.separated {
        separate_mask(g, &mut water);
    }
    // remove specks: tiny islets and one-tile puddles
    {
        let (ll, ls) = grid::label(n, n, |i| !water[i], true);
        let (wl, ws) = grid::label(n, n, |i| water[i], false);
        for i in 0..nn {
            if !water[i] && ls[ll[i] as usize] < 6 {
                water[i] = true;
            } else if water[i] && ws[wl[i] as usize] < 5 && !g.f[i].zone && g.river[i] == 0 {
                water[i] = false;
            }
        }
    }
    let dl = bfs_dist(n, n, |i| !water[i], 64);
    let dw = bfs_dist(n, n, |i| water[i], 64);
    let dsea = bfs_dist(n, n, |i| water[i] && g.river[i] == 0, 64);
    let wet = g.p.wet_near_water;
    for (f, &d) in g.f.iter_mut().zip(&dw) {
        f.moist += wet * (1.0 - smoothstep(0.0, 8.0, d as f32));
    }
    let land_ridges: Vec<f32> = (0..nn).filter(|&i| !water[i]).map(|i| g.f[i].ridge).collect();
    let mt = quantile(land_ridges.clone(), 1.0 - g.p.mountain_frac).max(0.05);
    let ht = quantile(land_ridges, 1.0 - g.p.mountain_frac - g.p.hill_frac).clamp(0.03, mt);
    g.mt = mt;
    g.ht = ht;
    let shoal = match g.kind {
        MapKind::Archipelago => -0.3,
        MapKind::Islands => -0.15,
        _ => -0.12,
    };
    let p = g.p;
    let kind = g.kind;
    let f = &g.f;
    let river = &g.river;
    g.map.tiles.par_chunks_mut(n as usize).enumerate().for_each(|(y, row)| {
        for (x, t) in row.iter_mut().enumerate() {
            let i = y * n as usize + x;
            let fi = &f[i];
            t.forest = 0;
            t.deposit = None;
            t.terrain = if water[i] {
                if river[i] == 1 || dl[i] <= p.shallow_w || fi.elev > shoal {
                    Terrain::ShallowWater
                } else {
                    Terrain::DeepWater
                }
            } else if river[i] == 2 {
                Terrain::Sand
            } else if fi.ridge >= mt {
                Terrain::Mountain
            } else if fi.ridge >= ht {
                Terrain::Hills
            } else {
                let d01 = fi.detail * 0.5 + 0.5;
                let beach = p.beach > 0.0 && dsea[i] <= 2 && d01 < p.beach * if dsea[i] <= 1 { 1.0 } else { 0.45 } && fi.elev < 0.35;
                let marsh = p.marsh > 0.0
                    && (dw[i] as f32) <= 1.0 + 3.0 * p.marsh
                    && fi.moist > 0.45 - 0.2 * p.marsh
                    && fi.marsh > 0.5 - 0.6 * p.marsh;
                if beach {
                    Terrain::Sand
                } else if marsh {
                    Terrain::Marsh
                } else {
                    let b = biome(fi.temp, fi.moist);
                    if kind == MapKind::Desert && b == Terrain::Desert && fi.marsh > 0.2 {
                        Terrain::Sand
                    } else {
                        b
                    }
                }
            };
        }
    });
    forests(g);
    border(g);
}

fn forest_eligible(kind: MapKind, t: Terrain) -> bool {
    match t {
        Terrain::Grass | Terrain::Plains => true,
        Terrain::Tundra | Terrain::Snow | Terrain::Hills | Terrain::Marsh => kind != MapKind::Desert,
        _ => false,
    }
}

fn forest_score(g: &Gen, i: usize, t: Terrain) -> f32 {
    let f = &g.f[i];
    f.forest
        + 0.5 * (f.moist - 0.5)
        - match t {
            Terrain::Snow => 0.25,
            Terrain::Hills => 0.1,
            Terrain::Marsh => 0.15,
            _ => 0.0,
        }
}

fn forests(g: &mut Gen) {
    let nn = g.map.tiles.len();
    let kind = g.kind;
    let scores: Vec<f32> = (0..nn)
        .filter(|&i| forest_eligible(kind, g.map.tiles[i].terrain))
        .map(|i| forest_score(g, i, g.map.tiles[i].terrain))
        .collect();
    let thr = quantile(scores, 1.0 - g.p.forest_frac);
    for i in 0..nn {
        let t = g.map.tiles[i].terrain;
        if !forest_eligible(kind, t) {
            continue;
        }
        let s = forest_score(g, i, t);
        if s > thr {
            let mut max = g.p.forest_max;
            if matches!(t, Terrain::Snow | Terrain::Marsh) {
                max = max.min(2);
            }
            let d = 1 + ((s - thr) / 0.09) as i32;
            g.map.tiles[i].forest = d.clamp(1, max as i32) as u8;
        }
    }
}

/// 2-tile border of the kind's base terrain.
pub fn border(g: &mut Gen) {
    let n = g.n;
    let base = g.p.traits.base;
    for y in 0..n {
        for x in 0..n {
            if is_border(n, x, y) {
                let t = g.map.tile_mut(x, y);
                t.terrain = base;
                t.forest = 0;
                t.deposit = None;
            }
        }
    }
}

fn is_water(map: &Map, i: usize) -> bool {
    map.tiles[i].terrain.is_water()
}

/// Kinds where every sizeable land area must be reachable by land.
fn full_connectivity(kind: MapKind) -> bool {
    matches!(kind, MapKind::Highlands | MapKind::Steppe | MapKind::Desert | MapKind::Tundra | MapKind::Rivers | MapKind::Lakes)
}

const POCKET_FILL: u32 = 30;

/// Remove mountain-locked pockets and connect land as the kind requires.
pub fn cleanup(g: &mut Gen) {
    fix_pockets(g);
    if g.p.traits.land_connected {
        connect_starts(g);
        if full_connectivity(g.kind) {
            connect_all(g);
        }
    }
    fix_shallow(g);
}

/// Inside each landmass (non-water area), passable regions cut off by
/// mountains are filled (small) or joined by a carved pass (large).
pub fn fix_pockets(g: &mut Gen) {
    let n = g.n;
    for _ in 0..16 {
        let (lm, lm_sizes) = grid::label(n, n, |i| !is_water(&g.map, i), false);
        let (pl, pl_sizes) = grid::land_labels(&g.map);
        // main passable component of each landmass: the one holding a start, else the largest
        let mut main = vec![u32::MAX; lm_sizes.len()];
        let mut fixed = vec![false; lm_sizes.len()];
        for s in &g.lay.starts {
            let t = Map::tile_of(*s);
            if g.map.in_bounds(t.x, t.y) {
                let i = g.map.idx(t.x, t.y);
                if pl[i] != grid::NONE && main[lm[i] as usize] == u32::MAX {
                    main[lm[i] as usize] = pl[i];
                    fixed[lm[i] as usize] = true;
                }
            }
        }
        for i in 0..pl.len() {
            if pl[i] == grid::NONE {
                continue;
            }
            let l = lm[i] as usize;
            if fixed[l] {
                continue;
            }
            let m = &mut main[l];
            if *m == u32::MAX || pl_sizes[pl[i] as usize] > pl_sizes[*m as usize] {
                *m = pl[i];
            }
        }
        // every offending component, in scan order
        let mut seen = vec![false; pl_sizes.len()];
        let mut targets = Vec::new();
        for i in 0..pl.len() {
            let c = pl[i];
            if c != grid::NONE && !seen[c as usize] && main[lm[i] as usize] != c {
                seen[c as usize] = true;
                targets.push((c, main[lm[i] as usize]));
            }
        }
        if targets.is_empty() {
            return;
        }
        let fill: Vec<u32> = targets.iter().filter(|t| pl_sizes[t.0 as usize] < POCKET_FILL).map(|t| t.0).collect();
        let mut fill_mask = vec![false; pl_sizes.len()];
        for c in fill {
            fill_mask[c as usize] = true;
        }
        for &(c, m) in targets.iter().filter(|t| pl_sizes[t.0 as usize] >= POCKET_FILL) {
            let path = grid::least_cost_path(
                n,
                n,
                |i| pl[i] == c,
                |i| pl[i] == m,
                |i| match g.map.tiles[i].terrain {
                    Terrain::Mountain => Some(4),
                    t if t.is_water() => None,
                    _ => Some(1),
                },
            );
            match path {
                Some(path) => carve(g, &path),
                None => fill_mask[c as usize] = true,
            }
        }
        for i in 0..pl.len() {
            if pl[i] != grid::NONE && fill_mask[pl[i] as usize] {
                set_land(g, i, Terrain::Mountain);
                g.map.tiles[i].deposit = None;
            }
        }
    }
}

fn crossing_cost(map: &Map, i: usize) -> Option<u32> {
    let n = map.w as i32;
    if map.tiles[i].terrain.is_water() && is_border(n, i as i32 % n, i as i32 / n) {
        // never fill in the sea border of water-border kinds
        return None;
    }
    Some(match map.tiles[i].terrain {
        Terrain::Mountain => 4,
        Terrain::ShallowWater => 3,
        Terrain::DeepWater => 8,
        _ => 1,
    })
}

/// Make every tile on a path land-passable, three tiles wide where it crosses
/// water or mountains (mountains become hills, water becomes sand).
pub fn carve(g: &mut Gen, path: &[usize]) {
    let n = g.n;
    let mut todo = Vec::new();
    for &i in path {
        let t = g.map.tiles[i].terrain;
        if t.land_passable() {
            continue;
        }
        todo.push(i);
        let x = i as i32 % n;
        let y = i as i32 / n;
        for (dx, dy) in N4 {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= n || ny >= n {
                continue;
            }
            let j = (ny * n + nx) as usize;
            let tj = g.map.tiles[j].terrain;
            if tj == t && !g.f[j].zone && !is_border(n, nx, ny) {
                todo.push(j);
            }
        }
    }
    for i in todo {
        let t = g.map.tiles[i].terrain;
        if t == Terrain::Mountain {
            set_land(g, i, Terrain::Hills);
        } else if t.is_water() {
            set_land(g, i, Terrain::Sand);
        }
    }
}

/// Join the land component of every start to that of start 0. Returns true if anything changed.
pub fn connect_starts(g: &mut Gen) -> bool {
    let n = g.n;
    let mut changed = false;
    for _ in 0..32 {
        let (pl, _) = grid::land_labels(&g.map);
        let comp = |s: Vec2| {
            let t = Map::tile_of(s);
            pl[(t.y * n + t.x) as usize]
        };
        let Some(&s0) = g.lay.starts.first() else { return changed };
        let c0 = comp(s0);
        let Some(&si) = g.lay.starts.iter().find(|&&s| comp(s) != c0) else { return changed };
        let ci = comp(si);
        let path = grid::least_cost_path(n, n, |i| pl[i] == ci && ci != grid::NONE, |i| pl[i] == c0, |i| crossing_cost(&g.map, i));
        let Some(path) = path else { return changed };
        carve(g, &path);
        changed = true;
    }
    changed
}

/// Join every land component of at least `POCKET_FILL` tiles to the main one.
fn connect_all(g: &mut Gen) {
    let n = g.n;
    for _ in 0..64 {
        let (pl, sizes) = grid::land_labels(&g.map);
        let main = match g.lay.starts.first() {
            Some(s) => {
                let t = Map::tile_of(*s);
                pl[(t.y * n + t.x) as usize]
            }
            None => (0..sizes.len()).max_by_key(|&c| (sizes[c], std::cmp::Reverse(c))).map(|c| c as u32).unwrap_or(grid::NONE),
        };
        if main == grid::NONE {
            return;
        }
        let Some(c) = (0..pl.len()).map(|i| pl[i]).find(|&c| c != grid::NONE && c != main && sizes[c as usize] >= POCKET_FILL) else {
            return;
        };
        let Some(path) = grid::least_cost_path(n, n, |i| pl[i] == c, |i| pl[i] == main, |i| crossing_cost(&g.map, i)) else { return };
        carve(g, &path);
    }
}

/// Deep water next to land becomes shallow (a coast always has a shallow shelf).
pub fn fix_shallow(g: &mut Gen) {
    let n = g.n;
    let mut change = Vec::new();
    for y in 0..n {
        for x in 0..n {
            if g.map.tile(x, y).terrain != Terrain::DeepWater || is_border(n, x, y) {
                continue;
            }
            let near_land = N8.iter().any(|&(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                g.map.in_bounds(nx, ny) && !g.map.tile(nx, ny).terrain.is_water()
            });
            if near_land {
                change.push(g.map.idx(x, y));
            }
        }
    }
    for i in change {
        g.map.tiles[i].terrain = Terrain::ShallowWater;
    }
}

/// Land components (8-connected, as a corner-cutting unit sees them) that
/// hold two or more starts. Returns a per-label flag, or `None` if there are none.
fn shared_components(g: &Gen, labels: &[u32], count: usize) -> Option<Vec<bool>> {
    let n = g.n;
    let comps: Vec<u32> = g
        .lay
        .starts
        .iter()
        .map(|s| {
            let t = Map::tile_of(*s);
            labels[(t.y * n + t.x) as usize]
        })
        .collect();
    let mut shared = vec![false; count];
    let mut any = false;
    for i in 0..comps.len() {
        for j in i + 1..comps.len() {
            if comps[i] == comps[j] && comps[i] != grid::NONE {
                shared[comps[i] as usize] = true;
                any = true;
            }
        }
    }
    any.then_some(shared)
}

/// Island kinds: cut land in the separation zone wherever it joins two starts
/// (on the water mask, before terrain is classified).
fn separate_mask(g: &Gen, water: &mut [bool]) {
    let n = g.n;
    for _ in 0..8 {
        let (ll, ls) = grid::label(n, n, |i| !water[i], true);
        let Some(shared) = shared_components(g, &ll, ls.len()) else { return };
        for i in 0..water.len() {
            if !water[i] && g.f[i].zone && shared[ll[i] as usize] {
                water[i] = true;
            }
        }
    }
}

/// Island kinds: same cut on the finished map. Returns true if anything changed.
pub fn separate(g: &mut Gen) -> bool {
    let mut changed = false;
    for _ in 0..8 {
        let (ll, ls) = grid::land_labels_diag(&g.map);
        let Some(shared) = shared_components(g, &ll, ls.len()) else { return changed };
        for i in 0..g.map.tiles.len() {
            if ll[i] != grid::NONE && g.f[i].zone && shared[ll[i] as usize] {
                set_water(g, i, Terrain::ShallowWater);
                changed = true;
            }
        }
    }
    changed
}

/// Render heights: water below 0, gentle lowlands, hills, mountains up to ~6.
pub fn heights(g: &mut Gen) {
    let n = g.n;
    let nn = (n * n) as usize;
    let map = &g.map;
    let dl = bfs_dist(n, n, |i| !map.tiles[i].terrain.is_water(), 16);
    let dw = bfs_dist(n, n, |i| map.tiles[i].terrain.is_water(), 16);
    let (mt, ht) = (g.mt, g.ht);
    let f = &g.f;
    let raw: Vec<f32> = (0..nn)
        .into_par_iter()
        .map(|i| {
            let t = &map.tiles[i];
            let fi = &f[i];
            match t.terrain {
                Terrain::DeepWater => -0.55 - 0.1 * dl[i].min(10) as f32,
                Terrain::ShallowWater => -0.12 - 0.07 * dl[i].min(3) as f32,
                Terrain::Sand => 0.06 + 0.04 * dw[i].min(3) as f32,
                Terrain::Marsh => 0.05,
                Terrain::Mountain => 2.6 + 3.2 * ((fi.ridge - mt) / (1.0 - mt).max(0.01)).clamp(0.0, 1.0),
                Terrain::Hills => 0.9 + 1.2 * ((fi.ridge - ht) / (mt - ht).max(0.01)).clamp(0.0, 1.0),
                _ => 0.12 + 0.05 * dw[i].min(6) as f32 + 0.18 * fi.elev.clamp(0.0, 1.0) + 0.05 * fi.detail,
            }
        })
        .collect();
    let clamp_for = |t: Terrain, h: f32| match t {
        Terrain::DeepWater | Terrain::ShallowWater => h.min(-0.06),
        Terrain::Mountain => h.clamp(2.0, 6.0),
        Terrain::Hills => h.clamp(0.6, 2.4),
        _ => h.clamp(0.03, 2.0),
    };
    let mut h = raw;
    for _ in 0..2 {
        let src = &h;
        h = (0..nn)
            .into_par_iter()
            .map(|i| {
                let x = i as i32 % n;
                let y = i as i32 / n;
                let mut sum = src[i] * 2.0;
                let mut w = 2.0;
                for (dx, dy) in N8 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && ny >= 0 && nx < n && ny < n {
                        sum += src[(ny * n + nx) as usize];
                        w += 1.0;
                    }
                }
                clamp_for(map.tiles[i].terrain, sum / w)
            })
            .collect();
    }
    // flatten each town site around the footprint height
    for s in &g.lay.starts {
        let o = Map::footprint_origin(*s, (4, 4));
        let mut avg = 0.0;
        for t in Map::footprint_tiles(o, (4, 4)) {
            if g.map.in_bounds(t.x, t.y) {
                avg += h[g.map.idx(t.x, t.y)];
            }
        }
        avg /= 16.0;
        let (x0, y0, x1, y1) = grid::disc_bounds(&g.map, *s, 8.0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = grid::tile_dist(*s, x, y);
                let i = g.map.idx(x, y);
                let k = 1.0 - smoothstep(5.0, 8.0, d);
                h[i] = clamp_for(g.map.tiles[i].terrain, lerp(h[i], avg, k));
            }
        }
    }
    for (t, hv) in g.map.tiles.iter_mut().zip(h) {
        t.height = hv;
    }
}
