//! The Explore order (`Command::Explore` / `Order::Explore`, `systems::explore`):
//! target choice, fanning out, domains, finishing and returning home, interaction
//! with other orders, determinism and cost.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{explore, fog, pathfind};
use std::time::Instant;

fn game(kind: MapKind, size: MapSize, seed: u64) -> Pilot {
    Pilot::new(setup(kind, size, seed, StartResources::Standard))
}

fn scout(p: &Pilot) -> EntityId {
    p.my_units("scout")[0]
}

fn explore_target(p: &Pilot, id: EntityId) -> Option<IVec2> {
    match p.e(id).u().order {
        Order::Explore { target, returning: false, .. } => target,
        _ => None,
    }
}

fn finished_events(p: &Pilot, unit: EntityId) -> Vec<bool> {
    finished_full(p, unit).into_iter().map(|(returning, _)| returning).collect()
}

/// (returning, complete) of the unit's `ExploreFinished` events.
fn finished_full(p: &Pilot, unit: EntityId) -> Vec<(bool, bool)> {
    p.events
        .iter()
        .filter_map(|e| match e {
            GameEvent::ExploreFinished { unit: u, returning, complete, .. } if *u == unit => Some((*returning, *complete)),
            _ => None,
        })
        .collect()
}

/// Mark every tile player 0 has not explored as explored, except where `keep` says.
fn mark_explored_except(p: &mut Pilot, keep: impl Fn(IVec2) -> bool) {
    let w = p.w().map.w as i32;
    for i in 0..p.w().fog.vis[0].len() {
        let t = IVec2::new(i as i32 % w, i as i32 / w);
        if !keep(t) && p.g.world.fog.vis[0][i] == fog::UNEXPLORED {
            p.g.world.fog.vis[0][i] = fog::EXPLORED;
        }
    }
    let d = p.d();
    fog::recompute(&d, &mut p.g.world);
}

/// An enemy (player 1) tower at a free spot near `at`, remembered by player 0 as if
/// seen before. Returns it with its danger zone.
fn remembered_tower(p: &mut Pilot, at: Vec2) -> (EntityId, explore::Threat) {
    let d = p.d();
    let o = free_site(p.w(), at, 2);
    let tower = p.g.world.spawn_building(&d, 1, p.bt("tower"), o, true);
    let rec = fog::threat_of(&d, p.w(), p.e(tower)).expect("a tower is a threat");
    p.g.world.fog.threats[0].push(rec);
    let zone = explore::threats(&d, p.w(), 0).into_iter().find(|t| t.pos == p.pos(tower)).expect("tower zone");
    (tower, zone)
}

/// Tiles `domain` can reach from `from` without ferrying.
fn reachable(map: &Map, domain: Domain, from: Vec2) -> Vec<bool> {
    let (w, h) = (map.w as i32, map.h as i32);
    let mut seen = vec![false; (w * h) as usize];
    let s = pathfind::nearest_passable(map, domain, false, from, 16, None).expect("start");
    let mut stack = vec![s];
    seen[(s.y * w + s.x) as usize] = true;
    while let Some(t) = stack.pop() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = IVec2::new(t.x + dx, t.y + dy);
            if n.x >= 0 && n.y >= 0 && n.x < w && n.y < h && !seen[(n.y * w + n.x) as usize] && pathfind::passable(map, domain, false, n) {
                seen[(n.y * w + n.x) as usize] = true;
                stack.push(n);
            }
        }
    }
    seen
}

/// Top-left tile of a free, walkable `size` site near `p`.
fn free_site(w: &World, p: Vec2, size: i32) -> IVec2 {
    let c = Map::tile_of(p);
    for r in 0..12 {
        for dy in -r..=r {
            for dx in -r..=r {
                let o = c + IVec2::new(dx, dy);
                let ok = (0..size).all(|y| (0..size).all(|x| w.map.land_walkable(o.x + x, o.y + y)));
                if ok {
                    return o;
                }
            }
        }
    }
    panic!("no free site near {p:?}");
}

/// Step one tick; returns the targets the given explorers picked during it, each
/// with whether it was unexplored in the fog the pick was made against.
fn step_watch(p: &mut Pilot, ids: &[EntityId]) -> Vec<(EntityId, IVec2, bool)> {
    let before: Vec<Option<IVec2>> = ids.iter().map(|id| if p.alive(*id) { explore_target(p, *id) } else { None }).collect();
    let fog_before = p.w().fog.vis[0].clone();
    let w = p.w().map.w;
    p.step();
    let mut out = Vec::new();
    for (k, id) in ids.iter().enumerate() {
        if !p.alive(*id) {
            continue;
        }
        if let Some(t) = explore_target(p, *id) {
            if Some(t) != before[k] {
                let fresh = fog_before[(t.y as u32 * w + t.x as u32) as usize] == fog::UNEXPLORED;
                out.push((*id, t, fresh));
            }
        }
    }
    out
}

#[test]
fn scout_explores_steadily_and_only_targets_unexplored_tiles() {
    let mut p = game(MapKind::Continental, MapSize::Small, 21);
    let s = scout(&p);
    let start = fog::explored_frac(p.w(), 0);
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert!(matches!(p.e(s).u().order, Order::Explore { .. }));
    let mut picks = 0;
    let mut last = start;
    let tps = p.d().rules.ticks_per_second as u64;
    for t in 0..(180 * tps) {
        for (_, tile, fresh) in step_watch(&mut p, &[s]) {
            assert!(fresh, "picked an explored tile {tile:?}");
            assert!(pathfind::passable(&p.w().map, Domain::Land, false, tile), "picked a tile it cannot stand on: {tile:?}");
            picks += 1;
        }
        if (t + 1) % (30 * tps) == 0 {
            let now = fog::explored_frac(p.w(), 0);
            assert!(now > last + 0.02, "exploring stalled: {last:.3} -> {now:.3} at {}s", (t + 1) / tps);
            last = now;
        }
    }
    assert!(picks >= 10, "only {picks} targets in 3 minutes");
    assert!(last > start + 0.25, "explored {start:.2} -> {last:.2} in 3 minutes");
    assert!(finished_events(&p, s).is_empty());
}

#[test]
fn fully_revealed_map_sends_the_scout_home_once() {
    let mut st = setup(MapKind::Continental, MapSize::Tiny, 22, StartResources::Standard);
    st.reveal_map = true;
    let mut p = Pilot::new(st);
    let s = scout(&p);
    let city = p.capital();
    let cpos = p.pos(city);
    // walk the scout away from home first
    let away = walkable_near(p.w(), cpos + Vec2::new(if cpos.x < 64.0 { 30.0 } else { -30.0 }, 0.0));
    assert!(p.move_wait(vec![s], away, 1.5, 60.0), "scout reached its spot");
    p.clear_events();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert_eq!(finished_events(&p, s), vec![true], "one ExploreFinished, returning home");
    assert!(matches!(p.e(s).u().order, Order::Explore { returning: true, .. }));
    assert!(p.run_until(60.0, |p| p.e(s).u().order == Order::Idle), "home and idle");
    let d = p.w().edge_distance(&p.d(), p.pos(s), p.e(city));
    assert!(d < 3.0, "idle next to its city ({d:.1} tiles from its edge)");
    p.run(10.0);
    assert_eq!(finished_events(&p, s).len(), 1, "no repeated notification");
    assert_eq!(p.e(s).u().order, Order::Idle);
    // already home: finishing again just idles (no "returning")
    p.clear_events();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert_eq!(finished_events(&p, s), vec![false]);
    assert_eq!(p.e(s).u().order, Order::Idle);
}

