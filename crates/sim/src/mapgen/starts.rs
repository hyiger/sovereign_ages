//! Start-position guarantees. Every start gets a home site (city footprint and
//! farmland), a home grove, two ore veins, a rare resource and, on coastal
//! kinds, a coast with fish and a dock site. `check_with` measures them,
//! `secure` stamps them and repairs the terrain (deterministically) until
//! every check passes.

use super::deposits::{grow_vein, open_land};
use super::grid::{self, disc_bounds, tile_dist, N4, N8, NONE};
use super::kinds::traits;
use super::noise;
use super::post::{self, is_border, natural_land, set_land, set_water};
use super::{Gen, GeneratedMap};
use crate::defs::{Defs, DepositKind};
use crate::map::{Map, MapKind, Terrain};
use crate::rng::Rng;
use glam::{IVec2, Vec2};

/// Radius of the cleared, buildable town site around each start.
pub const TOWN_R: f32 = 9.5;
/// Farms must be within this distance (footprint centre to start).
pub const FARM_R: f32 = 9.0;
pub const MIN_FARMS: usize = 5;
pub const FOREST_R: (f32, f32) = (7.0, 16.0);
pub const MIN_FOREST: usize = 16;
pub const ORE_R: (f32, f32) = (8.0, 18.0);
pub const MIN_ORE: usize = 2;
pub const RARE_R: (f32, f32) = (12.0, 25.0);
pub const COAST_R: f32 = 22.0;
/// Fish must be within this many tiles (chessboard) of the start's coast.
pub const FISH_NEAR: i32 = 8;

const TAU: f32 = std::f32::consts::TAU;

/// What one start position offers (see `check_start`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartCheck {
    /// City footprint (and the 4×4 around the start) is buildable, forest- and deposit-free.
    pub footprint: bool,
    /// Non-overlapping 3×3 farm sites within `FARM_R` (counted up to 8).
    pub farm_spots: usize,
    /// Largest connected forest patch 7–16 tiles away (reachable by land).
    pub forest_patch: usize,
    /// Ore veins 8–18 tiles away with a valid 2×2 mine site.
    pub ore_veins: usize,
    /// Rare-resource tiles 12–25 tiles away.
    pub rares: usize,
    /// Shallow water within 22 tiles touching land reachable from the start.
    pub coast: bool,
    /// Fish within `FISH_NEAR` of that coast.
    pub fish: bool,
    /// A 3×3 buildable dock site touching water within 22 tiles.
    pub dock: bool,
}

impl StartCheck {
    pub fn problems(&self, need_rare: bool, need_coast: bool) -> Vec<String> {
        let mut v = Vec::new();
        if !self.footprint {
            v.push("city footprint not clear".to_string());
        }
        if self.farm_spots < MIN_FARMS {
            v.push(format!("only {} farm spots", self.farm_spots));
        }
        if self.forest_patch < MIN_FOREST {
            v.push(format!("forest patch only {} tiles", self.forest_patch));
        }
        if self.ore_veins < MIN_ORE {
            v.push(format!("only {} ore veins", self.ore_veins));
        }
        if need_rare && self.rares < 1 {
            v.push("no rare resource".to_string());
        }
        if need_coast {
            if !self.coast {
                v.push("no coast".to_string());
            }
            if !self.fish {
                v.push("no fish near the coast".to_string());
            }
            if !self.dock {
                v.push("no dock site".to_string());
            }
        }
        v
    }

    pub fn ok(&self, need_rare: bool, need_coast: bool) -> bool {
        self.problems(need_rare, need_coast).is_empty()
    }
}

pub fn city_footprint(defs: &Defs) -> (u8, u8) {
    defs.city_building().map(|b| defs.building(b).footprint).unwrap_or((4, 4))
}

/// Check one start on a finished map.
pub fn check_start(defs: &Defs, kind: MapKind, map: &Map, start: Vec2) -> StartCheck {
    let (labels, _) = grid::land_labels(map);
    check_with(map, &labels, start, city_footprint(defs), defs.rares.len(), traits(kind).needs_coast)
}

fn city_rects(s: Vec2, fp: (u8, u8)) -> [(IVec2, (u8, u8)); 2] {
    [(Map::footprint_origin(s, fp), fp), (Map::footprint_origin(s, (4, 4)), (4, 4))]
}

