//! Economy system: gathering, caps, trickle, lumber efficiency, scholars, boats,
//! auto-assignment, caravans, rares, market.
//!
//! Tests pin the gather specs and footprints they rely on so they stay valid
//! when the content changes; rates are always read through `World` helpers.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::economy;

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap_or_else(|| panic!("building {id}"))
}

fn line(d: &Defs, id: &str) -> UnitLineId {
    d.line_id(id).unwrap_or_else(|| panic!("line {id}"))
}

fn econ_defs() -> Defs {
    let mut d = sovereign_sim::data::load_embedded();
    for n in &mut d.nations {
        n.powers.clear();
    }
    let specs: [(&str, (u8, u8), GatherSpec); 5] = [
        ("farm", (3, 3), GatherSpec { resource: Some(Resource::Food), max_workers: 4, work_radius: 1.5, needs: None }),
        ("lumber_camp", (2, 2), GatherSpec { resource: Some(Resource::Timber), max_workers: 6, work_radius: 5.0, needs: Some(DepositKind::Forest) }),
        ("mine", (2, 2), GatherSpec { resource: Some(Resource::Ore), max_workers: 6, work_radius: 2.0, needs: Some(DepositKind::Ore) }),
        ("academy", (3, 3), GatherSpec { resource: Some(Resource::Knowledge), max_workers: 8, work_radius: 1.5, needs: None }),
        ("dock", (3, 3), GatherSpec { resource: Some(Resource::Food), max_workers: 0, work_radius: 10.0, needs: Some(DepositKind::Fish) }),
    ];
    for (id, fp, g) in specs {
        let b = bt(&d, id);
        d.buildings[b.idx()].footprint = fp;
        d.buildings[b.idx()].gather = Some(g);
        d.buildings[b.idx()].effects.clear();
    }
    for id in ["market", "barracks"] {
        let b = bt(&d, id);
        d.buildings[b.idx()].footprint = (3, 3);
        d.buildings[b.idx()].effects.clear();
    }
    for u in ["worker", "scholar", "fishing_boat"] {
        let l = line(&d, u);
        let ut = d.line_tiers[l.idx()][0];
        assert!(d.unit(ut).gather_rate > 0.0, "{u} gathers");
    }
    d
}

/// Flat world with neutralised trickle and unlimited caps for player 0 and 1.
fn econ_world(d: &Defs) -> World {
    let mut w = World::new_flat(d, 64, 64, 2);
    for p in &mut w.players {
        p.mods.income = [0.0; 6];
        p.mods.gather_cap = [1.0e6; 6];
    }
    w
}

fn unit_of(d: &Defs, w: &World, p: PlayerId, l: &str) -> UnitTypeId {
    let lid = line(d, l);
    w.players[p as usize].line_unit(d, lid).unwrap_or(d.line_tiers[lid.idx()][0])
}

fn gatherer(d: &Defs, w: &mut World, p: PlayerId, l: &str, building: EntityId, pos: Vec2) -> EntityId {
    let ut = unit_of(d, w, p, l);
    let id = w.spawn_unit(d, p, ut, pos);
    w.entities.get_mut(id).unwrap().u_mut().order = Order::Gather { building };
    assert!(economy::join_workers(d, w, id, building), "join {l}");
    id
}

fn rate_of(d: &Defs, w: &World, id: EntityId, res: Resource) -> f32 {
    let e = w.entities.get(id).unwrap();
    w.unit_stat(d, e, UnitStat::GatherRate) * w.players[e.owner as usize].mods.gather_rate[res.idx()]
}

fn run(d: &Defs, w: &mut World, seconds: f32) {
    let ticks = (seconds * d.rules.ticks_per_second as f32).round() as u32;
    for _ in 0..ticks {
        economy::update(d, w);
    }
}

fn total(w: &World, p: PlayerId, r: Resource) -> f32 {
    w.players[p as usize].res[r] + w.players[p as usize].gather_accum[r]
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol.max(1e-3)
}

// ---------------------------------------------------------------------------
// gathering
// ---------------------------------------------------------------------------

#[test]
fn workers_gather_at_their_rate() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(20, 20), true);
    let a = gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(21.5, 19.5));
    let _b = gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(19.4, 19.4)); // diagonal corner
    let per_sec = rate_of(&d, &w, a, Resource::Food) * 2.0;
    run(&d, &mut w, 30.0);
    let expected = per_sec * 30.0;
    assert!(close(total(&w, 0, Resource::Food), expected, expected * 0.002), "{} vs {expected}", total(&w, 0, Resource::Food));
    assert_eq!(w.players[0].res.food, w.players[0].res.food.floor(), "whole units in the stockpile");
    assert!(close(w.players[0].stats.gathered.food, expected, expected * 0.002));
    let per_min = per_sec * 60.0;
    assert!(close(w.players[0].income_rate.food, per_min, per_min * 0.02), "income rate {}", w.players[0].income_rate.food);
    assert!(!economy::at_cap(&w, 0, Resource::Food));
    assert_eq!(total(&w, 1, Resource::Food), 0.0);
}

