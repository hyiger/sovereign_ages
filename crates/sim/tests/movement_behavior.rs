//! Behaviour: the per-unit order state machine.
//!
//! These tests drive only behavior + movement. Calls into combat/economy/production
//! go through their public API; assertions accept both the placeholder results of
//! those modules and their real behaviour where the outcome depends on them.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{behavior, commands, economy, movement};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap().idx()][0]
}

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

fn ticks(d: &Defs, w: &mut World, n: u32) {
    for _ in 0..n {
        tick(d, w);
    }
}

fn pos(w: &World, id: EntityId) -> Vec2 {
    w.entities.get(id).unwrap().pos
}

fn order(w: &World, id: EntityId) -> Order {
    w.entities.get(id).unwrap().u().order.clone()
}

fn edge(d: &Defs, w: &World, u: EntityId, b: EntityId) -> f32 {
    w.edge_distance(d, pos(w, u), w.entities.get(b).unwrap())
}

/// Chasers re-path when the target moved this far, so they can trail by about that much.
const RETARGET_GAP: f32 = behavior::RETARGET_DIST + 1.5;

fn mv(target: Vec2) -> Order {
    Order::Move { target, attack_move: false }
}

#[test]
fn move_completes_and_queue_pops() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    behavior::issue(&mut w, u, mv(Vec2::new(20.5, 10.5)), false);
    behavior::issue(&mut w, u, mv(Vec2::new(20.5, 20.5)), true);
    assert_eq!(w.entities.get(u).unwrap().u().queue.len(), 1);
    let mut saw_second = false;
    for _ in 0..600 {
        tick(&d, &mut w);
        if !saw_second && order(&w, u) == mv(Vec2::new(20.5, 20.5)) {
            saw_second = true;
            assert!(pos(&w, u).distance(Vec2::new(20.5, 10.5)) < 0.5, "second leg started only after the first");
        }
        if saw_second && order(&w, u) == Order::Idle {
            break;
        }
    }
    assert!(saw_second);
    assert_eq!(order(&w, u), Order::Idle);
    assert!(pos(&w, u).distance(Vec2::new(20.5, 20.5)) < 0.1);
}

#[test]
fn issue_replaces_and_queue_on_idle_starts_immediately() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    behavior::issue(&mut w, u, mv(Vec2::new(30.5, 10.5)), true);
    assert_eq!(order(&w, u), mv(Vec2::new(30.5, 10.5)), "queueing onto an idle unit starts it");
    ticks(&d, &mut w, 10);
    behavior::issue(&mut w, u, mv(Vec2::new(10.5, 30.5)), false);
    ticks(&d, &mut w, 20);
    assert!(pos(&w, u).y > 11.5, "follows the new order");
    commands::apply(&d, &mut w, 0, &Command::Stop { units: vec![u] }).unwrap();
    let p = pos(&w, u);
    ticks(&d, &mut w, 5);
    assert_eq!(order(&w, u), Order::Idle);
    assert!(pos(&w, u).distance(p) < 0.01, "stopped");
}

#[test]
fn attack_chases_and_ends_when_the_target_dies() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    // a fast attacker chasing a slower target
    let a = w.spawn_unit(&d, 0, line_unit(&d, "light_cav"), Vec2::new(10.5, 10.5));
    let t = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(25.5, 10.5));
    let sp = |id| w.unit_stat(&d, w.entities.get(id).unwrap(), UnitStat::Speed);
    assert!(sp(a) > sp(t) * 1.2);
    behavior::issue(&mut w, a, Order::Attack { target: t }, false);
    behavior::issue(&mut w, a, mv(Vec2::new(5.5, 5.5)), true);
    ticks(&d, &mut w, 2);
    assert_eq!(w.entities.get(a).unwrap().target, Some(t), "explicit attack sets the combat target");
    // target walks away: the attacker re-paths after it
    behavior::issue(&mut w, t, mv(Vec2::new(25.5, 40.5)), false);
    let mut min_gap = f32::MAX;
    for _ in 0..200 {
        tick(&d, &mut w);
        min_gap = min_gap.min(pos(&w, a).distance(pos(&w, t)));
    }
    assert!(min_gap < 2.0, "attacker catches up with the moving target: gap {min_gap}");
    assert!(pos(&w, a).distance(pos(&w, t)) < RETARGET_GAP, "and stays with it");
    w.kill(t, Some(0));
    ticks(&d, &mut w, 2);
    assert_eq!(order(&w, a), mv(Vec2::new(5.5, 5.5)), "next queued order after the kill");
    assert_eq!(w.entities.get(a).unwrap().target, None);
}

