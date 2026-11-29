//! Combat: automatic target acquisition (priorities, stances, orders,
//! hysteresis), armed buildings and attack effect selection.

mod combat_util;
use combat_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// Spawn a passive enemy (so it does not fight back and change the scene).
fn dummy(w: &mut World, d: &Defs, owner: PlayerId, line: &str, pos: Vec2) -> EntityId {
    let id = unit(w, d, owner, line, pos);
    if ent(w, id).is_unit() {
        set_stance(w, id, Stance::Passive);
    }
    id
}

fn target_of(w: &World, id: EntityId) -> Option<EntityId> {
    ent(w, id).target
}

#[test]
fn military_preferred_over_closer_civilians() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let _worker = dummy(&mut w, &d, 1, "worker", v(12.0, 10.0));
    let soldier = dummy(&mut w, &d, 1, "heavy_inf", v(16.0, 10.0));
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(soldier));
}

#[test]
fn priority_tiers_then_distance() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let worker = dummy(&mut w, &d, 1, "worker", v(11.0, 10.0));
    let scout = dummy(&mut w, &d, 1, "scout", v(10.0, 13.0));
    let farm = building(&mut w, &d, 1, "farm", v(10.5, 6.5)); // edge ≈ 2
    let tower = building(&mut w, &d, 1, "tower", v(15.0, 10.0)); // armed, edge 4
    ent_mut(&mut w, tower).b_mut().constructed = true;
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(tower), "armed buildings before other buildings");
    w.kill(tower, None);
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(farm), "buildings before support/civilians");
    w.kill(farm, None);
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(scout), "support before civilians");
    w.kill(scout, None);
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(worker));

    // same tier: nearest wins
    let far = dummy(&mut w, &d, 1, "heavy_inf", v(16.0, 10.0));
    let near = dummy(&mut w, &d, 1, "heavy_inf", v(13.0, 10.0));
    steps(&d, &mut w, 8);
    assert_eq!(target_of(&w, a), Some(near));
    let _ = far;
}

#[test]
fn stances_limit_acquisition_radius() {
    let d = defs();
    for (stance, dist, expect) in [
        (Stance::Aggressive, 7.0, true), // sight 8
        (Stance::Aggressive, 9.0, false),
        (Stance::Defensive, 3.5, true), // range 0.6 + 3
        (Stance::Defensive, 5.0, false),
        (Stance::StandGround, 0.8, true), // range 0.6
        (Stance::StandGround, 2.0, false),
        (Stance::Passive, 0.8, false),
    ] {
        let mut w = world(&d, 2);
        let a = unit(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
        set_stance(&mut w, a, stance);
        let e = dummy(&mut w, &d, 1, "heavy_inf", v(20.0 + dist, 20.0));
        steps(&d, &mut w, 2);
        assert_eq!(target_of(&w, a) == Some(e), expect, "{stance:?} at {dist}");
    }
}

#[test]
fn never_targets_allies_or_neutrals() {
    let d = defs();
    let mut w = world(&d, 2);
    w.players[1].team = 0;
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let _ally = dummy(&mut w, &d, 1, "heavy_inf", v(11.0, 10.0));
    let _neutral = dummy(&mut w, &d, NEUTRAL, "heavy_inf", v(10.0, 11.0));
    let _ally_tower = building(&mut w, &d, 1, "tower", v(14.0, 14.0));
    steps(&d, &mut w, 4);
    assert_eq!(target_of(&w, a), None);
    assert!(w.events.iter().all(|e| !matches!(e, GameEvent::Attack { .. })));
}

#[test]
fn orders_gate_auto_acquisition() {
    let d = defs();
    let cases: Vec<(Order, bool)> = vec![
        (Order::Idle, true),
        (Order::Move { target: Vec2::new(40.0, 40.0), attack_move: true }, true),
        (Order::Patrol { a: Vec2::new(20.0, 20.0), b: Vec2::new(40.0, 20.0), to_b: true }, true),
        (Order::Move { target: Vec2::new(40.0, 40.0), attack_move: false }, false),
        (Order::Follow { target: EntityId::INVALID }, false),
    ];
    for (order, expect) in cases {
        let mut w = world(&d, 2);
        let a = unit(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
        let e = dummy(&mut w, &d, 1, "heavy_inf", v(24.0, 20.0));
        set_order(&mut w, a, order.clone());
        steps(&d, &mut w, 2);
        assert_eq!(target_of(&w, a) == Some(e), expect, "{order:?}");
    }
}

#[test]
fn attack_order_targets_even_beyond_sight_and_falls_back_when_target_dies() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let far = dummy(&mut w, &d, 1, "heavy_inf", v(50.0, 50.0));
    set_order(&mut w, a, Order::Attack { target: far });
    step(&d, &mut w);
    assert_eq!(target_of(&w, a), Some(far));
    // ordered target dies: auto-acquire something nearby
    let near = dummy(&mut w, &d, 1, "worker", v(13.0, 10.0));
    w.kill(far, None);
    steps(&d, &mut w, 3);
    assert_eq!(target_of(&w, a), Some(near));
    // attack order on an ally is not executed
    let mut w = world(&d, 3);
    w.players[2].team = 0;
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let ally = dummy(&mut w, &d, 2, "heavy_inf", v(10.8, 10.0));
    set_order(&mut w, a, Order::Attack { target: ally });
    steps(&d, &mut w, 3);
    assert_eq!(target_of(&w, a), None);
    assert!(approx(hp(&w, ally), 100.0));
}

#[test]
fn keeps_current_target_unless_higher_priority_appears() {
    let d = defs();
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let first = dummy(&mut w, &d, 1, "heavy_inf", v(15.0, 10.0));
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(first));
    // a nearer enemy of the same tier does not steal the target
    let _closer = dummy(&mut w, &d, 1, "heavy_inf", v(12.0, 10.0));
    steps(&d, &mut w, 20);
    assert_eq!(target_of(&w, a), Some(first));

    // currently on a civilian: switches when a soldier shows up
    let mut w = world(&d, 2);
    let a = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    let worker = dummy(&mut w, &d, 1, "worker", v(12.0, 10.0));
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), Some(worker));
    let soldier = dummy(&mut w, &d, 1, "heavy_inf", v(16.0, 10.0));
    steps(&d, &mut w, 8);
    assert_eq!(target_of(&w, a), Some(soldier));

    // target that leaves sight (+ margin) is dropped
    ent_mut(&mut w, soldier).pos = v(40.0, 40.0);
    ent_mut(&mut w, worker).pos = v(40.0, 45.0);
    steps(&d, &mut w, 2);
    assert_eq!(target_of(&w, a), None);
}

