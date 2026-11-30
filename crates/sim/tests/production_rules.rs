//! Production system: placement, construction, queues, research, eras, governments.
//!
//! Tests pin the specific data properties they rely on (placement rules,
//! footprints, eras, nation powers) so they stay valid when the content changes.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn base_defs() -> Defs {
    let mut d = sovereign_sim::data::load_embedded();
    for n in &mut d.nations {
        n.powers.clear();
    }
    let city = bt(&d, "city");
    {
        let b = &mut d.buildings[city.idx()];
        b.footprint = (4, 4);
        b.era = 0;
        b.requires = None;
        b.placement = Placement { min_city_distance: Some(20.0), ..Default::default() };
    }
    d.building_requires[city.idx()] = None;
    let farm = bt(&d, "farm");
    {
        let b = &mut d.buildings[farm.idx()];
        b.footprint = (3, 3);
        b.era = 0;
        b.requires = None;
        b.placement = Placement { own_territory: true, near_city: Some(9.0), max_per_city: Some(2), ..Default::default() };
    }
    d.building_requires[farm.idx()] = None;
    for id in ["barracks", "mine", "dock", "capitol", "lumber_camp", "academy", "wonder_ziggurat", "market"] {
        let b = bt(&d, id);
        d.buildings[b.idx()].era = 0;
        d.buildings[b.idx()].requires = None;
        d.building_requires[b.idx()] = None;
    }
    for (id, fp) in [("barracks", (3, 3)), ("academy", (3, 3)), ("capitol", (3, 3)), ("lumber_camp", (2, 2)), ("mine", (2, 2)), ("dock", (3, 3)), ("wonder_ziggurat", (5, 5))] {
        let b = bt(&d, id);
        d.buildings[b.idx()].footprint = fp;
    }
    for e in &mut d.eras {
        e.min_techs = 0;
    }
    d.rules.queue_limit = 5;
    d
}

fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap_or_else(|| panic!("building {id}"))
}

fn line(d: &Defs, id: &str) -> UnitLineId {
    d.line_id(id).unwrap_or_else(|| panic!("line {id}"))
}

fn rich(w: &mut World, p: PlayerId) {
    w.players[p as usize].res = Res::splat(100_000.0);
}

fn claim(w: &mut World, p: PlayerId, x0: i32, y0: i32, x1: i32, y1: i32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.map.idx(x, y);
            w.territory.owner[i] = p;
        }
    }
}

/// Flat 64×64 world; player 0 owns a constructed city at origin (10,10) and all territory around it.
fn world_with_city(d: &Defs) -> (World, EntityId) {
    let mut w = World::new_flat(d, 64, 64, 2);
    let city = w.spawn_building(d, 0, bt(d, "city"), IVec2::new(10, 10), true);
    claim(&mut w, 0, 0, 0, 32, 32);
    w.refresh_mods(d);
    rich(&mut w, 0);
    rich(&mut w, 1);
    (w, city)
}

fn run_production(d: &Defs, w: &mut World, seconds: f32) {
    let ticks = (seconds * d.rules.ticks_per_second as f32).ceil() as u32;
    for _ in 0..ticks {
        w.tick += 1;
        w.time += w.dt(d);
        production::update(d, w);
        w.cleanup_dead(d);
    }
}

fn units_of(w: &World, p: PlayerId, ut: UnitTypeId) -> Vec<EntityId> {
    w.entities.iter().filter(|e| e.owner == p && !e.dead && e.unit_type() == Some(ut)).map(|e| e.id).collect()
}

fn err_msg(r: Result<(), String>) -> String {
    r.expect_err("placement should fail").to_lowercase()
}

// ---------------------------------------------------------------------------
// placement rules
// ---------------------------------------------------------------------------

#[test]
fn placement_bounds_terrain_occupied_forest() {
    let d = base_defs();
    let (mut w, _) = world_with_city(&d);
    let barracks = bt(&d, "barracks");
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(18, 10)).is_ok());
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(-1, 10))).contains("bounds"));
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(62, 62))).contains("bounds"));

    w.map.tile_mut(19, 11).terrain = Terrain::ShallowWater;
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(18, 10))).contains("water"));
    w.map.tile_mut(19, 11).terrain = Terrain::Mountain;
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(18, 10)).is_err());
    w.map.tile_mut(19, 11).terrain = Terrain::Grass;

    // overlapping the city footprint
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(12, 12))).contains("blocked"));

    // forest blocks every building, lumber camps included
    w.map.tile_mut(19, 11).forest = 2;
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(18, 10))).contains("forest"));
    let camp = bt(&d, "lumber_camp");
    let fp = d.building(camp).footprint;
    let o = IVec2::new(19 - fp.0 as i32 + 1, 11 - fp.1 as i32 + 1);
    assert!(err_msg(production::can_place(&d, &w, 0, camp, o)).contains("forest"));
    w.map.tile_mut(19, 11).forest = 0;

    // deposits do not block
    w.map.tile_mut(19, 11).deposit = Some(DepositKind::Ore);
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(18, 10)).is_ok());
}

#[test]
fn placement_own_territory() {
    let mut d = base_defs();
    let barracks = bt(&d, "barracks");
    d.buildings[barracks.idx()].placement.own_territory = true;
    let (mut w, _) = world_with_city(&d);
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 20)).is_ok());
    // partially outside
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(30, 20))).contains("territory"));
    // enemy-owned
    claim(&mut w, 1, 20, 20, 23, 23);
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 20)).is_err());
    // player 1 cannot build in player 0's land
    assert!(production::can_place(&d, &w, 1, barracks, IVec2::new(4, 20)).is_err());
}

#[test]
fn first_city_ignores_own_territory_and_cities_avoid_foreign_land() {
    let mut d = base_defs();
    let city = bt(&d, "city");
    d.buildings[city.idx()].placement.own_territory = true;
    let (mut w, _) = world_with_city(&d);
    claim(&mut w, 0, 0, 0, 40, 40);
    w.players[0].mods.city_limit = 5;
    // player 1 has no city and no territory: may found its first city on unclaimed land
    assert!(production::can_place(&d, &w, 1, city, IVec2::new(45, 45)).is_ok());
    // ... but not inside another player's territory
    let e = err_msg(production::can_place(&d, &w, 1, city, IVec2::new(30, 30)));
    assert!(e.contains("territory"), "{e}");
    // a second city of player 0 needs own territory (own_territory set) and distance
    assert!(err_msg(production::can_place(&d, &w, 0, city, IVec2::new(10, 26))).contains("close"));
    assert!(production::can_place(&d, &w, 0, city, IVec2::new(10, 30)).is_ok());
    assert!(production::can_place(&d, &w, 0, city, IVec2::new(45, 45)).is_err());

    // with no own_territory flag a city may go on unclaimed land, never on enemy land
    d.buildings[city.idx()].placement.own_territory = false;
    assert!(production::can_place(&d, &w, 0, city, IVec2::new(45, 45)).is_ok());
    claim(&mut w, 1, 40, 40, 60, 60);
    assert!(err_msg(production::can_place(&d, &w, 0, city, IVec2::new(45, 45))).contains("territory"));
}