#[test]
fn far_moving_or_reassigned_workers_do_not_gather() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(20, 20), true);
    let far = gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(21.5, 30.0));
    let moving = gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(21.5, 19.5));
    {
        let u = w.entities.get_mut(moving).unwrap().u_mut();
        u.path = vec![Vec2::new(21.5, 19.0)];
        u.path_idx = 0;
    }
    let other = gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(19.5, 21.5));
    w.entities.get_mut(other).unwrap().u_mut().order = Order::Idle;
    run(&d, &mut w, 10.0);
    assert_eq!(total(&w, 0, Resource::Food), 0.0);
    // the reassigned worker was pruned, the others keep their slots
    let ws = &w.entities.get(farm).unwrap().b().workers;
    assert!(ws.contains(&far) && ws.contains(&moving) && !ws.contains(&other));
    // arriving: path finished → gathers
    w.entities.get_mut(moving).unwrap().u_mut().path_idx = 1;
    run(&d, &mut w, 10.0);
    let expected = rate_of(&d, &w, moving, Resource::Food) * 10.0;
    assert!(close(total(&w, 0, Resource::Food), expected, expected * 0.01));
}

#[test]
fn per_minute_caps_and_uncapped_trickle() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(20, 20), true);
    for pos in [Vec2::new(21.5, 19.5), Vec2::new(19.5, 21.5), Vec2::new(23.5, 21.5), Vec2::new(21.5, 23.5)] {
        gatherer(&d, &mut w, 0, "worker", farm, pos);
    }
    let raw_per_min = rate_of(&d, &w, w.entities.get(farm).unwrap().b().workers[0], Resource::Food) * 4.0 * 60.0;
    let cap = raw_per_min * 0.25;
    w.players[0].mods.gather_cap[Resource::Food.idx()] = cap;
    w.players[0].mods.income[Resource::Gold.idx()] = 30.0;
    w.players[0].mods.gather_cap[Resource::Gold.idx()] = 0.0;
    run(&d, &mut w, 60.0);
    assert!(close(total(&w, 0, Resource::Food), cap, cap * 0.005), "capped: {} vs {cap}", total(&w, 0, Resource::Food));
    assert!(close(total(&w, 0, Resource::Gold), 30.0, 0.05), "trickle ignores caps: {}", total(&w, 0, Resource::Gold));
    assert!(economy::at_cap(&w, 0, Resource::Food));
    assert!(close(economy::raw_gather_rate(&w, 0).food, raw_per_min, raw_per_min * 0.02));
    assert!(close(w.players[0].income_rate.food, cap, cap * 0.02));
    assert!(close(w.players[0].income_rate.gold, 30.0, 0.6));
    assert!(close(w.players[0].stats.gathered.gold, 30.0, 0.05));
}

#[test]
fn eliminated_players_earn_nothing() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    w.players[1].mods.income[Resource::Gold.idx()] = 60.0;
    w.players[1].alive = false;
    run(&d, &mut w, 5.0);
    assert_eq!(total(&w, 1, Resource::Gold), 0.0);
}

#[test]
fn worker_capacity_stale_entries_and_leaving() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(20, 20), true);
    let ids: Vec<EntityId> = (0..4).map(|i| gatherer(&d, &mut w, 0, "worker", farm, Vec2::new(20.5 + i as f32, 19.5))).collect();
    let ut = unit_of(&d, &w, 0, "worker");
    let extra = w.spawn_unit(&d, 0, ut, Vec2::new(19.5, 21.5));
    w.entities.get_mut(extra).unwrap().u_mut().order = Order::Gather { building: farm };
    assert!(!economy::can_work_at(&d, &w, extra, farm), "farm is full");
    assert!(!economy::join_workers(&d, &mut w, extra, farm));
    assert!(economy::can_work_at(&d, &w, ids[0], farm), "members can keep working");
    assert!(economy::join_workers(&d, &mut w, ids[0], farm), "re-joining is idempotent");
    assert_eq!(economy::worker_count(&w, farm), 4);

    // a member given another order frees its slot immediately
    w.entities.get_mut(ids[1]).unwrap().u_mut().order = Order::Move { target: Vec2::new(40.0, 40.0), attack_move: false };
    assert_eq!(economy::worker_count(&w, farm), 3);
    assert!(economy::join_workers(&d, &mut w, extra, farm));
    assert_eq!(w.entities.get(farm).unwrap().b().workers.len(), 4, "stale entry replaced");

    // leaving and dying
    economy::leave_workers(&mut w, ids[2]);
    assert!(!w.entities.get(farm).unwrap().b().workers.contains(&ids[2]));
    w.kill(ids[3], None);
    economy::update(&d, &mut w);
    assert!(!w.entities.get(farm).unwrap().b().workers.contains(&ids[3]));
}

