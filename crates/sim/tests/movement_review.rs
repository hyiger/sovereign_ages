//! Regression tests from the movement/behaviour review. Each test pins down one bug
//! that was found (and fixed) in pathfind.rs / movement.rs / behavior.rs.
//!
//! Like the other movement tests these drive only behavior + movement; anything that
//! depends on the combat/economy/production placeholders is written so that it also
//! holds once those modules are real.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{behavior, commands, movement, pathfind};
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

fn speed(d: &Defs, w: &World, id: EntityId) -> f32 {
    w.unit_stat(d, w.entities.get(id).unwrap(), UnitStat::Speed)
}

// ---------------------------------------------------------------------------
// Trade
// ---------------------------------------------------------------------------

/// Bug: a caravan standing next to both ends of a route "arrived" on every tick and
/// called `economy::trade_arrived` 20 times a second without moving.
#[test]
fn trade_between_adjacent_ends_does_not_pay_every_tick() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let market = d.building_id("market").unwrap();
    let fp = d.building(market).footprint.0 as i32;
    // one-tile gap between the two markets; the caravan stands in it
    let m1 = w.spawn_building(&d, 0, market, IVec2::new(10, 10), true);
    let m2 = w.spawn_building(&d, 0, market, IVec2::new(10 + fp + 1, 10), true);
    let car = w.spawn_unit(&d, 0, line_unit(&d, "caravan"), Vec2::new(10.0 + fp as f32 + 0.5, 11.5));
    assert!(behavior::is_adjacent(&d, &w, car, m1) && behavior::is_adjacent(&d, &w, car, m2), "test setup: caravan touches both ends");
    let gold0 = w.players[0].res.gold;
    commands::apply(&d, &mut w, 0, &Command::Trade { units: vec![car], from: m1, to: m2 }).unwrap();
    ticks(&d, &mut w, 200);
    assert!(matches!(order(&w, car), Order::Trade { .. }));
    let trips = w.entities.get(car).unwrap().u().bh.trips;
    assert_eq!(trips, 0, "stationary caravan was paid {trips} times");
    // holds with the real economy too: no more than a trip's worth of gold
    let gained = w.players[0].res.gold - gold0;
    let per_trip = d.rules.caravan_gold_per_tile * 10.0 * 4.0;
    assert!(gained <= per_trip, "gained {gained} gold standing still");
}

/// Every walked leg that started at the other end pays exactly once.
#[test]
fn trade_pays_once_per_walked_leg() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let market = d.building_id("market").unwrap();
    let m1 = w.spawn_building(&d, 0, market, IVec2::new(10, 10), true);
    let m2 = w.spawn_building(&d, 0, market, IVec2::new(40, 10), true);
    // starts far from both ends: the first leg (to m2) does not pay
    let car = w.spawn_unit(&d, 0, line_unit(&d, "caravan"), Vec2::new(25.5, 30.5));
    commands::apply(&d, &mut w, 0, &Command::Trade { units: vec![car], from: m1, to: m2 }).unwrap();
    let mut arrivals = 0u32;
    let mut last = true;
    for _ in 0..3000 {
        tick(&d, &mut w);
        if let Order::Trade { to_dest, .. } = order(&w, car) {
            if to_dest != last {
                arrivals += 1;
                last = to_dest;
            }
        } else {
            panic!("trade ended");
        }
    }
    let trips = w.entities.get(car).unwrap().u().bh.trips;
    assert!(arrivals >= 4, "{arrivals} arrivals");
    assert_eq!(trips, arrivals - 1, "every leg but the unpaid first one pays");
}

// ---------------------------------------------------------------------------
// Non-finite input
// ---------------------------------------------------------------------------

