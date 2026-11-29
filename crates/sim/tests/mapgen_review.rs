//! Map generator review: regressions for the fishing guarantee (fish must be
//! workable from a dock site on the same water), usable ore and oil deposits,
//! and crowded requests. The checks here are independent of `mapgen::validate`.

use sovereign_sim::defs::{DepositKind, Defs};
use sovereign_sim::glam::{IVec2, Vec2};
use sovereign_sim::map::{Map, MapKind, MapSize, Terrain};
use sovereign_sim::mapgen::{self, GeneratedMap};
use std::sync::{Arc, OnceLock};

fn defs() -> Arc<Defs> {
    static D: OnceLock<Arc<Defs>> = OnceLock::new();
    D.get_or_init(|| Arc::new(sovereign_sim::data::load_embedded())).clone()
}

/// The dock's gather radius from the data, measured (conservatively) from the
/// dock's centre; the generator uses the same reach.
fn dock_reach(d: &Defs) -> f32 {
    d.building_id("dock")
        .and_then(|b| d.building(b).gather.as_ref())
        .map(|g| g.work_radius)
        .filter(|r| *r > 0.0)
        .unwrap_or(10.0)
        .clamp(2.5, 12.0)
}

fn components(map: &Map, pass: impl Fn(usize) -> bool, diag: bool) -> (Vec<u32>, Vec<u32>) {
    let w = map.w as i32;
    let mut lab = vec![u32::MAX; map.tiles.len()];
    let mut sizes = Vec::new();
    for s in 0..map.tiles.len() {
        if lab[s] != u32::MAX || !pass(s) {
            continue;
        }
        let id = sizes.len() as u32;
        lab[s] = id;
        let mut stack = vec![s];
        let mut n = 0;
        while let Some(i) = stack.pop() {
            n += 1;
            let (x, y) = (i as i32 % w, i as i32 / w);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if (dx == 0 && dy == 0) || (!diag && dx != 0 && dy != 0) {
                        continue;
                    }
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= w {
                        continue;
                    }
                    let j = (ny * w + nx) as usize;
                    if lab[j] == u32::MAX && pass(j) {
                        lab[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        sizes.push(n);
    }
    (lab, sizes)
}

/// Independent re-check: a 3×3 dock site within 22 tiles of `s` on land
/// reachable from `s`, touching a water body of ≥ 24 tiles that holds a fish
/// shoal within `reach` of the site's centre.
fn fishing_dock_exists(map: &Map, s: Vec2, reach: f32) -> bool {
    let (land, _) = components(map, |i| map.tiles[i].terrain.land_passable(), false);
    let (water, wsize) = components(map, |i| map.tiles[i].terrain.is_water(), false);
    let st = Map::tile_of(s);
    let home = land[map.idx(st.x, st.y)];
    for oy in st.y - 24..=st.y + 24 {
        for ox in st.x - 24..=st.x + 24 {
            let o = IVec2::new(ox, oy);
            let c = Map::footprint_center(o, (3, 3));
            if c.distance(s) > 22.0 {
                continue;
            }
            let site_ok = Map::footprint_tiles(o, (3, 3)).all(|t| {
                map.in_bounds(t.x, t.y) && {
                    let tile = map.tile(t.x, t.y);
                    tile.terrain.buildable() && tile.forest == 0 && tile.deposit.is_none() && land[map.idx(t.x, t.y)] == home
                }
            });
            if !site_ok {
                continue;
            }
            let mut bodies = Vec::new();
            for k in 0..3 {
                for (x, y) in [(ox - 1, oy + k), (ox + 3, oy + k), (ox + k, oy - 1), (ox + k, oy + 3)] {
                    if map.in_bounds(x, y) && map.tile(x, y).terrain.is_water() {
                        let b = water[map.idx(x, y)];
                        if wsize[b as usize] >= 24 {
                            bodies.push(b);
                        }
                    }
                }
            }
            if bodies.is_empty() {
                continue;
            }
            let r = reach.ceil() as i32 + 2;
            for y in c.y as i32 - r..=c.y as i32 + r {
                for x in c.x as i32 - r..=c.x as i32 + r {
                    if map.in_bounds(x, y)
                        && map.tile(x, y).deposit == Some(DepositKind::Fish)
                        && Map::center(IVec2::new(x, y)).distance(c) <= reach
                        && bodies.contains(&water[map.idx(x, y)])
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn fill_disc(map: &mut Map, c: Vec2, r: f32, t: Terrain) {
    for y in 0..map.h as i32 {
        for x in 0..map.w as i32 {
            if Map::center(IVec2::new(x, y)).distance(c) <= r {
                map.tile_mut(x, y).terrain = t;
            }
        }
    }
}

/// A start with an inland pond (no fish) next to a sea whose fish are just
/// across a land strip: a dock on the pond cannot fish, and the sea is beyond
/// dock range. The old check counted the sea fish because they lay within 8
/// tiles of the pond's shore.
#[test]
fn fish_in_another_water_body_do_not_count() {
    let d = defs();
    let mut map = Map::new(96, 96);
    let s = Vec2::new(40.0, 48.0);
    fill_disc(&mut map, Vec2::new(56.5, 48.5), 4.2, Terrain::ShallowWater);
    for y in 0..96 {
        for x in 66..96 {
            map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    map.tile_mut(68, 48).deposit = Some(DepositKind::Fish);
    let c = mapgen::check_start(&d, MapKind::Lakes, &map, s);
    assert!(c.coast && c.dock, "{c:?}");
    assert!(!c.fish, "sea fish behind a land strip must not count for a pond dock: {c:?}");
    assert!(!fishing_dock_exists(&map, s, dock_reach(&d)));

    // stock the pond: now a dock on its shore can fish
    map.tile_mut(54, 48).deposit = Some(DepositKind::Fish);
    let c = mapgen::check_start(&d, MapKind::Lakes, &map, s);
    assert!(c.coast && c.dock && c.fish, "{c:?}");
    assert!(fishing_dock_exists(&map, s, dock_reach(&d)));
}

/// A 3×3 puddle is no harbour: boats need room.
#[test]
fn puddles_are_not_dock_water() {
    let d = defs();
    let mut map = Map::new(96, 96);
    let s = Vec2::new(40.0, 48.0);
    for y in 47..50 {
        for x in 53..56 {
            map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    map.tile_mut(54, 48).deposit = Some(DepositKind::Fish);
    let c = mapgen::check_start(&d, MapKind::Lakes, &map, s);
    assert!(c.coast, "{c:?}");
    assert!(!c.dock && !c.fish, "{c:?}");
}

fn coastal_kinds() -> impl Iterator<Item = MapKind> {
    MapKind::ALL.into_iter().filter(|&k| mapgen::traits(k).needs_coast)
}

fn assert_fishing(kind: MapKind, size: MapSize, players: usize, seed: u64) -> GeneratedMap {
    let d = defs();
    let g = mapgen::generate(&d, kind, size, players, seed);
    for (i, s) in g.starts.iter().enumerate() {
        assert!(fishing_dock_exists(&g.map, *s, dock_reach(&d)), "{kind:?} {size:?} {players}p seed {seed}: start {i} cannot fish");
    }
    g
}

/// Every start on a coastal kind can build a dock that has fish within reach
/// on the water it touches (checked independently of `validate`).
#[test]
fn every_coastal_start_has_a_fishing_dock() {
    for kind in coastal_kinds() {
        for (size, players, seed) in [(MapSize::Tiny, 8, 11u64), (MapSize::Small, 1, 5), (MapSize::Medium, 4, 23), (MapSize::Large, 8, 3)] {
            assert_fishing(kind, size, players, seed);
        }
    }
}

/// Regressions found by a 12 000-map sweep of the original generator:
/// * Continental Large 8p 3031933: start 1's only shore within 22 tiles lay
///   behind a coastal mountain range, and the repair only considered shore
///   already reachable by land, so no dock site was made at all;
/// * lone Continental starts far inland got a dug pond without fish (sea fish
///   just across a land strip counted, but no dock can reach them).
#[test]
fn sweep_regressions_can_fish() {
    for (size, players, seed) in [
        (MapSize::Large, 8, 3_031_933u64),
        (MapSize::Small, 1, 1_205_928),
        (MapSize::Large, 1, 3_134_663),
        (MapSize::Huge, 1, 4_182_180),
    ] {
        let g = assert_fishing(MapKind::Continental, size, players, seed);
        if let Err(e) = mapgen::validate(&defs(), MapKind::Continental, &g) {
            panic!("{size:?} {players}p seed {seed}:\n{e}");
        }
    }
}

fn check_deposits(tag: &str, g: &GeneratedMap) {
    let map = &g.map;
    let w = map.w as i32;
    let site = |t: IVec2, kind: DepositKind| {
        [(t.x - 1, t.y - 1), (t.x, t.y - 1), (t.x - 1, t.y), (t.x, t.y)].iter().any(|&(ox, oy)| {
            Map::footprint_tiles(IVec2::new(ox, oy), (2, 2)).all(|q| {
                map.in_bounds(q.x, q.y) && {
                    let tile = map.tile(q.x, q.y);
                    tile.terrain.buildable() && tile.forest == 0 && tile.deposit.is_none_or(|k| k == kind)
                }
            })
        })
    };
    // ore: clusters of 2+ tiles, each with room for a 2×2 mine
    let (lab, sizes) = components(map, |i| map.tiles[i].deposit == Some(DepositKind::Ore), true);
    let mut minable = vec![false; sizes.len()];
    for i in 0..map.tiles.len() {
        if lab[i] != u32::MAX && site(IVec2::new(i as i32 % w, i as i32 / w), DepositKind::Ore) {
            minable[lab[i] as usize] = true;
        }
    }
    for (k, &n) in sizes.iter().enumerate() {
        assert!(n >= 2, "{tag}: lone ore tile");
        assert!(minable[k], "{tag}: ore vein without a mine site");
    }
    // land oil: room for a 2×2 well
    for y in 0..w {
        for x in 0..w {
            let t = map.tile(x, y);
            if t.deposit == Some(DepositKind::Oil) && !t.terrain.is_water() {
                assert!(site(IVec2::new(x, y), DepositKind::Oil), "{tag}: oil at ({x},{y}) without a well site");
            }
        }
    }
}

/// Ore veins are clusters of 2–4 tiles with a mine site, and every land oil
/// field leaves room for a well.
#[test]
fn deposits_are_usable() {
    let d = defs();
    for kind in MapKind::ALL {
        for (size, players, seed) in [(MapSize::Tiny, 2, 1u64), (MapSize::Tiny, 8, 2), (MapSize::Medium, 4, 3), (MapSize::Huge, 8, 4)] {
            let g = mapgen::generate(&d, kind, size, players, seed);
            check_deposits(&format!("{kind:?} {size:?} {players}p seed {seed}"), &g);
        }
    }
}

/// More players than the map has room for: generation still terminates with
/// one start per player.
#[test]
fn crowded_requests_terminate() {
    let d = defs();
    for kind in MapKind::ALL {
        let g = mapgen::generate(&d, kind, MapSize::Tiny, 12, 9);
        assert_eq!(g.starts.len(), 12, "{kind:?}");
        assert_eq!(g.map.tiles.len(), 128 * 128);
    }
}