#[test]
fn class_and_ownership_rules() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(10, 10), true);
    let academy = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 10), true);
    let dock = w.spawn_building(&d, 0, bt(&d, "dock"), IVec2::new(30, 10), true);
    let foundation = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(10, 20), false);
    let enemy_farm = w.spawn_building(&d, 1, bt(&d, "farm"), IVec2::new(20, 20), true);
    let worker = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "worker"), Vec2::new(5.0, 5.0));
    let scholar = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "scholar"), Vec2::new(5.0, 6.0));
    let boat = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "fishing_boat"), Vec2::new(5.0, 7.0));
    let caravan = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "caravan"), Vec2::new(5.0, 8.0));
    assert!(economy::can_work_at(&d, &w, worker, farm));
    assert!(!economy::can_work_at(&d, &w, worker, academy), "workers never gather Knowledge");
    assert!(!economy::can_work_at(&d, &w, worker, dock), "workers do not fish");
    assert!(!economy::can_work_at(&d, &w, worker, foundation), "not constructed");
    assert!(!economy::can_work_at(&d, &w, worker, enemy_farm), "not ours");
    assert!(economy::can_work_at(&d, &w, scholar, academy));
    assert!(!economy::can_work_at(&d, &w, scholar, farm));
    assert!(economy::can_work_at(&d, &w, boat, dock));
    assert!(!economy::can_work_at(&d, &w, boat, farm));
    assert!(!economy::can_work_at(&d, &w, caravan, farm));
    assert!(!economy::can_work_at(&d, &w, worker, scholar), "not a building");
}

#[test]
fn lumber_efficiency_scales_with_forest() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let camp = w.spawn_building(&d, 0, bt(&d, "lumber_camp"), IVec2::new(30, 30), true);
    assert_eq!(economy::building_efficiency(&d, &w, camp), 0.0, "no forest");
    let wk = gatherer(&d, &mut w, 0, "worker", camp, Vec2::new(29.5, 31.0));
    run(&d, &mut w, 5.0);
    assert_eq!(total(&w, 0, Resource::Timber), 0.0);

    // forest column at x = 34 (within 5 tiles of the camp edge), plus one far tile
    w.map.tile_mut(45, 31).forest = 3;
    let set = |w: &mut World, n: i32| {
        for y in 26..36 {
            w.map.tile_mut(34, y).forest = if y - 26 < n { 2 } else { 0 };
        }
    };
    set(&mut w, 4);
    assert!(close(economy::building_efficiency(&d, &w, camp), 0.5, 1e-4));
    set(&mut w, 2);
    assert!(close(economy::building_efficiency(&d, &w, camp), 0.5, 1e-4), "clamped at 0.5");
    set(&mut w, 10);
    assert!(close(economy::building_efficiency(&d, &w, camp), 1.0, 1e-4));
    set(&mut w, 6);
    assert!(close(economy::building_efficiency(&d, &w, camp), 0.75, 1e-4));
    assert_eq!(economy::forest_efficiency(0), 0.0);
    assert_eq!(economy::forest_efficiency(16), 1.0);

    // the worker gathers at the forest-scaled rate
    run(&d, &mut w, 20.0);
    let expected = rate_of(&d, &w, wk, Resource::Timber) * 0.75 * 20.0;
    assert!(close(total(&w, 0, Resource::Timber), expected, expected * 0.01), "{} vs {expected}", total(&w, 0, Resource::Timber));
}