fn overlap(a: IVec2, sa: (u8, u8), b: IVec2, sb: (u8, u8)) -> bool {
    a.x < b.x + sb.0 as i32 && b.x < a.x + sa.0 as i32 && a.y < b.y + sb.1 as i32 && b.y < a.y + sa.1 as i32
}

fn clear_buildable(map: &Map, x: i32, y: i32) -> bool {
    if !map.in_bounds(x, y) {
        return false;
    }
    let t = map.tile(x, y);
    t.terrain.buildable() && t.forest == 0 && t.deposit.is_none()
}

fn comp_at(map: &Map, labels: &[u32], s: Vec2) -> u32 {
    let t = Map::tile_of(s);
    if map.in_bounds(t.x, t.y) {
        labels[map.idx(t.x, t.y)]
    } else {
        NONE
    }
}

/// 8-connected clusters of marked cells in a w×h local grid.
fn clusters(mark: &[bool], w: i32, h: i32) -> Vec<Vec<(i32, i32)>> {
    let mut seen = vec![false; mark.len()];
    let mut out = Vec::new();
    for start in 0..mark.len() {
        if !mark[start] || seen[start] {
            continue;
        }
        let mut cl = Vec::new();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            cl.push((x, y));
            for (dx, dy) in N8 {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                    let j = (ny * w + nx) as usize;
                    if mark[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(cl);
    }
    out
}

/// Tiles within [r0, r1] of `s` matching `pred`, as clusters in map coordinates.
fn ring_clusters(map: &Map, s: Vec2, r0: f32, r1: f32, pred: impl Fn(i32, i32) -> bool) -> Vec<Vec<IVec2>> {
    let (x0, y0, x1, y1) = disc_bounds(map, s, r1);
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    let mut mark = vec![false; (w * h).max(0) as usize];
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = tile_dist(s, x, y);
            if d >= r0 && d <= r1 && pred(x, y) {
                mark[((y - y0) * w + (x - x0)) as usize] = true;
            }
        }
    }
    clusters(&mark, w, h).into_iter().map(|c| c.into_iter().map(|(x, y)| IVec2::new(x + x0, y + y0)).collect()).collect()
}

fn mine_spot(map: &Map, t: IVec2) -> bool {
    [(t.x - 1, t.y - 1), (t.x, t.y - 1), (t.x - 1, t.y), (t.x, t.y)].iter().any(|&(ox, oy)| {
        Map::footprint_tiles(IVec2::new(ox, oy), (2, 2)).all(|q| {
            map.in_bounds(q.x, q.y) && {
                let tile = map.tile(q.x, q.y);
                tile.terrain.buildable() && tile.forest == 0 && matches!(tile.deposit, None | Some(DepositKind::Ore))
            }
        })
    })
}

fn farm_spots(map: &Map, inc: &impl Fn(i32, i32) -> bool, s: Vec2, rects: &[(IVec2, (u8, u8))]) -> usize {
    let mut cands: Vec<(f32, i32, i32)> = Vec::new();
    let x0 = (s.x - FARM_R - 1.5).floor() as i32;
    let x1 = (s.x + FARM_R - 1.5).ceil() as i32;
    let y0 = (s.y - FARM_R - 1.5).floor() as i32;
    let y1 = (s.y + FARM_R - 1.5).ceil() as i32;
    for oy in y0..=y1 {
        for ox in x0..=x1 {
            let d = Vec2::new(ox as f32 + 1.5, oy as f32 + 1.5).distance(s);
            if d <= FARM_R {
                cands.push((d, oy, ox));
            }
        }
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut chosen: Vec<IVec2> = Vec::new();
    for (_, oy, ox) in cands {
        let o = IVec2::new(ox, oy);
        if chosen.iter().any(|q| overlap(*q, (3, 3), o, (3, 3))) || rects.iter().any(|&(ro, rs)| overlap(o, (3, 3), ro, rs)) {
            continue;
        }
        if Map::footprint_tiles(o, (3, 3)).all(|t| clear_buildable(map, t.x, t.y) && inc(t.x, t.y)) {
            chosen.push(o);
            if chosen.len() >= 8 {
                break;
            }
        }
    }
    chosen.len()
}

/// Shallow water within `COAST_R` that touches start-reachable land, nearest first.
fn coast_tiles(map: &Map, inc: &impl Fn(i32, i32) -> bool, s: Vec2) -> Vec<IVec2> {
    let (x0, y0, x1, y1) = disc_bounds(map, s, COAST_R);
    let mut out: Vec<(f32, IVec2)> = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            if map.tile(x, y).terrain != Terrain::ShallowWater {
                continue;
            }
            let d = tile_dist(s, x, y);
            if d > COAST_R {
                continue;
            }
            if N4.iter().any(|&(dx, dy)| inc(x + dx, y + dy)) {
                out.push((d, IVec2::new(x, y)));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.y.cmp(&b.1.y)).then(a.1.x.cmp(&b.1.x)));
    out.into_iter().map(|e| e.1).collect()
}

