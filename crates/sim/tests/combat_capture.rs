//! Combat: capturing buildings and cities.

mod combat_util;
use combat_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// Enemy farm at (30.5, 30.5) (tiles 29..32) below the capture threshold, and a
/// capturer of player 0 standing next to its west wall with a Capture order.
fn farm_scene(d: &Defs, players: usize) -> (World, EntityId, EntityId) {
    let mut w = world(d, players);
    let farm = building(&mut w, d, 1, "farm", v(30.5, 30.5));
    ent_mut(&mut w, farm).hp = 60.0; // 20 % of 300
    let cap = unit(&mut w, d, 0, "heavy_inf", v(28.3, 30.5)); // edge distance 0.7
    set_order(&mut w, cap, Order::Capture { target: farm });
    (w, farm, cap)
}

#[test]
fn capture_completes_after_capture_time() {
    let d = defs();
    let (mut w, farm, cap) = farm_scene(&d, 2);
    let n = secs(&d, d.rules.capture_time);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, farm).owner, 1);
    let (p, s) = ent(&w, farm).b().capture.expect("capture in progress");
    assert_eq!(p, 0);
    assert!((s - (d.rules.capture_time - 0.05)).abs() < 1e-3, "progress {s}");
    assert_eq!(ent(&w, cap).target, None, "capturers do not attack a capturable building");
    assert!(approx(hp(&w, farm), 60.0));

    step(&d, &mut w);
    let f = ent(&w, farm);
    assert_eq!(f.owner, 0);
    assert!(approx(f.hp, 150.0), "captured at 50 % hp, got {}", f.hp);
    assert!(f.b().capture.is_none());
    assert_eq!(ent(&w, cap).u().order, Order::Idle, "capture order completed");
    assert!(count_events(&w, |e| matches!(e, GameEvent::Notice { player: 1, .. })) >= 1);
    assert!(w.territory.dirty);
}

#[test]
fn capture_requires_adjacency_and_ability() {
    let d = defs();
    let (mut w, farm, cap) = farm_scene(&d, 2);
    ent_mut(&mut w, cap).pos = v(26.0, 30.5); // 3 tiles away
    steps(&d, &mut w, secs(&d, 8.0));
    assert_eq!(ent(&w, farm).owner, 1);
    assert!(ent(&w, farm).b().capture.is_none());

    // a unit without Ability::Capture attacks instead
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    set_order(&mut w, _cap, Order::Idle);
    set_stance(&mut w, _cap, Stance::Passive);
    let cav = unit(&mut w, &d, 0, "light_cav", v(32.0, 28.6)); // corner, edge distance 0.4
    set_order(&mut w, cav, Order::Capture { target: farm });
    step(&d, &mut w);
    assert_eq!(ent(&w, cav).target, Some(farm));
    assert!(hp(&w, farm) < 60.0);
}

#[test]
fn defenders_block_capture_but_civilians_do_not() {
    let d = defs();
    // enemy soldier 2.5 tiles from the farm: blocked, progress holds at zero
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    let def = unit(&mut w, &d, 1, "heavy_inf", v(34.0, 30.5));
    set_stance(&mut w, def, Stance::Passive);
    steps(&d, &mut w, secs(&d, 8.0));
    assert_eq!(ent(&w, farm).owner, 1);
    assert!(ent(&w, farm).b().capture.map_or(0.0, |c| c.1) < 1e-3);
    // defender leaves (beyond 6 tiles): capture proceeds
    ent_mut(&mut w, def).pos = v(39.0, 30.5); // edge distance 7.5
    steps(&d, &mut w, secs(&d, d.rules.capture_time));
    assert_eq!(ent(&w, farm).owner, 0);

    // a civilian next to the building does not block
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    let _civ = unit(&mut w, &d, 1, "worker", v(33.0, 30.5));
    steps(&d, &mut w, secs(&d, d.rules.capture_time));
    assert_eq!(ent(&w, farm).owner, 0);

    // a third player's soldier is an enemy of the capturer too
    let (mut w, farm, _cap) = farm_scene(&d, 3);
    let third = unit(&mut w, &d, 2, "heavy_inf", v(30.5, 35.0));
    set_stance(&mut w, third, Stance::Passive);
    steps(&d, &mut w, secs(&d, 8.0));
    assert_eq!(ent(&w, farm).owner, 1);
}

