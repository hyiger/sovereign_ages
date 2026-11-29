//! Map-wide deposits: ore veins, oil (land and offshore), fish shoals and
//! scattered rare resources. Home deposits near each start are placed by
//! `starts`; the map-wide ones keep their distance from starts for fairness.

use super::grid::{self, bfs_dist, N4, N8};
use super::post::is_border;
use super::Gen;
use crate::defs::DepositKind;
use crate::map::{Map, Terrain};
use crate::rng::Rng;
use glam::{IVec2, Vec2};

/// Map-wide deposits keep at least this far from every start.
pub const ORE_START_CLEAR: f32 = 20.0;
pub const RARE_START_CLEAR: f32 = 26.0;

fn near_start(g: &Gen, p: Vec2, r: f32) -> bool {
    g.lay.starts.iter().any(|s| s.distance(p) < r)
}

fn spaced(list: &[Vec2], p: Vec2, r: f32) -> bool {
    list.iter().all(|q| q.distance(p) >= r)
}

fn center(x: i32, y: i32) -> Vec2 {
    Vec2::new(x as f32 + 0.5, y as f32 + 0.5)
}

pub fn place(g: &mut Gen) {
    let mut rng = g.rng.fork(11);
    let land = g.map.tiles.iter().filter(|t| t.terrain.land_passable()).count();
    ore(g, &mut rng, land);
    oil(g, &mut rng, land);
    fish(g, &mut rng);
    rares(g, &mut rng);
}

/// Buildable, forest-free, deposit-free land away from the map border.
pub fn open_land(g: &Gen, x: i32, y: i32) -> bool {
    if !g.map.in_bounds(x, y) || is_border(g.n, x, y) {
        return false;
    }
    let t = g.map.tile(x, y);
    t.terrain.buildable() && t.forest == 0 && t.deposit.is_none()
}

fn random_tile(g: &Gen, rng: &mut Rng) -> (i32, i32) {
    (rng.range_i32(2, g.n - 3), rng.range_i32(2, g.n - 3))
}

/// Open land with no deposit on any of its eight neighbours, so a one-tile
/// deposit placed here (a rare) cannot block a mine or well site next to it.
pub fn rare_spot(g: &Gen, x: i32, y: i32) -> bool {
    open_land(g, x, y)
        && N8.iter().all(|&(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            !g.map.in_bounds(nx, ny) || g.map.tile(nx, ny).deposit.is_none()
        })
}

/// Final pass: drop deposits nobody could work — land oil without room for a
/// 2×2 well, and ore veins with no 2×2 mine site. No start guarantee relies
/// on these (the checks only count workable veins), and removing a deposit
/// only frees building sites.
pub fn tidy(g: &mut Gen) {
    let n = g.n;
    for i in 0..g.map.tiles.len() {
        let t = g.map.tiles[i];
        let at = IVec2::new(i as i32 % n, i as i32 / n);
        if t.deposit == Some(DepositKind::Oil) && !t.terrain.is_water() && !has_site(&g.map, at, DepositKind::Oil) {
            g.map.tiles[i].deposit = None;
        }
    }
    let map = &g.map;
    let (lab, sizes) = grid::label(n, n, |i| map.tiles[i].deposit == Some(DepositKind::Ore), true);
    let mut workable = vec![false; sizes.len()];
    for (i, &l) in lab.iter().enumerate() {
        if l != grid::NONE && !workable[l as usize] && has_site(map, IVec2::new(i as i32 % n, i as i32 / n), DepositKind::Ore) {
            workable[l as usize] = true;
        }
    }
    for (i, &l) in lab.iter().enumerate() {
        if l != grid::NONE && !workable[l as usize] {
            g.map.tiles[i].deposit = None;
        }
    }
}