#[test]
fn placement_near_city_and_max_per_city() {
    let d = base_defs();
    let farm = bt(&d, "farm");
    let (mut w, city) = world_with_city(&d);
    // city centre is (12,12); farm centre at (15.5,12.5) is 3.5 away
    assert!(production::can_place(&d, &w, 0, farm, IVec2::new(14, 11)).is_ok());
    // far from the city (inside own territory)
    assert!(err_msg(production::can_place(&d, &w, 0, farm, IVec2::new(25, 25))).contains("within"));

    // max 2 farms per city
    let f1 = production::place_foundation(&d, &mut w, 0, farm, IVec2::new(14, 11)).unwrap();
    let f2 = production::place_foundation(&d, &mut w, 0, farm, IVec2::new(9, 14)).unwrap();
    assert_eq!(w.entities.get(f1).unwrap().b().city, Some(city));
    assert_eq!(w.entities.get(f2).unwrap().b().city, Some(city));
    let e = err_msg(production::can_place(&d, &w, 0, farm, IVec2::new(6, 9)));
    assert!(e.contains("at most"), "{e}");

    // a second city gets its own allowance
    let city2 = w.spawn_building(&d, 0, bt(&d, "city"), IVec2::new(10, 25), true);
    assert!(production::can_place(&d, &w, 0, farm, IVec2::new(14, 26)).is_ok());
    let f3 = production::place_foundation(&d, &mut w, 0, farm, IVec2::new(14, 26)).unwrap();
    assert_eq!(w.entities.get(f3).unwrap().b().city, Some(city2));

    // an unconstructed city does not count for near_city
    let mut w2 = World::new_flat(&d, 64, 64, 2);
    w2.spawn_building(&d, 0, bt(&d, "city"), IVec2::new(10, 10), false);
    claim(&mut w2, 0, 0, 0, 32, 32);
    assert!(production::can_place(&d, &w2, 0, farm, IVec2::new(14, 11)).is_err());
}

#[test]
fn placement_on_deposit_and_coastal() {
    let mut d = base_defs();
    let mine = bt(&d, "mine");
    d.buildings[mine.idx()].placement = Placement { own_territory: true, on_deposit: Some(DepositKind::Ore), ..Default::default() };
    d.buildings[mine.idx()].footprint = (2, 2);
    let dock = bt(&d, "dock");
    d.buildings[dock.idx()].placement = Placement { own_territory: true, coastal: true, ..Default::default() };
    d.buildings[dock.idx()].footprint = (3, 3);
    let (mut w, _) = world_with_city(&d);

    assert!(err_msg(production::can_place(&d, &w, 0, mine, IVec2::new(20, 20))).contains("deposit"));
    w.map.tile_mut(21, 21).deposit = Some(DepositKind::Oil);
    assert!(production::can_place(&d, &w, 0, mine, IVec2::new(20, 20)).is_err());
    w.map.tile_mut(21, 21).deposit = Some(DepositKind::Ore);
    assert!(production::can_place(&d, &w, 0, mine, IVec2::new(20, 20)).is_ok());

    assert!(err_msg(production::can_place(&d, &w, 0, dock, IVec2::new(20, 24))).contains("coast"));
    // diagonal water only: still not coastal
    w.map.tile_mut(23, 27).terrain = Terrain::ShallowWater;
    assert!(production::can_place(&d, &w, 0, dock, IVec2::new(20, 24)).is_err());
    // orthogonally adjacent water below the footprint
    w.map.tile_mut(21, 27).terrain = Terrain::ShallowWater;
    assert!(production::can_place(&d, &w, 0, dock, IVec2::new(20, 24)).is_ok());
}

#[test]
fn placement_max_per_player_min_distance_era_requires() {
    let mut d = base_defs();
    let capitol = bt(&d, "capitol");
    d.buildings[capitol.idx()].placement = Placement { max_per_player: Some(1), ..Default::default() };
    let barracks = bt(&d, "barracks");
    d.buildings[barracks.idx()].era = 1;
    let (mut w, _) = world_with_city(&d);

    production::place_foundation(&d, &mut w, 0, capitol, IVec2::new(20, 20)).unwrap();
    assert!(production::can_place(&d, &w, 0, capitol, IVec2::new(25, 20)).is_err());
    assert!(production::can_place(&d, &w, 1, capitol, IVec2::new(25, 20)).is_ok(), "the limit is per player");

    // min city distance from every city of any player (own city centre (12,12), min 20)
    let city = bt(&d, "city");
    w.players[0].mods.city_limit = 5;
    assert!(err_msg(production::can_place(&d, &w, 0, city, IVec2::new(25, 10))).contains("close"));
    assert!(production::can_place(&d, &w, 1, city, IVec2::new(40, 40)).is_ok());
    // an enemy city (even a foundation) also keeps others away
    w.spawn_building(&d, 1, city, IVec2::new(40, 40), false);
    assert!(err_msg(production::can_place(&d, &w, 0, city, IVec2::new(40, 25))).contains("close"));
    assert!(production::can_place(&d, &w, 0, city, IVec2::new(40, 18)).is_ok());

    // era requirement
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 26))).contains("requires"));
    w.players[0].era = 1;
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 26)).is_ok());

    // tech requirement
    let drill = d.tech_id("drill").or_else(|| d.techs.iter().position(|t| t.upgrade_to.is_none()).map(|i| TechId(i as u16))).unwrap();
    d.buildings[barracks.idx()].requires = Some(d.tech(drill).id.clone());
    d.building_requires[barracks.idx()] = Some(drill);
    assert!(err_msg(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 26))).contains("requires"));
    w.players[0].techs[drill.idx()] = true;
    assert!(production::can_place(&d, &w, 0, barracks, IVec2::new(20, 26)).is_ok());
}

#[test]
fn city_limit_and_wonder_uniqueness() {
    let d = base_defs();
    let city = bt(&d, "city");
    let (mut w, _) = world_with_city(&d);
    w.players[0].mods.city_limit = 1;
    assert_eq!(production::can_place(&d, &w, 0, city, IVec2::new(40, 40)), Err("City limit reached".to_string()));
    assert_eq!(production::place_foundation(&d, &mut w, 0, city, IVec2::new(40, 40)), Err(CommandError::CityLimit));
    w.players[0].mods.city_limit = 2;
    assert!(production::can_place(&d, &w, 0, city, IVec2::new(40, 40)).is_ok());

    let wonder = bt(&d, "wonder_ziggurat");
    claim(&mut w, 1, 32, 32, 64, 64);
    let wid = production::place_foundation(&d, &mut w, 1, wonder, IVec2::new(45, 45)).unwrap();
    // one of each wonder per match, any player, even under construction
    assert!(production::can_place(&d, &w, 0, wonder, IVec2::new(20, 20)).is_err());
    assert!(production::can_place(&d, &w, 1, wonder, IVec2::new(52, 52)).is_err());
    w.kill(wid, None);
    w.cleanup_dead(&d);
    assert!(production::can_place(&d, &w, 0, wonder, IVec2::new(20, 20)).is_ok());
}

// ---------------------------------------------------------------------------
// foundations and construction
// ---------------------------------------------------------------------------