/// Bug: a NaN destination (e.g. from a script normalising a zero vector) was pathed to
/// and turned the unit's position into NaN; the Move order never finished.
#[test]
fn non_finite_destinations_are_rejected() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let start = Vec2::new(10.5, 10.5);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), start);
    behavior::issue(&mut w, u, Order::Move { target: Vec2::new(f32::NAN, 3.0), attack_move: false }, false);
    behavior::issue(&mut w, u, Order::Move { target: Vec2::new(20.5, 10.5), attack_move: false }, true);
    ticks(&d, &mut w, 3);
    assert!(pos(&w, u).is_finite());
    assert_eq!(order(&w, u), Order::Move { target: Vec2::new(20.5, 10.5), attack_move: false }, "the garbage order is skipped");
    ticks(&d, &mut w, 200);
    assert!(pos(&w, u).distance(Vec2::new(20.5, 10.5)) < 0.1);

    // movement API: rejected outright and reported as failed
    movement::set_destination(&mut w, u, Vec2::new(f32::INFINITY, 5.0));
    assert!(!movement::is_moving(&w, u));
    assert!(movement::path_failed(&w, u));
    ticks(&d, &mut w, 5);
    assert!(pos(&w, u).is_finite());

    // pathfinding API
    assert_eq!(pathfind::find_path(&w.map, Domain::Land, start, Vec2::new(f32::NAN, f32::NAN), false), None);
    assert_eq!(pathfind::find_path(&w.map, Domain::Land, Vec2::new(f32::NAN, 1.0), start, false), None);

    // patrol with a garbage point ends instead of walking to NaN
    let here = pos(&w, u);
    behavior::issue(&mut w, u, Order::Patrol { a: here, b: Vec2::new(f32::NAN, 0.0), to_b: true }, false);
    ticks(&d, &mut w, 3);
    assert_eq!(order(&w, u), Order::Idle);
    assert!(pos(&w, u).is_finite());
}

/// Bug: facing was normalised with `while diff > PI { diff -= TAU }` loops, which never
/// terminate for a huge facing value written by another system (and NaN stuck forever).
#[test]
fn facing_is_robust_to_absurd_values() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let b = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 20.5));
    w.entities.get_mut(a).unwrap().facing = 1.0e20;
    w.entities.get_mut(b).unwrap().facing = f32::NAN;
    movement::set_destination(&mut w, a, Vec2::new(30.5, 10.5));
    movement::set_destination(&mut w, b, Vec2::new(30.5, 20.5));
    ticks(&d, &mut w, 40);
    for id in [a, b] {
        let f = w.entities.get(id).unwrap().facing;
        assert!(f.is_finite() && (-std::f32::consts::PI..=std::f32::consts::PI).contains(&f), "facing {f}");
        assert!(f.abs() < 0.05, "turned to face +x: {f}");
    }
    // turn_toward: shortest way round, rate limited, wrapped
    use std::f32::consts::PI;
    let t = movement::turn_toward(PI - 0.1, -PI + 0.1, 0.05);
    assert!((t - (PI - 0.05)).abs() < 1e-4, "{t}");
    let t = movement::turn_toward(PI - 0.02, -PI + 0.1, 0.5);
    assert!((t - (-PI + 0.1)).abs() < 1e-4, "{t}");
    assert!(movement::turn_toward(1.0e30, 0.0, 0.1).is_finite());
}

// ---------------------------------------------------------------------------
// Stances
// ---------------------------------------------------------------------------

