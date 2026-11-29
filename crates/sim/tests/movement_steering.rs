//! Movement: path following, speed, separation, footprints, water, groups, stuck handling.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{behavior, commands, movement, pathfind};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap().idx()][0]
}

/// One tick of the systems this module owns (behavior + movement), like `Game::step`.
fn tick(d: &Defs, w: &mut World) {
    w.tick += 1;
    w.time += w.dt(d);
    for e in w.entities.iter_mut() {
        e.prev_pos = e.pos;
    }
    w.rebuild_spatial(d);
    behavior::update(d, w);
    movement::update(d, w);
    w.cleanup_dead(d);
}

fn pos(w: &World, id: EntityId) -> Vec2 {
    w.entities.get(id).unwrap().pos
}

fn speed(d: &Defs, w: &World, id: EntityId) -> f32 {
    w.unit_stat(d, w.entities.get(id).unwrap(), UnitStat::Speed)
}

fn run_until_stopped(d: &Defs, w: &mut World, id: EntityId, max: u32) -> u32 {
    for t in 1..=max {
        tick(d, w);
        if !movement::is_moving(w, id) {
            return t;
        }
    }
    panic!("unit still moving after {max} ticks at {}", pos(w, id));
}

#[test]
fn unit_reaches_destination_at_its_speed() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let goal = Vec2::new(30.5, 10.5);
    movement::set_destination(&mut w, u, goal);
    assert!(movement::is_moving(&w, u));
    assert!(!movement::arrived(&w, u, 0.5));
    let ticks = run_until_stopped(&d, &mut w, u, 2000);
    assert!(pos(&w, u).distance(goal) < 0.05, "ended at {}", pos(&w, u));
    assert!(movement::arrived(&w, u, 0.1));
    let expected = 20.0 / speed(&d, &w, u) * d.rules.ticks_per_second as f32;
    assert!((ticks as f32 - expected).abs() <= expected * 0.05 + 2.0, "took {ticks} ticks, expected ~{expected}");
    let e = w.entities.get(u).unwrap();
    assert_eq!(e.u().vel, Vec2::ZERO);
    assert!(e.facing.abs() < 0.05, "faces +x after walking east: {}", e.facing);
}

#[test]
fn same_destination_twice_keeps_the_path() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    movement::set_destination(&mut w, u, Vec2::new(40.5, 40.5));
    for _ in 0..10 {
        tick(&d, &mut w);
    }
    let before = w.entities.get(u).unwrap().u().path.clone();
    movement::set_destination(&mut w, u, Vec2::new(40.5, 40.5));
    assert!(!w.entities.get(u).unwrap().u().mv.pending);
    assert_eq!(w.entities.get(u).unwrap().u().path, before);
}

#[test]
fn forest_and_rough_terrain_slow_units() {
    let d = defs();
    let mut plain = World::new_flat(&d, 64, 64, 1);
    let mut slow = World::new_flat(&d, 64, 64, 1);
    for y in 0..64 {
        for x in 0..64 {
            slow.map.tile_mut(x, y).forest = 2;
        }
    }
    let ut = line_unit(&d, "heavy_inf");
    let a = plain.spawn_unit(&d, 0, ut, Vec2::new(5.5, 5.5));
    let b = slow.spawn_unit(&d, 0, ut, Vec2::new(5.5, 5.5));
    movement::set_destination(&mut plain, a, Vec2::new(25.5, 5.5));
    movement::set_destination(&mut slow, b, Vec2::new(25.5, 5.5));
    let ta = run_until_stopped(&d, &mut plain, a, 3000);
    let tb = run_until_stopped(&d, &mut slow, b, 3000);
    let ratio = tb as f32 / ta as f32;
    assert!((ratio - 1.5).abs() < 0.1, "forest (cost 1.5) should take 1.5x as long: {ta} vs {tb}");
}