/// Is there a 2×2 building site (mine, well) covering tile `t`: buildable,
/// forest-free, and free of deposits other than `kind`?
pub fn has_site(map: &Map, t: IVec2, kind: DepositKind) -> bool {
    [(t.x - 1, t.y - 1), (t.x, t.y - 1), (t.x - 1, t.y), (t.x, t.y)].iter().any(|&(ox, oy)| {
        Map::footprint_tiles(IVec2::new(ox, oy), (2, 2)).all(|q| {
            map.in_bounds(q.x, q.y) && {
                let tile = map.tile(q.x, q.y);
                tile.terrain.buildable() && tile.forest == 0 && tile.deposit.is_none_or(|d| d == kind)
            }
        })
    })
}

/// Grow a vein of `size` tiles from (x, y) over open land. A vein is never
/// left as a lone tile while an open neighbour (diagonals included) exists.
pub fn grow_vein(g: &mut Gen, rng: &mut Rng, x: i32, y: i32, size: usize) -> Vec<IVec2> {
    let mut tiles = vec![IVec2::new(x, y)];
    g.map.tile_mut(x, y).deposit = Some(DepositKind::Ore);
    let mut guard = 0;
    while tiles.len() < size && guard < 24 {
        guard += 1;
        let base = tiles[rng.below(tiles.len() as u32) as usize];
        let (dx, dy) = N4[rng.below(4) as usize];
        let (nx, ny) = (base.x + dx, base.y + dy);
        if open_land(g, nx, ny) {
            g.map.tile_mut(nx, ny).deposit = Some(DepositKind::Ore);
            tiles.push(IVec2::new(nx, ny));
        }
    }
    if tiles.len() < 2.min(size) {
        if let Some(&(dx, dy)) = N8.iter().find(|&&(dx, dy)| open_land(g, x + dx, y + dy)) {
            g.map.tile_mut(x + dx, y + dy).deposit = Some(DepositKind::Ore);
            tiles.push(IVec2::new(x + dx, y + dy));
        }
    }
    tiles
}

fn ore(g: &mut Gen, rng: &mut Rng, land: usize) {
    let target = (land as f32 / 1000.0 * g.p.ore_density) as usize;
    let mut placed: Vec<Vec2> = Vec::new();
    let (mt, ht) = (g.mt, g.ht);
    for _ in 0..target * 40 {
        if placed.len() >= target {
            break;
        }
        let (x, y) = random_tile(g, rng);
        if !open_land(g, x, y) {
            continue;
        }
        let p = center(x, y);
        // 9 apart: two veins (each within 3 tiles of its seed) never touch
        if near_start(g, p, ORE_START_CLEAR) || !spaced(&placed, p, 9.0) {
            continue;
        }
        // veins favour hills and the flanks of mountains
        let i = g.map.idx(x, y);
        let ridge = g.f[i].ridge;
        let pref = if g.map.tiles[i].terrain == Terrain::Hills {
            1.0
        } else if ridge > ht * 0.8 {
            0.7
        } else {
            0.3 + 0.2 * (ridge / mt.max(0.01))
        };
        if !rng.chance(pref) {
            continue;
        }
        let size = rng.range_i32(2, 4) as usize;
        let vein = grow_vein(g, rng, x, y, size);
        // a vein is 2–4 tiles and must leave room for a mine; otherwise try elsewhere
        if vein.len() < 2 || !vein.iter().any(|&t| has_site(&g.map, t, DepositKind::Ore)) {
            for t in vein {
                g.map.tile_mut(t.x, t.y).deposit = None;
            }
            continue;
        }
        placed.push(p);
    }
}

/// How suitable open land is for oil: 0 = desert, tundra, snow or a marsh
/// edge (the natural oil country), 1 = hills, 2 = any other open land.
fn oil_tier(g: &Gen, x: i32, y: i32) -> u8 {
    let t = g.map.tile(x, y).terrain;
    if matches!(t, Terrain::Desert | Terrain::Tundra | Terrain::Snow) {
        return 0;
    }
    let marsh_edge = grid::N8.iter().any(|&(dx, dy)| {
        let (nx, ny) = (x + dx, y + dy);
        g.map.in_bounds(nx, ny) && g.map.tile(nx, ny).terrain == Terrain::Marsh
    });
    if marsh_edge {
        0
    } else if t == Terrain::Hills {
        1
    } else {
        2
    }
}