fn fish_near(map: &Map, coast: &[IVec2], s: Vec2) -> bool {
    let (x0, y0, x1, y1) = disc_bounds(map, s, COAST_R + FISH_NEAR as f32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let t = map.tile(x, y);
            if t.deposit == Some(DepositKind::Fish)
                && t.terrain.is_water()
                && coast.iter().any(|c| (c.x - x).abs() <= FISH_NEAR && (c.y - y).abs() <= FISH_NEAR)
            {
                return true;
            }
        }
    }
    false
}

fn dock_spot(map: &Map, inc: &impl Fn(i32, i32) -> bool, s: Vec2) -> Option<IVec2> {
    let (x0, y0, x1, y1) = disc_bounds(map, s, COAST_R);
    for oy in y0..=y1 {
        for ox in x0..=x1 {
            let o = IVec2::new(ox, oy);
            if Map::footprint_center(o, (3, 3)).distance(s) > COAST_R {
                continue;
            }
            if !Map::footprint_tiles(o, (3, 3)).all(|t| clear_buildable(map, t.x, t.y) && inc(t.x, t.y)) {
                continue;
            }
            let touches = (0..3).any(|k| {
                let w = |x: i32, y: i32| map.in_bounds(x, y) && map.tile(x, y).terrain.is_water();
                w(ox - 1, oy + k) || w(ox + 3, oy + k) || w(ox + k, oy - 1) || w(ox + k, oy + 3)
            });
            if touches {
                return Some(o);
            }
        }
    }
    None
}

pub(super) fn check_with(map: &Map, labels: &[u32], s: Vec2, fp: (u8, u8), rares: usize, coast: bool) -> StartCheck {
    let mut c = StartCheck::default();
    let comp = comp_at(map, labels, s);
    if comp == NONE {
        return c;
    }
    let rects = city_rects(s, fp);
    c.footprint = rects.iter().all(|&(o, sz)| Map::footprint_tiles(o, sz).all(|t| clear_buildable(map, t.x, t.y)));
    let inc = |x: i32, y: i32| map.in_bounds(x, y) && labels[map.idx(x, y)] == comp;
    c.farm_spots = farm_spots(map, &inc, s, &rects);
    c.forest_patch = ring_clusters(map, s, FOREST_R.0, FOREST_R.1, |x, y| map.tile(x, y).forest > 0 && inc(x, y))
        .iter()
        .map(|c| c.len())
        .max()
        .unwrap_or(0);
    c.ore_veins = ring_clusters(map, s, ORE_R.0, ORE_R.1, |x, y| map.tile(x, y).deposit == Some(DepositKind::Ore) && inc(x, y))
        .iter()
        .filter(|cl| cl.iter().any(|t| mine_spot(map, *t)))
        .count();
    for t in grid::annulus(map, s, RARE_R.0, RARE_R.1) {
        if let Some(DepositKind::Rare(k)) = map.tile(t.x, t.y).deposit {
            if (k as usize) < rares && map.tile(t.x, t.y).terrain.land_passable() && inc(t.x, t.y) {
                c.rares += 1;
            }
        }
    }
    if coast {
        let w = coast_tiles(map, &inc, s);
        c.coast = !w.is_empty();
        c.fish = c.coast && fish_near(map, &w, s);
        c.dock = dock_spot(map, &inc, s).is_some();
    }
    c
}

// ---------------------------------------------------------------------------
// Stamping and repair
// ---------------------------------------------------------------------------

/// Graded penalty for directions close to ones already used by this start.
fn penalty(avoid: &[Vec2], d: Vec2, cos_thr: f32) -> f32 {
    avoid.iter().map(|a| (a.dot(d) - cos_thr).max(0.0) * 60.0).sum()
}