#[test]
fn two_scouts_fan_out_and_beat_one() {
    let minutes = 3.0;
    let seed = 23;
    // one scout
    let mut one = game(MapKind::Continental, MapSize::Medium, seed);
    let s1 = scout(&one);
    one.cmd(Command::Explore { units: vec![s1], queue: false });
    one.run(minutes * 60.0);
    let single = fog::explored_frac(one.w(), 0);
    // two scouts from the same spot
    let mut two = game(MapKind::Continental, MapSize::Medium, seed);
    let a = scout(&two);
    let ut = two.e(a).unit_type().unwrap();
    let d = two.d();
    let b = two.g.world.spawn_unit(&d, 0, ut, two.pos(a) + Vec2::new(0.8, 0.0));
    two.cmd(Command::Explore { units: vec![a, b], queue: false });
    let (mut both, mut apart) = (0, 0);
    let tps = d.rules.ticks_per_second as u64;
    for _ in 0..((minutes * 60.0) as u64 * tps) {
        two.step();
        if let (Some(ta), Some(tb)) = (explore_target(&two, a), explore_target(&two, b)) {
            both += 1;
            if Map::center(ta).distance(Map::center(tb)) >= 13.0 {
                apart += 1;
            }
        }
    }
    let double = fog::explored_frac(two.w(), 0);
    println!("after {minutes} min: one scout {:.1}% of the map, two {:.1}%; targets >= 13 tiles apart {apart}/{both} ticks", single * 100.0, double * 100.0);
    assert!(both > 0);
    assert!(apart as f32 >= 0.95 * both as f32, "targets apart only {apart}/{both} ticks");
    assert!(double > single * 1.4, "two scouts {double:.3} vs one {single:.3}");
    // and they really went different ways
    assert!(two.pos(a).distance(two.pos(b)) > 30.0, "scouts ended {:.0} tiles apart", two.pos(a).distance(two.pos(b)));
}

#[test]
fn ship_explores_water_only() {
    let mut p = game(MapKind::Islands, MapSize::Small, 24);
    let d = p.d();
    let cpos = p.pos(p.capital());
    let water = pathfind::nearest_passable(&p.w().map, Domain::Water, false, cpos, 40, None).expect("sea near the start");
    let ship = p.g.world.spawn_unit(&d, 0, p.unit_type("war_galley"), Map::center(water));
    let start = fog::explored_frac(p.w(), 0);
    p.cmd(Command::Explore { units: vec![ship], queue: false });
    let mut picks = 0;
    for _ in 0..(120 * d.rules.ticks_per_second) {
        for (_, t, fresh) in step_watch(&mut p, &[ship]) {
            assert!(fresh);
            assert!(p.w().map.water_navigable(t.x, t.y), "ship target {t:?} is not water");
            picks += 1;
        }
        let tile = Map::tile_of(p.pos(ship));
        assert!(p.w().map.tile(tile.x, tile.y).terrain.is_water(), "ship on land at {tile:?}");
    }
    assert!(picks >= 4, "{picks} picks");
    assert!(fog::explored_frac(p.w(), 0) > start + 0.08, "the ship explored {start:.2} -> {:.2}", fog::explored_frac(p.w(), 0));
}

#[test]
fn land_unit_on_an_island_finishes_when_its_island_is_explored() {
    let mut p = game(MapKind::Islands, MapSize::Small, 25);
    let s = scout(&p);
    let d = p.d();
    assert!(!sovereign_sim::systems::movement::can_embark(&d, p.w(), 0), "no dock: no ferrying");
    let reach = reachable(&p.w().map, Domain::Land, p.pos(s));
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert!(p.run_until(900.0, |p| !finished_events(p, s).is_empty()), "the scout finished its island");
    let vis = &p.w().fog.vis[0];
    let left = reach.iter().zip(vis.iter()).filter(|(r, v)| **r && **v == fog::UNEXPLORED).count();
    assert_eq!(left, 0, "{left} reachable tiles left unexplored");
    assert!(fog::explored_frac(p.w(), 0) < 0.9, "other islands stay unexplored");
    assert_eq!(finished_events(&p, s), vec![true], "once, returning home");
    assert!(p.run_until(240.0, |p| p.e(s).u().order == Order::Idle), "home and idle");
    p.run(20.0);
    assert_eq!(finished_events(&p, s).len(), 1);
}

#[test]
fn aircraft_explore_over_land_and_sea() {
    let mut p = game(MapKind::Islands, MapSize::Small, 32);
    let d = p.d();
    let plane = p.g.world.spawn_unit(&d, 0, p.unit_type("fighter"), p.pos(p.capital()) + Vec2::new(3.0, 3.0));
    let start = fog::explored_frac(p.w(), 0);
    p.cmd(Command::Explore { units: vec![plane], queue: false });
    let mut over_water = 0;
    for _ in 0..(60 * d.rules.ticks_per_second) {
        for (_, t, fresh) in step_watch(&mut p, &[plane]) {
            assert!(fresh);
            over_water += p.w().map.tile(t.x, t.y).terrain.is_water() as u32;
        }
    }
    let now = fog::explored_frac(p.w(), 0);
    assert!(over_water > 0, "an aircraft also heads out over the sea");
    assert!(now > start + 0.1, "explored {start:.2} -> {now:.2} in a minute of flying");
}

/// With a dock the owner's land units may cross water on transports (movement
/// auto-embarks them when that is shorter), but exploring still only targets land
/// the unit can walk to: it never sets off across the sea, never loops, and still
/// finishes when its island is done.
#[test]
fn explorers_with_ferries_do_not_loop() {
    let mut p = game(MapKind::Islands, MapSize::Small, 25);
    let s = scout(&p);
    let d = p.d();
    let cpos = p.pos(p.capital());
    let o = p.dock_site(cpos).expect("a dock site");
    p.g.world.spawn_building(&d, 0, p.bt("dock"), o, true);
    assert!(sovereign_sim::systems::movement::can_embark(&d, p.w(), 0), "the dock allows ferrying");
    let reach = reachable(&p.w().map, Domain::Land, p.pos(s));
    p.cmd(Command::Explore { units: vec![s], queue: false });
    let done = p.run_until(900.0, |p| {
        if let Some(target) = explore_target(p, s) {
            let i = (target.y as u32 * p.w().map.w + target.x as u32) as usize;
            assert!(reach[i], "target {target:?} is not on the scout's island");
        }
        !finished_events(p, s).is_empty()
    });
    assert!(done, "finished its island");
    assert_eq!(finished_events(&p, s), vec![true]);
    assert!(p.run_until(240.0, |p| p.e(s).u().order == Order::Idle), "home and idle");
    let left = reach.iter().zip(p.w().fog.vis[0].iter()).filter(|(r, v)| **r && **v == fog::UNEXPLORED).count();
    assert_eq!(left, 0);
}