#[test]
fn attack_on_building_walks_to_its_edge() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let bt = d.building_id("barracks").unwrap();
    let b = w.spawn_building(&d, 1, bt, IVec2::new(30, 30), true);
    behavior::issue(&mut w, a, Order::Attack { target: b }, false);
    ticks(&d, &mut w, 600);
    assert!(edge(&d, &w, a, b) < 1.0, "attacker stands at the building: {}", edge(&d, &w, a, b));
    assert_eq!(order(&w, a), Order::Attack { target: b });
}

#[test]
fn attack_move_engages_and_resumes() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 20.5));
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(16.5, 23.5));
    let dest = Vec2::new(45.5, 20.5);
    behavior::issue(&mut w, a, Order::Move { target: dest, attack_move: true }, false);
    ticks(&d, &mut w, 20);
    // combat's auto-acquire would set this
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 80);
    assert!(pos(&w, a).distance(pos(&w, enemy)) < 1.5, "diverted to the enemy: {}", pos(&w, a));
    assert!(matches!(order(&w, a), Order::Move { attack_move: true, .. }));
    w.kill(enemy, Some(0));
    ticks(&d, &mut w, 600);
    assert_eq!(order(&w, a), Order::Idle, "resumed and finished the attack-move");
    assert!(pos(&w, a).distance(dest) < 0.2);
}

#[test]
fn plain_move_ignores_targets() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 20.5));
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(20.5, 28.5));
    behavior::issue(&mut w, a, mv(Vec2::new(45.5, 20.5)), false);
    ticks(&d, &mut w, 5);
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 100);
    assert!((pos(&w, a).y - 20.5).abs() < 0.3, "kept walking straight: {}", pos(&w, a));
}

#[test]
fn aggressive_idle_chases_within_sight_only() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let sight = w.sight(&d, w.entities.get(a).unwrap());
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(10.5 + sight - 2.0, 10.5));
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 10);
    assert!(pos(&w, a).x > 10.9, "chases an enemy in sight");
    // enemy vanishes far away: the chase is dropped
    w.entities.get_mut(enemy).unwrap().pos = Vec2::new(60.5, 60.5);
    ticks(&d, &mut w, 2);
    assert_eq!(w.entities.get(a).unwrap().target, None);
    let p = pos(&w, a);
    ticks(&d, &mut w, 20);
    assert!(pos(&w, a).distance(p) < 0.3, "stops chasing");
}

#[test]
fn stand_ground_never_moves() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(14.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::SetStance { units: vec![a], stance: Stance::StandGround }).unwrap();
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 60);
    assert!(pos(&w, a).distance(Vec2::new(10.5, 10.5)) < 0.01);
}

#[test]
fn defensive_chases_on_a_leash_and_returns_home() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let home = Vec2::new(10.5, 10.5);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), home);
    commands::apply(&d, &mut w, 0, &Command::SetStance { units: vec![a], stance: Stance::Defensive }).unwrap();
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(15.5, 10.5));
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 15);
    assert!(pos(&w, a).x > 11.0, "engages near home");
    // dragged beyond the leash (still within sight of the target)
    w.entities.get_mut(a).unwrap().pos = Vec2::new(10.5 + behavior::DEFENSIVE_LEASH + 1.0, 10.5);
    w.entities.get_mut(enemy).unwrap().pos = Vec2::new(10.5 + behavior::DEFENSIVE_LEASH + 3.0, 10.5);
    ticks(&d, &mut w, 300);
    assert_eq!(w.entities.get(a).unwrap().target, None);
    assert!(pos(&w, a).distance(home) <= 1.0, "returned home: {}", pos(&w, a));
}

#[test]
fn gather_walks_to_the_building_edge() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 10.5));
    behavior::issue(&mut w, u, Order::Gather { building: b }, false);
    ticks(&d, &mut w, 400);
    assert!(edge(&d, &w, u, b) < 1.2, "worker stands at the farm: {}", edge(&d, &w, u, b));
    let working = w.entities.get(b).unwrap().b().workers.contains(&u);
    match order(&w, u) {
        Order::Gather { building } => assert!(working && building == b, "gathering means joined"),
        Order::Idle => assert!(!working, "could not join (economy placeholder)"),
        o => panic!("unexpected order {o:?}"),
    }
}