fn directions(rng: &mut Rng) -> Vec<Vec2> {
    let a0 = rng.range_f32(0.0, TAU);
    (0..16).map(|k| noise::dir(a0 + k as f32 * TAU / 16.0)).collect()
}

fn convertible(g: &Gen, x: i32, y: i32) -> bool {
    g.map.in_bounds(x, y) && !is_border(g.n, x, y) && !g.f[g.map.idx(x, y)].zone
}

/// Make a 4-connected two-tile-wide strip of passable land from `s + d*from` to `s + d*to`.
fn ray(g: &mut Gen, s: Vec2, d: Vec2, from: f32, to: f32) {
    let mut t = from;
    while t <= to {
        let p = s + d * t;
        let x0 = (p.x - 0.5).floor() as i32;
        let y0 = (p.y - 0.5).floor() as i32;
        for (x, y) in [(x0, y0), (x0 + 1, y0), (x0, y0 + 1), (x0 + 1, y0 + 1)] {
            if convertible(g, x, y) && !g.map.tile(x, y).terrain.land_passable() {
                let i = g.map.idx(x, y);
                set_land(g, i, natural_land(g, i));
            }
        }
        t += 0.5;
    }
}

/// Clear the town site: buildable flat land, no forest or deposits.
fn town(g: &mut Gen, i: usize) {
    let s = g.lay.starts[i];
    let (x0, y0, x1, y1) = disc_bounds(&g.map, s, 12.5);
    for y in y0..=y1 {
        for x in x0..=x1 {
            if !convertible(g, x, y) {
                continue;
            }
            let d = tile_dist(s, x, y);
            let idx = g.map.idx(x, y);
            if d <= TOWN_R {
                let t = g.map.tiles[idx].terrain;
                if !t.buildable() || t == Terrain::Hills {
                    set_land(g, idx, natural_land(g, idx));
                }
                let tile = &mut g.map.tiles[idx];
                tile.forest = 0;
                tile.deposit = None;
            } else if d <= 12.5 && g.map.tiles[idx].terrain == Terrain::Mountain {
                set_land(g, idx, Terrain::Hills);
            }
        }
    }
}

const GROVE_R: (f32, f32) = (9.0, 15.5);

fn grove_tiles(g: &Gen, s: Vec2, c: Vec2, rad: f32) -> Vec<(IVec2, f32)> {
    let (x0, y0, x1, y1) = disc_bounds(&g.map, c, rad);
    let mut v = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dc = tile_dist(c, x, y);
            let ds = tile_dist(s, x, y);
            if dc <= rad && ds >= GROVE_R.0 && ds <= GROVE_R.1 {
                v.push((IVec2::new(x, y), dc));
            }
        }
    }
    v
}

/// Plant the home grove (≥ 16 forest tiles 9–15.5 tiles from the start). Returns its direction.
fn grove(g: &mut Gen, i: usize, labels: &[u32], rng: &mut Rng, avoid: &[Vec2], force: bool) -> Vec2 {
    let s = g.lay.starts[i];
    let comp = comp_at(&g.map, labels, s);
    let pref = g.lay.grove_dir[i];
    let (dist, rad) = if pref.is_some() { (13.0, 5.6) } else { (12.2, 3.4) };
    let dirs = match pref {
        Some(d) if !force => vec![d],
        _ => directions(rng),
    };
    let ok = |g: &Gen, t: IVec2| {
        convertible(g, t.x, t.y) && {
            let idx = g.map.idx(t.x, t.y);
            let tile = &g.map.tiles[idx];
            labels[idx] == comp && tile.terrain.land_passable() && tile.deposit.is_none()
        }
    };
    let mut best = (f32::NEG_INFINITY, dirs[0]);
    for &d in &dirs {
        let c = s + d * dist;
        let mut score = 0.0;
        for (t, _) in grove_tiles(g, s, c, rad) {
            if ok(g, t) {
                score += 1.0;
                if g.map.tile(t.x, t.y).forest > 0 {
                    score += 0.5;
                }
            }
        }
        score -= penalty(avoid, d, 0.5);
        if score > best.0 {
            best = (score, d);
        }
    }
    let d = best.1;
    let c = s + d * dist;
    let tiles = grove_tiles(g, s, c, rad);
    if force {
        ray(g, s, d, TOWN_R, dist);
        for &(t, _) in &tiles {
            if convertible(g, t.x, t.y) && !g.map.tile(t.x, t.y).terrain.land_passable() {
                let idx = g.map.idx(t.x, t.y);
                set_land(g, idx, natural_land(g, idx));
            }
        }
    }
    for (t, dc) in tiles {
        let valid = if force {
            convertible(g, t.x, t.y) && {
                let tile = g.map.tile(t.x, t.y);
                tile.terrain.land_passable() && tile.deposit.is_none()
            }
        } else {
            ok(g, t)
        };
        if !valid {
            continue;
        }
        let mut dens: u8 = if dc < rad * 0.45 {
            3
        } else if dc < rad * 0.8 {
            2
        } else {
            1
        };
        if dens > 1 && rng.chance(0.25) {
            dens -= 1;
        }
        let tile = g.map.tile_mut(t.x, t.y);
        if matches!(tile.terrain, Terrain::Snow | Terrain::Marsh | Terrain::Sand) {
            dens = dens.min(2);
        }
        tile.forest = tile.forest.max(dens);
    }
    d
}