/// Bug: the Defensive leash was measured from the chaser: with sight > leash an enemy
/// sitting just outside the leash made the unit jitter on the boundary forever instead
/// of staying home.
#[test]
fn defensive_unit_ignores_enemies_beyond_its_leash() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let home = Vec2::new(10.5, 10.5);
    let a = w.spawn_unit(&d, 0, line_unit(&d, "light_cav"), home);
    commands::apply(&d, &mut w, 0, &Command::SetStance { units: vec![a], stance: Stance::Defensive }).unwrap();
    let sight = w.sight(&d, w.entities.get(a).unwrap());
    let dist = behavior::DEFENSIVE_LEASH + 1.3;
    assert!(sight + 1.0 > dist, "test needs a unit that sees beyond its leash");
    let enemy = w.spawn_unit(&d, 1, line_unit(&d, "worker"), home + Vec2::new(dist, 0.0));
    let mut max_x: f32 = 0.0;
    for _ in 0..300 {
        // combat's auto-acquire would pick the visible enemy every tick
        if w.entities.get(a).unwrap().target.is_none() {
            w.entities.get_mut(a).unwrap().target = Some(enemy);
        }
        tick(&d, &mut w);
        max_x = max_x.max(pos(&w, a).x);
    }
    assert!(max_x - home.x < 0.5, "chased an enemy outside the leash (reached x = {max_x})");
    assert!(pos(&w, a).distance(home) < 0.5, "stays home: {}", pos(&w, a));

    // the same enemy inside the leash is chased, and the unit returns afterwards
    w.entities.get_mut(enemy).unwrap().pos = home + Vec2::new(behavior::DEFENSIVE_LEASH - 2.0, 0.0);
    w.entities.get_mut(a).unwrap().target = Some(enemy);
    ticks(&d, &mut w, 40);
    assert!(pos(&w, a).x > home.x + 2.0, "chases inside the leash: {}", pos(&w, a));
    w.kill(enemy, Some(0));
    w.entities.get_mut(a).unwrap().target = None;
    ticks(&d, &mut w, 200);
    assert!(pos(&w, a).distance(home) <= 1.5, "back home: {}", pos(&w, a));
}

/// Bug: when a building was placed on a Defensive unit's home, the unit re-requested a
/// path home every 20 ticks forever and reported itself as moving.
#[test]
fn defensive_home_that_was_built_over_is_given_up() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(21.5, 21.5));
    commands::apply(&d, &mut w, 0, &Command::SetStance { units: vec![u], stance: Stance::Defensive }).unwrap();
    let city = d.building_id("city").unwrap();
    w.spawn_building(&d, 0, city, IVec2::new(20, 20), true);
    ticks(&d, &mut w, 100);
    let mut moving_ticks = 0;
    for _ in 0..200 {
        tick(&d, &mut w);
        moving_ticks += movement::is_moving(&w, u) as u32;
    }
    assert_eq!(moving_ticks, 0, "keeps trying to walk into the city");
    let p = pos(&w, u);
    assert!(w.map.land_walkable(p.x as i32, p.y as i32));
    let home = w.entities.get(u).unwrap().u().home.unwrap();
    assert!(home.distance(p) < 1.5, "new home where it stopped: {home} vs {p}");
}

/// Bug: a Defensive unit that garrisoned and was ejected walked all the way back to the
/// post it had before entering the building.
#[test]
fn ejected_defensive_unit_holds_where_it_was_put() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("city").unwrap();
    let c = w.spawn_building(&d, 0, city, IVec2::new(40, 40), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::SetStance { units: vec![u], stance: Stance::Defensive }).unwrap();
    ticks(&d, &mut w, 2);
    commands::apply(&d, &mut w, 0, &Command::Garrison { units: vec![u], target: c }).unwrap();
    for _ in 0..800 {
        tick(&d, &mut w);
        if w.entities.get(u).unwrap().u().garrisoned_in.is_some() {
            break;
        }
    }
    assert_eq!(w.entities.get(u).unwrap().u().garrisoned_in, Some(c));
    ticks(&d, &mut w, 20);
    commands::apply(&d, &mut w, 0, &Command::Ungarrison { building: c }).unwrap();
    ticks(&d, &mut w, 2);
    let p0 = pos(&w, u);
    ticks(&d, &mut w, 200);
    assert!(pos(&w, u).distance(p0) < 1.5, "walked off to its old post: {p0} -> {}", pos(&w, u));
    assert_eq!(w.entities.get(u).unwrap().u().stance, Stance::Defensive);
    assert!(w.entities.get(u).unwrap().u().home.map_or(false, |h| h.distance(p0) < 1.5));
}

// ---------------------------------------------------------------------------
// Orders and their side effects
// ---------------------------------------------------------------------------

