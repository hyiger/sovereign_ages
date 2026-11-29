//! Pathfinding: A*, obstacles, unreachable goals, water rules, smoothing, determinism.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::pathfind::{self, PathRequest};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn flat(w: u32, h: u32) -> Map {
    let mut m = Map::new(w, h);
    for t in &mut m.tiles {
        t.terrain = Terrain::Grass;
    }
    m
}

fn set(m: &mut Map, x: i32, y: i32, t: Terrain) {
    m.tile_mut(x, y).terrain = t;
}

/// Every point along every segment (start → waypoints) lies on a passable tile.
fn path_ok(m: &Map, dom: Domain, embark: bool, from: Vec2, wps: &[Vec2]) -> bool {
    let mut a = from;
    for &b in wps {
        let n = ((b - a).length() / 0.05).ceil().max(1.0) as i32;
        for i in 0..=n {
            let p = a + (b - a) * (i as f32 / n as f32);
            if !pathfind::passable(m, dom, embark, Map::tile_of(p)) {
                return false;
            }
        }
        a = b;
    }
    true
}

fn length(from: Vec2, wps: &[Vec2]) -> f32 {
    let mut a = from;
    let mut l = 0.0;
    for &b in wps {
        l += a.distance(b);
        a = b;
    }
    l
}

#[test]
fn straight_line_on_open_ground() {
    let m = flat(64, 64);
    let from = Vec2::new(5.5, 5.5);
    let to = Vec2::new(40.3, 30.7);
    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached);
    assert_eq!(r.waypoints, vec![to], "open ground is a single straight segment");
    assert_eq!(pathfind::find_path(&m, Domain::Land, from, to, false).unwrap(), vec![to]);
}

#[test]
fn path_goes_around_a_wall() {
    let mut m = flat(64, 64);
    for y in 0..50 {
        set(&mut m, 20, y, Terrain::Mountain);
    }
    let from = Vec2::new(10.5, 10.5);
    let to = Vec2::new(30.5, 10.5);
    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached);
    assert_eq!(*r.waypoints.last().unwrap(), to);
    assert!(path_ok(&m, Domain::Land, false, from, &r.waypoints), "path crosses the wall: {:?}", r.waypoints);
    assert!(r.waypoints.iter().any(|p| p.y >= 49.5), "must use the gap at y >= 50: {:?}", r.waypoints);
    let l = length(from, &r.waypoints);
    assert!(l > 70.0 && l < 95.0, "detour length {l}");
    // smoothing: a handful of waypoints rather than one per tile
    assert!(r.waypoints.len() <= 6, "too many waypoints: {:?}", r.waypoints);
}

#[test]
fn path_goes_around_buildings() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("city").unwrap();
    let fp = d.building(city).footprint;
    // a row of cities between start and goal
    for k in 0..6 {
        w.spawn_building(&d, 0, city, IVec2::new(20, 10 + k * fp.1 as i32), true);
    }
    let from = Vec2::new(12.5, 20.5);
    let to = Vec2::new(32.5, 20.5);
    let r = pathfind::find_path_ex(&w.map, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached);
    assert!(path_ok(&w.map, Domain::Land, false, from, &r.waypoints));
    assert!(length(from, &r.waypoints) > 20.5);
}

#[test]
fn no_corner_cutting_between_diagonal_blocks() {
    let mut m = flat(16, 16);
    set(&mut m, 5, 5, Terrain::Mountain);
    set(&mut m, 6, 6, Terrain::Mountain);
    let from = Vec2::new(5.5, 6.5);
    let to = Vec2::new(6.5, 5.5);
    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached);
    assert!(path_ok(&m, Domain::Land, false, from, &r.waypoints), "{:?}", r.waypoints);
    assert!(length(from, &r.waypoints) > 2.5, "squeezed through the corner: {:?}", r.waypoints);
}

#[test]
fn unreachable_goal_ends_at_nearest_reachable_tile() {
    let mut m = flat(64, 64);
    // ring of mountains around (40, 40), radius 5
    for y in 34..=46 {
        for x in 34..=46 {
            let ring = (x - 40i32).abs().max((y - 40i32).abs());
            if ring == 5 {
                set(&mut m, x, y, Terrain::Mountain);
            }
        }
    }
    let from = Vec2::new(10.5, 40.5);
    let to = Vec2::new(40.5, 40.5);
    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(!r.reached);
    let end = *r.waypoints.last().unwrap();
    assert!(path_ok(&m, Domain::Land, false, from, &r.waypoints));
    // just outside the ring on the side facing the goal
    assert!(end.distance(to) <= 6.5 + 0.01, "ended at {end}");
    assert!(pathfind::passable(&m, Domain::Land, false, Map::tile_of(end)));
}