#[test]
fn scholars_produce_knowledge_and_scholar_double() {
    let mut d = econ_defs();
    let mut w = econ_world(&d);
    let academy = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 20), true);
    let s = gatherer(&d, &mut w, 0, "scholar", academy, Vec2::new(21.5, 19.5));
    run(&d, &mut w, 20.0);
    let base = rate_of(&d, &w, s, Resource::Knowledge) * 20.0;
    assert!(close(total(&w, 0, Resource::Knowledge), base, base * 0.01));

    d.nations[0].powers.push(PowerDef { name: "Lore".into(), desc: String::new(), effects: vec![Effect::Special("scholar_double".into())] });
    let mut w = World::new_flat(&d, 64, 64, 2);
    w.players[0].mods.income = [0.0; 6];
    w.players[0].mods.gather_cap = [1.0e6; 6];
    let academy = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 20), true);
    gatherer(&d, &mut w, 0, "scholar", academy, Vec2::new(21.5, 19.5));
    run(&d, &mut w, 20.0);
    assert!(close(total(&w, 0, Resource::Knowledge), base * 1.5, base * 0.02), "×1.5: {}", total(&w, 0, Resource::Knowledge));
}

fn coast_world(d: &Defs) -> (World, EntityId) {
    let mut w = econ_world(d);
    for y in 30..64 {
        for x in 0..64 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    // dock on the shore: tiles (20..23, 27..30); its edge is at y = 30
    let dock = w.spawn_building(d, 0, bt(d, "dock"), IVec2::new(20, 27), true);
    (w, dock)
}

#[test]
fn fishing_boats_need_fish_near_the_dock() {
    let d = econ_defs();
    let (mut w, dock) = coast_world(&d);
    assert_eq!(economy::building_efficiency(&d, &w, dock), 0.0, "no fish in range");
    w.map.tile_mut(21, 36).deposit = Some(DepositKind::Fish); // 6 tiles from the dock edge
    w.map.tile_mut(21, 55).deposit = Some(DepositKind::Fish); // outside the work radius
    assert_eq!(economy::building_efficiency(&d, &w, dock), 1.0);
    let on_fish = gatherer(&d, &mut w, 0, "fishing_boat", dock, Vec2::new(21.5, 38.0));
    let _off_fish = gatherer(&d, &mut w, 0, "fishing_boat", dock, Vec2::new(40.5, 36.5));
    let _remote = gatherer(&d, &mut w, 0, "fishing_boat", dock, Vec2::new(21.5, 55.5));
    // no worker limit on docks
    for i in 0..10 {
        gatherer(&d, &mut w, 0, "fishing_boat", dock, Vec2::new(5.0 + i as f32, 60.0));
    }
    run(&d, &mut w, 20.0);
    let expected = rate_of(&d, &w, on_fish, Resource::Food) * 20.0;
    assert!(close(total(&w, 0, Resource::Food), expected, expected * 0.01), "{} vs {expected}", total(&w, 0, Resource::Food));
}

#[test]
fn find_gather_building_picks_nearest_free_matching() {
    let d = econ_defs();
    let (mut w, dock) = coast_world(&d);
    let near = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(10, 10), true);
    let far = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(16, 10), true);
    let too_far = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(40, 10), true);
    let _enemy = w.spawn_building(&d, 1, bt(&d, "farm"), IVec2::new(6, 4), true);
    let _foundation = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(6, 14), false);
    let academy = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(10, 20), true);
    w.rebuild_spatial(&d);
    let ut = unit_of(&d, &w, 0, "worker");
    let worker = w.spawn_unit(&d, 0, ut, Vec2::new(9.0, 9.0));
    let p = Vec2::new(9.0, 9.0);
    assert_eq!(economy::find_gather_building(&d, &w, worker, p), Some(near));
    // fill the near farm
    for i in 0..4 {
        gatherer(&d, &mut w, 0, "worker", near, Vec2::new(10.5 + i as f32 * 0.5, 9.5));
    }
    assert_eq!(economy::find_gather_building(&d, &w, worker, p), Some(far));
    for i in 0..4 {
        gatherer(&d, &mut w, 0, "worker", far, Vec2::new(16.5 + i as f32 * 0.5, 9.5));
    }
    assert_eq!(economy::find_gather_building(&d, &w, worker, p), None, "the third farm is beyond 12 tiles: {too_far:?}");
    // scholars only go to academies
    let scholar = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "scholar"), p);
    assert_eq!(economy::find_gather_building(&d, &w, scholar, p), Some(academy));
    // boats only go to docks with fish in range
    let boat = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "fishing_boat"), Vec2::new(21.5, 33.0));
    assert_eq!(economy::find_gather_building(&d, &w, boat, Vec2::new(21.5, 33.0)), None, "no fish");
    w.map.tile_mut(21, 34).deposit = Some(DepositKind::Fish);
    assert_eq!(economy::find_gather_building(&d, &w, boat, Vec2::new(21.5, 33.0)), Some(dock));
    // military units never auto-gather
    let soldier = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "heavy_inf"), p);
    assert_eq!(economy::find_gather_building(&d, &w, soldier, p), None);
    // without a spatial index (fresh grid) it still works by scanning
    let mut w2 = econ_world(&d);
    let f = w2.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(10, 10), true);
    w2.spatial = Default::default();
    let wk = w2.spawn_unit(&d, 0, ut, p);
    assert_eq!(economy::find_gather_building(&d, &w2, wk, p), Some(f));
}