/// Bug: leaving a WorkRare order (Stop, a new order, an unreachable tile) did not flag
/// the owner's mods, so the rare resource bonus stayed applied after work stopped.
#[test]
fn leaving_work_rare_drops_the_rare_bonus() {
    let d = defs();
    if d.rares.is_empty() {
        return;
    }
    let mut w = World::new_flat(&d, 64, 64, 1);
    let tile = IVec2::new(30, 30);
    w.map.tile_mut(tile.x, tile.y).deposit = Some(DepositKind::Rare(0));
    let base = w.players[0].mods.gather_rate;
    let car = w.spawn_unit(&d, 0, line_unit(&d, "caravan"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::WorkRare { units: vec![car], tile }).unwrap();
    w.refresh_mods(&d);
    let working = w.players[0].mods.gather_rate;
    ticks(&d, &mut w, 10);
    commands::apply(&d, &mut w, 0, &Command::Stop { units: vec![car] }).unwrap();
    assert!(w.players[0].mods_dirty, "stopping must trigger a mods refresh");
    w.refresh_mods(&d);
    assert_eq!(w.players[0].mods.gather_rate, base, "rare bonus still applied after Stop (working: {working:?})");

    // replacing the order with another one does the same
    commands::apply(&d, &mut w, 0, &Command::WorkRare { units: vec![car], tile }).unwrap();
    w.refresh_mods(&d);
    commands::apply(&d, &mut w, 0, &Command::Move { units: vec![car], target: Vec2::new(5.5, 5.5), queue: false, attack_move: false }).unwrap();
    assert!(w.players[0].mods_dirty);

    // ... and so does giving up on an unreachable tile
    for y in 26..=34 {
        for x in 26..=34 {
            if (x - 30i32).abs().max((y - 30i32).abs()) == 4 {
                w.map.tile_mut(x, y).terrain = Terrain::Mountain;
            }
        }
    }
    w.refresh_mods(&d);
    commands::apply(&d, &mut w, 0, &Command::WorkRare { units: vec![car], tile }).unwrap();
    w.refresh_mods(&d);
    let mut ended = false;
    for _ in 0..2000 {
        tick(&d, &mut w);
        if order(&w, car) == Order::Idle {
            ended = true;
            break;
        }
    }
    assert!(ended, "unreachable rare tile abandoned");
    assert!(w.players[0].mods_dirty);
}

/// Bug: a worker kept "gathering" at a farm after it was captured by an enemy.
#[test]
fn gather_ends_when_the_building_changes_hands() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let farm = d.building_id("farm").unwrap();
    let b = w.spawn_building(&d, 0, farm, IVec2::new(20, 20), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 10.5));
    behavior::issue(&mut w, u, Order::Gather { building: b }, false);
    ticks(&d, &mut w, 5);
    w.entities.get_mut(b).unwrap().owner = 1;
    ticks(&d, &mut w, 2);
    assert_eq!(order(&w, u), Order::Idle);
    // an enemy building is never a gather site
    behavior::issue(&mut w, u, Order::Gather { building: b }, false);
    tick(&d, &mut w);
    assert_eq!(order(&w, u), Order::Idle);
}

/// Following a building means waiting next to it (approach to its edge) and holding,
/// rather than walking toward the blocked footprint centre.
#[test]
fn follow_a_building_waits_next_to_it() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let city = d.building_id("wonder_ziggurat").unwrap();
    let c = w.spawn_building(&d, 0, city, IVec2::new(30, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "supply"), Vec2::new(10.5, 10.5));
    commands::apply(&d, &mut w, 0, &Command::Follow { units: vec![u], target: c }).unwrap();
    ticks(&d, &mut w, 600);
    assert_eq!(order(&w, u), Order::Follow { target: c });
    assert!(edge(&d, &w, u, c) < 1.3, "waits at the city: {}", edge(&d, &w, u, c));
    let mut moving = 0;
    for _ in 0..100 {
        tick(&d, &mut w);
        moving += movement::is_moving(&w, u) as u32;
    }
    assert_eq!(moving, 0, "keeps re-pathing next to the building");
}

