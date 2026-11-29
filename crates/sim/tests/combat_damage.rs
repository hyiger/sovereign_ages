//! Combat: damage formula, range and validity checks, attack execution,
//! projectiles, splash, death, loot and notifications.

mod combat_util;
use combat_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

#[test]
fn damage_formula_bonus_armor_and_minimum() {
    let d = defs_with(|d| {
        unit_mut(d, "heavy_inf").attack.as_mut().unwrap().bonus_vs = vec![(ArmorClass::Cavalry, 2.0)];
        unit_mut(d, "light_cav").armor = 0.25;
        unit_mut(d, "scout").armor = 0.9;
    });
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let inf = unit(&mut w, &d, 1, "heavy_inf", v(10.7, 10.0));
    let cav = unit(&mut w, &d, 1, "light_cav", v(11.0, 11.0));
    let scout = unit(&mut w, &d, 1, "scout", v(12.0, 11.0));
    let worker = unit(&mut w, &d, 0, "worker", v(12.0, 12.0));

    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, inf)), 10.0));
    // 10 × 2 (vs cavalry) × (1 − 0.25)
    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, cav)), 15.0));
    // worker: 2 × (1 − 0.9) = 0.2 → minimum 1
    assert!(approx(combat::damage_against(&d, &w, ent(&w, worker), ent(&w, scout)), 1.0));
    // unarmed attackers deal nothing
    assert_eq!(combat::damage_against(&d, &w, ent(&w, scout), ent(&w, a)), 0.0);
}

#[test]
fn damage_respects_modifiers_buffs_and_demolish() {
    let d = defs_with(|d| {
        unit_mut(d, "heavy_inf").abilities.push(Ability::Demolish { pct: 1.0 });
        add_power(d, vec![Effect::UnitStat { units: UnitFilter::Line("heavy_inf".into()), stat: UnitStat::Damage, pct: 0.2 }]);
    });
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "ranged_inf", v(10.7, 10.0));
    let farm = building(&mut w, &d, 1, "farm", v(20.0, 20.0));
    // +20 % damage from the nation power
    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, t)), 12.0));
    // demolish doubles damage against buildings only
    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, farm)), 24.0));
    ent_mut(&mut w, a).u_mut().buffs.push(Buff { damage_pct: 0.5, speed_pct: 0.0, armor_add: 0.0, remaining: 5.0 });
    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, t)), 18.0));
    // armor buff on the target
    ent_mut(&mut w, t).u_mut().buffs.push(Buff { damage_pct: 0.0, speed_pct: 0.0, armor_add: 0.5, remaining: 5.0 });
    assert!(approx(combat::damage_against(&d, &w, ent(&w, a), ent(&w, t)), 9.0));
}

#[test]
fn range_checks_use_edge_distance_and_min_range() {
    let d = defs_with(|d| unit_mut(d, "ranged_inf").attack.as_mut().unwrap().min_range = 2.0);
    let mut w = world(&d, 2);
    // distances are edge to edge: centre distance − both radii (0.35 each)
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let near = unit(&mut w, &d, 1, "heavy_inf", v(10.9, 10.0)); // edge 0.2
    let far = unit(&mut w, &d, 1, "heavy_inf", v(11.5, 10.0)); // edge 0.8
    assert!(combat::in_attack_range(&d, &w, ent(&w, a), ent(&w, near)));
    assert!(!combat::in_attack_range(&d, &w, ent(&w, a), ent(&w, far)));

    let r = unit(&mut w, &d, 0, "ranged_inf", v(30.0, 30.0));
    let too_close = unit(&mut w, &d, 1, "heavy_inf", v(31.5, 30.0)); // 0.8 < min 2
    let ok = unit(&mut w, &d, 1, "heavy_inf", v(34.0, 30.0)); // 3.3
    let out = unit(&mut w, &d, 1, "heavy_inf", v(37.0, 30.0)); // 6.3 > 6
    assert!(!combat::in_attack_range(&d, &w, ent(&w, r), ent(&w, too_close)));
    assert!(combat::in_attack_range(&d, &w, ent(&w, r), ent(&w, ok)));
    assert!(!combat::in_attack_range(&d, &w, ent(&w, r), ent(&w, out)));

    // melee unit next to a building: distance to the footprint edge counts
    let farm = building(&mut w, &d, 1, "farm", v(50.5, 50.5)); // tiles 49..52
    let at_wall = unit(&mut w, &d, 0, "heavy_inf", v(48.6, 50.5));
    assert!(combat::in_attack_range(&d, &w, ent(&w, at_wall), ent(&w, farm)));

    // building range is measured from its footprint edge
    let tower = building(&mut w, &d, 0, "tower", v(20.0, 50.0)); // 2×2, half-extent 1
    let in_r = unit(&mut w, &d, 1, "heavy_inf", v(29.0, 50.0)); // 9 − 0.35 − 1 = 7.65
    let out_r = unit(&mut w, &d, 1, "heavy_inf", v(30.0, 50.0)); // 8.65
    assert!(combat::in_attack_range(&d, &w, ent(&w, tower), ent(&w, in_r)));
    assert!(!combat::in_attack_range(&d, &w, ent(&w, tower), ent(&w, out_r)));
    assert!(approx(combat::attack_distance(&d, &w, ent(&w, tower), ent(&w, in_r)), 7.65));
    assert!(approx(combat::attack_distance(&d, &w, ent(&w, r), ent(&w, ok)), 3.3));
}

