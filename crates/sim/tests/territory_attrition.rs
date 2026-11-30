//! Attrition: grace, damage, floor, lethal special, supply immunity, specials, setup flag.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::territory;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap_or_else(|| panic!("line {line}")).idx()][0]
}

fn supply_unit(d: &Defs) -> (UnitTypeId, f32) {
    let ut = line_unit(d, "supply");
    let r = d
        .unit(ut)
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Supply { radius, .. } => Some(*radius),
            _ => None,
        })
        .expect("supply line has a Supply ability");
    (ut, r)
}

/// 64×64 world: P0 owns a city at (32, 32); `n` players on separate teams.
fn arena(d: &Defs, n: usize) -> (World, EntityId) {
    let mut w = World::new_flat(d, 64, 64, n);
    let b = d.building_id("city").unwrap();
    let city = w.spawn_building(d, 0, b, Map::footprint_origin(Vec2::new(32.0, 32.0), d.building(b).footprint), true);
    territory::update(d, &mut w);
    assert_eq!(territory::owner_at_pos(&w, Vec2::new(36.5, 32.5)), 0);
    (w, city)
}

const INSIDE: Vec2 = Vec2::new(36.5, 32.5);
const OUTSIDE: Vec2 = Vec2::new(60.5, 60.5);

fn step(d: &Defs, w: &mut World, n: usize) {
    for _ in 0..n {
        territory::update(d, w);
    }
}

fn hp(w: &World, id: EntityId) -> f32 {
    w.entities.get(id).unwrap().hp
}

fn hostile_time(w: &World, id: EntityId) -> f32 {
    w.entities.get(id).unwrap().u().hostile_time
}

fn ticks(d: &Defs, secs: f32) -> usize {
    (secs * d.rules.ticks_per_second as f32).round() as usize
}

#[test]
fn grace_then_damage_at_rate() {
    let d = defs();
    let (mut w, _) = arena(&d, 2);
    let inf = line_unit(&d, "heavy_inf");
    let u = w.spawn_unit(&d, 1, inf, INSIDE);
    let max = w.max_hp(&d, w.entities.get(u).unwrap());
    let grace = d.rules.attrition_grace;
    let dt = w.dt(&d);

    step(&d, &mut w, ticks(&d, grace) - 2);
    assert_eq!(hp(&w, u), max, "no damage during grace");
    assert!((hostile_time(&w, u) - (grace - 2.0 * dt)).abs() < 1e-3);

    // Run 4 more seconds; damage applies for the ticks after the grace period.
    let extra = 4.0;
    step(&d, &mut w, 2 + ticks(&d, extra));
    let per_sec = d.rules.attrition_frac_per_sec * max;
    let lost = max - hp(&w, u);
    assert!(lost > 0.0);
    assert!((lost - per_sec * extra).abs() <= per_sec * dt * 1.5 + 1e-3, "lost {lost}, expected ~{}", per_sec * extra);
}

#[test]
fn attrition_floor_and_lethal() {
    let d = defs();
    let (mut w, _) = arena(&d, 2);
    let inf = line_unit(&d, "heavy_inf");
    let u = w.spawn_unit(&d, 1, inf, INSIDE);
    let max = w.max_hp(&d, w.entities.get(u).unwrap());
    step(&d, &mut w, ticks(&d, d.rules.attrition_grace) + 2);
    // just above the floor: ends exactly at 10 %
    w.entities.get_mut(u).unwrap().hp = max * 0.1 + 0.01;
    step(&d, &mut w, ticks(&d, 5.0));
    assert!((hp(&w, u) - max * 0.1).abs() < 1e-4);
    assert!(!w.entities.get(u).unwrap().dead);
    // already below the floor (e.g. from combat): attrition does not touch it
    w.entities.get_mut(u).unwrap().hp = max * 0.05;
    step(&d, &mut w, ticks(&d, 2.0));
    assert_eq!(hp(&w, u), max * 0.05);

    // lethal_attrition on the territory owner: attrition kills, credited to the owner
    w.players[0].mods.specials.push("lethal_attrition".into());
    w.drain_events();
    step(&d, &mut w, ticks(&d, 10.0));
    let e = w.entities.get(u).unwrap();
    assert!(e.dead);
    let killed: Vec<_> = w
        .drain_events()
        .into_iter()
        .filter_map(|ev| match ev {
            GameEvent::Died { id, killer, .. } if id == u => Some(killer),
            _ => None,
        })
        .collect();
    assert_eq!(killed, vec![Some(0)]);
    assert_eq!(w.players[0].stats.units_killed, 1);
    assert_eq!(w.players[1].stats.units_lost, 1);
}