#[test]
fn armed_buildings_acquire_within_range_and_fire_volleys() {
    let d = defs();
    let mut w = world(&d, 2);
    let tower = building(&mut w, &d, 0, "tower", v(20.0, 20.0));
    let _out = dummy(&mut w, &d, 1, "heavy_inf", v(31.0, 20.0)); // 11 − 0.35 − 1 > 8
    step(&d, &mut w);
    assert_eq!(ent(&w, tower).target, None);
    let e = dummy(&mut w, &d, 1, "heavy_inf", v(26.0, 20.0));
    step(&d, &mut w);
    assert_eq!(ent(&w, tower).target, Some(e));
    assert_eq!(w.projectiles.len(), 1);
    assert_eq!(w.projectiles[0].fx, AttackFx::Arrow);

    // city with 7 garrisoned units: 1 + 7 capped at 5 projectiles
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 0, "city", v(20.0, 20.0));
    for i in 0..7 {
        let g = unit(&mut w, &d, 0, "worker", v(10.0 + i as f32, 40.0));
        garrison(&mut w, g, city);
    }
    let _e = dummy(&mut w, &d, 1, "heavy_inf", v(26.0, 20.0));
    step(&d, &mut w);
    assert_eq!(w.projectiles.len(), combat::MAX_VOLLEY);
    assert_eq!(count_events(&w, |e| matches!(e, GameEvent::Attack { attacker, .. } if *attacker == city)), 1);
    steps(&d, &mut w, 20);
    // all five arrows landed: 5 × 6 damage
    assert!(approx(hp(&w, _e), 70.0), "hp {}", hp(&w, _e));

    // two garrisoned → three projectiles
    let mut w = world(&d, 2);
    let tower = building(&mut w, &d, 0, "tower", v(20.0, 20.0));
    for i in 0..2 {
        let g = unit(&mut w, &d, 0, "worker", v(10.0 + i as f32, 40.0));
        garrison(&mut w, g, tower);
    }
    let _e = dummy(&mut w, &d, 1, "heavy_inf", v(24.0, 20.0));
    step(&d, &mut w);
    assert_eq!(w.projectiles.len(), 3);
}