/// Regression: range used to be measured from the attacker's centre, so a melee unit
/// whose radius exceeds its range could never reach a unit it was touching.
#[test]
fn large_melee_units_reach_targets_they_touch() {
    let d = defs_with(|d| {
        let c = unit_mut(d, "light_cav");
        c.radius = 0.75; // bigger than its 0.6 melee range
        c.attack.as_mut().unwrap().bonus_vs.clear();
    });
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "light_cav", v(10.0, 10.0));
    // bodies just touching: centre distance = 0.75 + 0.35
    let t = unit(&mut w, &d, 1, "heavy_inf", v(11.1, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    assert!(combat::in_attack_range(&d, &w, ent(&w, a), ent(&w, t)));
    // a gap wider than the melee range is still out of reach
    let gap = unit(&mut w, &d, 1, "heavy_inf", v(10.0, 11.8)); // 1.8 − 1.1 = 0.7 > 0.6
    assert!(!combat::in_attack_range(&d, &w, ent(&w, a), ent(&w, gap)));
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    assert!(approx(hp(&w, t), 91.0), "hp {}", hp(&w, t));
}

#[test]
fn can_attack_validity_rules() {
    let d = defs();
    let mut w = world(&d, 3);
    w.players[2].team = 0; // player 2 is player 0's ally
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let own = unit(&mut w, &d, 0, "heavy_inf", v(11.0, 10.0));
    let ally = unit(&mut w, &d, 2, "heavy_inf", v(12.0, 10.0));
    let enemy = unit(&mut w, &d, 1, "heavy_inf", v(13.0, 10.0));
    let neutral = unit(&mut w, &d, NEUTRAL, "heavy_inf", v(14.0, 10.0));
    let boat = unit(&mut w, &d, 1, "fishing_boat", v(15.0, 10.0));
    let farm = building(&mut w, &d, 1, "farm", v(20.5, 20.5));
    let worker = unit(&mut w, &d, 0, "worker", v(16.0, 10.0));
    let archer = unit(&mut w, &d, 0, "ranged_inf", v(17.0, 10.0));
    let scout = unit(&mut w, &d, 0, "scout", v(18.0, 10.0));
    let c = |w: &World, x: EntityId, y: EntityId| combat::can_attack(&d, w, ent(w, x), ent(w, y));

    assert!(!c(&w, a, own));
    assert!(!c(&w, a, ally));
    assert!(c(&w, a, enemy));
    assert!(!c(&w, a, neutral));
    assert!(!c(&w, a, a));
    // domain: melee land attack cannot hit a boat, the archer (water: true) can
    assert!(!c(&w, a, boat));
    assert!(c(&w, archer, boat));
    // buildings flag
    assert!(c(&w, a, farm));
    assert!(!c(&w, worker, farm));
    // unarmed
    assert!(!c(&w, scout, enemy));
    // garrisoned targets are off the map
    let tower = building(&mut w, &d, 1, "tower", v(40.0, 40.0));
    garrison(&mut w, enemy, tower);
    assert!(!c(&w, a, enemy));
    // dead targets
    w.kill(farm, Some(0));
    assert!(!c(&w, a, farm));
}

#[test]
fn melee_attack_hits_instantly_and_respects_cooldown() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(10.8, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });

    step(&d, &mut w);
    assert!(approx(hp(&w, t), 90.0), "hp {}", hp(&w, t));
    assert_eq!(ent(&w, a).target, Some(t));
    assert!(approx(ent(&w, a).attack_cooldown, 1.0));
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Attack { attacker, fx: AttackFx::Melee, .. } if *attacker == a)), 1);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Hit { target, .. } if *target == t)), 1);
    // facing toward +x
    assert!(ent(&w, a).facing.abs() < 1e-3);

    // cooldown 1 s = 20 ticks: attacks at ticks 1, 21, 41
    steps(&d, &mut w, 19);
    assert!(approx(hp(&w, t), 90.0));
    step(&d, &mut w);
    assert!(approx(hp(&w, t), 80.0), "hp {}", hp(&w, t));
    steps(&d, &mut w, 20);
    assert!(approx(hp(&w, t), 70.0));
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Attack { attacker, .. } if *attacker == a)), 3);
}