#[test]
fn overlapping_units_separate() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let ut = line_unit(&d, "heavy_inf");
    let r = d.unit(ut).radius;
    let ids: Vec<EntityId> = (0..12).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(20.5 + (i % 2) as f32 * 0.01, 20.5))).collect();
    for _ in 0..120 {
        tick(&d, &mut w);
    }
    for (i, &a) in ids.iter().enumerate() {
        for &b in &ids[i + 1..] {
            let dd = pos(&w, a).distance(pos(&w, b));
            assert!(dd >= 2.0 * r * 0.9, "units still overlap: {dd}");
        }
        assert!(pos(&w, a).distance(Vec2::new(20.5, 20.5)) < 4.0, "pushed too far");
    }
}

#[test]
fn separation_never_pushes_into_blocked_tiles() {
    let d = defs();
    let mut w = World::new_flat(&d, 32, 32, 1);
    for y in 0..32 {
        for x in 0..32 {
            if x != 10 {
                w.map.tile_mut(x, y).terrain = Terrain::Mountain;
            }
        }
    }
    // a one-tile-wide corridor crowded with units
    let ut = line_unit(&d, "heavy_inf");
    let ids: Vec<EntityId> = (0..8).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(10.5, 15.0 + i as f32 * 0.1))).collect();
    for _ in 0..100 {
        tick(&d, &mut w);
        for &id in &ids {
            let t = Map::tile_of(pos(&w, id));
            assert_eq!(t.x, 10, "pushed out of the corridor");
        }
    }
}

#[test]
fn units_inside_footprints_are_pushed_out() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let ut = line_unit(&d, "worker");
    let u = w.spawn_unit(&d, 0, ut, Vec2::new(21.4, 21.6));
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(20, 20), false);
    tick(&d, &mut w);
    let p = pos(&w, u);
    assert!(w.map.land_walkable(p.x as i32, p.y as i32), "still inside the footprint at {p}");
    let be = w.entities.get(b).unwrap();
    assert!(w.edge_distance(&d, p, be) < 1.0, "moved further than needed: {p}");
}

#[test]
fn units_never_end_inside_buildings_after_moving_through_a_town() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    for by in 0..4 {
        for bx in 0..4 {
            w.spawn_building(&d, 0, farm, IVec2::new(16 + bx * 4, 16 + by * 4), true);
        }
    }
    let ut = line_unit(&d, "heavy_inf");
    let units: Vec<EntityId> = (0..16).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(10.5 + (i % 4) as f32, 10.5 + (i / 4) as f32))).collect();
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target: Vec2::new(40.0, 40.0), queue: false, attack_move: false }).unwrap();
    for _ in 0..600 {
        tick(&d, &mut w);
        for &u in &units {
            let p = pos(&w, u);
            assert!(w.map.land_walkable(p.x as i32, p.y as i32), "unit inside a building at {p}");
        }
    }
    for &u in &units {
        assert!(!movement::is_moving(&w, u));
        assert!(pos(&w, u).distance(Vec2::new(40.0, 40.0)) < 4.5, "did not arrive: {}", pos(&w, u));
    }
}

#[test]
fn group_moves_at_the_slowest_speed() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 96, 1);
    let fast = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(10.5, 10.5));
    let slow = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(11.5, 10.5));
    assert!(speed(&d, &w, fast) > speed(&d, &w, slow) * 1.3, "test needs a fast and a slow unit");
    commands::apply(&d, &mut w, 0, &Command::Move { units: vec![fast, slow], target: Vec2::new(60.0, 10.5), queue: false, attack_move: false }).unwrap();
    let mut t_fast = None;
    let mut t_slow = None;
    for t in 0..2000u32 {
        tick(&d, &mut w);
        if t_fast.is_none() && !movement::is_moving(&w, fast) && t > 2 {
            t_fast = Some(t);
        }
        if t_slow.is_none() && !movement::is_moving(&w, slow) && t > 2 {
            t_slow = Some(t);
        }
        if t_fast.is_some() && t_slow.is_some() {
            break;
        }
    }
    let (tf, ts) = (t_fast.unwrap() as i64, t_slow.unwrap() as i64);
    assert!((tf - ts).abs() <= 20, "group should arrive together: fast {tf} slow {ts}");

    // a lone unit is not slowed down
    let lone = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(10.5, 50.5));
    commands::apply(&d, &mut w, 0, &Command::Move { units: vec![lone], target: Vec2::new(60.5, 50.5), queue: false, attack_move: false }).unwrap();
    let tl = run_until_stopped(&d, &mut w, lone, 2000) as i64;
    assert!(tl < ts * 3 / 4, "lone scout {tl} vs group {ts}");
}