#[test]
fn other_orders_replace_explore_and_explore_can_be_queued() {
    let mut p = game(MapKind::Continental, MapSize::Tiny, 26);
    let s = scout(&p);
    let cpos = p.pos(p.capital());
    p.cmd(Command::Explore { units: vec![s], queue: false });
    p.run(5.0);
    assert!(explore_target(&p, s).is_some());
    let spot = walkable_near(p.w(), cpos + Vec2::new(5.0, 5.0));
    p.cmd(Command::Move { units: vec![s], target: spot, queue: false, attack_move: false });
    assert!(matches!(p.e(s).u().order, Order::Move { .. }), "move replaces explore");
    assert!(p.e(s).u().queue.is_empty());
    // a queued explore starts after the move
    p.cmd(Command::Explore { units: vec![s], queue: true });
    assert!(matches!(p.e(s).u().order, Order::Move { .. }));
    assert_eq!(p.e(s).u().queue.len(), 1);
    assert!(p.run_until(60.0, |p| matches!(p.e(s).u().order, Order::Explore { .. })), "explores after arriving");
    // stop ends it
    p.cmd(Command::Stop { units: vec![s] });
    assert_eq!(p.e(s).u().order, Order::Idle);
    // with an order queued behind it, a finished explore goes on with the queue
    let mut st = setup(MapKind::Continental, MapSize::Tiny, 26, StartResources::Standard);
    st.reveal_map = true;
    let mut q = Pilot::new(st);
    let s = scout(&q);
    let spot = walkable_near(q.w(), q.pos(s) + Vec2::new(4.0, 0.0));
    q.cmd(Command::Move { units: vec![s], target: spot, queue: false, attack_move: false });
    q.cmd(Command::Explore { units: vec![s], queue: true });
    q.cmd(Command::Move { units: vec![s], target: walkable_near(q.w(), spot + Vec2::new(0.0, 4.0)), queue: true, attack_move: false });
    assert!(q.run_until(30.0, |q| !finished_events(q, s).is_empty()));
    assert_eq!(finished_events(&q, s), vec![false], "a queued order follows instead of going home");
    assert!(matches!(q.e(s).u().order, Order::Move { .. }) || q.e(s).u().order == Order::Idle);
}

#[test]
fn garrisoned_or_dead_explorers_drop_the_order() {
    let mut p = game(MapKind::Continental, MapSize::Tiny, 27);
    let s = scout(&p);
    let city = p.capital();
    let d = p.d();
    let ut = p.e(s).unit_type().unwrap();
    let other = p.g.world.spawn_unit(&d, 0, ut, p.pos(s) + Vec2::new(1.0, 0.0));
    p.cmd(Command::Explore { units: vec![s, other], queue: false });
    p.run(3.0);
    p.cmd(Command::Garrison { units: vec![s], target: city });
    assert!(p.run_until(60.0, |p| p.e(s).u().garrisoned_in.is_some()), "garrisoned");
    assert_eq!(p.e(s).u().order, Order::Idle);
    p.cmd(Command::Ungarrison { building: city });
    p.run(2.0);
    assert_eq!(p.e(s).u().order, Order::Idle, "ejected units do not resume exploring");
    // a dead explorer: the other one carries on
    p.cmd(Command::Explore { units: vec![s], queue: false });
    p.run(2.0);
    p.g.world.kill(other, None);
    p.run(5.0);
    assert!(!p.alive(other));
    assert!(explore_target(&p, s).is_some(), "the survivor keeps exploring");
    p.g.world.kill(s, None);
    p.run(2.0);
    assert!(!p.alive(s));
}

#[test]
fn explorers_avoid_known_towers() {
    let mut p = game(MapKind::Continental, MapSize::Small, 28);
    let s = scout(&p);
    let d = p.d();
    // an enemy tower in plain view, a little way off the city
    let cpos = p.pos(p.capital());
    let o = free_site(p.w(), cpos + Vec2::new(7.0, 5.0), 2);
    let tower = p.g.world.spawn_building(&d, 1, p.bt("tower"), o, true);
    fog::recompute(&d, &mut p.g.world);
    assert!(p.w().fog.threats(0).iter().any(|t| t.id == tower), "the tower is remembered");
    let zone = explore::threats(&d, p.w(), 0).into_iter().find(|t| t.pos == p.pos(tower)).expect("tower threat");
    p.cmd(Command::Explore { units: vec![s], queue: false });
    let hp = p.e(s).hp;
    for _ in 0..(120 * d.rules.ticks_per_second) {
        for (_, t, _) in step_watch(&mut p, &[s]) {
            // a target inside the zone is only looked at from its edge
            let d = Map::center(t).distance(zone.pos);
            assert!(d > zone.radius - explore::SEE_FRACTION * 13.0, "target {t:?} deep inside the tower's reach ({d:.1})");
        }
        let d = p.pos(s).distance(zone.pos);
        assert!(d > zone.radius - 1.0, "the scout walked into the tower's zone ({d:.1} < {:.1})", zone.radius);
    }
    assert_eq!(p.e(s).hp, hp, "never shot at");
}

/// Review finding: danger avoidance only shaped the choice of target, while the walk
/// itself was a plain shortest path through tower range. The walk follows the
/// search's own route now, which goes around known danger zones.
#[test]
fn explorers_walk_around_remembered_towers() {
    for seed in [51u64, 53, 55] {
        let mut st = setup(MapKind::Continental, MapSize::Small, seed, StartResources::Standard);
        st.attrition = false;
        let mut p = Pilot::new(st);
        let d = p.d();
        let s = scout(&p);
        let cpos = p.pos(p.capital());
        let mut zones = Vec::new();
        for k in 0..5 {
            let a = k as f32 * std::f32::consts::TAU / 5.0 + 0.3;
            let at = cpos + Vec2::new(a.cos(), a.sin()) * 22.0;
            let o = Map::tile_of(at);
            let m = &p.w().map;
            if (0..2).all(|dy| (0..2).all(|dx| m.land_walkable(o.x + dx, o.y + dy))) {
                zones.push(remembered_tower(&mut p, at).1);
            }
        }
        assert!(zones.len() >= 2, "seed {seed}: towers placed");
        let hp = p.e(s).hp;
        p.cmd(Command::Explore { units: vec![s], queue: false });
        for _ in 0..(180 * d.rules.ticks_per_second) {
            p.step();
            let pos = p.pos(s);
            for z in &zones {
                assert!(pos.distance(z.pos) > z.radius - 1.0, "seed {seed}: inside a remembered tower's zone at {pos:?} ({:.1} < {:.1})", pos.distance(z.pos), z.radius);
            }
        }
        assert_eq!(p.e(s).hp, hp, "seed {seed}: the scout was shot at");
    }
}

