//! Scripted playthroughs on water maps: docks and fishing boats, warships that
//! sail across the sea, and land armies that auto-embark to cross water.
//! Player 0 is driven with `Command`s only; the opponent is idle.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, movement, pathfind};

fn builders(p: &Pilot, n: usize) -> Vec<EntityId> {
    p.my_units("worker").into_iter().take(n).collect()
}

/// Build a dock with a fish shoal in reach near the capital.
fn dock(p: &mut Pilot) -> EntityId {
    let c = p.pos(p.capital());
    let o = p.dock_site(c).expect("dock site with fish");
    let b = p.build_at("dock", o, builders(p, 4));
    p.wait_built(b, 240.0);
    b
}

/// Land tiles reachable on foot (no embarking) from `from`.
fn land_region(w: &World, from: Vec2) -> Vec<bool> {
    let (wd, ht) = (w.map.w as i32, w.map.h as i32);
    let mut seen = vec![false; (wd * ht) as usize];
    let s = Map::tile_of(from);
    let mut stack = vec![s];
    seen[(s.y * wd + s.x) as usize] = true;
    while let Some(t) = stack.pop() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = IVec2::new(t.x + dx, t.y + dy);
            if !w.map.in_bounds(n.x, n.y) {
                continue;
            }
            let i = (n.y * wd + n.x) as usize;
            if !seen[i] && w.map.tile(n.x, n.y).terrain.land_passable() {
                seen[i] = true;
                stack.push(n);
            }
        }
    }
    seen
}

/// Regression: on every coastal map kind each player can place a dock (with fish
/// in its reach) inside its starting borders. The map generator used to guarantee
/// a dock site only within 22 tiles, beyond the capital's 14-tile influence, so
/// most Lakes starts (and some Islands/Continental ones) could not build a dock.
#[test]
fn every_coastal_start_can_build_a_dock() {
    let d = defs();
    assert!(sovereign_sim::mapgen::dock_radius(&d) <= 13.0);
    for kind in MapKind::ALL.into_iter().filter(|k| sovereign_sim::mapgen::traits(*k).needs_coast) {
        for (size, players, seeds) in [(MapSize::Small, 2, 0..8u64), (MapSize::Medium, 4, 0..3)] {
            for seed in seeds {
                let mut s = setup(kind, size, 500 + seed, StartResources::Standard);
                s.players = (0..players)
                    .map(|i| PlayerSetup { name: format!("P{i}"), nation: d.nations.first().map(|n| n.id.clone()), team: i as u8, ..Default::default() })
                    .collect();
                let mut p = Pilot::new(s);
                for pl in 0..players as u8 {
                    p.me = pl;
                    let c = p.pos(p.capital_of(pl));
                    assert!(p.dock_site(c).is_some(), "{kind:?} {size:?} seed {}: player {pl} cannot build a dock with fish at the start", 500 + seed);
                }
            }
        }
    }
}