#[test]
fn foundation_costs_and_events() {
    let d = base_defs();
    let farm = bt(&d, "farm");
    let (mut w, city) = world_with_city(&d);
    let cost = w.building_cost(&d, 0, farm);
    w.players[0].res = cost;
    let id = production::place_foundation(&d, &mut w, 0, farm, IVec2::new(14, 11)).unwrap();
    assert!(w.players[0].res.total() < 1e-3, "paid in full");
    assert_eq!(w.players[0].stats.spent, cost);
    let e = w.entities.get(id).unwrap();
    assert!(!e.is_constructed());
    assert!(e.hp <= 1.0 + 1e-3);
    assert_eq!(e.b().city, Some(city));
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::BuildingPlaced { player: 0, id: x } if *x == id)));
    // cannot afford: nothing changes
    let before = w.entities.len();
    if !cost.is_zero() {
        assert_eq!(production::place_foundation(&d, &mut w, 0, farm, IVec2::new(9, 14)), Err(CommandError::CannotAfford));
        assert_eq!(w.entities.len(), before);
    }
    // invalid placement is a BadPlacement error
    rich(&mut w, 0);
    assert!(matches!(production::place_foundation(&d, &mut w, 0, farm, IVec2::new(-5, 0)), Err(CommandError::BadPlacement(_))));
}

#[test]
fn free_first_farm_special() {
    let mut d = base_defs();
    d.nations[0].powers.push(PowerDef { name: "Granary".into(), desc: String::new(), effects: vec![Effect::Special("free_first_farm".into())] });
    let farm = bt(&d, "farm");
    let (mut w, _) = world_with_city(&d);
    let cost = w.building_cost(&d, 0, farm);
    assert!(!cost.is_zero());
    assert!(production::placement_cost(&d, &w, 0, farm, IVec2::new(14, 11)).is_zero());
    let start = w.players[0].res;
    production::place_foundation(&d, &mut w, 0, farm, IVec2::new(14, 11)).unwrap();
    assert_eq!(w.players[0].res, start, "first farm of the city is free");
    production::place_foundation(&d, &mut w, 0, farm, IVec2::new(9, 14)).unwrap();
    assert_eq!(w.players[0].res, start - cost, "second farm costs");
}

#[test]
fn construction_progress_hp_and_completion() {
    let d = base_defs();
    let barracks = bt(&d, "barracks");
    let (mut w, _) = world_with_city(&d);
    let id = production::place_foundation(&d, &mut w, 0, barracks, IVec2::new(20, 20)).unwrap();
    let time = w.build_time(&d, 0, barracks);
    let max = w.max_hp(&d, w.entities.get(id).unwrap());
    // half the work
    assert!(!production::add_build_progress(&d, &mut w, id, time * 0.5));
    let e = w.entities.get(id).unwrap();
    assert!((e.b().build_progress - 0.5).abs() < 1e-4);
    assert!((e.hp - (1.0 + max * 0.5)).abs() < 1.0, "hp rises with progress: {}", e.hp);
    assert!(production::trainable_lines(&d, &w, 0, id).is_empty(), "foundations do not train");
    let built_before = w.players[0].stats.buildings_built;
    w.territory.dirty = false;
    assert!(production::add_build_progress(&d, &mut w, id, time));
    let e = w.entities.get(id).unwrap();
    assert!(e.is_constructed());
    assert!((e.hp - max).abs() < 1e-3);
    assert_eq!(w.players[0].stats.buildings_built, built_before + 1);
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::BuildingComplete { player: 0, id: x } if *x == id)));
    assert!(w.territory.dirty);
    assert!(production::add_build_progress(&d, &mut w, id, 1.0), "nothing left to do");
}

#[test]
fn repair_is_half_speed_and_free_fast_build_is_faster() {
    let mut d = base_defs();
    let barracks = bt(&d, "barracks");
    let (mut w, _) = world_with_city(&d);
    let id = w.spawn_building(&d, 0, barracks, IVec2::new(20, 20), true);
    let time = w.build_time(&d, 0, barracks);
    let max = w.max_hp(&d, w.entities.get(id).unwrap());
    w.entities.get_mut(id).unwrap().hp = max * 0.5;
    let res = w.players[0].res;
    // building points equal to 25% of the build time repair 12.5% of max hp
    assert!(!production::add_build_progress(&d, &mut w, id, time * 0.25));
    assert!((w.entities.get(id).unwrap().hp - max * 0.625).abs() < 0.5);
    assert_eq!(w.players[0].res, res, "repair costs nothing");
    assert!(production::add_build_progress(&d, &mut w, id, time * 10.0));
    assert!((w.entities.get(id).unwrap().hp - max).abs() < 1e-3);

    d.nations[0].powers.push(PowerDef { name: "Builders".into(), desc: String::new(), effects: vec![Effect::Special("fast_build".into())] });
    let (mut w, _) = world_with_city(&d);
    let id = production::place_foundation(&d, &mut w, 0, barracks, IVec2::new(20, 20)).unwrap();
    let time = w.build_time(&d, 0, barracks);
    production::add_build_progress(&d, &mut w, id, time * 0.4);
    assert!((w.entities.get(id).unwrap().b().build_progress - 0.5).abs() < 1e-4, "×1.25 builders");
}

#[test]
fn new_city_free_workers_and_effects_dirty() {
    let mut d = base_defs();
    d.nations[0].powers.push(PowerDef { name: "Settlers".into(), desc: String::new(), effects: vec![Effect::Special("free_workers_on_city".into())] });
    let city = bt(&d, "city");
    let (mut w, _) = world_with_city(&d);
    w.players[0].mods.city_limit = 5;
    let worker = w.players[0].line_unit(&d, line(&d, "worker")).unwrap();
    let before = units_of(&w, 0, worker).len();
    let id = production::place_foundation(&d, &mut w, 0, city, IVec2::new(40, 40)).unwrap();
    w.players[0].mods_dirty = false;
    let secs = w.build_time(&d, 0, city) + 1.0;
    production::add_build_progress(&d, &mut w, id, secs);
    let workers = units_of(&w, 0, worker);
    assert_eq!(workers.len(), before + 2);
    let fp = d.building(city).footprint;
    let centre = Map::footprint_center(IVec2::new(40, 40), fp);
    for u in workers.iter().skip(before) {
        let p = w.entities.get(*u).unwrap().pos;
        assert!(!w.map.is_occupied(p.x as i32, p.y as i32), "spawned outside the footprint");
        assert!(p.distance(centre) < fp.0 as f32 + 3.0);
    }
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::CityFounded { player: 0, .. })));
    if !d.building(city).effects.is_empty() {
        assert!(w.players[0].mods_dirty, "a building with effects marks mods dirty");
    }
}

// ---------------------------------------------------------------------------
// training queues
// ---------------------------------------------------------------------------