fn river_world(d: &Defs) -> World {
    let mut w = World::new_flat(d, 64, 48, 2);
    for y in 0..48 {
        for x in 30..34 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    w
}

#[test]
fn land_units_stop_at_the_shore_without_boats() {
    let d = defs();
    let mut w = river_world(&d);
    assert!(!movement::can_embark(&d, &w, 0));
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(20.5, 20.5));
    movement::set_destination(&mut w, u, Vec2::new(45.5, 20.5));
    run_until_stopped(&d, &mut w, u, 2000);
    let p = pos(&w, u);
    assert!(p.x < 30.0 && p.x > 27.5, "waits at the shore: {p}");
    assert!(movement::path_failed(&w, u));
    assert!(!w.entities.get(u).unwrap().u().embarked);
}

#[test]
fn land_units_embark_with_a_coastal_building() {
    let d = defs();
    let mut w = river_world(&d);
    let dock = d.building_id("dock").unwrap();
    assert!(d.building(dock).placement.coastal);
    w.spawn_building(&d, 0, dock, IVec2::new(26, 2), true);
    assert!(movement::can_embark(&d, &w, 0));
    assert!(!movement::can_embark(&d, &w, 1));
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(20.5, 20.5));
    let goal = Vec2::new(45.5, 20.5);
    movement::set_destination(&mut w, u, goal);
    let mut saw_embarked = false;
    for _ in 0..2000 {
        tick(&d, &mut w);
        saw_embarked |= w.entities.get(u).unwrap().u().embarked;
        if !movement::is_moving(&w, u) {
            break;
        }
    }
    assert!(saw_embarked, "crossing water sets the embarked flag");
    assert!(pos(&w, u).distance(goal) < 0.1, "crossed the river: {}", pos(&w, u));
    assert!(!w.entities.get(u).unwrap().u().embarked, "disembarked on arrival");
    assert!(!movement::path_failed(&w, u));
}

#[test]
fn ships_stay_on_water() {
    let d = defs();
    let mut w = river_world(&d);
    let ship = w.spawn_unit(&d, 0, line_unit(&d, "light_ship"), Vec2::new(31.5, 3.5));
    // goal on land: the ship goes as close as the water allows
    movement::set_destination(&mut w, ship, Vec2::new(50.5, 40.5));
    for _ in 0..1500 {
        tick(&d, &mut w);
        let p = pos(&w, ship);
        assert!(w.map.tile(p.x as i32, p.y as i32).terrain.is_water(), "ship on land at {p}");
        if !movement::is_moving(&w, ship) {
            break;
        }
    }
    let p = pos(&w, ship);
    assert!(p.y > 36.0 && p.x > 32.0, "ship went toward the goal: {p}");
    // a ship spawned on land is put back into the water
    let s2 = w.spawn_unit(&d, 0, line_unit(&d, "light_ship"), Vec2::new(28.5, 10.5));
    tick(&d, &mut w);
    let p = pos(&w, s2);
    assert!(w.map.tile(p.x as i32, p.y as i32).terrain.is_water(), "ship moved onto water: {p}");
}

#[test]
fn unreachable_destination_stops_near_it() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    for y in 34..=46 {
        for x in 34..=46 {
            if (x - 40i32).abs().max((y - 40i32).abs()) == 4 {
                w.map.tile_mut(x, y).terrain = Terrain::Mountain;
            }
        }
    }
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 40.5));
    movement::set_destination(&mut w, u, Vec2::new(40.5, 40.5));
    run_until_stopped(&d, &mut w, u, 3000);
    let p = pos(&w, u);
    assert!(p.distance(Vec2::new(40.5, 40.5)) < 6.0, "stopped near the enclosure: {p}");
    assert!(movement::path_failed(&w, u));
}