#[test]
fn attack_speed_modifier_shortens_cooldown() {
    let d = defs_with(|d| {
        add_power(d, vec![Effect::UnitStat { units: UnitFilter::Line("heavy_inf".into()), stat: UnitStat::AttackSpeed, pct: 1.0 }]);
    });
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "light_cav", v(10.9, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });
    steps(&d, &mut w, 20); // 1 s at 2 attacks/s: ticks 1 and 11
    assert!(approx(hp(&w, t), 100.0), "hp {}", hp(&w, t));
}

#[test]
fn moving_units_do_not_attack() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(10.8, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });
    ent_mut(&mut w, a).u_mut().vel = v(2.0, 0.0);
    steps(&d, &mut w, 10);
    assert!(approx(hp(&w, t), 100.0));
    ent_mut(&mut w, a).u_mut().vel = Vec2::ZERO;
    step(&d, &mut w);
    assert!(approx(hp(&w, t), 90.0));
}

#[test]
fn projectile_travels_then_hits() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "ranged_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(15.0, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });

    step(&d, &mut w);
    assert_eq!(w.projectiles.len(), 1);
    let p = &w.projectiles[0];
    assert_eq!(p.owner, 0);
    assert_eq!(p.target, Some(t));
    assert_eq!(p.fx, AttackFx::Arrow);
    assert!(p.arc > 0.0, "arrows arc");
    assert!(approx(hp(&w, t), 100.0));
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Attack { fx: AttackFx::Arrow, .. })), 1);

    // 5 tiles at 10 t/s: 10 ticks of flight after the spawn tick
    steps(&d, &mut w, 9);
    assert_eq!(w.projectiles.len(), 1);
    assert!(approx(hp(&w, t), 100.0));
    step(&d, &mut w);
    assert!(w.projectiles.is_empty());
    assert!(approx(hp(&w, t), 94.0), "hp {}", hp(&w, t));
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Hit { target, fx: AttackFx::Arrow, .. } if *target == t)), 1);
}

#[test]
fn projectiles_home_on_moving_targets() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "ranged_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(15.0, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    set_order(&mut w, a, Order::Idle);
    set_stance(&mut w, a, Stance::Passive);
    ent_mut(&mut w, t).pos = v(14.0, 13.0);
    steps(&d, &mut w, 20);
    assert!(w.projectiles.is_empty());
    assert!(approx(hp(&w, t), 94.0));
}

#[test]
fn projectile_whose_target_died_hits_nothing() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "ranged_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(15.0, 10.0));
    let bystander = unit(&mut w, &d, 1, "heavy_inf", v(15.4, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_stance(&mut w, bystander, Stance::Passive);
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    set_order(&mut w, a, Order::Idle);
    set_stance(&mut w, a, Stance::Passive);
    w.kill(t, None);
    steps(&d, &mut w, 20);
    assert!(w.projectiles.is_empty());
    assert!(approx(hp(&w, bystander), 100.0));
}

#[test]
fn splash_damage_falls_off_and_spares_allies() {
    let d = defs();
    let mut w = world(&d, 2);
    let s = unit(&mut w, &d, 0, "siege", v(10.0, 10.0));
    let primary = unit(&mut w, &d, 1, "heavy_inf", v(16.0, 10.0));
    let second = unit(&mut w, &d, 1, "heavy_inf", v(17.0, 10.0)); // edge distance 0.65
    let ally = unit(&mut w, &d, 0, "heavy_inf", v(16.0, 11.0));
    let far = unit(&mut w, &d, 1, "heavy_inf", v(20.0, 10.0));
    for id in [primary, second, ally, far] {
        set_stance(&mut w, id, Stance::Passive);
    }
    set_order(&mut w, s, Order::Attack { target: primary });
    steps(&d, &mut w, 30);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Attack { fx: AttackFx::Shell, .. })), 1);
    assert!(w.projectiles.is_empty());
    assert!(approx(hp(&w, primary), 60.0), "primary {}", hp(&w, primary));
    let expected = 100.0 - 40.0 * (1.0 - 0.5 * 0.65 / 2.0);
    assert!((hp(&w, second) - expected).abs() < 0.01, "second {} vs {}", hp(&w, second), expected);
    assert!(approx(hp(&w, ally), 100.0));
    assert!(approx(hp(&w, far), 100.0));
}