// ---------------------------------------------------------------------------
// caravans, rares, special income
// ---------------------------------------------------------------------------

#[test]
fn caravan_trips_pay_by_distance_uncapped() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let a = w.spawn_building(&d, 0, bt(&d, "market"), IVec2::new(5, 5), true);
    let b = w.spawn_building(&d, 0, bt(&d, "market"), IVec2::new(45, 5), true);
    let car = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "caravan"), Vec2::new(47.0, 9.0));
    w.players[0].mods.caravan_income = 1.5;
    w.players[0].mods.gather_cap[Resource::Gold.idx()] = 0.0;
    let dist = w.entities.get(a).unwrap().pos.distance(w.entities.get(b).unwrap().pos);
    let expected = dist * d.rules.caravan_gold_per_tile * 1.5;
    assert!(close(economy::trade_value(&d, &w, 0, a, b), expected, 1e-3));
    let g = economy::trade_arrived(&d, &mut w, car, a, b);
    assert!(close(g, expected, 1e-3));
    assert!(close(w.players[0].res.gold, expected, 1e-3));
    assert!(close(w.players[0].stats.gathered.gold, expected, 1e-3));
    assert!(w.players[0].income_rate.gold > 0.0);
    assert_eq!(economy::trade_arrived(&d, &mut w, car, a, a), 0.0, "same building pays nothing");
    w.kill(b, None);
    assert_eq!(economy::trade_arrived(&d, &mut w, car, a, b), 0.0, "destroyed endpoint");
}

/// Regression: any two own buildings (e.g. two farms) paid trade gold, and any unit
/// on a Trade order (workers, soldiers) earned it. DESIGN §2: caravans trading
/// between two of your Cities/Markets.
#[test]
fn trade_needs_caravans_between_cities_and_markets() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let city = w.spawn_building(&d, 0, bt(&d, "city"), IVec2::new(5, 5), true);
    let market = w.spawn_building(&d, 0, bt(&d, "market"), IVec2::new(45, 5), true);
    let farm_a = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(5, 40), true);
    let farm_b = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(45, 40), true);
    let unbuilt = w.spawn_building(&d, 0, bt(&d, "market"), IVec2::new(45, 25), false);
    let car = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "caravan"), Vec2::new(47.0, 9.0));
    let worker = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "worker"), Vec2::new(47.0, 9.0));

    assert!(economy::is_trade_post(&d, w.entities.get(city).unwrap()));
    assert!(economy::is_trade_post(&d, w.entities.get(market).unwrap()));
    assert!(!economy::is_trade_post(&d, w.entities.get(farm_a).unwrap()));
    assert!(!economy::is_trade_post(&d, w.entities.get(unbuilt).unwrap()), "foundations do not trade");

    assert_eq!(economy::trade_value(&d, &w, 0, farm_a, farm_b), 0.0, "farms are not trade posts");
    assert_eq!(economy::trade_arrived(&d, &mut w, car, farm_a, farm_b), 0.0);
    assert_eq!(economy::trade_arrived(&d, &mut w, car, market, farm_b), 0.0, "one bad endpoint is enough");
    assert_eq!(economy::trade_arrived(&d, &mut w, car, unbuilt, city), 0.0);
    assert_eq!(economy::trade_arrived(&d, &mut w, worker, city, market), 0.0, "only caravans trade");
    assert_eq!(w.players[0].res.gold, 0.0);

    let g = economy::trade_arrived(&d, &mut w, car, city, market);
    assert!(g > 0.0, "city to market pays");
    assert!(close(w.players[0].res.gold, g, 1e-4));
    // a city of another player is not one of ours
    let enemy_city = w.spawn_building(&d, 1, bt(&d, "city"), IVec2::new(5, 25), true);
    assert_eq!(economy::trade_value(&d, &w, 0, market, enemy_city), 0.0);
}