/// Review finding: when only tiles inside a known tower's zone were left, the scout
/// walked into its range and lost a third of its hp. It now looks at them from outside
/// the zone; tiles it cannot see from there are guarded: it reports that it explored
/// all it safely can and goes home.
#[test]
fn pockets_inside_a_tower_zone_are_seen_from_outside_or_left_alone() {
    // (unit, the pocket: within this many tiles of the tower, on its far side only,
    // explored from outside the zone)
    for (unit, r_pocket, far_side, seen) in [("scout", 12.0, true, true), ("raider", 5.0, false, false)] {
        let mut st = setup(MapKind::Continental, MapSize::Small, 28, StartResources::Standard);
        st.attrition = false;
        let mut p = Pilot::new(st);
        let d = p.d();
        let cpos = p.pos(p.capital());
        let dir = if cpos.x < 80.0 { 1.0 } else { -1.0 };
        let s = p.g.world.spawn_unit(&d, 0, p.unit_type(unit), walkable_near(p.w(), cpos + Vec2::new(4.0 * dir, 3.0)));
        let at = walkable_near(p.w(), cpos + Vec2::new(30.0 * dir, 0.0));
        let (tower, zone) = remembered_tower(&mut p, at);
        let tpos = p.pos(tower);
        let pocket = |t: IVec2| {
            let c = Map::center(t);
            c.distance(tpos) < r_pocket && (!far_side || (c.x - tpos.x) * dir > 3.0)
        };
        mark_explored_except(&mut p, pocket);
        let hp = p.e(s).hp;
        p.clear_events();
        p.cmd(Command::Explore { units: vec![s], queue: false });
        let range = zone.radius - explore::DANGER_MARGIN;
        let mut closest = f32::MAX;
        assert!(
            p.run_until(180.0, |p| {
                closest = closest.min(p.pos(s).distance(tpos));
                p.e(s).u().order == Order::Idle
            }),
            "{unit}: finished and went home"
        );
        assert!(closest > range + 1.0, "{unit}: came within {closest:.1} tiles of the tower (range {range:.1})");
        assert_eq!(p.e(s).hp, hp, "{unit}: shot at");
        let ev = finished_full(&p, s);
        assert_eq!(ev.len(), 1, "{unit}: {ev:?}");
        let w = p.w().map.w as i32;
        let left = (0..p.w().fog.vis[0].len())
            .filter(|&i| p.w().fog.vis[0][i] == fog::UNEXPLORED && pathfind::passable(&p.w().map, Domain::Land, false, IVec2::new(i as i32 % w, i as i32 / w)))
            .count();
        if seen {
            assert_eq!(left, 0, "{unit}: the pocket was looked at from outside");
            assert!(ev[0].1, "{unit}: complete");
        } else {
            assert!(left > 0, "{unit}: some of the pocket is out of its sight from outside the zone");
            assert!(!ev[0].1, "{unit}: the guarded pocket is reported as not explored: {ev:?}");
        }
    }
}

/// Review finding: a far target the explore search reached but A* (30 000-node limit)
/// could not left the scout stuck in place, after which it reported "finished" with
/// reachable land left and stayed stranded far from home. Huge Peninsula, seed 1: the
/// spot and pocket the review found.
#[test]
fn far_pockets_do_not_depend_on_the_path_search_budget() {
    let mut p = game(MapKind::Peninsula, MapSize::Huge, 1);
    let s = scout(&p);
    let from = Vec2::new(38.5, 143.5);
    let pocket = IVec2::new(37, 31);
    let map = &p.w().map;
    let r = pathfind::find_path_ex(map, Domain::Land, from, Map::center(pocket), false, pathfind::MAX_EXPANDED).expect("a path result");
    assert!(!r.reached, "the pocket is beyond A*'s budget from here (else this test checks nothing)");
    let reach = reachable(map, Domain::Land, from);
    assert!(reach[(pocket.y as u32 * map.w + pocket.x as u32) as usize], "the pocket can be walked to");
    let w = map.w;
    p.g.world.entities.get_mut(s).unwrap().pos = from;
    mark_explored_except(&mut p, |t| reach[(t.y as u32 * w + t.x as u32) as usize] && t.distance_squared(pocket) <= 4);
    p.clear_events();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert!(p.run_until(300.0, |p| !finished_full(p, s).is_empty()), "the scout reached the pocket");
    assert_eq!(finished_full(&p, s), vec![(true, true)], "complete, and walking home");
    let left = reach.iter().zip(p.w().fog.vis[0].iter()).filter(|(r, v)| **r && **v == fog::UNEXPLORED).count();
    assert_eq!(left, 0);
}

/// Review finding: with many explorers, all of them chased the last unexplored pocket.
/// Tiles near another explorer's target that it is nearer to are its own: the others
/// finish and go home at once.
#[test]
fn a_last_pocket_is_left_to_the_nearest_explorer() {
    let mut p = game(MapKind::Continental, MapSize::Medium, 33);
    let d = p.d();
    let s = scout(&p);
    let cpos = p.pos(p.capital());
    let ut = p.e(s).unit_type().unwrap();
    let mut ids = vec![s];
    for k in 1..10 {
        let a = k as f32 * 0.63;
        ids.push(p.g.world.spawn_unit(&d, 0, ut, walkable_near(p.w(), cpos + Vec2::new(a.cos(), a.sin()) * 5.0)));
    }
    // one small pocket left, 50 tiles off
    let reach = reachable(&p.w().map, Domain::Land, p.pos(s));
    let w = p.w().map.w;
    let c = Map::tile_of(cpos);
    let pocket = (0..360)
        .step_by(10)
        .map(|deg| {
            let a = (deg as f32).to_radians();
            Map::tile_of(Map::center(c) + Vec2::new(a.cos(), a.sin()) * 50.0)
        })
        .find(|t| p.w().map.in_bounds(t.x, t.y) && reach[(t.y as u32 * w + t.x as u32) as usize])
        .expect("a pocket spot");
    mark_explored_except(&mut p, |t| t.distance_squared(pocket) <= 9);
    p.clear_events();
    p.cmd(Command::Explore { units: ids.clone(), queue: false });
    p.run(3.0);
    let chasing = ids.iter().filter(|id| explore_target(&p, **id).is_some()).count();
    assert!(chasing <= 2, "{chasing} explorers chase the last pocket");
    assert!(p.run_until(120.0, |p| ids.iter().all(|id| !finished_full(p, *id).is_empty())), "every explorer finished");
    for id in &ids {
        assert_eq!(finished_full(&p, *id).len(), 1);
        assert!(finished_full(&p, *id)[0].1, "complete (the pocket was left to another explorer)");
    }
}