/// Place one home ore vein 10.5–12.5 tiles out. Returns its direction.
fn vein(g: &mut Gen, i: usize, labels: &[u32], rng: &mut Rng, avoid: &[Vec2], force: bool) -> Option<Vec2> {
    let s = g.lay.starts[i];
    let comp = comp_at(&g.map, labels, s);
    let dist = rng.range_f32(10.5, 12.5);
    let ok = |g: &Gen, x: i32, y: i32| {
        convertible(g, x, y) && {
            let idx = g.map.idx(x, y);
            let tile = &g.map.tiles[idx];
            labels[idx] == comp && tile.terrain.buildable() && tile.deposit.is_none()
        }
    };
    let mut best: Option<(f32, Vec2)> = None;
    for d in directions(rng) {
        let t = Map::tile_of(s + d * dist);
        if !force && !ok(g, t.x, t.y) {
            continue;
        }
        let mut score = 0.0;
        for (dx, dy) in N8.iter().chain(std::iter::once(&(0, 0))) {
            if ok(g, t.x + dx, t.y + dy) {
                score += 1.0;
            }
        }
        score -= penalty(avoid, d, 0.42);
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, d));
        }
    }
    let (_, d) = best?;
    let t = Map::tile_of(s + d * dist);
    if !convertible(g, t.x, t.y) {
        return None;
    }
    if force {
        ray(g, s, d, TOWN_R, dist);
    }
    for (dx, dy) in N8.iter().chain(std::iter::once(&(0, 0))) {
        let (x, y) = (t.x + dx, t.y + dy);
        if !convertible(g, x, y) {
            continue;
        }
        let idx = g.map.idx(x, y);
        if force && !g.map.tiles[idx].terrain.buildable() {
            set_land(g, idx, natural_land(g, idx));
        }
        let tile = &mut g.map.tiles[idx];
        tile.forest = 0;
        if force && !matches!(tile.deposit, Some(DepositKind::Rare(_))) {
            tile.deposit = None;
        }
    }
    if !open_land(g, t.x, t.y) {
        return None;
    }
    let size = rng.range_i32(2, 4) as usize;
    grow_vein(g, rng, t.x, t.y, size);
    Some(d)
}

/// Place the home rare 13–20 tiles out. Returns its direction.
fn rare(g: &mut Gen, i: usize, labels: &[u32], rng: &mut Rng, avoid: &[Vec2], force: bool) -> Option<Vec2> {
    let kinds = g.defs.rares.len().min(256);
    if kinds == 0 {
        return None;
    }
    let s = g.lay.starts[i];
    let comp = comp_at(&g.map, labels, s);
    let all: Vec<IVec2> = grid::annulus(&g.map, s, 13.0, 20.0)
        .into_iter()
        .filter(|t| open_land(g, t.x, t.y) && labels[g.map.idx(t.x, t.y)] == comp)
        .collect();
    let away: Vec<IVec2> = all
        .iter()
        .copied()
        .filter(|t| {
            let d = (Map::center(*t) - s).normalize_or_zero();
            avoid.iter().all(|a| a.dot(d) < 0.766)
        })
        .collect();
    let pool = if away.is_empty() { &all } else { &away };
    let k = rng.below(kinds as u32) as u8;
    if let Some(&t) = rng.pick(pool) {
        g.map.tile_mut(t.x, t.y).deposit = Some(DepositKind::Rare(k));
        return Some((Map::center(t) - s).normalize_or_zero());
    }
    if !force {
        return None;
    }
    let dirs = directions(rng);
    let d = dirs.iter().copied().min_by(|a, b| penalty(avoid, *a, 0.0).total_cmp(&penalty(avoid, *b, 0.0))).unwrap_or(Vec2::X);
    ray(g, s, d, TOWN_R, 15.5);
    let t = Map::tile_of(s + d * 15.0);
    if !convertible(g, t.x, t.y) {
        return None;
    }
    let idx = g.map.idx(t.x, t.y);
    if !g.map.tiles[idx].terrain.buildable() {
        set_land(g, idx, natural_land(g, idx));
    }
    let tile = &mut g.map.tiles[idx];
    tile.forest = 0;
    tile.deposit = Some(DepositKind::Rare(k));
    Some(d)
}