#[test]
fn train_pay_cancel_refund_and_queue_limit() {
    let d = base_defs();
    let (mut w, city) = world_with_city(&d);
    let wl = line(&d, "worker");
    assert!(production::trainable_lines(&d, &w, 0, city).contains(&wl));
    assert!(production::trainable_lines(&d, &w, 1, city).is_empty(), "not the owner");
    let ut = w.players[0].line_unit(&d, wl).unwrap();
    let cost = production::train_cost(&d, &w, 0, ut);
    let start = w.players[0].res;
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    assert_eq!(w.players[0].res, start - cost);
    assert_eq!(w.entities.get(city).unwrap().b().queue.len(), 1);
    production::cancel_queue(&d, &mut w, 0, city, 0).unwrap();
    assert_eq!(w.players[0].res, start, "full refund");
    assert_eq!(w.players[0].reserved_pop, 0);
    assert_eq!(production::cancel_queue(&d, &mut w, 0, city, 0), Err(CommandError::InvalidTarget));

    // count larger than the limit queues up to the limit
    production::queue_train(&d, &mut w, 0, city, wl, 9).unwrap();
    assert_eq!(w.entities.get(city).unwrap().b().queue.len(), 5);
    assert_eq!(production::queue_train(&d, &mut w, 0, city, wl, 1), Err(CommandError::QueueFull));
    assert_eq!(w.players[0].res, start - cost * 5.0);

    // cancelling a middle item refunds what was paid even if prices changed since
    w.players[0].mods.unit_cost[ut.idx()] = 3.0;
    let before = w.players[0].res;
    production::cancel_queue(&d, &mut w, 0, city, 2).unwrap();
    assert_eq!(w.players[0].res, before + cost);
    assert_eq!(w.entities.get(city).unwrap().b().queue.len(), 4);
    assert_eq!(w.entities.get(city).unwrap().b().queue_paid.len(), 4);

    // cannot afford
    let (mut w, city) = world_with_city(&d);
    w.players[0].res = Res::ZERO;
    if !cost.is_zero() {
        assert_eq!(production::queue_train(&d, &mut w, 0, city, wl, 1), Err(CommandError::CannotAfford));
    }
    // not the owner
    assert_eq!(production::queue_train(&d, &mut w, 1, city, wl, 1), Err(CommandError::NotOwner));
}

#[test]
fn queued_units_reserve_population() {
    let d = base_defs();
    let (mut w, city) = world_with_city(&d);
    let wl = line(&d, "worker");
    let ut = w.players[0].line_unit(&d, wl).unwrap();
    let pop = d.unit(ut).pop as u32;
    assert!(pop > 0);
    // 2 live workers, cap allows 2 more
    w.spawn_unit(&d, 0, ut, Vec2::new(30.0, 30.0));
    w.spawn_unit(&d, 0, ut, Vec2::new(31.0, 30.0));
    w.players[0].mods.pop_cap = 4 * pop;
    production::queue_train(&d, &mut w, 0, city, wl, 5).unwrap();
    assert_eq!(w.entities.get(city).unwrap().b().queue.len(), 2, "only two fit under the cap");
    // `pop` includes queued units (PlayerState::pop doc; the HUD and capture code read it so)
    assert_eq!(w.players[0].pop, 4 * pop);
    assert_eq!(w.players[0].reserved_pop, 2 * pop);
    assert_eq!(production::pop_used(&w, 0), 4 * pop);
    assert_eq!(production::queue_train(&d, &mut w, 0, city, wl, 1), Err(CommandError::PopCapReached));
    production::update(&d, &mut w);
    assert_eq!((w.players[0].pop, w.players[0].reserved_pop), (4 * pop, 2 * pop), "re-derivation agrees");

    // finishing one moves its reservation into live population
    let t = w.train_time(&d, 0, ut);
    run_production(&d, &mut w, t + 0.1);
    assert_eq!(units_of(&w, 0, ut).len(), 3);
    assert_eq!(w.players[0].pop, 4 * pop, "3 live + 1 queued");
    assert_eq!(w.players[0].reserved_pop, pop);
    assert_eq!(production::pop_used(&w, 0), 4 * pop);
    // cancelling releases the reservation
    production::cancel_queue(&d, &mut w, 0, city, 0).unwrap();
    assert_eq!(w.players[0].reserved_pop, 0);
    assert_eq!(w.players[0].pop, 3 * pop);
    production::update(&d, &mut w);
    assert_eq!((w.players[0].pop, w.players[0].reserved_pop), (3 * pop, 0));

    // a destroyed building's queue no longer reserves anything
    let (mut w, city) = world_with_city(&d);
    production::queue_train(&d, &mut w, 0, city, wl, 3).unwrap();
    assert_eq!(w.players[0].reserved_pop, 3 * pop);
    assert_eq!(w.players[0].pop, 3 * pop);
    w.kill(city, None);
    w.cleanup_dead(&d);
    production::update(&d, &mut w);
    assert_eq!(w.players[0].reserved_pop, 0);
    assert_eq!(w.players[0].pop, 0);
}

/// Regression: the capture code (combat) takes a building's queue and subtracts the
/// queued units from `pop` (it reads `pop` as including queued units). Production
/// used to keep queued units out of `pop`, so a capture lowered the live count and
/// let the victim train past the cap. `pop` must stay "units + queued" and heal.
#[test]
fn pop_stays_consistent_when_another_system_takes_a_queue() {
    let d = base_defs();
    let (mut w, city) = world_with_city(&d);
    let wl = line(&d, "worker");
    let ut = w.players[0].line_unit(&d, wl).unwrap();
    let pop = d.unit(ut).pop as u32;
    for i in 0..3 {
        w.spawn_unit(&d, 0, ut, Vec2::new(30.0 + i as f32, 30.0));
    }
    w.players[0].mods.pop_cap = 5 * pop;
    production::queue_train(&d, &mut w, 0, city, wl, 2).unwrap();
    assert_eq!(w.players[0].pop, 5 * pop);

    // what combat's capture does: take the queue, release the queued pop
    {
        let b = w.entities.get_mut(city).unwrap().b_mut();
        let q = std::mem::take(&mut b.queue);
        assert_eq!(q.len(), 2);
    }
    w.players[0].pop -= 2 * pop;
    production::update(&d, &mut w);
    assert_eq!(w.players[0].pop, 3 * pop, "3 live units, nothing queued");
    assert_eq!(w.players[0].reserved_pop, 0);
    assert!(w.entities.get(city).unwrap().b().queue_paid.is_empty(), "stale paid list dropped");

    // the cap still holds: exactly two more fit
    production::queue_train(&d, &mut w, 0, city, wl, 5).unwrap();
    assert_eq!(w.entities.get(city).unwrap().b().queue.len(), 2);
    assert_eq!(production::queue_train(&d, &mut w, 0, city, wl, 1), Err(CommandError::PopCapReached));
    // a cancel refunds exactly what was paid now, not the stale entries
    let res = w.players[0].res;
    let cost = production::train_cost(&d, &w, 0, ut);
    production::cancel_queue(&d, &mut w, 0, city, 1).unwrap();
    assert_eq!(w.players[0].res, res + cost);

    // a corrupted counter heals on the next production tick
    w.players[0].pop = 0;
    production::update(&d, &mut w);
    assert_eq!(w.players[0].pop, 4 * pop);
    // the HUD/command-card check `pop + unit.pop > cap` agrees with queue_train
    let p = &w.players[0];
    assert_eq!(p.pop + pop > p.mods.pop_cap, production::queue_train(&d, &mut w, 0, city, wl, 1).is_err());
}