#[test]
fn goal_inside_building_ends_adjacent() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("city").unwrap();
    let b = w.spawn_building(&d, 0, city, IVec2::new(30, 30), true);
    let center = w.entities.get(b).unwrap().pos;
    let from = Vec2::new(10.5, 12.5);
    let r = pathfind::find_path_ex(&w.map, Domain::Land, from, center, false, pathfind::MAX_EXPANDED).unwrap();
    let end = *r.waypoints.last().unwrap();
    let be = w.entities.get(b).unwrap();
    assert!(w.edge_distance(&d, end, be) <= 1.0, "end {end} not adjacent to the building");
    assert!(pathfind::passable(&w.map, Domain::Land, false, Map::tile_of(end)));
    // the approach side faces the start (south-west of the city)
    assert!(end.x <= center.x + 0.01 || end.y <= center.y + 0.01, "went around to the far side: {end}");
}

#[test]
fn start_inside_blocked_tile_walks_out() {
    let mut m = flat(32, 32);
    set(&mut m, 10, 10, Terrain::Mountain);
    let from = Vec2::new(10.5, 10.5);
    let to = Vec2::new(20.5, 10.5);
    let wps = pathfind::find_path(&m, Domain::Land, from, to, false).unwrap();
    assert_eq!(*wps.last().unwrap(), to);
    assert!(pathfind::passable(&m, Domain::Land, false, Map::tile_of(wps[0])));
}

fn river_map() -> Map {
    let mut m = flat(64, 64);
    for y in 0..64 {
        for x in 30..34 {
            set(&mut m, x, y, Terrain::ShallowWater);
        }
    }
    m
}

#[test]
fn land_units_need_embark_to_cross_water() {
    let m = river_map();
    let from = Vec2::new(10.5, 20.5);
    let to = Vec2::new(50.5, 20.5);
    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(!r.reached, "cannot cross without boats");
    let end = *r.waypoints.last().unwrap();
    assert!(end.x < 30.0 && end.x > 28.0, "waits at the near shore: {end}");
    assert!(path_ok(&m, Domain::Land, false, from, &r.waypoints));

    let r = pathfind::find_path_ex(&m, Domain::Land, from, to, true, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached, "auto-embark crosses the river");
    assert_eq!(*r.waypoints.last().unwrap(), to);
    assert!(path_ok(&m, Domain::Land, true, from, &r.waypoints));
}

#[test]
fn embark_prefers_land_when_detour_is_short() {
    // a lake (not spanning the map): walking around is cheaper than 2.5x water cost
    let mut m = flat(64, 64);
    for y in 18..24 {
        for x in 28..36 {
            set(&mut m, x, y, Terrain::ShallowWater);
        }
    }
    let from = Vec2::new(20.5, 20.5);
    let to = Vec2::new(44.5, 20.5);
    let wps = pathfind::find_path(&m, Domain::Land, from, to, true).unwrap();
    assert!(path_ok(&m, Domain::Land, false, from, &wps), "should walk around the small lake: {wps:?}");
}

#[test]
fn ships_stay_on_water() {
    let m = river_map();
    let from = Vec2::new(31.5, 2.5);
    let to = Vec2::new(32.5, 60.5);
    let r = pathfind::find_path_ex(&m, Domain::Water, from, to, false, pathfind::MAX_EXPANDED).unwrap();
    assert!(r.reached);
    assert!(path_ok(&m, Domain::Water, false, from, &r.waypoints));
    // goal on land: ends on the water tile nearest to it
    let r = pathfind::find_path_ex(&m, Domain::Water, from, Vec2::new(45.5, 30.5), false, pathfind::MAX_EXPANDED).unwrap();
    let end = *r.waypoints.last().unwrap();
    assert!(m.tile(end.x as i32, end.y as i32).terrain.is_water());
    assert!(end.x > 32.0, "nearest water to the goal is on the east bank side: {end}");
    assert!(path_ok(&m, Domain::Water, false, from, &r.waypoints));
}

#[test]
fn air_paths_are_direct() {
    let mut m = river_map();
    for y in 0..64 {
        set(&mut m, 10, y, Terrain::Mountain);
    }
    let to = Vec2::new(50.5, 50.5);
    assert_eq!(pathfind::find_path(&m, Domain::Air, Vec2::new(2.5, 2.5), to, false).unwrap(), vec![to]);
}

#[test]
fn forest_is_avoided_when_the_detour_is_cheap() {
    let mut m = flat(48, 48);
    for y in 19..22 {
        for x in 20..23 {
            m.tile_mut(x, y).forest = 3;
        }
    }
    let from = Vec2::new(10.5, 20.5);
    let to = Vec2::new(34.5, 20.5);
    let wps = pathfind::find_path(&m, Domain::Land, from, to, false).unwrap();
    let mut a = from;
    for &b in &wps {
        let n = ((b - a).length() / 0.05).ceil().max(1.0) as i32;
        for i in 0..=n {
            let p = a + (b - a) * (i as f32 / n as f32);
            let t = Map::tile_of(p);
            assert_eq!(m.tile(t.x, t.y).forest, 0, "path enters the forest at {p}: {wps:?}");
        }
        a = b;
    }
}