#[test]
fn gather_on_dead_building_goes_idle() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 10.5));
    behavior::issue(&mut w, u, Order::Gather { building: b }, false);
    ticks(&d, &mut w, 20);
    w.kill(b, None);
    ticks(&d, &mut w, 3);
    assert_eq!(order(&w, u), Order::Idle);
}

#[test]
fn build_walks_adjacent_and_keeps_building() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), false);
    let builders: Vec<EntityId> = (0..3).map(|i| w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5 + i as f32, 10.5))).collect();
    commands::apply(&d, &mut w, 0, &Command::Repair { units: builders.clone(), target: b, queue: false }).unwrap();
    ticks(&d, &mut w, 300);
    let constructed = w.entities.get(b).map_or(true, |e| e.is_constructed());
    for &u in &builders {
        let p = pos(&w, u);
        assert!(w.map.land_walkable(p.x as i32, p.y as i32), "builder inside the foundation");
        if !constructed {
            assert_eq!(order(&w, u), Order::Build { target: b });
            assert!(edge(&d, &w, u, b) < 1.2, "builder adjacent: {}", edge(&d, &w, u, b));
        }
    }
}

#[test]
fn build_of_finished_building_moves_on() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(20, 20), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(18.0, 18.0));
    // nothing queued: work there if the economy allows, else idle
    behavior::issue(&mut w, u, Order::Build { target: b }, false);
    let can = economy::can_work_at(&d, &w, u, b);
    tick(&d, &mut w);
    if can {
        assert_eq!(order(&w, u), Order::Gather { building: b });
    } else {
        assert_eq!(order(&w, u), Order::Idle);
    }
    // with a queued order the queue wins
    behavior::issue(&mut w, u, Order::Build { target: b }, false);
    behavior::issue(&mut w, u, mv(Vec2::new(5.5, 5.5)), true);
    tick(&d, &mut w);
    assert_eq!(order(&w, u), mv(Vec2::new(5.5, 5.5)));
}

#[test]
fn garrison_enters_and_full_garrison_refuses() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("city").unwrap();
    let c = w.spawn_building(&d, 0, city, IVec2::new(30, 30), true);
    let cap = w.building_type_stat(&d, 0, city, BuildingStat::Garrison) as usize;
    assert!(cap >= 2, "test needs a garrisonable city");
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::Garrison { units: vec![u], target: c }).unwrap();
    for _ in 0..600 {
        tick(&d, &mut w);
        if w.entities.get(u).unwrap().u().garrisoned_in.is_some() {
            break;
        }
    }
    let e = w.entities.get(u).unwrap();
    assert_eq!(e.u().garrisoned_in, Some(c));
    assert!(!e.on_map());
    assert_eq!(e.u().order, Order::Idle);
    assert!(w.entities.get(c).unwrap().b().garrison.contains(&u));
    // garrisoned civilians do not wander off to work
    ticks(&d, &mut w, 100);
    assert_eq!(w.entities.get(u).unwrap().u().garrisoned_in, Some(c));

    // fill it up: the next unit is refused
    let fill: Vec<EntityId> = (1..cap).map(|i| w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(28.0, 28.0 + i as f32 * 0.1))).collect();
    for &f in &fill {
        commands::apply(&d, &mut w, 0, &Command::Garrison { units: vec![f], target: c }).unwrap();
    }
    ticks(&d, &mut w, 300);
    assert_eq!(w.entities.get(c).unwrap().b().garrison.len(), cap);
    let late = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(28.0, 28.0));
    commands::apply(&d, &mut w, 0, &Command::Garrison { units: vec![late], target: c }).unwrap();
    ticks(&d, &mut w, 100);
    assert_eq!(w.entities.get(late).unwrap().u().garrisoned_in, None);
    assert_eq!(order(&w, late), Order::Idle);
    // ungarrison puts them back on the map
    commands::apply(&d, &mut w, 0, &Command::Ungarrison { building: c }).unwrap();
    ticks(&d, &mut w, 2);
    for &f in fill.iter().chain([u].iter()) {
        let p = pos(&w, f);
        assert!(w.entities.get(f).unwrap().on_map());
        assert!(w.map.land_walkable(p.x as i32, p.y as i32), "ejected unit inside the city at {p}");
    }
}