#[test]
fn city_hp_never_drops_below_one() {
    let d = defs_with(|d| unit_mut(d, "heavy_inf").attack.as_mut().unwrap().damage = 500.0);
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 1, "city", v(30.0, 30.0)); // tiles 28..32
    let farm = building(&mut w, &d, 1, "farm", v(40.5, 40.5));
    ent_mut(&mut w, city).hp = 5.0;
    let a = unit(&mut w, &d, 0, "heavy_inf", v(27.5, 30.0));
    set_order(&mut w, a, Order::Attack { target: city });
    steps(&d, &mut w, 60);
    assert!(w.entities.alive(city));
    assert!(approx(hp(&w, city), 1.0));
    // other buildings are destroyed at 0 hp
    let b = unit(&mut w, &d, 0, "heavy_inf", v(38.6, 40.5));
    set_order(&mut w, b, Order::Attack { target: farm });
    step(&d, &mut w);
    assert!(!w.entities.contains(farm));
    assert_eq!(w.players[0].stats.buildings_razed, 1);
}

/// Regression: the city hp floor also covered foundations, which cannot be
/// captured either, so an enemy city foundation was indestructible.
#[test]
fn city_foundations_can_be_destroyed() {
    let d = defs();
    let mut w = world(&d, 2);
    let city_bt = bt(&d, "city");
    let origin = Map::footprint_origin(v(30.0, 30.0), d.building(city_bt).footprint);
    let site = w.spawn_building(&d, 1, city_bt, origin, false);
    assert_eq!(w.players[1].city_count, 1);
    assert!(!combat::can_capture(&d, &w, 0, ent(&w, site)), "foundations are not capturable");
    let a = unit(&mut w, &d, 0, "heavy_inf", v(27.5, 30.0));
    set_order(&mut w, a, Order::Attack { target: site });
    step(&d, &mut w);
    assert!(!w.entities.contains(site), "the foundation is razed");
    assert_eq!(w.players[0].stats.buildings_razed, 1);
    assert_eq!(w.players[1].city_count, 0);

    // a half-built foundation is destroyed too, a finished city still floors at 1 hp
    let site = w.spawn_building(&d, 1, city_bt, origin, false);
    ent_mut(&mut w, site).hp = 500.0;
    assert!(!combat::apply_damage(&d, &mut w, site, 499.0, None, Some(0), AttackFx::Melee));
    assert!(combat::apply_damage(&d, &mut w, site, 5.0, None, Some(0), AttackFx::Melee));
    let city = building(&mut w, &d, 1, "city", v(50.0, 50.0));
    assert!(!combat::apply_damage(&d, &mut w, city, 1.0e6, None, Some(0), AttackFx::Melee));
    assert!(approx(hp(&w, city), 1.0));
}

#[test]
fn non_finite_damage_is_ignored() {
    let d = defs();
    let mut w = world(&d, 2);
    let t = unit(&mut w, &d, 1, "heavy_inf", v(10.0, 10.0));
    assert!(!combat::apply_damage(&d, &mut w, t, f32::NAN, None, Some(0), AttackFx::Melee));
    assert!(!combat::apply_damage(&d, &mut w, t, f32::INFINITY, None, Some(0), AttackFx::Melee));
    assert!(!combat::apply_damage(&d, &mut w, t, -5.0, None, Some(0), AttackFx::Melee));
    assert!(approx(hp(&w, t), 100.0));
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Hit { .. })), 0);
}