/// Units killed during command application are still counted until `cleanup_dead`
/// removes them (which subtracts their pop), so the re-derivation never double-counts.
#[test]
fn pop_rederivation_agrees_with_cleanup_dead() {
    let d = base_defs();
    let (mut w, _) = world_with_city(&d);
    let ut = w.players[0].line_unit(&d, line(&d, "worker")).unwrap();
    let pop = d.unit(ut).pop as u32;
    let a = w.spawn_unit(&d, 0, ut, Vec2::new(30.0, 30.0));
    w.spawn_unit(&d, 0, ut, Vec2::new(31.0, 30.0));
    w.kill(a, None);
    production::update(&d, &mut w);
    assert_eq!(w.players[0].pop, 2 * pop, "not yet removed");
    w.cleanup_dead(&d);
    assert_eq!(w.players[0].pop, pop);
    production::update(&d, &mut w);
    assert_eq!(w.players[0].pop, pop);
}

#[test]
fn training_spawns_next_to_building_and_follows_rally() {
    let d = base_defs();
    let (mut w, city) = world_with_city(&d);
    let wl = line(&d, "worker");
    let ut = w.players[0].line_unit(&d, wl).unwrap();
    let t = w.train_time(&d, 0, ut);

    // no rally: spawns adjacent, idle
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    run_production(&d, &mut w, t * 0.5);
    assert!(units_of(&w, 0, ut).is_empty(), "not done yet");
    assert!(production::queue_progress(&d, &w, city) > 0.4);
    run_production(&d, &mut w, t * 0.5 + 0.1);
    let u = units_of(&w, 0, ut);
    assert_eq!(u.len(), 1);
    let e = w.entities.get(u[0]).unwrap();
    let ct = Map::tile_of(e.pos);
    assert!(w.map.land_walkable(ct.x, ct.y), "spawn tile is free");
    assert!(w.edge_distance(&d, e.pos, w.entities.get(city).unwrap()) < 1.5);
    assert_eq!(e.u().order, Order::Idle);
    assert_eq!(w.players[0].stats.units_trained, 1);
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::UnitTrained { player: 0, id } if *id == u[0])));

    // rally to open ground: Move order, spawn on the side facing the rally
    let rally = Vec2::new(30.5, 12.5);
    w.entities.get_mut(city).unwrap().b_mut().rally = Some(rally);
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    run_production(&d, &mut w, t + 0.1);
    let u2 = *units_of(&w, 0, ut).iter().find(|x| **x != u[0]).unwrap();
    let e2 = w.entities.get(u2).unwrap();
    assert!(matches!(e2.u().order, Order::Move { target, .. } if target == rally));
    assert!(e2.pos.x > 14.0, "spawned on the east side: {:?}", e2.pos);

    // rally onto an own farm: workers gather there
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(14, 11), true);
    let fpos = w.entities.get(farm).unwrap().pos;
    w.entities.get_mut(city).unwrap().b_mut().rally = Some(fpos);
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    run_production(&d, &mut w, t + 0.1);
    let all = units_of(&w, 0, ut);
    let u3 = *all.last().unwrap();
    assert_eq!(w.entities.get(u3).unwrap().u().order, Order::Gather { building: farm });

    // rally onto an enemy farm: just move
    let efarm = w.spawn_building(&d, 1, bt(&d, "farm"), IVec2::new(20, 4), true);
    let epos = w.entities.get(efarm).unwrap().pos;
    w.entities.get_mut(city).unwrap().b_mut().rally = Some(epos);
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    run_production(&d, &mut w, t + 0.1);
    let u4 = *units_of(&w, 0, ut).last().unwrap();
    assert!(matches!(w.entities.get(u4).unwrap().u().order, Order::Move { .. }));
}

#[test]
fn military_rallied_onto_farm_moves_and_ships_spawn_on_water() {
    let mut d = base_defs();
    let dock = bt(&d, "dock");
    d.buildings[dock.idx()].placement = Placement { coastal: true, ..Default::default() };
    d.buildings[dock.idx()].footprint = (3, 3);
    let (mut w, _) = world_with_city(&d);
    // barracks → heavy infantry
    let barracks = w.spawn_building(&d, 0, bt(&d, "barracks"), IVec2::new(20, 20), true);
    let hl = line(&d, "heavy_inf");
    if production::trainable_lines(&d, &w, 0, barracks).contains(&hl) {
        let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(14, 11), true);
        let fpos = w.entities.get(farm).unwrap().pos;
        w.entities.get_mut(barracks).unwrap().b_mut().rally = Some(fpos);
        let ut = w.players[0].line_unit(&d, hl).unwrap();
        production::queue_train(&d, &mut w, 0, barracks, hl, 1).unwrap();
        let secs = w.train_time(&d, 0, ut) + 0.1;
        run_production(&d, &mut w, secs);
        let u = units_of(&w, 0, ut);
        assert_eq!(u.len(), 1);
        assert!(matches!(w.entities.get(u[0]).unwrap().u().order, Order::Move { .. }));
    }

    // a dock on the shore: water rows y >= 30
    for y in 30..64 {
        for x in 0..64 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    let dk = w.spawn_building(&d, 0, dock, IVec2::new(20, 27), true);
    let bl = line(&d, "fishing_boat");
    assert!(production::trainable_lines(&d, &w, 0, dk).contains(&bl));
    let boat = w.players[0].line_unit(&d, bl).unwrap();
    production::queue_train(&d, &mut w, 0, dk, bl, 1).unwrap();
    let secs = w.train_time(&d, 0, boat) + 0.1;
    run_production(&d, &mut w, secs);
    let b = units_of(&w, 0, boat);
    assert_eq!(b.len(), 1);
    let p = w.entities.get(b[0]).unwrap().pos;
    assert!(w.map.tile(p.x as i32, p.y as i32).terrain.is_water(), "boat spawned on water at {p:?}");
}

#[test]
fn ship_cost_half_timber_special() {
    let mut d = base_defs();
    d.nations[0].powers.push(PowerDef { name: "Shipwrights".into(), desc: String::new(), effects: vec![Effect::Special("ship_cost_half_timber".into())] });
    let (w, _) = world_with_city(&d);
    let boat = w.players[0].line_unit(&d, line(&d, "fishing_boat")).unwrap();
    let base = w.unit_cost(&d, 0, boat);
    let c = production::train_cost(&d, &w, 0, boat);
    assert_eq!(c.timber, (base.timber * 0.5).round());
    assert_eq!(c.food, base.food);
    let worker = w.players[0].line_unit(&d, line(&d, "worker")).unwrap();
    assert_eq!(production::train_cost(&d, &w, 0, worker), w.unit_cost(&d, 0, worker));
}

#[test]
fn disabled_buildings_pause_production() {
    let d = base_defs();
    let (mut w, city) = world_with_city(&d);
    let wl = line(&d, "worker");
    let ut = w.players[0].line_unit(&d, wl).unwrap();
    let t = w.train_time(&d, 0, ut);
    production::queue_train(&d, &mut w, 0, city, wl, 1).unwrap();
    w.entities.get_mut(city).unwrap().b_mut().disabled = 5.0;
    run_production(&d, &mut w, 4.0);
    assert!(w.entities.get(city).unwrap().b().prod_progress < 1e-6);
    assert!(w.entities.get(city).unwrap().b().disabled > 0.0);
    // production only reads `disabled`; the combat system counts it down
    assert_eq!(w.entities.get(city).unwrap().b().disabled, 5.0);
    w.entities.get_mut(city).unwrap().b_mut().disabled = 0.0;
    run_production(&d, &mut w, t + 0.2);
    assert_eq!(units_of(&w, 0, ut).len(), 1);
}