/// A small unexplored pocket within reach is finished before the scout moves on into
/// the open unexplored land (left behind, it would cost a long walk back later).
#[test]
fn a_small_pocket_next_to_the_unit_is_finished_before_it_moves_on() {
    let mut p = game(MapKind::Steppe, MapSize::Small, 26);
    let s = scout(&p);
    let d = p.d();
    let sight = fog::entity_sight(&d, p.w(), p.e(s));
    let mw = p.w().map.w as i32;
    // a spot on open land 40 tiles from home, the pocket further out, open land between
    let cpos = p.pos(p.capital());
    let (here, pocket, out) = {
        let map = &p.w().map;
        let open = |c: Vec2, r: i32| (-r..=r).all(|dy| (-r..=r).all(|dx| map.land_walkable(Map::tile_of(c).x + dx, Map::tile_of(c).y + dy)));
        let out = (Vec2::new(map.w as f32, map.h as f32) * 0.5 - cpos).normalize();
        let (here, pocket) = (0..12)
            .map(|k| {
                let here = Map::center(Map::tile_of(cpos + out * (40.0 + 3.0 * k as f32)));
                (here, here + out * (sight + 9.0))
            })
            .find(|(here, pocket)| open(*here, 2) && open(*pocket, 3) && (1..=(sight as i32 + 6)).all(|k| open(*here + out * k as f32, 0)))
            .expect("open land out from home");
        (here, pocket, out)
    };
    p.g.world.entities.get_mut(s).unwrap().pos = here;
    // explored: everything but a pocket of radius 2.5 out there (its near edge 6.5
    // tiles beyond the scout's sight) and the open land beyond its sight (plus a tile)
    // back towards home, nearer and with more to see
    mark_explored_except(&mut p, |t| {
        let c = Map::center(t);
        c.distance(pocket) <= 2.5 || (c - here).dot(-out) > sight + 1.0
    });
    let pocket_tiles: Vec<IVec2> = (0..p.w().fog.vis[0].len())
        .map(|i| IVec2::new(i as i32 % mw, i as i32 / mw))
        .filter(|t| Map::center(*t).distance(pocket) <= 2.5 && !p.w().fog.explored(0, *t))
        .collect();
    assert!(pocket_tiles.len() >= 15, "a pocket of {} tiles", pocket_tiles.len());
    p.cmd(Command::Explore { units: vec![s], queue: false });
    let mut targets = Vec::new();
    let done = p.run_until(20.0, |p| {
        if let Some(t) = explore_target(p, s) {
            if targets.last() != Some(&t) {
                targets.push(t);
            }
        }
        pocket_tiles.iter().all(|t| p.w().fog.explored(0, *t))
    });
    assert!(done, "the pocket was finished (targets {targets:?})");
    assert!(Map::center(targets[0]).distance(pocket) <= 4.0, "went for the pocket first: {targets:?}, pocket at {pocket:?}");
    assert!((p.pos(s) - here).dot(-out) < sight, "it did not wander off towards the open land first");
}

/// The order's main promise: the explorer sweeps without walking back over land it
/// discovered before. One scout, Medium maps, until it finishes: the share of its walk
/// over tiles explored more than 8 s before it stepped on them, and tiles walked per
/// 100 newly explored reachable tiles (as `examples/explore_coverage.rs` measures
/// them). The order before the lane sweeps and pockets walked 37-45 % of the way over
/// known land on these maps (7.8-8.7 tiles per 100).
#[test]
fn one_scout_sweeps_without_walking_back_over_explored_land() {
    for (kind, seed, max_again, max_walk) in [(MapKind::Steppe, 12, 0.15, 6.5), (MapKind::Steppe, 13, 0.15, 6.5), (MapKind::Continental, 12, 0.30, 7.6)] {
        let mut p = game(kind, MapSize::Medium, seed);
        let s = scout(&p);
        let tps = p.d().rules.ticks_per_second;
        let reach = reachable(&p.w().map, Domain::Land, p.pos(s));
        let mut first_seen = vec![u32::MAX; reach.len()];
        let scan = |p: &Pilot, first_seen: &mut [u32], tick: u32| {
            let mut new = 0;
            for (i, v) in p.w().fog.vis[0].iter().enumerate() {
                if *v != fog::UNEXPLORED && first_seen[i] == u32::MAX {
                    first_seen[i] = tick;
                    new += reach[i] as usize;
                }
            }
            new
        };
        scan(&p, &mut first_seen, 0);
        p.cmd(Command::Explore { units: vec![s], queue: false });
        let (mut walked, mut again, mut new_tiles) = (0.0f32, 0.0f32, 0usize);
        let (mut prev, mut tick, mut fog_ver) = (p.pos(s), 0u32, p.w().fog.version);
        while finished_events(&p, s).is_empty() && tick < 20 * 60 * tps {
            p.step();
            tick += 1;
            if p.w().fog.version != fog_ver {
                fog_ver = p.w().fog.version;
                new_tiles += scan(&p, &mut first_seen, tick);
            }
            let pos = p.pos(s);
            let step = pos.distance(prev);
            prev = pos;
            let t = Map::tile_of(pos);
            let seen = first_seen[(t.y as u32 * p.w().map.w + t.x as u32) as usize];
            walked += step;
            if seen != u32::MAX && tick - seen > 8 * tps {
                again += step;
            }
        }
        assert!(!finished_events(&p, s).is_empty(), "{kind:?} {seed}: finished");
        let (share, per100) = (again / walked, walked / new_tiles as f32 * 100.0);
        println!("{kind:?} seed {seed}: {:.1} % of {walked:.0} tiles walked over known land, {per100:.2} tiles per 100 new, finished at {:.1} min", share * 100.0, p.time() / 60.0);
        assert!(share < max_again, "{kind:?} {seed}: {:.1} % of the walk over known land", share * 100.0);
        assert!(per100 < max_walk, "{kind:?} {seed}: {per100:.2} tiles walked per 100 new");
    }
}

/// Random, not a fixed pattern: the same map and scout with only the explorer's random
/// draws changed (the match seed after setup: its hand and its picks) goes other ways.
#[test]
fn explorers_take_other_ways_in_other_games() {
    let mut runs: Vec<(Vec2, Vec<bool>)> = Vec::new();
    for salt in 0..4u64 {
        let mut p = game(MapKind::Continental, MapSize::Medium, 36);
        p.g.world.setup.seed ^= salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let s = scout(&p);
        p.cmd(Command::Explore { units: vec![s], queue: false });
        p.run(150.0);
        runs.push((p.pos(s), p.w().fog.vis[0].iter().map(|v| *v != fog::UNEXPLORED).collect()));
    }
    let mut far = 0.0f32;
    let mut differ = 0.0f32;
    for a in 0..runs.len() {
        for b in (a + 1)..runs.len() {
            far = far.max(runs[a].0.distance(runs[b].0));
            let (x, y) = (&runs[a].1, &runs[b].1);
            let union = x.iter().zip(y).filter(|(i, j)| **i || **j).count();
            let sym = x.iter().zip(y).filter(|(i, j)| **i != **j).count();
            differ = differ.max(sym as f32 / union as f32);
        }
    }
    println!("scouts up to {far:.0} tiles apart after 2.5 min; explored areas differ by up to {:.0} %", differ * 100.0);
    assert!(far > 40.0, "the scouts all ended within {far:.0} tiles of each other");
    assert!(differ > 0.25, "the explored areas differ by at most {:.0} %", differ * 100.0);
}

