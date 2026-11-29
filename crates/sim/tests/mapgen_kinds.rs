//! Map generator: every kind × size × player count must satisfy the start
//! guarantees, be deterministic, and keep land reachability / island
//! separation as the kind requires. Several properties are re-checked here
//! independently of `mapgen::validate`.

use sovereign_sim::defs::{DepositKind, Defs};
use sovereign_sim::glam::{IVec2, Vec2};
use sovereign_sim::map::{Map, MapKind, MapSize, Terrain};
use sovereign_sim::mapgen::{self, GeneratedMap};
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

fn defs() -> Arc<Defs> {
    static D: OnceLock<Arc<Defs>> = OnceLock::new();
    D.get_or_init(|| Arc::new(sovereign_sim::data::load_embedded())).clone()
}

const SIZES: [MapSize; 3] = [MapSize::Tiny, MapSize::Medium, MapSize::Huge];
const PLAYERS: [usize; 3] = [2, 4, 8];

fn seed_for(kind: MapKind, size: MapSize, players: usize) -> u64 {
    0x5eed_0000 + kind as u64 * 1000 + size as u64 * 100 + players as u64
}

/// Independent 4-connected land flood fill from a start tile.
fn land_reach(map: &Map, from: Vec2) -> Vec<bool> {
    let n = map.w as i32;
    let mut seen = vec![false; map.tiles.len()];
    let s = Map::tile_of(from);
    let mut q = VecDeque::new();
    if map.tile(s.x, s.y).terrain.land_passable() {
        seen[map.idx(s.x, s.y)] = true;
        q.push_back(s);
    }
    while let Some(t) = q.pop_front() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (t.x + dx, t.y + dy);
            if x < 0 || y < 0 || x >= n || y >= n {
                continue;
            }
            let i = map.idx(x, y);
            if !seen[i] && map.tiles[i].terrain.land_passable() {
                seen[i] = true;
                q.push_back(IVec2::new(x, y));
            }
        }
    }
    seen
}

/// Independent 8-connected land flood fill (corner cutting allowed).
fn land_reach_diag(map: &Map, from: Vec2) -> Vec<bool> {
    let n = map.w as i32;
    let mut seen = vec![false; map.tiles.len()];
    let s = Map::tile_of(from);
    let mut q = VecDeque::new();
    seen[map.idx(s.x, s.y)] = true;
    q.push_back(s);
    while let Some(t) = q.pop_front() {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (x, y) = (t.x + dx, t.y + dy);
                if x < 0 || y < 0 || x >= n || y >= n {
                    continue;
                }
                let i = map.idx(x, y);
                if !seen[i] && map.tiles[i].terrain.land_passable() {
                    seen[i] = true;
                    q.push_back(IVec2::new(x, y));
                }
            }
        }
    }
    seen
}

fn min_start_distance(starts: &[Vec2]) -> f32 {
    let mut m = f32::INFINITY;
    for i in 0..starts.len() {
        for j in i + 1..starts.len() {
            m = m.min(starts[i].distance(starts[j]));
        }
    }
    m
}