// ---------------------------------------------------------------------------
// Approaching buildings
// ---------------------------------------------------------------------------

/// Bug: the approach point was the footprint point nearest the unit even when that
/// side was walled in by other buildings; the path then ended at the far side of the
/// neighbour and the order was abandoned as unreachable after one try.
#[test]
fn approach_uses_an_open_side_of_an_enclosed_building() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 1);
    let farm = d.building_id("farm").unwrap();
    let wonder = d.building_id("wonder_ziggurat").unwrap();
    let barracks = d.building_id("barracks").unwrap();
    let (ff, wf, bf) = (d.building(farm).footprint, d.building(wonder).footprint, d.building(barracks).footprint);
    assert!(ff == (3, 3) && wf == (5, 5) && bf == (3, 3), "test layout assumes 3x3 farm/barracks and a 5x5 wonder");
    // farm at x 30..32, y 30..32: walls north (incl. corners), south (incl. corners) and west
    let target = w.spawn_building(&d, 0, farm, IVec2::new(30, 30), false);
    w.spawn_building(&d, 0, wonder, IVec2::new(29, 25), true); // x 29..33, y 25..29
    w.spawn_building(&d, 0, wonder, IVec2::new(29, 33), true); // x 29..33, y 33..37
    w.spawn_building(&d, 0, barracks, IVec2::new(27, 30), true); // x 27..29, y 30..32
    let u = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(10.5, 31.5));
    commands::apply(&d, &mut w, 0, &Command::Repair { units: vec![u], target, queue: false }).unwrap();
    ticks(&d, &mut w, 1200);
    // Once the foundation is finished the builder starts working the farm (DESIGN §2),
    // so either order proves it did not give up on the reachable site.
    let o = order(&w, u);
    assert!(o == Order::Build { target } || o == Order::Gather { building: target }, "gave up on a reachable foundation: {o:?}");
    assert!(edge(&d, &w, u, target) < 1.2, "builder at the farm: {} (edge {})", pos(&w, u), edge(&d, &w, u, target));
    assert!(pos(&w, u).x > 33.0, "reached the open east side: {}", pos(&w, u));
}

/// Explicit attacks on a building approach a side the attacker can stand on too.
#[test]
fn attack_on_walled_building_goes_round_to_the_open_side() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let farm = d.building_id("farm").unwrap();
    let wonder = d.building_id("wonder_ziggurat").unwrap();
    let barracks = d.building_id("barracks").unwrap();
    let target = w.spawn_building(&d, 1, farm, IVec2::new(30, 30), true);
    w.spawn_building(&d, 1, wonder, IVec2::new(29, 25), true);
    w.spawn_building(&d, 1, wonder, IVec2::new(29, 33), true);
    w.spawn_building(&d, 1, barracks, IVec2::new(27, 30), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 31.5));
    behavior::issue(&mut w, u, Order::Attack { target }, false);
    ticks(&d, &mut w, 1200);
    assert_eq!(order(&w, u), Order::Attack { target });
    assert!(edge(&d, &w, u, target) < 1.0, "attacker next to the farm: {} (edge {})", pos(&w, u), edge(&d, &w, u, target));
}

/// Ships approach buildings from the water side.
#[test]
fn ships_approach_buildings_from_the_water() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    for y in 0..64 {
        for x in 30..64 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    let barracks = d.building_id("barracks").unwrap();
    // one tile inland: its closest point to the ship's start is on land
    let b = w.spawn_building(&d, 1, barracks, IVec2::new(26, 30), true);
    let ship = w.spawn_unit(&d, 0, line_unit(&d, "light_ship"), Vec2::new(40.5, 10.5));
    behavior::issue(&mut w, ship, Order::Attack { target: b }, false);
    for _ in 0..600 {
        tick(&d, &mut w);
        let p = pos(&w, ship);
        assert!(w.map.tile(p.x as i32, p.y as i32).terrain.is_water(), "ship on land at {p}");
    }
    // With combat active the ship stops once the building is within its weapon range
    // (it never needs to beach itself); it must have closed to firing range from the water.
    let (se, be) = (w.entities.get(ship).unwrap(), w.entities.get(b).unwrap());
    assert!(
        sovereign_sim::systems::combat::in_attack_range(&d, &w, se, be),
        "ship reached firing range from the water: edge {}",
        edge(&d, &w, ship, b)
    );
}