/// Review finding: an Aggressive military explorer walking home never fought back.
#[test]
fn explorers_walking_home_defend_themselves() {
    let mut st = setup(MapKind::Steppe, MapSize::Small, 72, StartResources::Standard);
    st.reveal_map = true;
    st.attrition = false;
    let mut p = Pilot::new(st);
    let d = p.d();
    let cpos = p.pos(p.capital());
    let dir = if cpos.x < 80.0 { 1.0 } else { -1.0 };
    let r = p.g.world.spawn_unit(&d, 0, p.unit_type("raider"), walkable_near(p.w(), cpos + Vec2::new(dir * 45.0, 0.0)));
    p.cmd(Command::Explore { units: vec![r], queue: false });
    assert!(matches!(p.e(r).u().order, Order::Explore { returning: true, .. }), "nothing to explore: walking home");
    p.run(1.0);
    let enemy = p.g.world.spawn_unit(&d, 1, p.unit_type("raider"), p.pos(r) + Vec2::new(0.8, 0.0));
    p.cmd_as(1, Command::Attack { units: vec![enemy], target: r, queue: false });
    let mut fought = false;
    for _ in 0..(20 * d.rules.ticks_per_second) {
        p.step();
        if !p.alive(r) || !p.alive(enemy) {
            break;
        }
        fought |= p.e(r).target == Some(enemy) && matches!(p.e(r).u().order, Order::Explore { returning: true, .. });
    }
    assert!(fought, "fought back on its way home");
    if p.alive(r) {
        assert!(p.run_until(90.0, |p| p.e(r).u().order == Order::Idle), "then went on home");
        assert!(p.pos(r).distance(cpos) < 8.0);
    }
}

/// Review finding: pressing X again on an exploring unit restarted its order (new
/// target, swinging round, the random sequence from the start).
#[test]
fn pressing_explore_again_keeps_the_way() {
    let mut p = game(MapKind::Continental, MapSize::Medium, 34);
    let s = scout(&p);
    p.cmd(Command::Explore { units: vec![s], queue: false });
    p.run(20.0);
    let before = p.e(s).u().order.clone();
    assert!(matches!(before, Order::Explore { target: Some(_), picks: 2.., returning: false }), "{before:?}");
    let path = p.e(s).u().path.clone();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert_eq!(p.e(s).u().order, before, "same target and pick count");
    assert_eq!(p.e(s).u().path, path, "same way");
    // a queue behind it is dropped, as with any order given without Shift
    let spot = walkable_near(p.w(), p.pos(s));
    p.cmd(Command::Move { units: vec![s], target: spot, queue: true, attack_move: false });
    assert_eq!(p.e(s).u().queue.len(), 1);
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert!(p.e(s).u().queue.is_empty());
    assert_eq!(p.e(s).u().order, before);
}

/// A tower first seen while the scout is on its way: if its zone lies across the rest
/// of the route, the scout plans again (and goes around).
#[test]
fn a_newly_seen_tower_across_the_way_makes_the_scout_replan() {
    let mut p = game(MapKind::Continental, MapSize::Medium, 35);
    let s = scout(&p);
    let d = p.d();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    // wait for a long leg
    assert!(p.run_until(120.0, |p| {
        let u = p.e(s).u();
        u.path.len() > u.path_idx && u.path.last().is_some_and(|g| g.distance(p.pos(s)) > 25.0)
    }));
    let u = p.e(s).u();
    let ahead = p.pos(s) + (u.path[u.path_idx] - p.pos(s)).normalize_or_zero() * 18.0;
    let (tower, zone) = remembered_tower(&mut p, ahead);
    assert!(explore::route_endangered(&d, p.w(), s), "the tower's zone lies across the way");
    let hp = p.e(s).hp;
    p.step();
    p.step();
    assert!(!explore::route_endangered(&d, p.w(), s), "planned again around it");
    for _ in 0..(30 * d.rules.ticks_per_second) {
        p.step();
        assert!(p.pos(s).distance(zone.pos) > zone.radius - 1.0, "walked into the new tower's zone");
    }
    assert_eq!(p.e(s).hp, hp);
    assert!(p.alive(tower));
}

/// The point `dist` tiles further along the unit's path.
fn along_path(p: &Pilot, id: EntityId, dist: f32) -> Vec2 {
    let u = p.e(id).u();
    let (mut a, mut left) = (p.pos(id), dist);
    for &b in &u.path[u.path_idx..] {
        let len = a.distance(b);
        if len >= left {
            return a + (b - a) * (left / len);
        }
        left -= len;
        a = b;
    }
    a
}

/// Three enemy (player 1) spearmen that keep still and do not attack, around `at`.
fn idle_spearmen(p: &mut Pilot, at: Vec2) -> Vec<EntityId> {
    let d = p.d();
    let ut = p.unit_type("spearman");
    let ids: Vec<EntityId> = [Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]
        .iter()
        .map(|o| {
            let q = walkable_near(p.w(), at + *o);
            p.g.world.spawn_unit(&d, 1, ut, q)
        })
        .collect();
    p.cmd_as(1, Command::SetStance { units: ids.clone(), stance: Stance::Passive });
    fog::recompute(&d, &mut p.g.world);
    ids
}

/// The scout keeps out of the spearmen's danger zones for `secs` and takes no hit.
fn keeps_clear_of(p: &mut Pilot, s: EntityId, army: &[EntityId], secs: f32) {
    let d = p.d();
    let zones: Vec<explore::Threat> = explore::threats(&d, p.w(), 0).into_iter().filter(|t| army.iter().any(|a| p.pos(*a) == t.pos)).collect();
    assert_eq!(zones.len(), army.len(), "every spearman is a known danger");
    let hp = p.e(s).hp;
    for _ in 0..(secs * d.rules.ticks_per_second as f32) as usize {
        p.step();
        for z in &zones {
            assert!(p.pos(s).distance(z.pos) > z.radius - 2.0, "walked into the army: {:?} vs {z:?}", p.pos(s));
        }
    }
    assert_eq!(p.e(s).hp, hp, "never hit");
}

/// Review finding: an explorer only re-planned around enemy armies once they hit it,
/// so scouts walked into armies on the march (most of the scout deaths against Hard
/// computer opponents). An army that comes into sight across the next stretch of the
/// way now makes it plan again around the army before it gets there.
#[test]
fn an_enemy_army_across_the_way_makes_the_scout_replan() {
    let mut p = game(MapKind::Continental, MapSize::Medium, 35);
    let s = scout(&p);
    let d = p.d();
    p.cmd(Command::Explore { units: vec![s], queue: false });
    assert!(p.run_until(120.0, |p| {
        let u = p.e(s).u();
        u.path.len() > u.path_idx && u.path.last().is_some_and(|g| g.distance(p.pos(s)) > 25.0)
    }));
    let at = along_path(&p, s, 10.0);
    let army = idle_spearmen(&mut p, at);
    assert!(explore::route_meets_army(&d, p.w(), s, &mut explore::Budget::new()), "the army stands across the way");
    let target = explore_target(&p, s);
    for _ in 0..5 {
        p.step();
    }
    assert!(!explore::route_meets_army(&d, p.w(), s, &mut explore::Budget::new()), "planned again around it");
    assert!(matches!(p.e(s).u().order, Order::Explore { returning: false, .. }), "still exploring");
    println!("target {target:?} -> {:?}", explore_target(&p, s));
    keeps_clear_of(&mut p, s, &army, 20.0);
}