// ---------------------------------------------------------------------------
// research and upgrades
// ---------------------------------------------------------------------------

fn non_upgrade_tech_at(d: &Defs, building: &str) -> TechId {
    let b = bt(d, building);
    *d.building_techs[b.idx()]
        .iter()
        .find(|t| d.tech(**t).upgrade_to.is_none() && d.tech_requires[t.idx()].is_empty() && d.tech(**t).era == 0)
        .expect("a root tech")
}

#[test]
fn research_completes_and_is_exclusive() {
    let d = base_defs();
    let (mut w, _) = world_with_city(&d);
    let a = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 20), true);
    let a2 = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(25, 20), true);
    let tech = non_upgrade_tech_at(&d, "academy");
    assert!(production::available_techs(&d, &w, 0, a).contains(&tech));
    let cost = w.tech_cost(&d, 0, tech);
    let start = w.players[0].res;
    production::queue_research(&d, &mut w, 0, a, tech).unwrap();
    assert_eq!(w.players[0].res, start - cost);
    assert!(w.players[0].researching[tech.idx()]);
    assert!(!production::available_techs(&d, &w, 0, a2).contains(&tech));
    assert!(matches!(production::queue_research(&d, &mut w, 0, a2, tech), Err(CommandError::NotAvailable(_))));
    // cancel and requeue elsewhere
    production::cancel_queue(&d, &mut w, 0, a, 0).unwrap();
    assert_eq!(w.players[0].res, start);
    assert!(!w.players[0].researching[tech.idx()]);
    production::queue_research(&d, &mut w, 0, a2, tech).unwrap();

    let time = w.tech_time(&d, 0, tech);
    w.players[0].mods_dirty = false;
    run_production(&d, &mut w, time + 0.1);
    assert!(w.players[0].has_tech(tech));
    assert!(!w.players[0].researching[tech.idx()]);
    assert!(w.players[0].mods_dirty);
    assert_eq!(w.players[0].stats.techs_researched, 1);
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::ResearchComplete { player: 0, tech: t } if *t == tech)));
    assert!(!production::available_techs(&d, &w, 0, a).contains(&tech));
    assert!(matches!(production::queue_research(&d, &mut w, 0, a, tech), Err(CommandError::NotAvailable(_))));
}

#[test]
fn research_effects_apply_after_refresh() {
    let mut d = base_defs();
    let tech = non_upgrade_tech_at(&d, "academy");
    d.techs[tech.idx()].effects = vec![Effect::PopCap(15), Effect::GatherRate { res: Resource::Food, pct: 0.2 }];
    let (mut w, _) = world_with_city(&d);
    let a = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 20), true);
    let cap = w.players[0].mods.pop_cap;
    let rate = w.players[0].mods.gather_rate[Resource::Food.idx()];
    production::queue_research(&d, &mut w, 0, a, tech).unwrap();
    let secs = w.tech_time(&d, 0, tech) + 0.1;
    run_production(&d, &mut w, secs);
    w.refresh_mods(&d);
    assert_eq!(w.players[0].mods.pop_cap, (cap + 15).min(d.rules.max_pop_cap));
    assert!((w.players[0].mods.gather_rate[Resource::Food.idx()] - (rate + 0.2)).abs() < 1e-4);
}

#[test]
fn research_prerequisites_and_era_gate() {
    let mut d = base_defs();
    let tech = non_upgrade_tech_at(&d, "academy");
    let other = *d.building_techs[bt(&d, "academy").idx()].iter().find(|t| **t != tech && d.tech(**t).upgrade_to.is_none()).unwrap();
    d.techs[other.idx()].era = 0;
    d.tech_requires[other.idx()] = vec![tech];
    let (mut w, _) = world_with_city(&d);
    let a = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(20, 20), true);
    assert!(!production::available_techs(&d, &w, 0, a).contains(&other));
    assert!(production::tech_status(&d, &w, 0, other).unwrap_err().contains(&d.tech(tech).name));
    w.players[0].techs[tech.idx()] = true;
    assert!(production::available_techs(&d, &w, 0, a).contains(&other));
    d.techs[other.idx()].era = 2;
    assert!(production::tech_status(&d, &w, 0, other).is_err());
    w.players[0].era = 2;
    assert!(production::tech_status(&d, &w, 0, other).is_ok());
    // a tech from another building is rejected here
    let barracks_tech = d.building_techs[bt(&d, "barracks").idx()].first().copied();
    if let Some(bt_tech) = barracks_tech {
        if !d.building_techs[bt(&d, "academy").idx()].contains(&bt_tech) {
            assert!(matches!(production::queue_research(&d, &mut w, 0, a, bt_tech), Err(CommandError::NotAvailable(_))));
        }
    }
}

/// (line, trainer building type, tier-1 unit, its upgrade tech)
fn upgradeable_line(d: &Defs) -> (UnitLineId, BuildingTypeId, UnitTypeId, UnitTypeId, TechId) {
    let hl = line(d, "heavy_inf");
    let tiers = &d.line_tiers[hl.idx()];
    assert!(tiers.len() >= 2, "heavy_inf needs two tiers");
    let tech = d.tech_id(&format!("upgrade_{}", d.unit(tiers[1]).id)).unwrap();
    let trainer = BuildingTypeId(d.building_trains.iter().position(|ls| ls.contains(&hl)).unwrap() as u16);
    (hl, trainer, tiers[0], tiers[1], tech)
}

#[test]
fn line_upgrade_converts_existing_units() {
    let d = base_defs();
    let (hl, trainer, t0, t1, tech) = upgradeable_line(&d);
    let (mut w, _) = world_with_city(&d);
    let b = w.spawn_building(&d, 0, trainer, IVec2::new(20, 20), true);
    let u0 = w.spawn_unit(&d, 0, t0, Vec2::new(30.0, 30.0));
    let full = w.spawn_unit(&d, 0, t0, Vec2::new(31.0, 30.0));
    let enemy = w.spawn_unit(&d, 1, t0, Vec2::new(40.0, 40.0));
    let max0 = w.unit_type_stat(&d, 0, t0, UnitStat::Hp);
    w.entities.get_mut(u0).unwrap().hp = max0 * 0.5;
    assert!(!production::available_techs(&d, &w, 0, b).contains(&tech), "era gated");
    w.players[0].era = d.unit(t1).era;
    assert!(production::available_techs(&d, &w, 0, b).contains(&tech));
    let pop_before = w.players[0].pop;
    production::queue_research(&d, &mut w, 0, b, tech).unwrap();
    let secs = w.tech_time(&d, 0, tech) + 0.1;
    run_production(&d, &mut w, secs);
    assert!(w.players[0].has_tech(tech));
    assert_eq!(w.players[0].line_unit(&d, hl), Some(t1));
    let max1 = w.unit_type_stat(&d, 0, t1, UnitStat::Hp);
    let e = w.entities.get(u0).unwrap();
    assert_eq!(e.unit_type(), Some(t1));
    assert!((e.hp / max1 - 0.5).abs() < 1e-3, "hp fraction kept");
    assert!((w.entities.get(full).unwrap().hp - max1).abs() < 1e-3);
    assert_eq!(w.entities.get(enemy).unwrap().unit_type(), Some(t0), "other players untouched");
    let dp = (d.unit(t1).pop as i64 - d.unit(t0).pop as i64) * 2;
    assert_eq!(w.players[0].pop as i64, pop_before as i64 + dp);
    // new production uses the new tier
    production::queue_train(&d, &mut w, 0, b, hl, 1).unwrap();
    let secs = w.train_time(&d, 0, t1) + 0.1;
    run_production(&d, &mut w, secs);
    assert_eq!(units_of(&w, 0, t1).len(), 3);
    assert!(!production::available_techs(&d, &w, 0, b).contains(&tech));
}

