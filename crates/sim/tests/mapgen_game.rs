//! Map generator integration: matches start on every map kind, generation is
//! independent of the rayon thread count, kinds have distinct character, and
//! Huge maps generate quickly.

use sovereign_sim::defs::{DepositKind, Defs};
use sovereign_sim::map::{Map, MapKind, MapSize, Terrain};
use sovereign_sim::mapgen;
use sovereign_sim::prelude::*;
use std::sync::{Arc, OnceLock};

fn defs() -> Arc<Defs> {
    static D: OnceLock<Arc<Defs>> = OnceLock::new();
    D.get_or_init(|| Arc::new(sovereign_sim::data::load_embedded())).clone()
}

fn setup(kind: MapKind, size: MapSize, players: usize, seed: u64) -> MatchSetup {
    MatchSetup {
        seed,
        map_kind: kind,
        map_size: size,
        players: (0..players)
            .map(|i| PlayerSetup {
                name: format!("P{i}"),
                nation: None,
                team: i as u8,
                color: PLAYER_COLORS[i % 8],
                controller: Controller::Human,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn game_new_works_on_every_map_kind() {
    let d = defs();
    let city = d.city_building().expect("city building");
    for kind in MapKind::ALL {
        for (size, players) in [(MapSize::Tiny, 2), (MapSize::Small, 4), (MapSize::Medium, 8)] {
            let mut g = Game::new(d.clone(), setup(kind, size, players, 99 + kind as u64));
            let n = size.tiles();
            assert_eq!((g.world.map.w, g.world.map.h), (n, n));
            assert_eq!(g.world.players.len(), players);
            for p in 0..players {
                let cities: Vec<_> = g
                    .world
                    .entities
                    .iter()
                    .filter(|e| e.owner == p as u8 && e.building_type() == Some(city))
                    .collect();
                assert_eq!(cities.len(), 1, "{kind:?}: player {p} starts with one city");
                let c = cities[0];
                let t = Map::tile_of(c.pos);
                assert!(g.world.map.tile(t.x, t.y).terrain.buildable(), "{kind:?}: city on {:?}", g.world.map.tile(t.x, t.y).terrain);
                // every starting unit stands on walkable land
                for u in g.world.entities.iter().filter(|e| e.owner == p as u8 && e.is_unit()) {
                    let t = Map::tile_of(u.pos);
                    assert!(g.world.map.tile(t.x, t.y).terrain.land_passable(), "{kind:?}: unit spawned on {:?}", g.world.map.tile(t.x, t.y).terrain);
                }
            }
            g.run_ticks(10);
        }
    }
}

#[test]
fn same_setup_same_map_through_game() {
    let d = defs();
    for kind in [MapKind::Islands, MapKind::Rivers, MapKind::Peninsula] {
        let a = Game::new(d.clone(), setup(kind, MapSize::Small, 3, 1234));
        let b = Game::new(d.clone(), setup(kind, MapSize::Small, 3, 1234));
        assert!(a.world.map.tiles == b.world.map.tiles, "{kind:?}");
        let c = Game::new(d.clone(), setup(kind, MapSize::Small, 3, 1235));
        assert!(a.world.map.tiles != c.world.map.tiles, "{kind:?}: different seeds should differ");
    }
}

#[test]
fn independent_of_thread_count() {
    let d = defs();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let four = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    for kind in MapKind::ALL {
        let a = one.install(|| mapgen::generate(&d, kind, MapSize::Large, 6, 777));
        let b = four.install(|| mapgen::generate(&d, kind, MapSize::Large, 6, 777));
        assert!(a.map.tiles == b.map.tiles, "{kind:?}: tiles differ between 1 and 4 threads");
        assert_eq!(a.starts, b.starts, "{kind:?}");
    }
}

#[test]
fn seeds_vary_the_map() {
    let d = defs();
    for kind in MapKind::ALL {
        let a = mapgen::generate(&d, kind, MapSize::Tiny, 2, 1);
        let b = mapgen::generate(&d, kind, MapSize::Tiny, 2, 2);
        let differing = a.map.tiles.iter().zip(&b.map.tiles).filter(|(x, y)| x.terrain != y.terrain).count();
        assert!(differing > a.map.tiles.len() / 50, "{kind:?}: seeds 1 and 2 nearly identical ({differing} tiles differ)");
    }
}

#[test]
fn odd_player_counts_and_sizes() {
    let d = defs();
    for kind in MapKind::ALL {
        for (size, players) in [(MapSize::Small, 1), (MapSize::Small, 3), (MapSize::Large, 5), (MapSize::Large, 7), (MapSize::Tiny, 6)] {
            let g = mapgen::generate(&d, kind, size, players, 4242 + players as u64);
            assert_eq!(g.starts.len(), players);
            if let Err(e) = mapgen::validate(&d, kind, &g) {
                panic!("{kind:?} {size:?} {players}p:\n{e}");
            }
        }
        // no players: still a valid map, no starts
        let g = mapgen::generate(&d, kind, MapSize::Tiny, 0, 5);
        assert!(g.starts.is_empty());
        assert_eq!(g.map.tiles.len(), 128 * 128);
    }
}

#[test]
fn many_seeds_hold_the_guarantees() {
    let d = defs();
    for kind in MapKind::ALL {
        for seed in 0..6u64 {
            let players = 2 + (seed as usize * 3) % 7;
            let g = mapgen::generate(&d, kind, MapSize::Small, players, seed * 31 + 7);
            if let Err(e) = mapgen::validate(&d, kind, &g) {
                panic!("{kind:?} seed {seed} {players}p:\n{e}");
            }
        }
    }
}

#[test]
fn descriptions() {
    let mut seen = Vec::new();
    for kind in MapKind::ALL {
        let s = mapgen::describe(kind);
        assert!(!s.is_empty() && s.len() < 140 && !s.contains('\n'), "{kind:?}: {s}");
        assert!(!seen.contains(&s), "{kind:?}: duplicate description");
        seen.push(s);
    }
}

#[derive(Default, Debug)]
struct Stats {
    water: f32,
    deep: f32,
    mountain: f32,
    hills: f32,
    forest: f32,
    desert: f32,
    cold: f32,
    marsh: f32,
    oil: usize,
    fish: usize,
    ore: usize,
    land_components: usize,
}

fn stats(kind: MapKind) -> Stats {
    let d = defs();
    let g = mapgen::generate(&d, kind, MapSize::Medium, 4, 2024);
    let map = &g.map;
    let n = map.tiles.len() as f32;
    let land = map.tiles.iter().filter(|t| !t.terrain.is_water()).count().max(1) as f32;
    let count = |f: &dyn Fn(&sovereign_sim::map::Tile) -> bool| map.tiles.iter().filter(|t| f(t)).count() as f32;
    // 4-connected land components of at least 20 tiles
    let w = map.w as i32;
    let mut seen = vec![false; map.tiles.len()];
    let mut comps = 0;
    for start in 0..map.tiles.len() {
        if seen[start] || !map.tiles[start].terrain.land_passable() {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut size = 0;
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i as i32 % w, i as i32 / w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < w && ny < w {
                    let j = (ny * w + nx) as usize;
                    if !seen[j] && map.tiles[j].terrain.land_passable() {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        if size >= 20 {
            comps += 1;
        }
    }
    Stats {
        water: count(&|t| t.terrain.is_water()) / n,
        deep: count(&|t| t.terrain == Terrain::DeepWater) / n,
        mountain: count(&|t| t.terrain == Terrain::Mountain) / land,
        hills: count(&|t| t.terrain == Terrain::Hills) / land,
        forest: count(&|t| t.forest > 0) / land,
        desert: count(&|t| matches!(t.terrain, Terrain::Desert | Terrain::Sand)) / land,
        cold: count(&|t| matches!(t.terrain, Terrain::Tundra | Terrain::Snow)) / land,
        marsh: count(&|t| t.terrain == Terrain::Marsh) / land,
        oil: map.tiles.iter().filter(|t| t.deposit == Some(DepositKind::Oil)).count(),
        fish: map.tiles.iter().filter(|t| t.deposit == Some(DepositKind::Fish)).count(),
        ore: map.tiles.iter().filter(|t| t.deposit == Some(DepositKind::Ore)).count(),
        land_components: comps,
    }
}

#[test]
fn kinds_have_distinct_character() {
    use MapKind::*;
    let s: Vec<(MapKind, Stats)> = MapKind::ALL.iter().map(|&k| (k, stats(k))).collect();
    let get = |k: MapKind| &s.iter().find(|e| e.0 == k).unwrap().1;
    for (k, st) in &s {
        assert!(st.ore >= 8 * 2, "{k:?}: ore {st:?}");
        assert!(st.oil >= 4, "{k:?}: every map has some oil {st:?}");
    }
    let c = get(Continental);
    assert!(c.water > 0.1 && c.water < 0.45 && c.land_components <= 4, "Continental {c:?}");
    let h = get(Highlands);
    assert!(h.mountain > 0.1 && h.mountain + h.hills > 0.3 && h.water < 0.05, "Highlands {h:?}");
    let i = get(Islands);
    assert!(i.water > 0.45 && i.land_components >= 6 && i.fish >= 20, "Islands {i:?}");
    let l = get(Lakes);
    assert!(l.water > 0.04 && l.water < 0.3 && l.deep > 0.0 && l.forest > 0.15, "Lakes {l:?}");
    let st = get(Steppe);
    assert!(st.forest < 0.1 && st.mountain < 0.05 && st.water < 0.03, "Steppe {st:?}");
    let de = get(Desert);
    assert!(de.desert > 0.5 && de.forest < 0.08 && de.oil > st.oil, "Desert {de:?}");
    let t = get(Tundra);
    assert!(t.cold > 0.6 && t.forest > 0.25 && t.oil > st.oil, "Tundra {t:?}");
    let a = get(Archipelago);
    assert!(a.water > 0.45 && a.land_components >= 15 && a.land_components > i.land_components, "Archipelago {a:?}");
    let p = get(Peninsula);
    assert!(p.water > 0.15 && p.water < 0.5, "Peninsula {p:?}");
    let r = get(Rivers);
    assert!(r.water > 0.015 && r.deep == 0.0 && r.marsh > 0.0, "Rivers {r:?}");
}

#[test]
fn huge_maps_generate_quickly() {
    let d = defs();
    // warm up the thread pool and allocator
    let _ = mapgen::generate(&d, MapKind::Continental, MapSize::Tiny, 2, 1);
    let mut worst = std::time::Duration::ZERO;
    for kind in MapKind::ALL {
        // best of three runs, so other tests running in parallel do not skew the number
        let mut best = std::time::Duration::MAX;
        for _ in 0..3 {
            let t0 = std::time::Instant::now();
            let g = mapgen::generate(&d, kind, MapSize::Huge, 8, 31337);
            best = best.min(t0.elapsed());
            assert_eq!(g.map.w, 288);
        }
        worst = worst.max(best);
    }
    eprintln!("worst Huge generation: {worst:?}");
    // The target is 300 ms in optimised builds (debug builds get 10x). Wall-clock
    // time on a shared or busy machine can exceed it without a regression, so the
    // test fails only past 3x the target (a real slowdown) and warns in between.
    let target = if cfg!(debug_assertions) { 3000 } else { 300 };
    if worst.as_millis() >= target {
        eprintln!("warning: worst Huge generation {worst:?} is over the {target} ms target (busy machine?)");
    }
    assert!(worst.as_millis() < 3 * target, "Huge map took {worst:?}, over 3x the {target} ms target");
}