#[test]
fn blocked_path_triggers_repath() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 30.5));
    let goal = Vec2::new(50.5, 30.5);
    movement::set_destination(&mut w, u, goal);
    for _ in 0..20 {
        tick(&d, &mut w);
    }
    // a wall of buildings appears across the straight path (passability changed)
    let city = d.building_id("city").unwrap();
    let fp = d.building(city).footprint.1 as i32;
    for k in 0..5 {
        w.spawn_building(&d, 0, city, IVec2::new(25, 21 + k * fp), true);
    }
    run_until_stopped(&d, &mut w, u, 4000);
    assert!(pos(&w, u).distance(goal) < 0.2, "walked around the new wall: {}", pos(&w, u));
}

#[test]
fn crowd_converging_settles() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let ut = line_unit(&d, "heavy_inf");
    let units: Vec<EntityId> = (0..30).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(5.5 + (i % 6) as f32, 5.5 + (i / 6) as f32))).collect();
    // every unit to the very same point (no formation spread)
    for &u in &units {
        movement::set_destination(&mut w, u, Vec2::new(40.5, 40.5));
    }
    for _ in 0..1200 {
        tick(&d, &mut w);
    }
    for &u in &units {
        assert!(!movement::is_moving(&w, u), "unit never settled");
        assert!(pos(&w, u).distance(Vec2::new(40.5, 40.5)) < 4.0);
    }
}

#[test]
fn air_units_ignore_terrain() {
    let d = defs();
    let Some(air) = d.units.iter().position(|u| u.domain == Domain::Air) else { return };
    let ut = UnitTypeId(air as u16);
    let mut w = World::new_flat(&d, 64, 64, 1);
    for y in 0..64 {
        w.map.tile_mut(20, y).terrain = Terrain::Mountain;
    }
    let u = w.spawn_unit(&d, 0, ut, Vec2::new(10.5, 10.5));
    movement::set_destination(&mut w, u, Vec2::new(30.5, 10.5));
    run_until_stopped(&d, &mut w, u, 2000);
    assert!(pos(&w, u).distance(Vec2::new(30.5, 10.5)) < 0.1);
}

#[test]
fn stop_halts_immediately() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    movement::set_destination(&mut w, u, Vec2::new(40.5, 10.5));
    for _ in 0..10 {
        tick(&d, &mut w);
    }
    movement::stop(&mut w, u);
    let p = pos(&w, u);
    tick(&d, &mut w);
    assert_eq!(pos(&w, u), p);
    assert!(movement::arrived(&w, u, 0.0));
}

#[test]
fn movement_is_deterministic() {
    let d = defs();
    let run = || {
        let mut w = World::new_flat(&d, 96, 96, 2);
        for y in 10..80 {
            w.map.tile_mut(48, y).terrain = Terrain::Mountain;
        }
        for y in 30..40 {
            for x in 20..30 {
                w.map.tile_mut(x, y).forest = 2;
            }
        }
        let ut = line_unit(&d, "heavy_inf");
        let cav = line_unit(&d, "light_cav");
        let mut ids = Vec::new();
        for i in 0..120 {
            let t = if i % 3 == 0 { cav } else { ut };
            ids.push(w.spawn_unit(&d, (i % 2) as PlayerId, t, Vec2::new(5.0 + (i % 12) as f32 * 0.7, 5.0 + (i / 12) as f32 * 0.7)));
        }
        let (a, b): (Vec<EntityId>, Vec<EntityId>) = ids.iter().partition(|id| w.entities.get(**id).unwrap().owner == 0);
        commands::apply(&d, &mut w, 0, &Command::Move { units: a, target: Vec2::new(80.0, 60.0), queue: false, attack_move: false }).unwrap();
        commands::apply(&d, &mut w, 1, &Command::Move { units: b, target: Vec2::new(70.0, 20.0), queue: false, attack_move: false }).unwrap();
        for _ in 0..400 {
            tick(&d, &mut w);
        }
        ids.iter().map(|id| (pos(&w, *id), w.entities.get(*id).unwrap().facing)).collect::<Vec<_>>()
    };
    let a = run();
    let b = run();
    for (x, y) in a.iter().zip(b.iter()) {
        assert_eq!(x.0.to_array().map(f32::to_bits), y.0.to_array().map(f32::to_bits));
        assert_eq!(x.1.to_bits(), y.1.to_bits());
    }
}