#[test]
fn capturers_attack_until_threshold_then_capture() {
    let d = defs();
    let (mut w, farm, cap) = farm_scene(&d, 2);
    ent_mut(&mut w, farm).hp = 300.0;
    ent_mut(&mut w, cap).pos = v(28.6, 30.5); // edge 0.4: in melee range
    step(&d, &mut w);
    assert_eq!(ent(&w, cap).target, Some(farm));
    assert!(approx(hp(&w, farm), 290.0));
    // 10 dmg/s: below 75 hp after 23 hits (70 hp), then 6 s of capture
    steps(&d, &mut w, secs(&d, 35.0));
    let f = ent(&w, farm);
    assert_eq!(f.owner, 0, "captured, not destroyed");
    assert!(approx(f.hp, 150.0));
}

#[test]
fn wonders_cannot_be_captured() {
    let d = defs();
    let mut w = world(&d, 2);
    let wonder = building(&mut w, &d, 1, "wonder_ziggurat", v(30.5, 30.5)); // tiles 28..33
    ent_mut(&mut w, wonder).hp = 100.0;
    let cap = unit(&mut w, &d, 0, "heavy_inf", v(27.6, 30.5));
    set_order(&mut w, cap, Order::Capture { target: wonder });
    assert!(!combat::can_capture(&d, &w, 0, ent(&w, wonder)));
    steps(&d, &mut w, secs(&d, 7.0));
    assert_eq!(ent(&w, wonder).owner, 1);
    assert!(hp(&w, wonder) < 100.0, "attacked instead");
}

/// Any building that grants wonder points is a wonder for capture purposes,
/// whatever its category.
#[test]
fn buildings_with_wonder_points_cannot_be_captured() {
    let d = defs_with(|d| {
        let b = building_mut(d, "barracks");
        b.category = BuildingCategory::Military;
        b.wonder_points = 3;
    });
    let mut w = world(&d, 2);
    let site = building(&mut w, &d, 1, "barracks", v(30.5, 30.5));
    ent_mut(&mut w, site).hp = 10.0;
    assert!(!combat::can_capture(&d, &w, 0, ent(&w, site)));
}

#[test]
fn capture_in_progress_warns_the_owner() {
    let d = defs();
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    let ua = |w: &World| count_events(w, |e| matches!(e, GameEvent::UnderAttack { player: 1, .. }));
    step(&d, &mut w);
    assert!(ent(&w, farm).b().capture.is_some());
    assert_eq!(ua(&w), 1, "the owner is told even though no damage is dealt");
    steps(&d, &mut w, secs(&d, 3.0));
    assert_eq!(ua(&w), 1, "throttled like damage notices");
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::UnderAttack { player: 0, .. })), 0);
}

#[test]
fn fast_capture_halves_the_time() {
    let d = defs_with(|d| add_power(d, vec![Effect::Special("fast_capture".into())]));
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    let n = secs(&d, d.rules.capture_time / 2.0);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, farm).owner, 1);
    step(&d, &mut w);
    assert_eq!(ent(&w, farm).owner, 0);
}

#[test]
fn extra_capturers_stack_up_to_one_and_a_half() {
    let d = defs();
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    for p in [v(30.5, 28.3), v(30.5, 32.7), v(32.7, 30.5)] {
        let c = unit(&mut w, &d, 0, "heavy_inf", p);
        set_order(&mut w, c, Order::Capture { target: farm });
    }
    // 4 capturers → ×1.5 → capture_time / 1.5
    let n = secs(&d, d.rules.capture_time / 1.5);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, farm).owner, 1);
    step(&d, &mut w);
    assert_eq!(ent(&w, farm).owner, 0);

    // two capturers → ×1.25
    let (mut w, farm, _cap) = farm_scene(&d, 2);
    let c = unit(&mut w, &d, 0, "heavy_inf", v(30.5, 28.3));
    set_order(&mut w, c, Order::Capture { target: farm });
    let n = secs(&d, d.rules.capture_time / 1.25);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, farm).owner, 1);
    step(&d, &mut w);
    assert_eq!(ent(&w, farm).owner, 0);
}