/// Dig a small shallow lake 13–22 tiles out in the most open direction.
fn dig_pond(g: &mut Gen, i: usize, rng: &mut Rng) {
    let s = g.lay.starts[i];
    let (dist, rad) = (17.5, 4.5);
    let mut best = (f32::NEG_INFINITY, Vec2::X);
    for d in directions(rng) {
        let c = s + d * dist;
        let mut score = 0.0;
        for t in grid::annulus(&g.map, c, 0.0, rad) {
            if !convertible(g, t.x, t.y) {
                score -= 3.0;
                continue;
            }
            let tile = g.map.tile(t.x, t.y);
            if tile.deposit.is_some() && !tile.terrain.is_water() {
                score -= 20.0;
            }
            if tile.forest > 0 {
                score -= 1.0;
            }
            if tile.terrain.is_water() {
                score += 0.5;
            }
        }
        let rival = g.lay.starts.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, q)| q.distance(c)).fold(f32::INFINITY, f32::min);
        if rival < TOWN_R + rad + 4.0 {
            score -= 1000.0;
        }
        if score > best.0 {
            best = (score, d);
        }
    }
    let c = s + best.1 * dist;
    for t in grid::annulus(&g.map, c, 0.0, rad) {
        if convertible(g, t.x, t.y) && tile_dist(s, t.x, t.y) >= 12.0 {
            let idx = g.map.idx(t.x, t.y);
            set_water(g, idx, Terrain::ShallowWater);
        }
    }
}

/// Land-side 3×3 footprint touching coastal water `w` through land tile `l`.
fn dock_rect(w: IVec2, l: IVec2) -> IVec2 {
    match (l.x - w.x, l.y - w.y) {
        (1, 0) => IVec2::new(l.x, l.y - 1),
        (-1, 0) => IVec2::new(l.x - 2, l.y - 1),
        (0, 1) => IVec2::new(l.x - 1, l.y),
        _ => IVec2::new(l.x - 1, l.y - 2),
    }
}