#[test]
fn foundations_do_not_shoot() {
    let d = defs();
    let mut w = world(&d, 2);
    let b = bt(&d, "tower");
    let tower = w.spawn_building(&d, 0, b, IVec2::new(19, 19), false);
    let _e = dummy(&mut w, &d, 1, "heavy_inf", v(24.0, 20.0));
    steps(&d, &mut w, 5);
    assert_eq!(ent(&w, tower).target, None);
    assert!(w.projectiles.is_empty());
}

#[test]
fn garrisoned_and_passive_units_do_not_attack() {
    let d = defs();
    let mut w = world(&d, 2);
    let city = building(&mut w, &d, 0, "city", v(40.0, 40.0));
    let g = unit(&mut w, &d, 0, "heavy_inf", v(10.0, 10.0));
    garrison(&mut w, g, city);
    let worker = unit(&mut w, &d, 0, "worker", v(12.0, 12.0)); // civilians default to passive
    let _e = dummy(&mut w, &d, 1, "heavy_inf", v(12.5, 12.0));
    steps(&d, &mut w, 4);
    assert_eq!(ent(&w, g).target, None);
    assert_eq!(ent(&w, worker).target, None);
    assert!(approx(hp(&w, _e), 100.0));
}

#[test]
fn attack_fx_follows_class_and_model() {
    let check = |line: &str, f: &dyn Fn(&mut UnitDef), expect: AttackFx| {
        let d = defs_with(|d| f(unit_mut(d, line)));
        let mut w = world(&d, 1);
        let id = unit(&mut w, &d, 0, line, v(5.0, 5.0));
        assert_eq!(combat::attack_fx(&d, &w, ent(&w, id)), expect, "{line}");
    };
    check("heavy_inf", &|_| {}, AttackFx::Melee);
    check("ranged_inf", &|_| {}, AttackFx::Arrow);
    check("ranged_inf", &|u| u.model = "crossbow".into(), AttackFx::Arrow);
    check("ranged_inf", &|u| u.model = "musket".into(), AttackFx::Bullet);
    check("ranged_inf", &|u| u.model = "rifle_infantry".into(), AttackFx::Bullet);
    check("ranged_inf", &|u| u.model = "mg_team".into(), AttackFx::Bullet);
    check("ranged_inf", &|u| u.model = "rocket_team".into(), AttackFx::Rocket);
    // inflected model keys (regression: only bare tokens such as "musket" matched)
    check("ranged_inf", &|u| u.model = "crossbowman".into(), AttackFx::Arrow);
    check(
        "ranged_inf",
        &|u| {
            u.model = "musketeer".into();
            u.era = 3; // before the generic gunpowder fallback
        },
        AttackFx::Bullet,
    );
    check("ranged_inf", &|u| u.model = "rifleman".into(), AttackFx::Bullet);
    check("ranged_inf", &|u| u.model = "machine_gunner".into(), AttackFx::Bullet);
    check(
        "ranged_inf",
        &|u| {
            u.model = "longbowman".into();
            u.era = 5; // the model wins over the era fallback
        },
        AttackFx::Arrow,
    );
    check(
        "ranged_inf",
        &|u| {
            u.model = "trooper".into();
            u.era = 5;
        },
        AttackFx::Bullet,
    );
    check("siege", &|_| {}, AttackFx::Shell);
    check(
        "siege",
        &|u| {
            u.class = UnitClass::Artillery;
            u.model = "howitzer".into();
        },
        AttackFx::Shell,
    );
    check(
        "ranged_inf",
        &|u| {
            u.class = UnitClass::LightShip;
            u.model = "frigate".into();
        },
        AttackFx::Shell,
    );
    check(
        "ranged_inf",
        &|u| {
            u.class = UnitClass::Bomber;
            u.model = "bomber".into();
        },
        AttackFx::Bomb,
    );
    check(
        "ranged_inf",
        &|u| {
            u.class = UnitClass::Submarine;
            u.model = "sub".into();
        },
        AttackFx::Torpedo,
    );
    // a ram is siege but strikes in melee
    check(
        "siege",
        &|u| {
            let a = u.attack.as_mut().unwrap();
            a.projectile_speed = 0.0;
            a.range = 0.8;
            u.model = "ram".into();
        },
        AttackFx::Melee,
    );

    // buildings: arrows before the gunpowder era, bullets after
    let d = defs();
    let mut w = world(&d, 1);
    let tower = building(&mut w, &d, 0, "tower", v(20.0, 20.0));
    assert_eq!(combat::attack_fx(&d, &w, ent(&w, tower)), AttackFx::Arrow);
    w.players[0].era = 5;
    assert_eq!(combat::attack_fx(&d, &w, ent(&w, tower)), AttackFx::Bullet);
}