#[test]
fn progress_decays_when_capturers_leave_and_contested_holds() {
    let d = defs();
    let (mut w, farm, cap) = farm_scene(&d, 2);
    steps(&d, &mut w, secs(&d, 3.0));
    ent_mut(&mut w, cap).pos = v(10.0, 10.0);
    steps(&d, &mut w, secs(&d, 1.0));
    let s = ent(&w, farm).b().capture.expect("still partially captured").1;
    assert!((s - 2.0).abs() < 0.06, "decayed to {s}");
    steps(&d, &mut w, secs(&d, 2.5));
    assert!(ent(&w, farm).b().capture.is_none());

    // capturers from two hostile players contest the building: no progress for either.
    // (The rival is a civilian with the ability so it does not count as a blocking defender.)
    let d = defs_with(|d| unit_mut(d, "worker").abilities.push(Ability::Capture));
    let (mut w, farm, _cap) = farm_scene(&d, 3);
    let rival = unit(&mut w, &d, 2, "worker", v(32.7, 30.5));
    set_order(&mut w, rival, Order::Capture { target: farm });
    steps(&d, &mut w, secs(&d, 8.0));
    assert_eq!(ent(&w, farm).owner, 1);
    assert!(ent(&w, farm).b().capture.is_none());
}

#[test]
fn allied_capturers_pool_their_rate() {
    let d = defs();
    let (mut w, farm, cap) = farm_scene(&d, 3);
    w.players[2].team = 0;
    let ally = unit(&mut w, &d, 2, "heavy_inf", v(32.7, 30.5));
    set_order(&mut w, ally, Order::Capture { target: farm });
    let n = secs(&d, d.rules.capture_time / 1.25);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, farm).owner, 1);
    assert_eq!(ent(&w, farm).b().capture.map(|c| c.0), Some(0), "lowest player id is credited");
    step(&d, &mut w);
    assert_eq!(ent(&w, farm).owner, 0);
    assert_eq!(ent(&w, cap).u().order, Order::Idle);
    assert_eq!(ent(&w, ally).u().order, Order::Idle);
}

#[test]
fn city_capture_transfers_linked_buildings_and_updates_players() {
    let d = defs();
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 1, "city", v(30.0, 30.0)); // tiles 28..32
    let second = building(&mut w, &d, 1, "city", v(52.0, 52.0));
    let farm = building(&mut w, &d, 1, "farm", v(30.5, 37.5));
    ent_mut(&mut w, farm).b_mut().city = Some(city);
    let unlinked = building(&mut w, &d, 1, "barracks", v(44.5, 30.5));
    assert_eq!(w.players[1].city_count, 2);
    assert_eq!(w.players[1].capital, Some(city));

    // garrison, queue (research + training) to be cleared
    let g = unit(&mut w, &d, 1, "worker", v(5.0, 5.0));
    garrison(&mut w, g, city);
    let tech = TechId(0);
    w.players[1].researching[tech.idx()] = true;
    let worker_line = d.line_id("worker").unwrap();
    let pop_reserved = d.unit(w.players[1].line_unit(&d, worker_line).unwrap()).pop as u32;
    w.players[1].pop += pop_reserved;
    let pop_before = w.players[1].pop;
    {
        let b = ent_mut(&mut w, city).b_mut();
        b.queue.push_back(ProdItem::Research(tech));
        b.queue.push_back(ProdItem::Train(worker_line));
        b.prod_progress = 3.0;
    }
    ent_mut(&mut w, city).hp = 400.0; // 20 %

    let cap = unit(&mut w, &d, 0, "heavy_inf", v(27.5, 30.0));
    set_order(&mut w, cap, Order::Capture { target: city });
    w.territory.dirty = false;
    steps(&d, &mut w, secs(&d, d.rules.capture_time));

    let c = ent(&w, city);
    assert_eq!(c.owner, 0);
    assert!(approx(c.hp, 1000.0), "hp {}", c.hp);
    assert!(c.b().garrison.is_empty());
    assert!(c.b().queue.is_empty());
    assert_eq!(c.b().prod_progress, 0.0);
    assert!(c.b().is_capital, "first city of the capturer becomes its capital");
    assert_eq!(ent(&w, farm).owner, 0, "linked buildings flip with the city");
    assert_eq!(ent(&w, unlinked).owner, 1);
    assert_eq!(ent(&w, second).owner, 1);

    // garrison ejected, still owned by the defender
    let ge = ent(&w, g);
    assert_eq!(ge.owner, 1);
    assert!(ge.on_map());
    assert!(ge.u().garrisoned_in.is_none());

    // players
    assert_eq!(w.players[1].city_count, 1);
    assert_eq!(w.players[0].city_count, 1);
    assert_eq!(w.players[0].capital, Some(city));
    assert_eq!(w.players[1].capital, Some(second));
    assert!(ent(&w, second).b().is_capital);
    assert_eq!(w.players[0].stats.cities_captured, 1);
    assert!(!w.players[1].researching[tech.idx()]);
    assert_eq!(w.players[1].pop, pop_before - pop_reserved);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::CityCaptured { city: c, from: 1, to: 0 } if *c == city)), 1);
    assert!(w.territory.dirty);
}