#[test]
fn instant_upgrade_special() {
    let mut d = base_defs();
    d.nations[0].powers.push(PowerDef { name: "Drillmasters".into(), desc: String::new(), effects: vec![Effect::Special("instant_upgrade".into())] });
    let (hl, trainer, t0, t1, tech) = upgradeable_line(&d);
    let (mut w, _) = world_with_city(&d);
    let b = w.spawn_building(&d, 0, trainer, IVec2::new(20, 20), true);
    let u = w.spawn_unit(&d, 0, t0, Vec2::new(30.0, 30.0));
    w.players[0].era = d.unit(t1).era;
    let cost = w.tech_cost(&d, 0, tech);
    let start = w.players[0].res;
    production::queue_research(&d, &mut w, 0, b, tech).unwrap();
    assert!(w.players[0].has_tech(tech), "completes immediately");
    assert_eq!(w.players[0].res, start - cost, "still paid");
    assert!(w.entities.get(b).unwrap().b().queue.is_empty());
    assert_eq!(w.entities.get(u).unwrap().unit_type(), Some(t1));
    assert_eq!(w.players[0].line_unit(&d, hl), Some(t1));
}

// ---------------------------------------------------------------------------
// eras
// ---------------------------------------------------------------------------

#[test]
fn era_advance_gating_and_completion() {
    let mut d = base_defs();
    d.eras[1].min_techs = 1;
    let (mut w, city) = world_with_city(&d);
    let barracks = w.spawn_building(&d, 0, bt(&d, "barracks"), IVec2::new(20, 20), true);
    assert!(matches!(production::queue_era(&d, &mut w, 0, barracks), Err(CommandError::NotAvailable(_))), "not an era building");
    let e = production::queue_era(&d, &mut w, 0, city).unwrap_err();
    assert!(matches!(e, CommandError::NotAvailable(ref m) if m.contains("requires")), "{e:?}");
    let tech = non_upgrade_tech_at(&d, "academy");
    w.players[0].techs[tech.idx()] = true;

    let cost = w.era_cost(&d, 0).unwrap();
    let start = w.players[0].res;
    production::queue_era(&d, &mut w, 0, city).unwrap();
    assert_eq!(w.players[0].res, start - cost);
    assert!(w.players[0].era_researching);
    let city2 = w.spawn_building(&d, 0, bt(&d, "city"), IVec2::new(40, 40), true);
    assert!(production::queue_era(&d, &mut w, 0, city2).is_err(), "one era advance at a time");

    let t = w.era_time(&d, 0);
    w.players[0].mods_dirty = false;
    run_production(&d, &mut w, t + 0.1);
    assert_eq!(w.players[0].era, 1);
    assert!(!w.players[0].era_researching);
    assert!(w.players[0].mods_dirty);
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::EraAdvanced { player: 0, era: 1 })));

    // cancel refunds and frees the slot
    let start = w.players[0].res;
    d.eras[2].min_techs = 0;
    production::queue_era(&d, &mut w, 0, city).unwrap();
    production::cancel_queue(&d, &mut w, 0, city, 0).unwrap();
    assert_eq!(w.players[0].res, start);
    assert!(!w.players[0].era_researching);

    // the match's end era caps advancement
    w.setup.end_era = 1;
    assert!(matches!(production::queue_era(&d, &mut w, 0, city), Err(CommandError::NotAvailable(_))));
}

// ---------------------------------------------------------------------------
// governments and leaders
// ---------------------------------------------------------------------------

fn gov_defs() -> Defs {
    let mut d = base_defs();
    let leader = d.governments[0].leader.clone();
    d.governments = vec![
        GovernmentDef { id: "gov_a".into(), name: "Gov A".into(), tier: 1, leader: leader.clone(), effects: vec![Effect::PopCap(5)], ..Default::default() },
        GovernmentDef { id: "gov_b".into(), name: "Gov B".into(), tier: 1, leader, effects: vec![], ..Default::default() },
    ];
    d.government_ids = d.governments.iter().enumerate().map(|(i, g)| (g.id.clone(), GovernmentId(i as u16))).collect();
    d.nations[0].powers.push(PowerDef { name: "Charter".into(), desc: String::new(), effects: vec![Effect::UnlockGovernmentTier(1)] });
    d
}

#[test]
fn government_requires_seat_and_tier_and_spawns_leader() {
    let d = gov_defs();
    let (mut w, _) = world_with_city(&d);
    let (ga, gb) = (GovernmentId(0), GovernmentId(1));
    assert!(matches!(production::choose_government(&d, &mut w, 0, ga), Err(CommandError::NotAvailable(_))), "no seat");
    let seat_bt = d.buildings.iter().position(|b| b.government_seat).map(|i| BuildingTypeId(i as u16)).unwrap();
    let found = w.spawn_building(&d, 0, seat_bt, IVec2::new(20, 20), false);
    assert!(production::choose_government(&d, &mut w, 0, ga).is_err(), "seat under construction");
    w.kill(found, None);
    w.cleanup_dead(&d);
    let seat = w.spawn_building(&d, 0, seat_bt, IVec2::new(20, 20), true);
    assert_eq!(w.players[0].mods.gov_tier, 1);
    w.players[0].mods.gov_tier = 0;
    assert!(matches!(production::choose_government(&d, &mut w, 0, ga), Err(CommandError::NotAvailable(_))), "tier locked");
    w.players[0].mods_dirty = true;
    w.refresh_mods(&d);
    production::choose_government(&d, &mut w, 0, ga).unwrap();
    assert_eq!(w.players[0].government, Some(ga));
    assert!(w.events.iter().any(|ev| matches!(ev, GameEvent::GovernmentAdopted { player: 0, government } if *government == ga)));
    let leader = w.players[0].leader.expect("leader");
    let le = w.entities.get(leader).unwrap();
    assert_eq!(le.unit_type(), d.unit_id(&d.governments[0].leader));
    assert!(w.edge_distance(&d, le.pos, w.entities.get(seat).unwrap()) < 1.5, "next to the seat");
    // the government's effects are live immediately
    assert!(!w.players[0].mods_dirty);
    // adopting the same one again fails
    assert!(production::choose_government(&d, &mut w, 0, ga).is_err());

    // switching replaces the leader
    let lost = w.players[0].stats.units_lost;
    production::choose_government(&d, &mut w, 0, gb).unwrap();
    assert!(!w.entities.alive(leader), "previous leader retired");
    let leader2 = w.players[0].leader.unwrap();
    assert_ne!(leader, leader2);
    assert!(w.entities.alive(leader2));
    assert_eq!(w.players[0].stats.units_lost, lost);
}