// ---------------------------------------------------------------------------
// Water crossing
// ---------------------------------------------------------------------------

/// Bug: when the owner lost its last coastal building while a unit was crossing water,
/// the next path was solved without water, stranding the unit, and the blocked-tile fix
/// teleported it to the nearest shore.
#[test]
fn afloat_unit_finishes_crossing_after_losing_its_dock() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 48, 1);
    for y in 0..48 {
        for x in 26..38 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    let dock = d.building_id("dock").unwrap();
    let dk = w.spawn_building(&d, 0, dock, IVec2::new(22, 2), true);
    let u = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(20.5, 20.5));
    let goal = Vec2::new(45.5, 20.5);
    movement::set_destination(&mut w, u, goal);
    for _ in 0..400 {
        tick(&d, &mut w);
        if w.entities.get(u).unwrap().u().embarked && pos(&w, u).x > 28.0 {
            break;
        }
    }
    assert!(w.entities.get(u).unwrap().u().embarked, "crossing");
    w.kill(dk, None);
    // a re-path while afloat (e.g. new orders) must not strand it
    movement::set_destination(&mut w, u, goal + Vec2::new(0.0, 2.0));
    let max_step = speed(&d, &w, u) / d.rules.ticks_per_second as f32 + 0.1;
    let mut last = pos(&w, u);
    for _ in 0..600 {
        tick(&d, &mut w);
        let p = pos(&w, u);
        assert!(p.distance(last) <= max_step, "teleported from {last} to {p}");
        last = p;
        if !movement::is_moving(&w, u) {
            break;
        }
    }
    assert!(pos(&w, u).distance(goal + Vec2::new(0.0, 2.0)) < 0.2, "finished the crossing: {}", pos(&w, u));
    assert!(!w.entities.get(u).unwrap().u().embarked);
}

// ---------------------------------------------------------------------------
// Solve scheduling and pathfinding work
// ---------------------------------------------------------------------------

/// Under a sustained backlog (new requests arriving every tick) the oldest requests are
/// served first: nobody waits much longer than backlog / MAX_SOLVES_PER_TICK ticks.
/// (The old round-robin window could skip the same request tick after tick.)
#[test]
fn backlogged_path_requests_are_served_oldest_first() {
    let d = defs();
    let mut w = World::new_flat(&d, 128, 128, 1);
    let ut = line_unit(&d, "heavy_inf");
    let per = movement::MAX_SOLVES_PER_TICK;
    let first: Vec<EntityId> = (0..2 * per + 8).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(4.5 + (i % 40) as f32 * 0.8, 4.5 + (i / 40) as f32 * 0.8))).collect();
    let churn: Vec<EntityId> = (0..per * 6).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(4.5 + (i % 60) as f32 * 0.8, 60.5 + (i / 60) as f32 * 0.8))).collect();
    for (k, &u) in first.iter().enumerate() {
        movement::set_destination(&mut w, u, Vec2::new(120.5 - (k % 30) as f32, 120.5 - (k / 30) as f32));
    }
    let pending = |w: &World, ids: &[EntityId]| ids.iter().filter(|&&u| w.entities.get(u).unwrap().u().mv.pending).count();
    for t in 0..6usize {
        // a fresh wave of requests every tick keeps the backlog above the limit
        for (k, &u) in churn[t * per..(t + 1) * per].iter().enumerate() {
            movement::set_destination(&mut w, u, Vec2::new(100.5 - (k % 20) as f32, 30.5 + t as f32));
        }
        tick(&d, &mut w);
        let left = pending(&w, &first);
        let expected = first.len().saturating_sub((t + 1) * per);
        assert_eq!(left, expected, "tick {t}: {left} of the first wave still waiting");
    }
    for &u in &first {
        assert_eq!(w.entities.get(u).unwrap().u().mv.wait, 0, "served requests reset their wait counter");
    }
}