fn check_map(kind: MapKind, size: MapSize, players: usize, gen: &GeneratedMap) {
    let d = defs();
    let tag = format!("{kind:?} {size:?} {players}p");
    let n = size.tiles();
    let map = &gen.map;
    assert_eq!((map.w, map.h), (n, n), "{tag}: size");
    assert_eq!(map.tiles.len(), (n * n) as usize, "{tag}: tile count");
    assert!(map.occupied.iter().all(|&o| o == 0), "{tag}: occupancy must start empty");
    assert_eq!(gen.starts.len(), players, "{tag}: one start per player");

    if let Err(e) = mapgen::validate(&d, kind, gen) {
        panic!("{tag}: guarantees violated:\n{e}");
    }

    // independent checks
    let fp = d.city_building().map(|b| d.building(b).footprint).unwrap_or((4, 4));
    for (i, s) in gen.starts.iter().enumerate() {
        let o = Map::footprint_origin(*s, fp);
        assert_eq!(Map::footprint_center(o, fp), *s, "{tag}: start {i} is the footprint centre");
        for t in Map::footprint_tiles(o, fp) {
            let tile = map.tile(t.x, t.y);
            assert!(tile.terrain.buildable(), "{tag}: start {i} footprint on {:?}", tile.terrain);
            assert!(tile.forest == 0 && tile.deposit.is_none(), "{tag}: start {i} footprint not clear");
            assert!(!tile.terrain.is_water() && tile.terrain != Terrain::Mountain);
        }
        // starting units spawn in a ring 3.5..5.5 tiles out: must be walkable land
        for k in 0..16 {
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            for r in [3.5f32, 5.5] {
                let p = *s + Vec2::new(a.cos(), a.sin()) * r;
                let t = Map::tile_of(p);
                assert!(map.tile(t.x, t.y).terrain.land_passable(), "{tag}: start {i} spawn ring blocked at {t}");
            }
        }
        let c = mapgen::check_start(&d, kind, map, *s);
        assert!(c.farm_spots >= 5 && c.forest_patch >= 16 && c.ore_veins >= 2, "{tag}: start {i}: {c:?}");
    }
    let traits = mapgen::traits(kind);
    if traits.land_connected {
        let reach = land_reach(map, gen.starts[0]);
        for (i, s) in gen.starts.iter().enumerate() {
            let t = Map::tile_of(*s);
            assert!(reach[map.idx(t.x, t.y)], "{tag}: start {i} not reachable by land from start 0");
        }
    }
    if traits.separated {
        for i in 0..gen.starts.len() {
            let reach = land_reach_diag(map, gen.starts[i]);
            for (j, s) in gen.starts.iter().enumerate() {
                if j != i {
                    let t = Map::tile_of(*s);
                    assert!(!reach[map.idx(t.x, t.y)], "{tag}: starts {i} and {j} share an island");
                }
            }
        }
    }
    // border is the base terrain
    let ni = n as i32;
    for y in 0..ni {
        for x in 0..ni {
            if x < 2 || y < 2 || x >= ni - 2 || y >= ni - 2 {
                assert_eq!(map.tile(x, y).terrain, traits.base, "{tag}: border ({x},{y})");
            }
        }
    }
    // rares: valid indices, 2-4 per player
    let rares: Vec<u8> = map
        .tiles
        .iter()
        .filter_map(|t| match t.deposit {
            Some(DepositKind::Rare(k)) => Some(k),
            _ => None,
        })
        .collect();
    assert!(rares.iter().all(|&k| (k as usize) < d.rares.len()), "{tag}: rare index out of range");
    if !d.rares.is_empty() {
        assert!(rares.len() >= 2 * players && rares.len() <= 4 * players, "{tag}: {} rares", rares.len());
    }
    // starts are spread out
    let spread = match players {
        2 => 0.55,
        3..=4 => 0.4,
        _ => 0.22,
    };
    let md = min_start_distance(&gen.starts);
    assert!(md >= n as f32 * spread, "{tag}: starts too close ({md})");
    // heights for rendering
    let mut max_h = f32::MIN;
    for t in &map.tiles {
        assert!(t.height.is_finite());
        if t.terrain.is_water() {
            assert!(t.height < 0.0, "{tag}: water height {}", t.height);
        } else {
            assert!(t.height >= 0.0, "{tag}: land height {}", t.height);
        }
        max_h = max_h.max(t.height);
    }
    assert!(max_h <= 6.5, "{tag}: max height {max_h}");
}

fn run_kind(kind: MapKind) {
    let d = defs();
    for size in SIZES {
        for players in PLAYERS {
            let seed = seed_for(kind, size, players);
            let a = mapgen::generate(&d, kind, size, players, seed);
            check_map(kind, size, players, &a);
            let b = mapgen::generate(&d, kind, size, players, seed);
            assert!(a.map.tiles == b.map.tiles, "{kind:?} {size:?} {players}p: same seed must give identical tiles");
            assert_eq!(a.starts, b.starts, "{kind:?} {size:?} {players}p: same seed must give identical starts");
        }
    }
}

#[test]
fn continental() {
    run_kind(MapKind::Continental);
}

#[test]
fn highlands() {
    run_kind(MapKind::Highlands);
}

#[test]
fn islands() {
    run_kind(MapKind::Islands);
}

#[test]
fn lakes() {
    run_kind(MapKind::Lakes);
}

#[test]
fn steppe() {
    run_kind(MapKind::Steppe);
}

#[test]
fn desert() {
    run_kind(MapKind::Desert);
}

#[test]
fn tundra() {
    run_kind(MapKind::Tundra);
}

#[test]
fn archipelago() {
    run_kind(MapKind::Archipelago);
}

#[test]
fn peninsula() {
    run_kind(MapKind::Peninsula);
}

#[test]
fn rivers() {
    run_kind(MapKind::Rivers);
}