#[test]
fn supply_aura_grants_immunity_to_friends_only() {
    let d = defs();
    let (mut w, _) = arena(&d, 3);
    // P2 is P1's ally
    w.players[2].team = w.players[1].team;
    let inf = line_unit(&d, "heavy_inf");
    let (sup, r) = supply_unit(&d);
    let u = w.spawn_unit(&d, 1, inf, INSIDE);
    let max = w.max_hp(&d, w.entities.get(u).unwrap());
    let wagon = w.spawn_unit(&d, 1, sup, INSIDE + Vec2::new(0.0, r * 0.8));
    step(&d, &mut w, ticks(&d, d.rules.attrition_grace + 3.0));
    assert_eq!(hp(&w, u), max, "own supply wagon protects");
    assert!(hostile_time(&w, u) > d.rules.attrition_grace, "grace timer still runs");
    assert_eq!(w.entities.get(wagon).unwrap().hp, w.max_hp(&d, w.entities.get(wagon).unwrap()), "supply wagons are not military");

    // allied wagon also protects
    w.entities.get_mut(wagon).unwrap().owner = 2;
    step(&d, &mut w, ticks(&d, 2.0));
    assert_eq!(hp(&w, u), max, "allied supply wagon protects");

    // enemy (territory owner's) wagon does not
    w.entities.get_mut(wagon).unwrap().owner = 0;
    step(&d, &mut w, ticks(&d, 1.0));
    assert!(hp(&w, u) < max);

    // wagon out of range does not
    let h1 = hp(&w, u);
    {
        let e = w.entities.get_mut(wagon).unwrap();
        e.owner = 1;
        e.pos = INSIDE + Vec2::new(0.0, r + 1.0);
    }
    step(&d, &mut w, ticks(&d, 1.0));
    assert!(hp(&w, u) < h1);

    // a garrisoned wagon projects no aura
    let h2 = hp(&w, u);
    {
        let city = w.entities.iter().find(|e| e.is_building()).unwrap().id;
        let e = w.entities.get_mut(wagon).unwrap();
        e.pos = INSIDE;
        e.u_mut().garrisoned_in = Some(city);
    }
    step(&d, &mut w, ticks(&d, 1.0));
    assert!(hp(&w, u) < h2);
}

#[test]
fn specials_mods_and_setup_flag() {
    let d = defs();
    let inf = line_unit(&d, "heavy_inf");
    let run = |setup: &dyn Fn(&mut World)| -> (f32, f32) {
        let (mut w, _) = arena(&d, 2);
        setup(&mut w);
        let u = w.spawn_unit(&d, 1, inf, INSIDE);
        let max = w.max_hp(&d, w.entities.get(u).unwrap());
        step(&d, &mut w, ticks(&d, d.rules.attrition_grace + 2.0));
        (max - hp(&w, u), hostile_time(&w, u))
    };
    let (base, ht) = run(&|_| {});
    assert!(base > 0.0);
    assert!(ht > d.rules.attrition_grace);

    let (none, _) = run(&|w| w.players[1].mods.specials.push("no_attrition_taken".into()));
    assert_eq!(none, 0.0);

    let (off, ht_off) = run(&|w| w.setup.attrition = false);
    assert_eq!(off, 0.0);
    assert!(ht_off > d.rules.attrition_grace, "hostile time is still tracked when attrition is off");

    let (double, _) = run(&|w| w.players[0].mods.attrition = 2.0);
    assert!((double - 2.0 * base).abs() < 1e-3, "{double} vs {base}");

    let (resisted, _) = run(&|w| {
        w.players[0].mods.attrition = 2.0;
        w.players[1].mods.attrition_resist = 0.5;
    });
    assert!((resisted - base).abs() < 1e-3);

    let (immune, _) = run(&|w| w.players[1].mods.attrition_resist = 1.0);
    assert_eq!(immune, 0.0);
}