/// Regression: any unit with a WorkRare order (soldiers, workers) produced rare gold.
#[test]
fn only_caravans_earn_rare_gold() {
    let d = econ_defs();
    let mut w = econ_world(&d);
    let tile = IVec2::new(30, 30);
    w.map.tile_mut(30, 30).deposit = Some(DepositKind::Rare(0));
    let soldier = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "heavy_inf"), Vec2::new(31.4, 30.5));
    let worker = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "worker"), Vec2::new(30.5, 31.4));
    for u in [soldier, worker] {
        w.entities.get_mut(u).unwrap().u_mut().order = Order::WorkRare { tile };
    }
    run(&d, &mut w, 30.0);
    assert_eq!(total(&w, 0, Resource::Gold), 0.0);
    let car = w.spawn_unit(&d, 0, unit_of(&d, &w, 0, "caravan"), Vec2::new(29.5, 30.5));
    w.entities.get_mut(car).unwrap().u_mut().order = Order::WorkRare { tile };
    run(&d, &mut w, 30.0);
    let expected = d.rares[0].gold_per_min * 0.5;
    assert!(close(total(&w, 0, Resource::Gold), expected, expected * 0.01 + 0.05), "{} vs {expected}", total(&w, 0, Resource::Gold));
}

#[test]
fn rares_pay_gold_and_flag_mods() {
    let d = econ_defs();
    assert!(!d.rares.is_empty());
    let mut w = econ_world(&d);
    let tile = IVec2::new(30, 30);
    w.map.tile_mut(30, 30).deposit = Some(DepositKind::Rare(0));
    let ut = unit_of(&d, &w, 0, "caravan");
    let near = w.spawn_unit(&d, 0, ut, Vec2::new(31.6, 30.5)); // 0.6 from the tile edge
    let far = w.spawn_unit(&d, 0, ut, Vec2::new(40.0, 40.0));
    w.players[0].mods.gather_cap[Resource::Gold.idx()] = 0.0;
    economy::update(&d, &mut w);
    w.players[0].mods_dirty = false;
    w.entities.get_mut(near).unwrap().u_mut().order = Order::WorkRare { tile };
    w.entities.get_mut(far).unwrap().u_mut().order = Order::WorkRare { tile };
    economy::update(&d, &mut w);
    assert!(w.players[0].mods_dirty, "worked set changed");
    w.players[0].mods_dirty = false;
    run(&d, &mut w, 60.0);
    assert!(!w.players[0].mods_dirty, "unchanged set");
    let per_min = d.rares[0].gold_per_min;
    assert!(close(total(&w, 0, Resource::Gold), per_min, per_min * 0.01 + 0.05), "{} vs {per_min}", total(&w, 0, Resource::Gold));
    // stop working: set empties → dirty again
    w.entities.get_mut(near).unwrap().u_mut().order = Order::Idle;
    w.entities.get_mut(far).unwrap().u_mut().order = Order::Idle;
    economy::update(&d, &mut w);
    assert!(w.players[0].mods_dirty);
    // the shared mods refresh agrees with the worked set
    w.refresh_mods(&d);
}

#[test]
fn knowledge_from_buildings_special() {
    let mut d = econ_defs();
    d.nations[0].powers.push(PowerDef { name: "Libraries".into(), desc: String::new(), effects: vec![Effect::Special("knowledge_from_buildings".into())] });
    let mut w = World::new_flat(&d, 64, 64, 2);
    w.players[0].mods.income = [0.0; 6];
    for (i, id) in ["farm", "barracks", "academy"].iter().enumerate() {
        w.spawn_building(&d, 0, bt(&d, id), IVec2::new(5 + i as i32 * 6, 5), true);
    }
    w.spawn_building(&d, 0, bt(&d, "barracks"), IVec2::new(5, 20), false); // foundation: not standing
    run(&d, &mut w, 60.0);
    assert!(close(total(&w, 0, Resource::Knowledge), 3.0, 0.02), "{}", total(&w, 0, Resource::Knowledge));
}

// ---------------------------------------------------------------------------
// market
// ---------------------------------------------------------------------------

fn market_world(d: &Defs) -> World {
    let mut w = econ_world(d);
    w.spawn_building(d, 0, bt(d, "market"), IVec2::new(10, 10), true);
    w.players[0].res = Res::splat(1000.0);
    w.players[1].res = Res::splat(1000.0);
    w
}