/// The same on the way home after exploring.
#[test]
fn an_enemy_army_across_the_way_home_makes_the_scout_replan() {
    let mut st = setup(MapKind::Steppe, MapSize::Small, 27, StartResources::Standard);
    st.reveal_map = true;
    let mut p = Pilot::new(st);
    let s = scout(&p);
    let d = p.d();
    let cpos = p.pos(p.capital());
    let mid = Vec2::new(p.w().map.w as f32, p.w().map.h as f32) * 0.5;
    p.g.world.entities.get_mut(s).unwrap().pos = walkable_near(p.w(), cpos + (mid - cpos) * 1.6);
    p.cmd(Command::Explore { units: vec![s], queue: false });
    p.step();
    assert!(matches!(p.e(s).u().order, Order::Explore { returning: true, .. }), "{:?}", p.e(s).u().order);
    let at = along_path(&p, s, 10.0);
    let army = idle_spearmen(&mut p, at);
    assert!(explore::route_meets_army(&d, p.w(), s, &mut explore::Budget::new()), "the army stands across the way home");
    for _ in 0..5 {
        p.step();
    }
    assert!(!explore::route_meets_army(&d, p.w(), s, &mut explore::Budget::new()), "planned again around it");
    assert!(matches!(p.e(s).u().order, Order::Explore { returning: true, .. }), "still on the way home");
    keeps_clear_of(&mut p, s, &army, 20.0);
    assert!(p.run_until(120.0, |p| p.e(s).u().order == Order::Idle), "got home");
}

#[test]
fn aggressive_explorers_defend_themselves_but_never_hunt() {
    let mut st = setup(MapKind::Steppe, MapSize::Tiny, 29, StartResources::Standard);
    st.attrition = false;
    let mut p = Pilot::new(st);
    let d = p.d();
    let cpos = p.pos(p.capital());
    let spot = walkable_near(p.w(), cpos + Vec2::new(if cpos.x < 64.0 { 14.0 } else { -14.0 }, 0.0));
    let raider = p.g.world.spawn_unit(&d, 0, p.unit_type("raider"), spot);
    // an enemy in sight that does not attack: no chase
    let watcher = p.g.world.spawn_unit(&d, 1, p.unit_type("raider"), walkable_near(p.w(), spot + Vec2::new(0.0, 5.0)));
    p.cmd_as(1, Command::SetStance { units: vec![watcher], stance: Stance::Passive });
    p.cmd(Command::Explore { units: vec![raider], queue: false });
    for _ in 0..60 {
        p.step();
        assert_eq!(p.e(raider).target, None, "an explorer does not hunt");
    }
    // an enemy attacks it: it fights back
    let enemy = p.g.world.spawn_unit(&d, 1, p.unit_type("raider"), p.pos(raider) + Vec2::new(0.7, 0.0));
    p.cmd_as(1, Command::Attack { units: vec![enemy], target: raider, queue: false });
    let mut fought = false;
    for _ in 0..(30 * d.rules.ticks_per_second) {
        p.step();
        if !p.alive(raider) || !p.alive(enemy) {
            break;
        }
        fought |= p.e(raider).target == Some(enemy);
    }
    assert!(fought, "an attacked Aggressive explorer fights back");
    assert!(p.run_until(60.0, |p| !p.alive(enemy) || !p.alive(raider)));
    if p.alive(raider) {
        // and then goes on exploring
        p.run(2.0);
        assert!(matches!(p.e(raider).u().order, Order::Explore { .. }), "{:?}", p.e(raider).u().order);
    }
    // a Passive explorer never fights back
    let mut q = Pilot::new(setup(MapKind::Steppe, MapSize::Tiny, 29, StartResources::Standard));
    let r2 = q.g.world.spawn_unit(&d, 0, q.unit_type("raider"), spot);
    q.cmd(Command::SetStance { units: vec![r2], stance: Stance::Passive });
    q.cmd(Command::Explore { units: vec![r2], queue: false });
    let e2 = q.g.world.spawn_unit(&d, 1, q.unit_type("raider"), q.pos(r2) + Vec2::new(0.7, 0.0));
    q.cmd_as(1, Command::Attack { units: vec![e2], target: r2, queue: false });
    for _ in 0..100 {
        q.step();
        if !q.alive(r2) {
            break;
        }
        assert_eq!(q.e(r2).target, None, "a Passive explorer never fights");
    }
}

/// Review finding: per-search work outside the tick budget (stamping every known
/// threat, scoring against every other explorer) stacked up in one tick. Danger zones
/// are now looked up per tile through a per-tick grid, and a tick runs at most one big
/// (map-wide) search: here every search must cover the map (all that is left is
/// guarded by 400 remembered towers), and the others wait for later ticks.
#[test]
fn a_tick_runs_at_most_one_map_wide_search() {
    let mut p = game(MapKind::Continental, MapSize::Huge, 42);
    let d = p.d();
    let s = scout(&p);
    let cpos = p.pos(p.capital());
    let ut = p.e(s).unit_type().unwrap();
    let ids: Vec<EntityId> = (0..10).map(|k| p.g.world.spawn_unit(&d, 0, ut, walkable_near(p.w(), cpos + Vec2::new(4.0 + k as f32 * 0.6, 3.0)))).collect();
    let (w, h) = (p.w().map.w as f32, p.w().map.h as f32);
    for i in 0..20 {
        for j in 0..20 {
            let pos = Vec2::new((i as f32 + 0.5) * w / 20.0, (j as f32 + 0.5) * h / 20.0);
            let id = EntityId { index: 100_000 + i * 20 + j, generation: 0 };
            p.g.world.fog.threats[0].push(fog::SeenThreat { id, owner: 1, pos, range: 9.0, half: 1.0 });
        }
    }
    let map_tiles = (w * h) as usize;
    // each simulated tick: every explorer still waiting asks (forced, as after deferrals)
    let mut waiting = ids.clone();
    for tick in 0..12 {
        let mut b = explore::Budget::new();
        let mut whole = 0;
        waiting.retain(|id| match explore::pick(&d, p.w(), *id, &explore::Request { force: true, ..Default::default() }, &mut b) {
            explore::Pick::Deferred => true,
            explore::Pick::Done { complete, .. } => {
                assert!(!complete, "the rest is guarded");
                whole += 1;
                false
            }
            other => panic!("tick {tick}: a target among the guarded tiles: {other:?}"),
        });
        assert!(whole <= 1, "tick {tick}: {whole} map-wide searches");
        assert!(b.spent < map_tiles + explore::TICK_NODES + explore::MIN_SEARCH, "tick {tick}: {} tiles of work", b.spent);
    }
    assert!(waiting.is_empty(), "one map-wide search per tick, every explorer served ({} left)", waiting.len());
}