#[test]
fn dead_leader_respawns_after_sixty_seconds() {
    let d = gov_defs();
    let (mut w, _) = world_with_city(&d);
    let seat_bt = d.buildings.iter().position(|b| b.government_seat).map(|i| BuildingTypeId(i as u16)).unwrap();
    w.spawn_building(&d, 0, seat_bt, IVec2::new(20, 20), true);
    production::choose_government(&d, &mut w, 0, GovernmentId(0)).unwrap();
    let leader = w.players[0].leader.unwrap();
    w.kill(leader, Some(1));
    w.cleanup_dead(&d);
    run_production(&d, &mut w, 30.0);
    assert!(w.players[0].leader.is_none_or(|l| !w.entities.alive(l)), "not yet");
    assert!(w.players[0].leader_respawn.unwrap() > 25.0);
    run_production(&d, &mut w, 30.5);
    let l2 = w.players[0].leader.expect("respawned");
    assert!(w.entities.alive(l2));
    assert!(w.players[0].leader_respawn.is_none());
    let count = w.entities.iter().filter(|e| e.owner == 0 && e.unit_type() == d.unit_id(&d.governments[0].leader)).count();
    assert_eq!(count, 1, "exactly one leader");
}

#[test]
fn leader_waits_for_a_new_seat_when_the_capitol_is_gone() {
    let d = gov_defs();
    let (mut w, _) = world_with_city(&d);
    let seat_bt = d.buildings.iter().position(|b| b.government_seat).map(|i| BuildingTypeId(i as u16)).unwrap();
    let seat = w.spawn_building(&d, 0, seat_bt, IVec2::new(20, 20), true);
    production::choose_government(&d, &mut w, 0, GovernmentId(0)).unwrap();
    let leader = w.players[0].leader.unwrap();
    w.kill(leader, Some(1));
    w.kill(seat, Some(1));
    w.cleanup_dead(&d);
    run_production(&d, &mut w, LEADER_WAIT + 5.0);
    let leader_ut = d.unit_id(&d.governments[0].leader);
    let leaders = |w: &World| w.entities.iter().filter(|e| e.owner == 0 && !e.dead && e.unit_type() == leader_ut).count();
    assert_eq!(leaders(&w), 0, "no seat, no leader");
    // a new Capitol: the overdue leader appears at once, exactly once
    let seat2 = w.spawn_building(&d, 0, seat_bt, IVec2::new(26, 20), true);
    run_production(&d, &mut w, 0.1);
    assert_eq!(leaders(&w), 1);
    let l = w.players[0].leader.unwrap();
    assert!(w.edge_distance(&d, w.entities.get(l).unwrap().pos, w.entities.get(seat2).unwrap()) < 1.5);
    run_production(&d, &mut w, 5.0);
    assert_eq!(leaders(&w), 1);
}

const LEADER_WAIT: f32 = production::LEADER_RESPAWN_SECS;

#[test]
fn lines_are_era_gated_and_only_trained_where_listed() {
    let mut d = base_defs();
    let stable = bt(&d, "stable");
    d.buildings[stable.idx()].era = 0;
    let cav = line(&d, "light_cav");
    let cav_era = d.unit(d.line_tiers[cav.idx()][0]).era;
    assert!(cav_era > 0, "placeholder and final data: light cavalry is not a Founding-era line");
    let (mut w, city) = world_with_city(&d);
    let st = w.spawn_building(&d, 0, stable, IVec2::new(20, 20), true);
    assert!(!production::trainable_lines(&d, &w, 0, st).contains(&cav));
    assert!(matches!(production::queue_train(&d, &mut w, 0, st, cav, 1), Err(CommandError::NotAvailable(_))));
    w.players[0].era = cav_era;
    assert!(production::trainable_lines(&d, &w, 0, st).contains(&cav));
    production::queue_train(&d, &mut w, 0, st, cav, 1).unwrap();
    // the city does not train cavalry
    assert!(matches!(production::queue_train(&d, &mut w, 0, city, cav, 1), Err(CommandError::NotAvailable(_))));
    // foundations neither train nor research
    let found = w.spawn_building(&d, 0, bt(&d, "academy"), IVec2::new(26, 26), false);
    let tech = non_upgrade_tech_at(&d, "academy");
    assert!(production::available_techs(&d, &w, 0, found).is_empty());
    assert!(matches!(production::queue_research(&d, &mut w, 0, found, tech), Err(CommandError::NotAvailable(_))));
    assert!(matches!(production::queue_era(&d, &mut w, 0, found), Err(CommandError::NotAvailable(_))));
}

// ---------------------------------------------------------------------------
// whole-game integration and determinism
// ---------------------------------------------------------------------------

fn human_setup(seed: u64) -> MatchSetup {
    let mut s = MatchSetup { seed, reveal_map: true, ..Default::default() };
    for p in &mut s.players {
        p.controller = Controller::Human;
        p.nation = Some(sovereign_sim::data::load_embedded().nations[0].id.clone());
    }
    s
}

#[test]
fn train_command_through_game_step() {
    let d = std::sync::Arc::new(base_defs());
    let mut g = Game::new(d.clone(), human_setup(11));
    let city = g.world.cities(&d, 0).next().expect("starting city").id;
    let wl = line(&d, "worker");
    let ut = g.world.players[0].line_unit(&d, wl).unwrap();
    g.world.players[0].res = Res::splat(1000.0);
    let before = units_of(&g.world, 0, ut).len();
    g.command(0, Command::Train { building: city, line: wl, count: 2 });
    let t = g.world.train_time(&d, 0, ut);
    let ticks = ((2.0 * t + 0.5) * d.rules.ticks_per_second as f32) as u64;
    g.run_ticks(ticks);
    assert_eq!(units_of(&g.world, 0, ut).len(), before + 2);
}

fn scripted_run(d: &Defs) -> String {
    let (mut w, city) = world_with_city(d);
    let wl = line(d, "worker");
    let a = w.spawn_building(d, 0, bt(d, "academy"), IVec2::new(20, 20), true);
    let farm = w.spawn_building(d, 0, bt(d, "farm"), IVec2::new(14, 11), true);
    let fpos = w.entities.get(farm).unwrap().pos;
    w.entities.get_mut(city).unwrap().b_mut().rally = Some(fpos);
    production::queue_train(d, &mut w, 0, city, wl, 4).unwrap();
    let tech = non_upgrade_tech_at(d, "academy");
    production::queue_research(d, &mut w, 0, a, tech).unwrap();
    production::queue_era(d, &mut w, 0, city).unwrap();
    for _ in 0..(d.rules.ticks_per_second * 120) {
        production::update(d, &mut w);
        economy::update(d, &mut w);
        w.refresh_mods(d);
        w.cleanup_dead(d);
    }
    let mut s = format!("{:?}|{:?}|{}|{}", w.players[0].res, w.players[0].techs, w.players[0].era, w.players[0].pop);
    for e in w.entities.iter() {
        s += &format!("|{:?}{:?}{:.4}", e.id, e.pos, e.hp);
    }
    s
}

#[test]
fn production_is_deterministic() {
    let d = base_defs();
    assert_eq!(scripted_run(&d), scripted_run(&d));
}