fn split_by_sea(d: &Defs, n: u32) -> World {
    let mut w = World::new_flat(d, n, n, 2);
    for y in 0..n as i32 {
        for x in (n as i32 / 2)..(n as i32 / 2 + 6) {
            w.map.tile_mut(x, y).terrain = Terrain::DeepWater;
        }
    }
    w
}

/// Bug: a group ordered to an unreachable spot (across water, no dock) ran one full
/// 30k-node search per member, because members could only reuse a leader path that
/// reached the goal; 1600 units stalled the game for ~16 ticks of 200+ ms. Members now
/// follow the leader's partial path to the shore, all in the command's tick.
#[test]
fn group_to_an_unreachable_goal_shares_the_partial_path() {
    let d = defs();
    let mut w = split_by_sea(&d, 128);
    let ut = line_unit(&d, "heavy_inf");
    let units: Vec<EntityId> = (0..150).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(10.5 + (i % 15) as f32 * 0.9, 50.5 + (i / 15) as f32 * 0.9))).collect();
    let target = Vec2::new(100.0, 55.0);
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target, queue: false, attack_move: false }).unwrap();
    tick(&d, &mut w);
    let waiting = units.iter().filter(|&&u| w.entities.get(u).unwrap().u().mv.pending).count();
    assert_eq!(waiting, 0, "{waiting} members still waiting for their own search");
    ticks(&d, &mut w, 900);
    let shore = 64.0;
    let mut ends: Vec<(i32, i32)> = Vec::new();
    for &u in &units {
        let p = pos(&w, u);
        assert!(!movement::is_moving(&w, u), "still moving at {p}");
        assert!(p.x < shore && p.x > shore - 12.0, "waits at the shore: {p}");
        assert!(!w.map.tile(p.x as i32, p.y as i32).terrain.is_water());
        assert!(movement::path_failed(&w, u) || p.x > shore - 3.0);
        ends.push((p.x as i32, p.y as i32));
    }
    ends.sort_unstable();
    ends.dedup();
    assert!(ends.len() > 20, "the group spreads along the shore instead of piling up ({} tiles)", ends.len());

    // clicking across the water again from the shore (the leader is already at the
    // closest spot, so its partial path is empty) is still answered in one tick
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target: target + Vec2::new(0.0, 6.0), queue: false, attack_move: false }).unwrap();
    tick(&d, &mut w);
    let waiting = units.iter().filter(|&&u| w.entities.get(u).unwrap().u().mv.pending).count();
    assert_eq!(waiting, 0, "repeat order: {waiting} members still waiting for their own search");
    ticks(&d, &mut w, 300);
    for &u in &units {
        let p = pos(&w, u);
        assert!(p.x < shore && !w.map.tile(p.x as i32, p.y as i32).terrain.is_water(), "{p}");
    }
}

/// Individual solves are limited by an A* node budget per tick: a burst of requests for
/// unreachable goals is spread over several ticks instead of stalling one, and still
/// gets served (oldest first).
#[test]
fn node_budget_spreads_expensive_solves_over_ticks() {
    let d = defs();
    let mut w = split_by_sea(&d, 256);
    let ut = line_unit(&d, "heavy_inf");
    let n = 24;
    // spread out so no two count as a group; plain set_destination is not a group move anyway
    let units: Vec<EntityId> = (0..n).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(10.5 + (i % 6) as f32 * 18.0, 10.5 + (i / 6) as f32 * 50.0))).collect();
    for (k, &u) in units.iter().enumerate() {
        movement::set_destination(&mut w, u, Vec2::new(200.5, 20.5 + k as f32 * 8.0));
    }
    let pending = |w: &World| units.iter().filter(|&&u| w.entities.get(u).unwrap().u().mv.pending).count();
    tick(&d, &mut w);
    let after_one = pending(&w);
    assert!(after_one > 0, "all {n} unreachable searches ran in one tick");
    assert!(after_one < n, "nothing was solved");
    let mut t = 1;
    while pending(&w) > 0 {
        tick(&d, &mut w);
        t += 1;
        assert!(t < 30, "budgeted requests starve");
    }
    for &u in &units {
        assert!(pos(&w, u).is_finite());
    }
}