/// Regression: when a city and one of its linked buildings complete their captures
/// in the same tick, the city transfer flips the linked building first; the later
/// capture group must not then record progress (and warn the capturer) on what is
/// already the capturer's own building.
#[test]
fn city_and_linked_building_captured_in_the_same_tick() {
    let d = defs();
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 1, "city", v(30.0, 30.0)); // tiles 28..32
    let farm = building(&mut w, &d, 1, "farm", v(30.5, 40.5)); // tiles 29..32 × 39..42
    ent_mut(&mut w, farm).b_mut().city = Some(city);
    ent_mut(&mut w, city).hp = 100.0;
    ent_mut(&mut w, farm).hp = 10.0;
    let cap_city = unit(&mut w, &d, 0, "heavy_inf", v(27.5, 30.0));
    let cap_farm = unit(&mut w, &d, 0, "heavy_inf", v(28.3, 40.5));
    set_order(&mut w, cap_city, Order::Capture { target: city });
    set_order(&mut w, cap_farm, Order::Capture { target: farm });
    let n = secs(&d, d.rules.capture_time);
    steps(&d, &mut w, n - 1);
    assert_eq!(ent(&w, city).owner, 1);
    assert_eq!(ent(&w, farm).owner, 1);
    assert!(ent(&w, farm).b().capture.is_some());
    w.events.clear();

    step(&d, &mut w);
    assert_eq!(ent(&w, city).owner, 0);
    let f = ent(&w, farm);
    assert_eq!(f.owner, 0, "flipped with its city");
    assert!(f.b().capture.is_none(), "no capture progress on an own building: {:?}", f.b().capture);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::UnderAttack { player: 0, .. })), 0);
    assert_eq!(ent(&w, cap_farm).u().order, Order::Idle, "the farm capturer's order is done");
    assert_eq!(w.players[0].stats.cities_captured, 1);
}

#[test]
fn city_above_threshold_is_attacked_and_floors_at_one() {
    let d = defs_with(|d| unit_mut(d, "heavy_inf").attack.as_mut().unwrap().damage = 400.0);
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 1, "city", v(30.0, 30.0));
    let cap = unit(&mut w, &d, 0, "heavy_inf", v(27.6, 30.0));
    set_order(&mut w, cap, Order::Capture { target: city });
    step(&d, &mut w);
    assert_eq!(ent(&w, cap).target, Some(city));
    assert!(approx(hp(&w, city), 1600.0));
    steps(&d, &mut w, secs(&d, 3.0));
    // below threshold after 4 hits (400 hp): from the next tick attacking stops, capturing starts
    assert!(approx(hp(&w, city), 400.0), "hp {}", hp(&w, city));
    step(&d, &mut w);
    assert_eq!(ent(&w, cap).target, None);
    assert!(ent(&w, city).b().capture.is_some());
    steps(&d, &mut w, secs(&d, d.rules.capture_time));
    assert_eq!(ent(&w, city).owner, 0);
}

#[test]
fn transfer_building_marks_mods_and_territory_dirty() {
    let d = defs_with(|d| building_mut(d, "barracks").effects = vec![Effect::PopCap(5)]);
    let mut w = world(&d, 2);
    let b = building(&mut w, &d, 1, "barracks", v(20.5, 20.5));
    w.refresh_mods(&d);
    w.territory.dirty = false;
    assert!(!w.players[0].mods_dirty && !w.players[1].mods_dirty);
    combat::transfer_building(&d, &mut w, b, 0);
    assert_eq!(ent(&w, b).owner, 0);
    assert!(w.players[0].mods_dirty && w.players[1].mods_dirty);
    assert!(w.territory.dirty);
    w.refresh_mods(&d);
    assert_eq!(w.players[0].mods.pop_cap, w.players[1].mods.pop_cap + 5);
}