#[test]
fn patrol_turns_around() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::Patrol { units: vec![u], target: Vec2::new(20.5, 10.5) }).unwrap();
    let mut flips = 0;
    let mut last = true;
    let mut max_x: f32 = 0.0;
    for _ in 0..1000 {
        tick(&d, &mut w);
        max_x = max_x.max(pos(&w, u).x);
        if let Order::Patrol { to_b, .. } = order(&w, u) {
            if to_b != last {
                flips += 1;
                last = to_b;
            }
        } else {
            panic!("patrol ended");
        }
    }
    assert!(flips >= 3, "patrolled back and forth ({flips} turns)");
    assert!(max_x > 20.0 && max_x < 21.0);
}

#[test]
fn follow_stays_close() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 64, 1);
    let leader = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let f = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(5.5, 20.5));
    commands::apply(&d, &mut w, 0, &Command::Follow { units: vec![f], target: leader }).unwrap();
    behavior::issue(&mut w, leader, mv(Vec2::new(80.5, 30.5)), false);
    ticks(&d, &mut w, 120);
    for _ in 0..400 {
        tick(&d, &mut w);
        let gap = pos(&w, f).distance(pos(&w, leader));
        assert!(gap <= behavior::FOLLOW_DIST + 1.0, "follower fell behind: {gap}");
    }
    assert_eq!(order(&w, f), Order::Follow { target: leader });
    w.kill(leader, None);
    ticks(&d, &mut w, 2);
    assert_eq!(order(&w, f), Order::Idle);
}

#[test]
fn capture_holds_next_to_the_target_until_it_changes_hands() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let city = d.building_id("city").unwrap();
    let c = w.spawn_building(&d, 1, city, IVec2::new(30, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::Capture { units: vec![u], target: c }).unwrap();
    ticks(&d, &mut w, 500);
    assert_eq!(order(&w, u), Order::Capture { target: c });
    assert!(edge(&d, &w, u, c) < 1.2, "holds adjacent: {}", edge(&d, &w, u, c));
    assert!(!movement::is_moving(&w, u));
    w.entities.get_mut(c).unwrap().owner = 0; // combat completed the capture
    ticks(&d, &mut w, 2);
    assert_eq!(order(&w, u), Order::Idle);
}

#[test]
fn trade_shuttles_between_both_ends() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let market = d.building_id("market").unwrap();
    let m1 = w.spawn_building(&d, 0, market, IVec2::new(10, 10), true);
    let m2 = w.spawn_building(&d, 0, market, IVec2::new(40, 10), true);
    let car = w.spawn_unit(&d, 0, line_unit(&d, "caravan"), Vec2::new(14.0, 11.5));
    commands::apply(&d, &mut w, 0, &Command::Trade { units: vec![car], from: m1, to: m2 }).unwrap();
    let mut arrivals_at_m2 = 0;
    let mut arrivals_at_m1 = 0;
    let mut last = true;
    for _ in 0..3000 {
        tick(&d, &mut w);
        match order(&w, car) {
            Order::Trade { to_dest, .. } => {
                if to_dest != last {
                    if last {
                        arrivals_at_m2 += 1;
                        assert!(edge(&d, &w, car, m2) < 1.5);
                    } else {
                        arrivals_at_m1 += 1;
                        assert!(edge(&d, &w, car, m1) < 1.5);
                    }
                    last = to_dest;
                }
            }
            o => panic!("trade ended: {o:?}"),
        }
    }
    assert!(arrivals_at_m2 >= 2 && arrivals_at_m1 >= 2, "{arrivals_at_m2} / {arrivals_at_m1}");
    // losing an end stops the route
    w.kill(m2, None);
    ticks(&d, &mut w, 2);
    assert_eq!(order(&w, car), Order::Idle);
}

#[test]
fn work_rare_walks_next_to_the_tile_and_stays() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let car = w.spawn_unit(&d, 0, line_unit(&d, "caravan"), Vec2::new(10.5, 10.5));
    let tile = IVec2::new(40, 35);
    commands::apply(&d, &mut w, 0, &Command::WorkRare { units: vec![car], tile }).unwrap();
    ticks(&d, &mut w, 600);
    assert_eq!(order(&w, car), Order::WorkRare { tile });
    assert!(pos(&w, car).distance(Map::center(tile)) < 1.5);
    assert!(!movement::is_moving(&w, car));
}