/// Regression: a group ordered to a shore point keeps every member's destination
/// on land (formation slots that fall in the water move ashore), and ships ordered
/// next to the shore keep theirs on the water.
#[test]
fn group_move_to_a_shore_keeps_slots_standable() {
    use sovereign_sim::systems::commands;
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    for y in 0..64 {
        for x in 32..64 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    let inf = d.line_tiers[d.line_id("light_inf").unwrap().idx()][0];
    let boat = d.line_tiers[d.line_id("light_ship").unwrap().idx()][0];
    let land: Vec<EntityId> = (0..9).map(|i| w.spawn_unit(&d, 0, inf, Vec2::new(10.0 + i as f32, 20.0))).collect();
    let ships: Vec<EntityId> = (0..9).map(|i| w.spawn_unit(&d, 0, boat, Vec2::new(50.0, 10.0 + i as f32 * 1.5))).collect();
    // the click is on the last land column; a 3×3 formation reaches 1.1 tiles into the sea
    commands::apply(&d, &mut w, 0, &Command::Move { units: land.clone(), target: Vec2::new(31.5, 30.0), queue: false, attack_move: false }).unwrap();
    commands::apply(&d, &mut w, 0, &Command::Move { units: ships.clone(), target: Vec2::new(32.5, 30.0), queue: false, attack_move: false }).unwrap();
    let goal = |w: &World, u: EntityId| match w.entities.get(u).unwrap().u().order {
        Order::Move { target, .. } => target,
        ref o => panic!("{o:?}"),
    };
    let mut goals = Vec::new();
    for u in &land {
        let g = goal(&w, *u);
        assert!(g.x < 32.0, "land unit sent into the sea: {g}");
        assert!(g.distance(Vec2::new(31.5, 30.0)) < 4.0);
        goals.push(g);
    }
    for u in &ships {
        let g = goal(&w, *u);
        assert!(g.x >= 32.0, "ship sent onto land: {g}");
    }
    // slots that were already standable are unchanged (west half of the formation)
    assert!(goals.iter().any(|g| (g.x - 30.4).abs() < 1e-3), "{goals:?}");
}

#[test]
fn docks_and_fishing_boats_gather_food() {
    for (kind, seed) in [(MapKind::Islands, 61), (MapKind::Lakes, 62), (MapKind::Archipelago, 63), (MapKind::Continental, 64)] {
        let mut p = Pilot::new(setup(kind, MapSize::Small, seed, StartResources::High));
        let dk = dock(&mut p);
        let boats = p.train_wait(dk, "fishing_boat", 3, 150.0);
        // boats find the dock's shoal by themselves
        let ok = p.run_until(60.0, |p| economy::worker_count(p.w(), dk) == 3);
        assert!(ok, "{kind:?}: boats did not start fishing: {:?}", boats.iter().map(|b| p.e(*b).u().order.clone()).collect::<Vec<_>>());
        let ok = p.run_until(60.0, |p| boats.iter().all(|b| !movement::is_moving(p.w(), *b)));
        assert!(ok, "{kind:?}: boats still sailing");
        for b in &boats {
            let t = Map::tile_of(p.pos(*b));
            assert!(p.w().map.tile(t.x, t.y).terrain.is_water(), "{kind:?}: boat on land at {t}");
        }
        let f0 = p.p().stats.gathered.food;
        let t0 = p.time();
        p.run(60.0);
        let trickle = p.p().mods.income[Resource::Food.idx()] / 60.0 * (p.time() - t0);
        let fished = p.p().stats.gathered.food - f0 - trickle;
        // 3 boats × 0.4/s = 72/min (below the 140 cap)
        let rate = p.w().unit_stat(&p.d(), p.e(boats[0]), UnitStat::GatherRate) * 60.0 * 3.0;
        assert!((fished - rate).abs() < 4.0, "{kind:?}: fished {fished:.1}/min, expected {rate:.1}");
    }
}

#[test]
fn warships_sail_and_land_armies_auto_embark() {
    let mut p = Pilot::new(setup(MapKind::Islands, MapSize::Small, 65, StartResources::Deathmatch));
    let d = p.d();
    let home = p.pos(p.capital());
    let ep = p.pos(p.capital_of(1));
    let my_island = land_region(p.w(), home);
    let idx = |w: &World, v: Vec2| {
        let t = Map::tile_of(v);
        (t.y * w.map.w as i32 + t.x) as usize
    };
    assert!(!my_island[idx(p.w(), ep)], "Islands: the enemy lives on another island");

    // no coastal building yet: land units cannot cross the sea
    let raider_line = p.line("light_inf");
    let barracks = {
        let o = p.find_site("barracks", home, 20).unwrap();
        let b = p.build_at("barracks", o, builders(&p, 4));
        p.wait_built(b, 200.0);
        b
    };
    let landing = {
        // a land tile on the enemy island, well outside its city's arrows
        let enemy_island = land_region(p.w(), ep);
        let mut best: Option<(f32, Vec2)> = None;
        for y in 0..p.w().map.h as i32 {
            for x in 0..p.w().map.w as i32 {
                let c = Map::center(IVec2::new(x, y));
                if !enemy_island[(y * p.w().map.w as i32 + x) as usize] || !p.w().map.land_walkable(x, y) || p.w().map.tile(x, y).forest > 0 {
                    continue;
                }
                let de = c.distance(ep);
                if de < 16.0 {
                    continue;
                }
                let dh = c.distance(home);
                if best.is_none_or(|(b, _)| dh < b) {
                    best = Some((dh, c));
                }
            }
        }
        best.expect("landing site").1
    };
    assert!(!movement::can_embark(&d, p.w(), 0));
    p.cmd(Command::Train { building: barracks, line: raider_line, count: 3 });
    p.run_until(120.0, |p| p.my_units("light_inf").len() >= 3);
    let raiders = p.my_units("light_inf");
    p.cmd(Command::Move { units: raiders.clone(), target: landing, queue: false, attack_move: false });
    p.run(40.0);
    assert!(raiders.iter().all(|r| my_island[idx(p.w(), p.pos(*r))]), "no one left the island without a dock");
    assert!(raiders.iter().all(|r| !p.e(*r).u().embarked));

    // with a dock, warships sail and the army auto-embarks
    let dk = dock(&mut p);
    assert!(movement::can_embark(&d, p.w(), 0));
    p.advance_to(1);
    let galley = p.train_wait(dk, "light_ship", 1, 150.0)[0];
    assert_eq!(d.unit(p.e(galley).unit_type().unwrap()).domain, Domain::Water);
    // sail to the water nearest the enemy island
    let sea_target = {
        let mut best: Option<(f32, Vec2)> = None;
        for y in 0..p.w().map.h as i32 {
            for x in 0..p.w().map.w as i32 {
                if !p.w().map.water_navigable(x, y) {
                    continue;
                }
                let c = Map::center(IVec2::new(x, y));
                let de = c.distance(landing);
                if best.is_none_or(|(b, _)| de < b) {
                    best = Some((de, c));
                }
            }
        }
        best.unwrap().1
    };
    p.cmd(Command::Move { units: vec![galley], target: sea_target, queue: false, attack_move: false });
    let mut on_land = 0;
    let ok = p.run_until(300.0, |p| {
        let t = Map::tile_of(p.pos(galley));
        if !p.w().map.tile(t.x, t.y).terrain.is_water() {
            on_land += 1;
        }
        p.pos(galley).distance(sea_target) < 2.5
    });
    assert!(ok, "galley did not reach {sea_target} (at {})", p.pos(galley));
    assert_eq!(on_land, 0, "the galley never left the water");

    p.cmd(Command::Move { units: raiders.clone(), target: landing, queue: false, attack_move: false });
    let mut embarked_seen = false;
    let ok = p.run_until(400.0, |p| {
        embarked_seen |= raiders.iter().any(|r| p.e(*r).u().embarked);
        raiders.iter().all(|r| p.pos(*r).distance(landing) < 4.0 && !movement::is_moving(p.w(), *r))
    });
    let state = |p: &Pilot| {
        raiders
            .iter()
            .map(|r| {
                let t = Map::tile_of(p.pos(*r));
                (p.pos(*r), p.e(*r).u().embarked, p.e(*r).u().path_goal, p.w().map.tile(t.x, t.y).terrain)
            })
            .collect::<Vec<_>>()
    };
    assert!(ok, "army did not cross and land: {:?}", state(&p));
    assert!(embarked_seen, "the crossing used transports");
    for r in &raiders {
        let t = Map::tile_of(p.pos(*r));
        assert!(p.w().map.tile(t.x, t.y).terrain.land_passable(), "landed on land: {:?}", state(&p));
        assert!(!p.e(*r).u().embarked, "disembarked after landing");
        assert!(!my_island[idx(p.w(), p.pos(*r))], "on the enemy island");
    }
    // a fresh path back home also works (already ashore: still allowed to embark)
    let back = walkable_near(p.w(), home + Vec2::new(4.0, 4.0));
    let path = pathfind::find_path(&p.w().map, Domain::Land, p.pos(raiders[0]), back, true);
    assert!(path.is_some());
}