/// Explorers plus some fighting, scripted as a pure function of the world.
fn explore_script(p: &mut Pilot) {
    let t = p.w().tick;
    if t == 1 {
        let d = p.d();
        let s = scout(p);
        let ut = p.e(s).unit_type().unwrap();
        let extra = p.g.world.spawn_unit(&d, 0, ut, p.pos(s) + Vec2::new(1.0, 0.0));
        let raider = p.g.world.spawn_unit(&d, 0, p.unit_type("raider"), p.pos(s) + Vec2::new(0.0, 1.0));
        p.g.command(0, Command::Explore { units: vec![s, extra, raider], queue: false });
        let es = p.units_of(1, "scout");
        p.g.command(1, Command::Explore { units: es, queue: false });
    }
}

fn run_explore_script(p: &mut Pilot, until: u64) {
    while p.w().tick < until && !p.g.is_over() {
        explore_script(p);
        p.step();
    }
}

#[test]
fn exploring_is_deterministic_across_save_load_and_threads() {
    let mk = || Pilot::new(setup(MapKind::Rivers, MapSize::Tiny, 30, StartResources::Standard));
    let mut a = mk();
    run_explore_script(&mut a, 900);
    let saved = a.g.save().expect("save");
    let mut b = Pilot::from_game(Game::load(defs(), &saved).expect("load"));
    assert_eq!(state_hash(&a.g), state_hash(&b.g));
    for checkpoint in [901u64, 960, 1500, 2400] {
        run_explore_script(&mut a, checkpoint);
        run_explore_script(&mut b, checkpoint);
        assert_eq!(state_hash(&a.g), state_hash(&b.g), "save/load run diverged by tick {checkpoint}");
    }
    let picks: u32 = a.w().owned(0).filter_map(|e| match e.unit.as_ref().map(|u| &u.order) {
        Some(Order::Explore { picks, .. }) => Some(*picks as u32),
        _ => None,
    }).sum();
    assert!(picks > 10, "the explorers really explored ({picks} picks)");
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let many = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let ha = one.install(|| {
        let mut p = mk();
        run_explore_script(&mut p, 2000);
        state_hash(&p.g)
    });
    let hb = many.install(|| {
        let mut p = mk();
        run_explore_script(&mut p, 2000);
        state_hash(&p.g)
    });
    assert_eq!(ha, hb, "1-thread and 4-thread runs diverged");
}

/// Cost: 20 explorers of one player on a Huge map, from the start until they have
/// explored the whole continent and walked home (the end of exploring runs the
/// costliest, map-wide searches). Prints the cost of single searches, and the worst
/// and mean tick with idle scouts and with exploring ones (the difference is the
/// cost of exploring; on a busy machine both worst ticks carry scheduling noise).
/// Run with `cargo test --release -p sovereign-sim --test explore -- --ignored
/// --nocapture --test-threads=1`.
#[test]
#[ignore]
fn twenty_explorers_on_a_huge_map_keep_ticks_small() {
    // single searches: a fresh pick next to the city, one after a minute of
    // exploring, and the map-wide search that ends exploring
    let time_pick = |p: &Pilot, id: EntityId| -> (f64, usize, explore::Pick) {
        let d = p.d();
        let n = 20;
        let mut v = Vec::new();
        let mut last = (0, explore::Pick::Deferred);
        for _ in 0..n {
            let mut b = explore::Budget::new();
            let t0 = Instant::now();
            let pick = explore::pick(&d, p.w(), id, &explore::Request::default(), &mut b);
            v.push(t0.elapsed().as_secs_f64() * 1000.0);
            last = (b.spent, pick.clone());
        }
        v.sort_by(f64::total_cmp);
        (v[n / 2], last.0, last.1)
    };
    let mut p = game(MapKind::Continental, MapSize::Huge, 31);
    let s = scout(&p);
    let (t_start, n_start, _) = time_pick(&p, s);
    p.cmd(Command::Explore { units: vec![s], queue: false });
    p.run(60.0);
    let (t_min, n_min, _) = time_pick(&p, s);
    let mut st = setup(MapKind::Continental, MapSize::Huge, 31, StartResources::Standard);
    st.reveal_map = true;
    let r = Pilot::new(st);
    let (t_done, n_done, pick) = time_pick(&r, scout(&r));
    assert!(matches!(pick, explore::Pick::Done { home: Some(_), route: Some(_), .. }));
    println!(
        "single searches (median of 20): first pick {t_start:.2} ms / {n_start} tiles; after a minute {t_min:.2} ms / {n_min} tiles; \
         map-wide (done) {t_done:.2} ms / {n_done} tiles"
    );

    let run = |explore: bool| -> (f64, f64, u32, usize, f32) {
        let mut p = game(MapKind::Continental, MapSize::Huge, 31);
        let d = p.d();
        let s = scout(&p);
        let ut = p.e(s).unit_type().unwrap();
        let mut ids = vec![s];
        for k in 1..20 {
            let a = k as f32 * 0.7;
            ids.push(p.g.world.spawn_unit(&d, 0, ut, p.pos(s) + Vec2::new(a.cos(), a.sin()) * (1.0 + k as f32 * 0.1)));
        }
        if explore {
            p.g.command(0, Command::Explore { units: ids.clone(), queue: false });
        }
        let ticks = 300 * d.rules.ticks_per_second;
        let (mut worst, mut total) = (0.0f64, 0.0f64);
        let mut picks = vec![0u16; ids.len()];
        let mut finished = 0;
        for _ in 0..ticks {
            let t0 = Instant::now();
            p.g.step();
            let dt = t0.elapsed().as_secs_f64() * 1000.0;
            finished += p.g.world.drain_events().iter().filter(|e| matches!(e, GameEvent::ExploreFinished { .. })).count();
            worst = worst.max(dt);
            total += dt;
            for (k, id) in ids.iter().enumerate() {
                if let Some(Order::Explore { picks: n, .. }) = p.g.world.entities.get(*id).map(|e| &e.u().order) {
                    picks[k] = picks[k].max(*n);
                }
            }
        }
        let picks: u32 = picks.iter().map(|n| *n as u32).sum();
        (worst, total / ticks as f64, picks, finished, fog::explored_frac(&p.g.world, 0))
    };
    let (w0, m0, ..) = run(false);
    let (w1, m1, picks, finished, frac) = run(true);
    println!(
        "Huge Continental, 5 game minutes: 20 idle scouts worst tick {w0:.2} ms, mean {m0:.3} ms; 20 explorers worst {w1:.2} ms, \
         mean {m1:.3} ms ({picks} picks, {finished} finished, {:.0}% of the map explored)",
        frac * 100.0
    );
    assert_eq!(finished, 20, "every explorer finished the continent");
    assert!(picks > 200, "{picks} picks");
    assert!(t_done < 25.0 && t_start < 5.0, "single searches too slow");
    assert!(w1 < w0 + 25.0, "worst tick {w1:.1} ms (idle {w0:.1} ms)");
}