#[test]
fn only_hostile_military_land_units_are_affected() {
    let d = defs();
    let (mut w, city) = arena(&d, 3);
    w.players[2].team = w.players[0].team; // P2 allied with the territory owner
    let inf = line_unit(&d, "heavy_inf");
    let worker = w.spawn_unit(&d, 1, line_unit(&d, "worker"), INSIDE);
    let scout = w.spawn_unit(&d, 1, line_unit(&d, "scout"), INSIDE);
    let ship = w.spawn_unit(&d, 1, line_unit(&d, "light_ship"), INSIDE);
    let own = w.spawn_unit(&d, 0, inf, INSIDE);
    let ally = w.spawn_unit(&d, 2, inf, INSIDE);
    let garrisoned = w.spawn_unit(&d, 1, inf, INSIDE);
    w.entities.get_mut(garrisoned).unwrap().u_mut().garrisoned_in = Some(city);
    let embarked = w.spawn_unit(&d, 1, inf, INSIDE);
    w.entities.get_mut(embarked).unwrap().u_mut().embarked = true;
    let outside = w.spawn_unit(&d, 1, inf, OUTSIDE);
    let victim = w.spawn_unit(&d, 1, inf, INSIDE);
    step(&d, &mut w, ticks(&d, d.rules.attrition_grace + 2.0));
    for id in [worker, scout, ship, own, ally, garrisoned, embarked, outside] {
        let e = w.entities.get(id).unwrap();
        assert_eq!(e.hp, w.max_hp(&d, e), "{:?} should be untouched", d.unit(e.unit_type().unwrap()).id);
        assert_eq!(e.u().hostile_time, 0.0);
    }
    assert!(hp(&w, victim) < w.max_hp(&d, w.entities.get(victim).unwrap()));

    // Leaving hostile territory resets the grace timer.
    assert!(hostile_time(&w, victim) > 0.0);
    w.entities.get_mut(victim).unwrap().pos = OUTSIDE;
    step(&d, &mut w, 1);
    assert_eq!(hostile_time(&w, victim), 0.0);
    // Re-entering starts a fresh grace period.
    let h = hp(&w, victim);
    w.entities.get_mut(victim).unwrap().pos = INSIDE;
    step(&d, &mut w, ticks(&d, d.rules.attrition_grace) - 2);
    assert_eq!(hp(&w, victim), h);
}

#[test]
fn attrition_is_deterministic_in_full_game() {
    let d = defs();
    let mk = || {
        let mut g = sovereign_sim::game::quick_game(d.clone(), 11);
        // march a squad of P1 infantry into P0's capital territory
        let cap = g.world.players[0].capital.unwrap();
        let p = g.world.entities.get(cap).unwrap().pos;
        let inf = line_unit(&d, "heavy_inf");
        for i in 0..6 {
            g.world.spawn_unit(&d, 1, inf, p + Vec2::new(5.0 + i as f32 * 0.7, 0.5));
        }
        g.run_ticks(200);
        let hurt = g
            .world
            .entities
            .iter()
            .filter(|e| e.owner == 1 && e.unit_type() == Some(inf))
            .filter(|e| e.u().hostile_time > 0.0 && e.hp < g.world.max_hp(&d, e))
            .count();
        assert!(hurt > 0, "invaders inside enemy borders suffer attrition");
        g
    };
    let (a, b) = (mk(), mk());
    let ha: Vec<(f32, f32)> = a.world.entities.iter().filter(|e| e.is_unit()).map(|e| (e.hp, e.u().hostile_time)).collect();
    let hb: Vec<(f32, f32)> = b.world.entities.iter().filter(|e| e.is_unit()).map(|e| (e.hp, e.u().hostile_time)).collect();
    assert_eq!(ha, hb);
}