#[test]
fn game_loop_moves_units_and_survives_save_load() {
    let d = defs();
    let mut g = sovereign_sim::game::quick_game(d.clone(), 11);
    let units: Vec<EntityId> = g.world.entities.iter().filter(|e| e.owner == 0 && e.is_unit()).map(|e| e.id).collect();
    if units.is_empty() {
        return; // no starting units in this data set
    }
    let start: Vec<Vec2> = units.iter().map(|u| pos(&g.world, *u)).collect();
    let c = start.iter().fold(Vec2::ZERO, |a, b| a + *b) / start.len() as f32;
    let target = g.world.map.clamp_pos(c + Vec2::new(12.0, 8.0));
    g.command(0, Command::Move { units: units.clone(), target, queue: false, attack_move: false });
    g.run_ticks(60);
    let s = g.save().unwrap();
    let mut g2 = Game::load(d.clone(), &s).unwrap();
    g.run_ticks(400);
    g2.run_ticks(400);
    for (k, u) in units.iter().enumerate() {
        let (Some(a), Some(b)) = (g.world.entities.get(*u), g2.world.entities.get(*u)) else { continue };
        assert_eq!(a.pos, b.pos, "save/load changed the outcome");
        let p = a.pos;
        assert!(pathfind::passable(&g.world.map, Domain::Land, true, Map::tile_of(p)) || a.u().garrisoned_in.is_some(), "unit {k} on a blocked tile at {p}");
    }
    let moved = units.iter().filter(|u| g.world.entities.get(**u).map_or(false, |e| e.pos.distance(target) < 8.0)).count();
    assert!(moved * 2 >= units.len(), "most units reached the target area ({moved}/{})", units.len());
}

#[test]
fn group_squeezes_through_a_gap() {
    let d = defs();
    let mut w = World::new_flat(&d, 80, 80, 1);
    // wall at x = 30 with a 3-tile gap at y = 38..41
    for y in 0..80 {
        if !(38..41).contains(&y) {
            w.map.tile_mut(30, y).terrain = Terrain::Mountain;
        }
    }
    let ut = line_unit(&d, "heavy_inf");
    let units: Vec<EntityId> = (0..40).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(8.5 + (i % 8) as f32, 10.5 + (i / 8) as f32))).collect();
    let target = Vec2::new(55.0, 15.0);
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target, queue: false, attack_move: false }).unwrap();
    let mut max_stuck = 0u16;
    let mut done_at = None;
    for t in 0..4000u32 {
        tick(&d, &mut w);
        for &u in &units {
            max_stuck = max_stuck.max(w.entities.get(u).unwrap().u().stuck_ticks);
        }
        if units.iter().all(|&u| !movement::is_moving(&w, u)) {
            done_at = Some(t);
            break;
        }
    }
    let t = done_at.expect("group never arrived");
    let gap = Vec2::new(30.5, 39.5);
    let ideal = (Vec2::new(12.0, 12.0).distance(gap) + gap.distance(target)) / speed(&d, &w, units[0]) * d.rules.ticks_per_second as f32;
    println!("group through gap: {t} ticks (ideal {ideal:.0}), max stuck ticks {max_stuck}");
    assert!((t as f32) < ideal * 2.0, "took {t} ticks (ideal {ideal})");
    for &u in &units {
        let p = pos(&w, u);
        assert!(p.x > 30.0, "unit left behind at {p}");
        assert!(p.distance(target) < 6.0, "unit far from the target: {p}");
    }
}

#[test]
fn nearest_walkable_helper_used_by_resolution() {
    let d = defs();
    let w = World::new_flat(&d, 16, 16, 1);
    assert_eq!(pathfind::nearest_walkable(&w.map, Domain::Land, Vec2::new(3.5, 3.5)), Some(IVec2::new(3, 3)));
}