/// `find_path_counted` returns the same path as `find_path_ex` and a deterministic,
/// bounded count of expanded nodes (0 for direct lines).
#[test]
fn counted_search_matches_and_reports_its_work() {
    let mut m = Map::new(96, 96);
    for t in &mut m.tiles {
        t.terrain = Terrain::Grass;
    }
    let from = Vec2::new(5.5, 40.5);
    let to = Vec2::new(90.5, 40.5);
    let (r, n) = pathfind::find_path_counted(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED);
    assert_eq!(n, 0, "open ground needs no search");
    assert_eq!(r.unwrap().waypoints, vec![to]);
    for y in 10..90 {
        m.tile_mut(48, y).terrain = Terrain::Mountain;
    }
    let (r, n) = pathfind::find_path_counted(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED);
    let r = r.unwrap();
    assert!(r.reached && n > 0);
    assert_eq!(Some(r.clone()), pathfind::find_path_ex(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED));
    assert_eq!(pathfind::find_path_counted(&m, Domain::Land, from, to, false, pathfind::MAX_EXPANDED).1, n, "deterministic");
    let (_, small) = pathfind::find_path_counted(&m, Domain::Land, from, to, false, 50);
    assert!(small <= 51, "budget respected: {small}");
    // the path goes round the wall's end, not through it, and is close to optimal
    let len = r.waypoints.iter().fold((from, 0.0f32), |(a, l), &b| (b, l + a.distance(b))).1;
    let around = from.distance(Vec2::new(48.5, 9.5)) + Vec2::new(48.5, 9.5).distance(to);
    assert!(len <= around * 1.06, "path length {len} vs ~{around}");
    let reqs: Vec<pathfind::PathRequest> = (0..8).map(|k| pathfind::PathRequest { domain: Domain::Land, from: from + Vec2::new(0.0, k as f32), to, allow_embark: false }).collect();
    let counted = pathfind::solve_batch_counted(&m, &reqs, pathfind::MAX_EXPANDED);
    let plain = pathfind::solve_batch_ex(&m, &reqs, pathfind::MAX_EXPANDED);
    for (c, p) in counted.iter().zip(plain.iter()) {
        assert_eq!(&c.0, p);
    }
}

// ---------------------------------------------------------------------------
// Groups
// ---------------------------------------------------------------------------

/// Bug: an immobile member (speed 0, e.g. a debuff) capped the whole group's speed at 0,
/// so nobody in the group ever arrived.
#[test]
fn immobile_member_does_not_freeze_its_group() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 64, 1);
    let ut = line_unit(&d, "heavy_inf");
    let units: Vec<EntityId> = (0..4).map(|i| w.spawn_unit(&d, 0, ut, Vec2::new(10.5 + i as f32, 10.5))).collect();
    w.entities.get_mut(units[0]).unwrap().u_mut().buffs.push(Buff { damage_pct: 0.0, speed_pct: -1.0, armor_add: 0.0, remaining: 1000.0 });
    assert_eq!(speed(&d, &w, units[0]), 0.0);
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target: Vec2::new(60.0, 10.5), queue: false, attack_move: false }).unwrap();
    ticks(&d, &mut w, 900);
    for &u in &units[1..] {
        assert!(!movement::is_moving(&w, u), "group member never arrived: {}", pos(&w, u));
        assert!(pos(&w, u).x > 55.0, "{}", pos(&w, u));
    }
}