#[test]
fn market_requires_a_market_and_tradeable_resources() {
    let d = econ_defs();
    let mut w = market_world(&d);
    assert!(economy::has_market(&d, &w, 0));
    assert!(!economy::has_market(&d, &w, 1));
    assert!(!economy::market_sell(&d, &mut w, 1, Resource::Food, 100.0), "no market");
    w.spawn_building(&d, 1, bt(&d, "market"), IVec2::new(30, 30), false);
    assert!(!economy::market_sell(&d, &mut w, 1, Resource::Food, 100.0), "foundation is not enough");
    assert!(!economy::market_sell(&d, &mut w, 0, Resource::Gold, 100.0));
    assert!(!economy::market_buy(&d, &mut w, 0, Resource::Knowledge, 100.0));
    assert!(!economy::market_sell(&d, &mut w, 0, Resource::Food, 0.0));
    assert!(!economy::market_sell(&d, &mut w, 0, Resource::Food, f32::NAN));
    assert!(!economy::market_sell(&d, &mut w, 0, Resource::Food, 5000.0), "not enough food");
    assert_eq!(w.players[0].res, Res::splat(1000.0), "rejected trades change nothing");
}

#[test]
fn market_prices_drift_per_lot_and_partial_lots() {
    let d = econ_defs();
    let mut w = market_world(&d);
    let base = d.rules.market_base_price;
    let drift = d.rules.market_drift;
    // sell one lot of food at 70 % of the buy price
    assert!(economy::market_sell(&d, &mut w, 0, Resource::Food, 100.0));
    assert!(close(w.players[0].res.gold, 1000.0 + base * economy::SELL_RATIO, 1e-3));
    assert_eq!(w.players[0].res.food, 900.0);
    assert!(close(w.market.buy_price(Resource::Food), base - drift, 1e-4), "selling lowers the price");
    assert!(close(w.market.sell_price(Resource::Food), (base - drift) * economy::SELL_RATIO, 1e-4));
    // buying two lots of timber: first at base, second at base + drift
    let gold = w.players[0].res.gold;
    let quote = economy::market_quote_buy(&d, &w, 0, Resource::Timber, 200.0).unwrap();
    assert!(close(quote, base + (base + drift), 1e-3));
    assert!(economy::market_buy(&d, &mut w, 0, Resource::Timber, 200.0));
    assert!(close(w.players[0].res.gold, gold - quote, 1e-3));
    assert_eq!(w.players[0].res.timber, 1200.0);
    assert!(close(w.market.buy_price(Resource::Timber), base + 2.0 * drift, 1e-4));
    // half a lot moves the price half a step and costs half
    let gold = w.players[0].res.gold;
    let ore = w.market.buy_price(Resource::Ore);
    assert!(economy::market_buy(&d, &mut w, 0, Resource::Ore, 50.0));
    assert!(close(w.players[0].res.gold, gold - ore * 0.5, 1e-3));
    assert!(close(w.market.buy_price(Resource::Ore), ore + drift * 0.5, 1e-4));
    // prices are global: player 1 sees the same prices
    assert!(close(economy::market_quote_sell(&d, &w, 1, Resource::Food, 100.0).unwrap(), (base - drift) * economy::SELL_RATIO, 1e-3));
}

#[test]
fn market_cannot_overspend_and_bonus_applies() {
    let d = econ_defs();
    let mut w = market_world(&d);
    w.players[0].res.gold = 10.0;
    assert!(!economy::market_buy(&d, &mut w, 0, Resource::Food, 100.0));
    assert_eq!(w.players[0].res.gold, 10.0);
    assert_eq!(w.players[0].res.food, 1000.0);
    assert!(close(w.market.buy_price(Resource::Food), d.rules.market_base_price, 1e-4), "no drift on failure");

    w.players[0].res.gold = 1000.0;
    w.players[0].mods.market_bonus = 1.25;
    let base = d.rules.market_base_price;
    assert!(economy::market_sell(&d, &mut w, 0, Resource::Fuel, 100.0));
    assert!(close(w.players[0].res.gold, 1000.0 + base * economy::SELL_RATIO * 1.25, 1e-3));
    let gold = w.players[0].res.gold;
    assert!(economy::market_buy(&d, &mut w, 0, Resource::Ore, 100.0));
    assert!(close(w.players[0].res.gold, gold - base / 1.25, 1e-3));
}

#[test]
fn market_prices_recover_toward_base() {
    let d = econ_defs();
    let mut w = market_world(&d);
    let base = d.rules.market_base_price;
    for _ in 0..5 {
        assert!(economy::market_buy(&d, &mut w, 0, Resource::Food, 100.0));
        assert!(economy::market_sell(&d, &mut w, 0, Resource::Timber, 100.0));
    }
    let hi = w.market.buy_price(Resource::Food);
    let lo = w.market.buy_price(Resource::Timber);
    assert!(hi > base && lo < base);
    run(&d, &mut w, 10.0);
    assert!(close(w.market.buy_price(Resource::Food), hi - base * 0.01, 1e-2), "1 % of base per 10 s");
    assert!(close(w.market.buy_price(Resource::Timber), lo + base * 0.01, 1e-2));
    run(&d, &mut w, 2000.0);
    assert!(close(w.market.buy_price(Resource::Food), base, 1e-3), "settles at base, no overshoot");
    assert!(close(w.market.buy_price(Resource::Timber), base, 1e-3));
}