#[test]
fn unreachable_approach_gives_up() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    // farm surrounded by mountains
    for y in 26..=36 {
        for x in 26..=36 {
            if (x - 31i32).abs().max((y - 31i32).abs()) == 5 {
                w.map.tile_mut(x, y).terrain = Terrain::Mountain;
            }
        }
    }
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(5.5, 5.5));
    behavior::issue(&mut w, u, Order::Gather { building: b }, false);
    behavior::issue(&mut w, u, mv(Vec2::new(5.5, 50.5)), true);
    let mut moved_on = false;
    for _ in 0..2000 {
        tick(&d, &mut w);
        if order(&w, u) == mv(Vec2::new(5.5, 50.5)) {
            moved_on = true;
            break;
        }
    }
    assert!(moved_on, "unreachable gather site abandoned, order {:?}", order(&w, u));
}

#[test]
fn idle_civilians_look_for_work_periodically() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 10.5));
    let tps = d.rules.ticks_per_second;
    ticks(&d, &mut w, tps * 2);
    let t = w.entities.get(u).unwrap().u().bh.idle_time;
    assert!((t - 2.0).abs() < 0.11, "idle timer counts: {t}");
    ticks(&d, &mut w, tps * 2);
    // after 3 s the search ran (placeholder economy finds nothing → timer restarts)
    let o = order(&w, u);
    assert!(matches!(o, Order::Idle | Order::Gather { .. }));
    if o == Order::Idle {
        assert!(w.entities.get(u).unwrap().u().bh.idle_time < 1.5);
    }
    // soldiers never look for work
    let s = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(20.5, 10.5));
    ticks(&d, &mut w, tps * 4);
    assert_eq!(order(&w, s), Order::Idle);
}

#[test]
fn approach_points_hug_the_building() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("city").unwrap();
    let c = w.spawn_building(&d, 0, city, IVec2::new(30, 30), true);
    let be = w.entities.get(c).unwrap().clone();
    for (k, from) in [Vec2::new(10.0, 32.0), Vec2::new(32.0, 50.0), Vec2::new(5.0, 5.0), Vec2::new(31.0, 31.0)].iter().enumerate() {
        for attempt in 0..6u8 {
            let p = behavior::approach_point(&d, *from, 0.35, &be, attempt);
            let ed = w.edge_distance(&d, p, &be);
            assert!(ed > 0.3 && ed < 0.8, "case {k} attempt {attempt}: approach point {p} edge distance {ed}");
        }
    }
    // closest side first
    let p = behavior::approach_point(&d, Vec2::new(10.0, 32.0), 0.35, &be, 0);
    assert!(p.x < 30.0 && (p.y - 32.0).abs() < 0.01, "{p}");
}

#[test]
fn behavior_is_deterministic() {
    let d = defs();
    let run = || {
        let mut w = World::new_flat(&d, 80, 80, 2);
        let farm = d.building_id("farm").unwrap();
        let city = d.building_id("city").unwrap();
        let f = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), false);
        let c = w.spawn_building(&d, 1, city, IVec2::new(60, 60), true);
        let mut ids = Vec::new();
        for i in 0..40 {
            let line = if i % 2 == 0 { "worker" } else { "heavy_inf" };
            let id = w.spawn_unit(&d, 0, line_unit(&d, line), Vec2::new(5.0 + (i % 8) as f32, 5.0 + (i / 8) as f32));
            ids.push(id);
        }
        let workers: Vec<EntityId> = ids.iter().copied().step_by(2).collect();
        let soldiers: Vec<EntityId> = ids.iter().copied().skip(1).step_by(2).collect();
        commands::apply(&d, &mut w, 0, &Command::Repair { units: workers, target: f, queue: false }).unwrap();
        commands::apply(&d, &mut w, 0, &Command::Capture { units: soldiers, target: c }).unwrap();
        for _ in 0..500 {
            tick(&d, &mut w);
        }
        ids.iter().map(|id| (pos(&w, *id).to_array().map(f32::to_bits), order(&w, *id))).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}