/// Coast, fish and dock site for coastal kinds.
fn coast(g: &mut Gen, i: usize, rng: &mut Rng) {
    let s = g.lay.starts[i];
    let mut labels = grid::land_labels(&g.map).0;
    let mut w = {
        let comp = comp_at(&g.map, &labels, s);
        let map = &g.map;
        coast_tiles(map, &|x, y| map.in_bounds(x, y) && labels[map.idx(x, y)] == comp, s)
    };
    if w.is_empty() {
        dig_pond(g, i, rng);
        labels = grid::land_labels(&g.map).0;
        let comp = comp_at(&g.map, &labels, s);
        let map = &g.map;
        w = coast_tiles(map, &|x, y| map.in_bounds(x, y) && labels[map.idx(x, y)] == comp, s);
        if w.is_empty() {
            return;
        }
    }
    if !fish_near(&g.map, &w, s) {
        let mut cands: Vec<(f32, IVec2)> = Vec::new();
        for wt in w.iter().take(40) {
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let t = *wt + IVec2::new(dx, dy);
                    if !convertible(g, t.x, t.y) {
                        continue;
                    }
                    let tile = g.map.tile(t.x, t.y);
                    if tile.terrain == Terrain::ShallowWater && tile.deposit.is_none() {
                        cands.push((tile_dist(s, t.x, t.y), t));
                    }
                }
            }
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.y.cmp(&b.1.y)).then(a.1.x.cmp(&b.1.x)));
        cands.dedup_by(|a, b| a.1 == b.1);
        let mut placed: Vec<IVec2> = Vec::new();
        for (_, t) in cands {
            if placed.len() >= 2 {
                break;
            }
            if placed.iter().all(|p| (p.x - t.x).abs().max((p.y - t.y).abs()) >= 2) {
                g.map.tile_mut(t.x, t.y).deposit = Some(DepositKind::Fish);
                placed.push(t);
            }
        }
    }
    let comp = comp_at(&g.map, &labels, s);
    let has_dock = {
        let map = &g.map;
        dock_spot(map, &|x, y| map.in_bounds(x, y) && labels[map.idx(x, y)] == comp, s).is_some()
    };
    if has_dock {
        return;
    }
    for pass in 0..2 {
        for wt in &w {
            for (dx, dy) in N4 {
                let l = *wt + IVec2::new(dx, dy);
                if !g.map.in_bounds(l.x, l.y) || labels[g.map.idx(l.x, l.y)] != comp {
                    continue;
                }
                let o = dock_rect(*wt, l);
                if Map::footprint_center(o, (3, 3)).distance(s) > COAST_R {
                    continue;
                }
                let usable = Map::footprint_tiles(o, (3, 3)).all(|t| {
                    convertible(g, t.x, t.y) && {
                        let tile = g.map.tile(t.x, t.y);
                        let dep_ok = tile.deposit.is_none() || (tile.terrain.is_water() && tile.deposit == Some(DepositKind::Oil));
                        dep_ok && (pass == 1 || tile.forest == 0)
                    }
                });
                if !usable {
                    continue;
                }
                for t in Map::footprint_tiles(o, (3, 3)) {
                    let idx = g.map.idx(t.x, t.y);
                    if !g.map.tiles[idx].terrain.buildable() {
                        set_land(g, idx, Terrain::Sand);
                    }
                    let tile = &mut g.map.tiles[idx];
                    tile.forest = 0;
                    tile.deposit = None;
                }
                return;
            }
        }
    }
}

/// Stamp every start's home features, then validate and repair until all pass.
pub(super) fn secure(g: &mut Gen) {
    let ns = g.lay.starts.len();
    if ns == 0 {
        return;
    }
    let mut rng = g.rng.fork(21);
    let need_rare = !g.defs.rares.is_empty();
    let need_coast = g.p.traits.needs_coast;
    let mut homes: Vec<Vec<Vec2>> = vec![Vec::new(); ns];
    for i in 0..ns {
        town(g, i);
    }
    // planting forest and deposits does not change passability: one labelling serves all starts
    let labels = grid::land_labels(&g.map).0;
    let mut rngs: Vec<Rng> = (0..ns).map(|i| rng.fork(100 + i as u64)).collect();
    for i in 0..ns {
        let r = &mut rngs[i];
        let d = grove(g, i, &labels, r, &homes[i], false);
        homes[i].push(d);
        for _ in 0..MIN_ORE {
            if let Some(d) = vein(g, i, &labels, r, &homes[i], false) {
                homes[i].push(d);
            }
        }
        if need_rare {
            if let Some(d) = rare(g, i, &labels, r, &homes[i], false) {
                homes[i].push(d);
            }
        }
    }
    if need_coast {
        for (i, r) in rngs.iter_mut().enumerate() {
            coast(g, i, r);
        }
    }
    for round in 0..8u64 {
        let mut changed = false;
        if g.p.traits.land_connected {
            changed |= post::connect_starts(g);
        }
        if g.p.traits.separated {
            changed |= post::separate(g);
        }
        let mut labels = grid::land_labels(&g.map).0;
        for (i, home) in homes.iter_mut().enumerate() {
            let s = g.lay.starts[i];
            let c = check_with(&g.map, &labels, s, g.city_fp, g.defs.rares.len(), need_coast);
            if c.ok(need_rare, need_coast) {
                continue;
            }
            changed = true;
            let mut r = rng.fork(1000 + round * 16 + i as u64);
            if !c.footprint || c.farm_spots < MIN_FARMS {
                town(g, i);
                labels = grid::land_labels(&g.map).0;
            }
            if c.forest_patch < MIN_FOREST {
                let d = grove(g, i, &labels, &mut r, home, true);
                home.push(d);
                labels = grid::land_labels(&g.map).0;
            }
            for _ in c.ore_veins..MIN_ORE {
                if let Some(d) = vein(g, i, &labels, &mut r, home, true) {
                    home.push(d);
                }
                labels = grid::land_labels(&g.map).0;
            }
            if need_rare && c.rares == 0 {
                if let Some(d) = rare(g, i, &labels, &mut r, home, true) {
                    home.push(d);
                }
            }
            if need_coast && !(c.coast && c.fish && c.dock) {
                coast(g, i, &mut r);
            }
            labels = grid::land_labels(&g.map).0;
        }
        if !changed {
            break;
        }
    }
    post::fix_shallow(g);
}