#[test]
fn market_uses_prices_set_by_game_setup() {
    let d = std::sync::Arc::new(econ_defs());
    let mut g = sovereign_sim::game::quick_game(d.clone(), 5);
    let fuel = g.world.market.buy_price(Resource::Fuel);
    assert!(fuel > 0.0);
    let city = g.world.cities(&d, 0).next().unwrap().pos;
    let o = IVec2::new(city.x as i32 + 4, city.y as i32 + 4);
    let mt = bt(&d, "market");
    // place a market directly (placement is tested elsewhere)
    let mut placed = None;
    'outer: for dy in -8..8 {
        for dx in -8..8 {
            let og = o + IVec2::new(dx, dy);
            let free = Map::footprint_tiles(og, (3, 3)).all(|t| g.world.map.land_walkable(t.x, t.y) && g.world.map.tile(t.x, t.y).forest == 0);
            if free {
                placed = Some(g.world.spawn_building(&d, 0, mt, og, true));
                break 'outer;
            }
        }
    }
    assert!(placed.is_some());
    g.world.players[0].res.fuel = 500.0;
    let gold = g.world.players[0].res.gold;
    assert!(economy::market_sell(&d, &mut g.world, 0, Resource::Fuel, 100.0));
    assert!(close(g.world.players[0].res.gold - gold, fuel * economy::SELL_RATIO * g.world.players[0].mods.market_bonus, 1e-2));
    // recovery targets the setup's base price, not the rules default
    let mut w = g.world.clone();
    economy::update(&d, &mut w);
    for _ in 0..(d.rules.ticks_per_second * 200) {
        economy::update(&d, &mut w);
    }
    assert!(close(w.market.buy_price(Resource::Fuel), fuel, 1e-2));
}

// ---------------------------------------------------------------------------
// determinism
// ---------------------------------------------------------------------------

fn scripted(d: &Defs) -> String {
    let (mut w, dock) = coast_world(d);
    w.map.tile_mut(21, 34).deposit = Some(DepositKind::Fish);
    w.map.tile_mut(10, 10).deposit = Some(DepositKind::Rare(0));
    for y in 15..20 {
        w.map.tile_mut(45, y).forest = 2;
    }
    let farm = w.spawn_building(d, 0, bt(d, "farm"), IVec2::new(20, 20), true);
    let camp = w.spawn_building(d, 1, bt(d, "lumber_camp"), IVec2::new(42, 16), true);
    let market = w.spawn_building(d, 0, bt(d, "market"), IVec2::new(5, 20), true);
    let city = w.spawn_building(d, 0, bt(d, "city"), IVec2::new(50, 5), true);
    w.players[0].mods.gather_cap[Resource::Food.idx()] = 40.0;
    for i in 0..4 {
        gatherer(d, &mut w, 0, "worker", farm, Vec2::new(20.5 + i as f32, 19.5));
        gatherer(d, &mut w, 1, "worker", camp, Vec2::new(41.5, 15.0 + i as f32));
    }
    gatherer(d, &mut w, 0, "fishing_boat", dock, Vec2::new(21.5, 35.5));
    let car = w.spawn_unit(d, 0, unit_of(d, &w, 0, "caravan"), Vec2::new(11.0, 10.5));
    w.entities.get_mut(car).unwrap().u_mut().order = Order::WorkRare { tile: IVec2::new(10, 10) };
    w.players[0].res = Res::splat(500.0);
    for t in 0..(d.rules.ticks_per_second * 90) {
        if t % 200 == 0 {
            economy::market_sell(d, &mut w, 0, Resource::Food, 37.5);
            economy::market_buy(d, &mut w, 0, Resource::Ore, 120.0);
            assert!(economy::trade_arrived(d, &mut w, car, market, city) > 0.0);
        }
        economy::update(d, &mut w);
        w.refresh_mods(d);
    }
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        w.players[0].res, w.players[1].res, w.players[0].income_rate, w.players[1].gather_accum, w.market.buy, w.market.sell
    )
}

#[test]
fn economy_is_deterministic() {
    let d = econ_defs();
    let a = scripted(&d);
    assert_eq!(a, scripted(&d));
    assert!(!a.is_empty());
}