/// Regression: loot was computed from the base data cost, ignoring the victim
/// owner's cost modifiers (`World::unit_cost`).
#[test]
fn loot_uses_the_victims_modified_cost() {
    let d = defs_with(|d| {
        add_power(
            d,
            vec![
                Effect::Special("loot_on_kill".into()),
                Effect::Loot { pct: 0.5 },
                Effect::CostPct { target: CostTarget::Units(UnitFilter::Line("worker".into())), pct: -0.5 },
            ],
        )
    });
    let mut w = world(&d, 2);
    let worker = tier0(&d, "worker");
    let paid = w.unit_cost(&d, 1, worker);
    assert!(approx(paid.food, 25.0), "worker costs 25 food after the discount");
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "worker", v(10.7, 10.0));
    ent_mut(&mut w, t).hp = 1.0;
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    assert!(!w.entities.contains(t));
    let res = w.players[0].res;
    assert!(approx(res.gold, paid.total() * combat::LOOT_ON_KILL_FRAC), "gold {}", res.gold);
    assert!(approx(res.food, paid.food * 0.5), "food {}", res.food);

    // neutral victims fall back to the base cost (no player modifiers to read)
    let n = unit(&mut w, &d, NEUTRAL, "worker", v(30.0, 30.0));
    let before = w.players[0].res.gold;
    assert!(combat::apply_damage(&d, &mut w, n, 100.0, None, Some(0), AttackFx::Melee));
    let base = d.unit(worker).cost.total();
    assert!(approx(w.players[0].res.gold - before, base * combat::LOOT_ON_KILL_FRAC));
}

#[test]
fn kill_credits_killer_and_cleans_up() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "worker", v(10.7, 10.0));
    let pop_before = w.players[1].pop;
    ent_mut(&mut w, t).hp = 5.0;
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    assert!(!w.entities.contains(t), "removed by cleanup_dead");
    assert_eq!(w.players[1].pop, pop_before - 1);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Died { id, killer: Some(0), was_building: false, .. } if *id == t)), 1);
    assert_eq!(w.players[0].stats.units_killed, 1);
    assert_eq!(w.players[1].stats.units_lost, 1);
    assert_eq!(ent(&w, a).u().kills, 1);
    // dead target: the attack order now acquires automatically, nothing left → no target
    step(&d, &mut w);
    step(&d, &mut w);
    assert_eq!(ent(&w, a).target, None);
}

#[test]
fn loot_from_mods_and_loot_on_kill() {
    let d = defs_with(|d| add_power(d, vec![Effect::Special("loot_on_kill".into()), Effect::Loot { pct: 0.5 }]));
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "worker", v(10.7, 10.0)); // costs 50 food
    ent_mut(&mut w, t).hp = 1.0;
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    let res = w.players[0].res;
    assert!(approx(res.gold, 50.0 * combat::LOOT_ON_KILL_FRAC), "gold {}", res.gold);
    assert!(approx(res.food, 25.0), "food {}", res.food);
    assert!(approx(w.players[1].res.total(), 0.0));
}

#[test]
fn no_loot_without_powers() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "worker", v(10.7, 10.0));
    ent_mut(&mut w, t).hp = 1.0;
    set_order(&mut w, a, Order::Attack { target: t });
    step(&d, &mut w);
    assert!(!w.entities.contains(t));
    assert!(approx(w.players[0].res.total(), 0.0));
}

#[test]
fn under_attack_is_throttled_per_player() {
    let d = defs();
    let mut w = world(&d, 2);
    let t = unit(&mut w, &d, 1, "heavy_inf", v(10.0, 10.0));
    let t2 = unit(&mut w, &d, 1, "heavy_inf", v(30.0, 30.0));
    let ua = |w: &World| count_events(w, |e| matches!(e, GameEvent::UnderAttack { player: 1, .. }));
    combat::apply_damage(&d, &mut w, t, 1.0, None, Some(0), AttackFx::Melee);
    assert_eq!(ua(&w), 1);
    w.time += 5.0;
    combat::apply_damage(&d, &mut w, t2, 1.0, None, Some(0), AttackFx::Melee);
    assert_eq!(ua(&w), 1, "throttled");
    w.time += 10.5;
    combat::apply_damage(&d, &mut w, t, 1.0, None, Some(0), AttackFx::Melee);
    assert_eq!(ua(&w), 2);
}

#[test]
fn damage_resets_combat_timers_for_both_sides() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "ranged_inf", v(10.0, 10.0));
    let t = unit(&mut w, &d, 1, "heavy_inf", v(14.0, 10.0));
    set_stance(&mut w, t, Stance::Passive);
    set_stance(&mut w, a, Stance::Passive);
    steps(&d, &mut w, 3);
    assert!(ent(&w, t).u().since_combat > 0.1);
    ent_mut(&mut w, t).u_mut().since_combat = 10.0;
    combat::apply_damage(&d, &mut w, t, 5.0, Some(a), Some(0), AttackFx::Arrow);
    assert_eq!(ent(&w, t).u().since_combat, 0.0);
    assert_eq!(ent(&w, a).u().since_combat, 0.0);
    // zero/negative damage is ignored
    assert!(!combat::apply_damage(&d, &mut w, t, 0.0, Some(a), Some(0), AttackFx::Arrow));
    assert!(approx(hp(&w, t), 95.0));
}