fn oil(g: &mut Gen, rng: &mut Rng, land: usize) {
    let players = g.lay.starts.len();
    let target = ((land as f32 / 1000.0 * g.p.oil_land) as usize).max(players * 2);
    // candidate tiles by tier, each list shuffled; better tiers are used first
    let mut tiers: [Vec<IVec2>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for y in 2..g.n - 2 {
        for x in 2..g.n - 2 {
            if open_land(g, x, y) {
                tiers[oil_tier(g, x, y) as usize].push(IVec2::new(x, y));
            }
        }
    }
    for t in tiers.iter_mut() {
        rng.shuffle(t);
    }
    let mut placed: Vec<Vec2> = Vec::new();
    // one "home" field per player 18–30 tiles out on its own land, for fairness
    let (labels, _) = grid::land_labels(&g.map);
    for i in 0..players {
        let s = g.lay.starts[i];
        let st = crate::map::Map::tile_of(s);
        let comp = labels[g.map.idx(st.x, st.y)];
        let pick = tiers.iter().find_map(|tier| {
            tier.iter().copied().find(|t| {
                let p = center(t.x, t.y);
                let d = p.distance(s);
                (18.0..=30.0).contains(&d)
                    && labels[g.map.idx(t.x, t.y)] == comp
                    && g.lay.starts.iter().all(|o| o.distance(p) >= 18.0)
                    && spaced(&placed, p, 10.0)
                    && has_site(&g.map, *t, DepositKind::Oil)
            })
        });
        if let Some(t) = pick {
            g.map.tile_mut(t.x, t.y).deposit = Some(DepositKind::Oil);
            placed.push(center(t.x, t.y));
        }
    }
    'fill: for tier in &tiers {
        for &t in tier {
            if placed.len() >= target {
                break 'fill;
            }
            let p = center(t.x, t.y);
            // a land field needs room for a 2×2 well over it
            if g.map.tile(t.x, t.y).deposit.is_some()
                || near_start(g, p, 18.0)
                || !spaced(&placed, p, 10.0)
                || !has_site(&g.map, t, DepositKind::Oil)
            {
                continue;
            }
            g.map.tile_mut(t.x, t.y).deposit = Some(DepositKind::Oil);
            placed.push(p);
        }
    }
    // offshore oil on shallow shelves away from the beach
    let map = &g.map;
    let dl = bfs_dist(g.n, g.n, |i| !map.tiles[i].terrain.is_water(), 8);
    let shallow: Vec<usize> = (0..map.tiles.len())
        .filter(|&i| map.tiles[i].terrain == Terrain::ShallowWater && dl[i] >= 2 && g.river[i] == 0)
        .collect();
    let target = (shallow.len() as f32 / 1000.0 * g.p.oil_sea) as usize;
    let mut placed: Vec<Vec2> = Vec::new();
    for _ in 0..target * 30 {
        if placed.len() >= target || shallow.is_empty() {
            break;
        }
        let i = shallow[rng.below(shallow.len() as u32) as usize];
        let (x, y) = (i as i32 % g.n, i as i32 / g.n);
        let p = center(x, y);
        if g.map.tiles[i].deposit.is_some() || is_border(g.n, x, y) || !spaced(&placed, p, 10.0) || near_start(g, p, 14.0) {
            continue;
        }
        g.map.tiles[i].deposit = Some(DepositKind::Oil);
        placed.push(p);
    }
}