#[test]
fn nearest_walkable_finds_closest_free_tile() {
    let mut m = flat(32, 32);
    for y in 8..13 {
        for x in 8..13 {
            set(&mut m, x, y, Terrain::Mountain);
        }
    }
    let t = pathfind::nearest_walkable(&m, Domain::Land, Vec2::new(10.5, 9.0)).unwrap();
    assert_eq!(t, IVec2::new(10, 7));
    assert_eq!(pathfind::nearest_walkable(&m, Domain::Land, Vec2::new(3.2, 3.2)), Some(IVec2::new(3, 3)));
    assert_eq!(pathfind::nearest_walkable(&m, Domain::Water, Vec2::new(3.2, 3.2)), None, "no water on the map");
}

#[test]
fn line_clear_respects_blocking_and_cost() {
    let mut m = flat(32, 32);
    set(&mut m, 10, 10, Terrain::Mountain);
    assert!(!pathfind::line_clear(&m, Domain::Land, false, Vec2::new(5.5, 10.5), Vec2::new(15.5, 10.5), 1.0));
    assert!(pathfind::line_clear(&m, Domain::Land, false, Vec2::new(5.5, 12.5), Vec2::new(15.5, 12.5), 1.0));
    m.tile_mut(10, 12).forest = 2;
    assert!(!pathfind::line_clear(&m, Domain::Land, false, Vec2::new(5.5, 12.5), Vec2::new(15.5, 12.5), 1.0));
    assert!(pathfind::line_clear(&m, Domain::Land, false, Vec2::new(5.5, 12.5), Vec2::new(15.5, 12.5), 1.5));
    // passing exactly through a corner touching a blocked tile is not clear
    assert!(!pathfind::line_clear(&m, Domain::Land, false, Vec2::new(9.0, 9.0), Vec2::new(12.0, 12.0), 2.0));
}

fn maze() -> Map {
    let mut m = flat(96, 96);
    let mut s: u32 = 12345;
    for y in 0..96 {
        for x in 0..96 {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            if (s >> 24) % 7 == 0 && !(x < 4 && y < 4) {
                set(&mut m, x, y, Terrain::Mountain);
            } else if (s >> 16) % 11 == 0 {
                m.tile_mut(x, y).forest = 2;
            }
        }
    }
    m
}

#[test]
fn batch_matches_sequential_and_is_deterministic() {
    let m = maze();
    let mut reqs = Vec::new();
    let mut s: u32 = 99;
    let mut rnd = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..64 {
        let from = Vec2::new(rnd() * 95.0, rnd() * 95.0);
        let to = Vec2::new(rnd() * 95.0, rnd() * 95.0);
        reqs.push(PathRequest { domain: Domain::Land, from, to, allow_embark: false });
    }
    let a = pathfind::solve_batch(&m, &reqs);
    let b = pathfind::solve_batch(&m, &reqs);
    assert_eq!(a, b);
    for (r, res) in reqs.iter().zip(a.iter()) {
        let seq = pathfind::find_path(&m, r.domain, r.from, r.to, r.allow_embark);
        assert_eq!(&seq, res);
        if let Some(wps) = res {
            let start_ok = pathfind::passable(&m, Domain::Land, false, Map::tile_of(r.from));
            if start_ok {
                assert!(path_ok(&m, Domain::Land, false, r.from, wps), "{:?} -> {:?}: {wps:?}", r.from, r.to);
            }
        }
    }
    let ex = pathfind::solve_batch_ex(&m, &reqs, pathfind::MAX_EXPANDED);
    for (x, y) in ex.iter().zip(a.iter()) {
        assert_eq!(x.as_ref().map(|r| &r.waypoints), y.as_ref());
    }
}

#[test]
fn node_budget_bounds_the_search() {
    let mut m = flat(200, 200);
    // goal enclosed: a full search would expand the whole map
    for y in 150..=160 {
        for x in 150..=160 {
            if (x - 155i32).abs().max((y - 155i32).abs()) == 5 {
                set(&mut m, x, y, Terrain::Mountain);
            }
        }
    }
    let r = pathfind::find_path_ex(&m, Domain::Land, Vec2::new(5.5, 5.5), Vec2::new(155.5, 155.5), false, 500).unwrap();
    assert!(!r.reached);
    assert!(!r.waypoints.is_empty(), "makes progress toward the goal");
}