/// Check every guarantee of a generated map. Returns all violations.
pub fn validate(defs: &Defs, kind: MapKind, gen: &GeneratedMap) -> Result<(), String> {
    let map = &gen.map;
    let tr = traits(kind);
    let mut errs: Vec<String> = Vec::new();
    let n = map.w as i32;
    if map.w != map.h || map.tiles.len() != (map.w * map.h) as usize || map.occupied.len() != map.tiles.len() {
        return Err("bad map dimensions".into());
    }
    let (labels, _) = grid::land_labels(map);
    let fp = city_footprint(defs);
    let need_rare = !defs.rares.is_empty();
    for (i, s) in gen.starts.iter().enumerate() {
        if !(s.x >= 0.0 && s.y >= 0.0 && s.x < map.w as f32 && s.y < map.h as f32) {
            errs.push(format!("start {i} at {s} out of bounds"));
            continue;
        }
        let c = check_with(map, &labels, *s, fp, defs.rares.len(), tr.needs_coast);
        for p in c.problems(need_rare, tr.needs_coast) {
            errs.push(format!("start {i} at {s}: {p}"));
        }
    }
    let comps: Vec<u32> = gen.starts.iter().map(|s| comp_at(map, &labels, *s)).collect();
    if tr.land_connected && comps.iter().any(|&c| c != comps[0]) {
        errs.push(format!("starts not connected by land: {comps:?}"));
    }
    if tr.separated {
        let (dl, _) = grid::land_labels_diag(map);
        let dc: Vec<u32> = gen.starts.iter().map(|s| comp_at(map, &dl, *s)).collect();
        for i in 0..dc.len() {
            for j in i + 1..dc.len() {
                if dc[i] == dc[j] {
                    errs.push(format!("starts {i} and {j} share an island"));
                }
            }
        }
    }
    let mut rares = 0usize;
    for y in 0..n {
        for x in 0..n {
            let t = map.tile(x, y);
            if is_border(n, x, y) && (t.terrain != tr.base || t.forest != 0 || t.deposit.is_some()) {
                errs.push(format!("border tile ({x},{y}) is {:?}", t.terrain));
            }
            if t.forest > 3 || (t.forest > 0 && !t.terrain.land_passable()) {
                errs.push(format!("bad forest at ({x},{y})"));
            }
            match t.deposit {
                Some(DepositKind::Fish) if !t.terrain.is_water() => errs.push(format!("fish on land at ({x},{y})")),
                Some(DepositKind::Ore) if !t.terrain.buildable() => errs.push(format!("ore on {:?} at ({x},{y})", t.terrain)),
                Some(DepositKind::Oil) if t.terrain == Terrain::Mountain || t.terrain == Terrain::DeepWater => {
                    errs.push(format!("oil on {:?} at ({x},{y})", t.terrain))
                }
                Some(DepositKind::Rare(k)) => {
                    rares += 1;
                    if k as usize >= defs.rares.len() || !t.terrain.land_passable() {
                        errs.push(format!("bad rare at ({x},{y})"));
                    }
                }
                Some(DepositKind::Forest) => errs.push(format!("forest deposit at ({x},{y})")),
                _ => {}
            }
            let h = t.height;
            if !h.is_finite() || h > 6.5 || (t.terrain.is_water() && h >= 0.0) || (!t.terrain.is_water() && h < 0.0) {
                errs.push(format!("bad height {h} for {:?} at ({x},{y})", t.terrain));
            }
        }
    }
    if need_rare && !gen.starts.is_empty() {
        let p = gen.starts.len();
        if rares < 2 * p || rares > 4 * p {
            errs.push(format!("{rares} rares for {p} players (want 2-4 each)"));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        errs.truncate(40);
        Err(errs.join("\n"))
    }
}