fn fish(g: &mut Gen, rng: &mut Rng) {
    let map = &g.map;
    let dl = bfs_dist(g.n, g.n, |i| !map.tiles[i].terrain.is_water(), 8);
    let coastal: Vec<usize> = (0..map.tiles.len())
        .filter(|&i| {
            let (x, y) = (i as i32 % g.n, i as i32 / g.n);
            map.tiles[i].terrain == Terrain::ShallowWater && dl[i] <= 3 && !is_border(g.n, x, y)
        })
        .collect();
    let target = (coastal.len() as f32 / 100.0 * g.p.fish) as usize;
    let mut placed: Vec<Vec2> = Vec::new();
    for _ in 0..target * 20 {
        if placed.len() >= target || coastal.is_empty() {
            break;
        }
        let i = coastal[rng.below(coastal.len() as u32) as usize];
        let p = center(i as i32 % g.n, i as i32 / g.n);
        if g.map.tiles[i].deposit.is_some() || !spaced(&placed, p, 4.5) {
            continue;
        }
        g.map.tiles[i].deposit = Some(DepositKind::Fish);
        placed.push(p);
    }
}

fn rares(g: &mut Gen, rng: &mut Rng) {
    let kinds = g.defs.rares.len().min(u8::MAX as usize + 1);
    let players = g.lay.starts.len();
    if kinds == 0 || players == 0 {
        return;
    }
    // 2–4 rares per player in total; one per player is the home rare (see starts)
    let per = rng.range_i32(2, 4) as usize;
    let scattered = players * (per - 1);
    let mut placed: Vec<Vec2> = Vec::new();
    let mut order: Vec<u8> = (0..kinds as u32).map(|k| k as u8).collect();
    rng.shuffle(&mut order);
    // contested ground first, a little closer on crowded maps
    for (clear, spacing) in [(RARE_START_CLEAR, 14.0), (20.0, 11.0)] {
        for _ in 0..scattered * 80 {
            if placed.len() >= scattered {
                return;
            }
            let (x, y) = random_tile(g, rng);
            if !rare_spot(g, x, y) {
                continue;
            }
            let p = center(x, y);
            if near_start(g, p, clear) || !spaced(&placed, p, spacing) {
                continue;
            }
            let k = order[placed.len() % order.len()];
            g.map.tile_mut(x, y).deposit = Some(DepositKind::Rare(k));
            placed.push(p);
        }
    }
    // no contested room left (small island maps): hand the rest out round-robin,
    // one per player in turn, 16–34 tiles from that player's start on its own land
    let (labels, _) = grid::land_labels(&g.map);
    let mut stalls = 0;
    let mut i = 0usize;
    while placed.len() < scattered && stalls < players {
        let s = g.lay.starts[i % players];
        i += 1;
        let st = crate::map::Map::tile_of(s);
        let comp = labels[g.map.idx(st.x, st.y)];
        let cands: Vec<IVec2> = grid::annulus(&g.map, s, 16.0, 34.0)
            .into_iter()
            .filter(|t| {
                let p = center(t.x, t.y);
                rare_spot(g, t.x, t.y)
                    && labels[g.map.idx(t.x, t.y)] == comp
                    && spaced(&placed, p, 8.0)
                    && g.lay.starts.iter().all(|o| o.distance(p) >= 16.0)
            })
            .collect();
        match rng.pick(&cands) {
            Some(&t) => {
                let k = order[placed.len() % order.len()];
                g.map.tile_mut(t.x, t.y).deposit = Some(DepositKind::Rare(k));
                placed.push(center(t.x, t.y));
                stalls = 0;
            }
            None => stalls += 1,
        }
    }
    // last resort: any open land not too close to a start
    for _ in 0..4000 {
        if placed.len() >= scattered {
            break;
        }
        let (x, y) = random_tile(g, rng);
        let p = center(x, y);
        if rare_spot(g, x, y) && !near_start(g, p, 13.0) && spaced(&placed, p, 5.0) {
            let k = order[placed.len() % order.len()];
            g.map.tile_mut(x, y).deposit = Some(DepositKind::Rare(k));
            placed.push(p);
        }
    }
}
