//! Scripted playthroughs: siege and capture, elimination and victory, territory
//! and attrition, fog of war, spies, sabotage, stealth and detection.
//! Player 0 is driven with `Command`s only; the opponent only acts where a test
//! scripts it explicitly (building a farm and barracks, training a unit).

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{combat, fog, territory, victory};

fn workers_of(p: &Pilot, player: PlayerId, n: usize) -> Vec<EntityId> {
    p.units_of(player, "worker").into_iter().take(n).collect()
}

/// Build `id` for `player` near its capital and wait until it stands.
fn build_for(p: &mut Pilot, player: PlayerId, id: &str, n: usize) -> EntityId {
    let c = p.pos(p.capital_of(player));
    let o = p.find_site_for(player, id, c, 22, |_, _| true).unwrap_or_else(|| panic!("P{player}: no site for {id}"));
    let bt = p.bt(id);
    p.cmd_as(player, Command::Build { units: workers_of(p, player, n), building: bt, origin: o, queue: false });
    let b = p.w().building_at(o).expect("foundation placed");
    p.wait_built(b, 240.0);
    b
}

/// A walkable point `dist` tiles from `from` on the way to `to`.
fn toward(p: &Pilot, from: Vec2, to: Vec2, dist: f32) -> Vec2 {
    walkable_near(p.w(), from + (to - from).normalize() * dist)
}

#[test]
fn siege_reduces_a_city_infantry_capture_it_and_win() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 51, StartResources::Deathmatch));
    let d = p.d();
    // the opponent has a farm and a barracks tied to its only city
    let efarm = build_for(&mut p, 1, "farm", 2);
    let ebarracks = build_for(&mut p, 1, "barracks", 3);
    let ecity = p.capital_of(1);
    assert_eq!(p.e(efarm).b().city, Some(ecity));
    assert_eq!(p.e(ebarracks).b().city, Some(ecity));

    p.advance_to(1);
    let workshop = build_for(&mut p, 0, "workshop", 4);
    let barracks = build_for(&mut p, 0, "barracks", 4);
    let rams = p.train_wait(workshop, "siege", 4, 200.0);
    let raiders = p.train_wait(barracks, "light_inf", 5, 200.0);
    assert!(rams.iter().all(|r| d.unit(p.e(*r).unit_type().unwrap()).class == UnitClass::Siege));

    // march to a staging point outside the city's arrows
    let my_city = p.pos(p.capital());
    let ep = p.pos(ecity);
    let stage = toward(&p, ep, my_city, 16.0);
    let mut army = rams.clone();
    army.extend(&raiders);
    let ok = p.move_wait(army.clone(), stage, 6.0, 240.0);
    assert!(ok, "army did not reach the staging point");

    // rams batter the city down below the capture threshold
    let max = p.w().max_hp(&d, p.e(ecity));
    p.cmd(Command::Attack { units: rams.clone(), target: ecity, queue: false });
    let ok = p.run_until(240.0, |p| p.e(ecity).hp < d.rules.capture_hp_frac * max);
    assert!(ok, "rams did not reduce the city: hp {} / {max}", p.e(ecity).hp);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::UnderAttack { player: 1, .. })), "owner warned");
    // cities are never destroyed by damage
    p.run(20.0);
    assert!(p.alive(ecity) && p.e(ecity).hp >= 1.0, "city hp {}", p.e(ecity).hp);
    p.cmd(Command::Stop { units: rams.clone() });

    // infantry capture it
    p.cmd(Command::Capture { units: raiders.clone(), target: ecity });
    let ok = p.run_until(90.0, |p| p.e(ecity).owner == 0);
    assert!(ok, "capture did not complete (progress {:?}, hp {})", p.e(ecity).b().capture, p.e(ecity).hp);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::CityCaptured { city, from: 1, to: 0 } if *city == ecity)));
    let max0 = p.w().max_hp(&d, p.e(ecity));
    assert!((p.e(ecity).hp - 0.5 * max0).abs() < max0 * 0.05, "captured city at 50 % hp: {}", p.e(ecity).hp);
    // its buildings flip with it
    assert_eq!(p.e(efarm).owner, 0, "farm flipped");
    assert_eq!(p.e(ebarracks).owner, 0, "barracks flipped");
    assert_eq!(p.p().city_count, 2);
    assert_eq!(p.pl(1).city_count, 0);
    assert!(raiders.iter().all(|r| !p.alive(*r) || !matches!(p.e(*r).u().order, Order::Capture { .. })), "capture orders done");
    // the captured buildings work for the new owner
    let lines = sovereign_sim::systems::production::trainable_lines(&d, p.w(), 0, ebarracks);
    assert!(!lines.is_empty(), "captured barracks trains for its new owner");
    p.run(2.0);
    assert_eq!(p.owner_at(ep), 0, "borders follow the captured city");

    // without a city the opponent is eliminated after the grace period; we win
    let ok = p.run_until(victory::NO_CITY_GRACE + 5.0, |p| p.g.is_over());
    assert!(ok, "match did not end (P1 alive {}, no-city time {})", p.pl(1).alive, p.pl(1).no_city_time);
    assert!(!p.pl(1).alive);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::PlayerEliminated { player: 1 })));
    let o = p.w().outcome.clone().unwrap();
    assert_eq!(o.winning_team, Some(0));
    assert_eq!(o.reason, victory::REASON_CONQUEST);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::MatchOver { winning_team: Some(0) })));
    assert_eq!(p.w().owned(1).count(), 0, "eliminated player's entities are gone");
    // the finished match no longer advances
    let t = p.w().tick;
    p.step();
    assert_eq!(p.w().tick, t);
}

#[test]
fn territory_and_attrition() {
    let mut p = Pilot::new(setup(MapKind::Steppe, MapSize::Small, 52, StartResources::Deathmatch));
    let d = p.d();
    p.advance_to(1);
    let barracks = build_for(&mut p, 0, "barracks", 4);
    let workshop = build_for(&mut p, 0, "workshop", 4);
    let spear = p.train_wait(barracks, "heavy_inf", 1, 60.0)[0];
    let wagon = p.train_wait(workshop, "supply", 1, 60.0)[0];
    // own territory: no attrition
    assert_eq!(p.owner_at(p.pos(spear)), 0);
    p.run(10.0);
    assert_eq!(p.e(spear).u().hostile_time, 0.0);

    // a spot inside the enemy's borders but out of its city's arrows
    let ecity = p.capital_of(1);
    let ep = p.pos(ecity);
    let home = p.pos(p.capital());
    let city_range = combat::attack_range(&d, p.w(), p.e(ecity));
    // city arrows reach units whose centre is within range + half footprint + unit radius
    let reach = city_range + p.w().radius(&d, p.e(ecity)) + p.w().radius(&d, p.e(spear)) + 1.0;
    let mut spot = None;
    for k in 0..60 {
        let dist = 9.0 + k as f32 * 0.1;
        let q = toward(&p, ep, home, dist);
        if territory::owner_at_pos(p.w(), q) == 1 && q.distance(ep) > reach {
            spot = Some(q);
            break;
        }
    }
    let spot = spot.expect("enemy-territory spot out of range");
    p.cmd(Command::SetStance { units: vec![spear], stance: Stance::StandGround });
    let ok = p.move_wait(vec![spear], spot, 1.5, 120.0);
    assert!(ok, "spearman did not reach {spot}");
    let max = p.w().max_hp(&d, p.e(spear));
    let hp0 = p.e(spear).hp;
    // grace period, then max_hp × frac × enemy attrition per second
    p.run(d.rules.attrition_grace - 0.5);
    assert!(p.e(spear).hp >= hp0 - 0.01, "no attrition during the grace period");
    p.run(1.0);
    let h1 = p.e(spear).hp;
    p.run(10.0);
    let lost = h1 - p.e(spear).hp;
    let rate = d.rules.attrition_frac_per_sec * max * p.pl(1).mods.attrition * (1.0 - p.p().mods.attrition_resist);
    assert!((lost - rate * 10.0).abs() < rate * 0.6, "lost {lost:.2} in 10 s, expected {:.2}", rate * 10.0);
    // a worker in the same place is not attrited (civilians are exempt)
    let worker = workers_of(&p, 0, 1)[0];
    p.move_wait(vec![worker], spot + Vec2::new(0.8, 0.0), 2.0, 120.0);
    let wh = p.e(worker).hp;
    p.run(10.0);
    assert_eq!(p.e(worker).hp, wh, "civilians take no attrition");
    p.cmd(Command::Move { units: vec![worker], target: home, queue: false, attack_move: false });

    // attrition never kills (no lethal_attrition): it stops at 10 %
    let ok = p.run_until(400.0, |p| p.e(spear).hp <= 0.1 * max + 0.05);
    assert!(ok, "attrition floor not reached: {}", p.e(spear).hp);
    p.run(20.0);
    assert!(p.alive(spear) && p.e(spear).hp >= 0.1 * max - 0.05, "attrition killed / went below the floor: {}", p.e(spear).hp);

    // a supply wagon alongside stops attrition and heals
    p.move_wait(vec![wagon], spot + Vec2::new(-1.0, 0.0), 2.0, 150.0);
    let hs = p.e(spear).hp;
    p.run(10.0);
    assert!(p.e(spear).hp > hs + 1.0, "supply heals and blocks attrition: {hs} -> {}", p.e(spear).hp);
    assert!(p.alive(wagon) && p.e(wagon).hp >= p.w().max_hp(&d, p.e(wagon)) - 0.01, "support units take no attrition");
}

#[test]
fn fog_hides_the_enemy_until_scouted() {
    let mut p = Pilot::new(setup(MapKind::Highlands, MapSize::Small, 53, StartResources::Standard));
    let d = p.d();
    let ecity = p.capital_of(1);
    let ep = p.pos(ecity);
    let home = p.pos(p.capital());
    let enemy_units: Vec<EntityId> = p.w().owned(1).filter(|e| e.is_unit()).map(|e| e.id).collect();
    assert!(!fog::is_entity_visible(&d, p.w(), 0, p.e(ecity)), "enemy city hidden at the start");
    assert!(!p.w().fog.explored_pos(0, ep), "enemy start unexplored");
    assert!(enemy_units.iter().all(|u| !fog::is_entity_visible(&d, p.w(), 0, p.e(*u))));
    let explored0 = fog::explored_frac(p.w(), 0);

    let scout = p.my_units("scout")[0];
    let look = toward(&p, ep, home, 9.0);
    let ok = p.move_wait(vec![scout], look, 2.0, 200.0);
    assert!(ok, "scout did not get there");
    p.run(1.0);
    assert!(fog::is_entity_visible(&d, p.w(), 0, p.e(ecity)), "city visible while scouted");
    assert!(p.w().fog.visible_pos(0, ep));
    assert!(fog::explored_frac(p.w(), 0) > explored0, "exploring reveals tiles");
    let seen_units = enemy_units.iter().filter(|u| fog::is_entity_visible(&d, p.w(), 0, p.e(**u))).count();
    assert!(seen_units > 0, "the enemy's workers are seen");

    // after the scout leaves the area stays explored but hidden
    p.move_wait(vec![scout], home, 6.0, 200.0);
    p.run(1.0);
    assert!(p.w().fog.explored_pos(0, ep), "stays explored");
    assert!(!p.w().fog.visible_pos(0, ep), "no longer visible");
    assert!(!fog::is_entity_visible(&d, p.w(), 0, p.e(ecity)));
    // an unseen enemy cannot be auto-targeted
    let mine = p.w().owned(0).find(|e| e.is_building()).unwrap().id;
    assert!(!combat::can_attack(&d, p.w(), p.e(mine), p.e(ecity)));
}

#[test]
fn spy_sabotage_stealth_and_detection() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 54, StartResources::Deathmatch));
    let d = p.d();
    // the opponent builds barracks and queues infantry
    let eb = build_for(&mut p, 1, "barracks", 3);
    let heavy = p.line("heavy_inf");
    p.cmd_as(1, Command::Train { building: eb, line: heavy, count: 5 });
    // its scout (a detector) goes exploring far away for now
    let escout = p.units_of(1, "scout")[0];
    let corner = walkable_near(p.w(), Vec2::new(p.w().map.w as f32 - 12.0, 12.0));
    p.cmd_as(1, Command::Move { units: vec![escout], target: corner, queue: false, attack_move: false });

    p.advance_to(3);
    let capitol = build_for(&mut p, 0, "capitol", 5);
    let spy = p.train_wait(capitol, "spy", 1, 120.0)[0];
    let sab = d.unit(p.e(spy).unit_type().unwrap()).abilities.iter().position(|a| matches!(a, Ability::Sabotage { .. })).expect("spy sabotage");

    // the spy walks into the enemy base unseen
    let bp = p.pos(eb);
    let home = p.pos(p.capital());
    let near = toward(&p, bp, home, 3.5);
    p.cmd(Command::Move { units: vec![spy], target: near, queue: false, attack_move: false });
    let mut seen = false;
    let ok = p.run_until(300.0, |p| {
        let e = p.e(spy);
        if p.w().fog.visible_pos(1, e.pos) && fog::is_entity_visible(&d, p.w(), 1, e) {
            seen = true;
        }
        e.pos.distance(near) < 1.5
    });
    assert!(ok, "spy did not reach the barracks");
    assert!(p.w().fog.visible_pos(1, p.pos(spy)), "the spy stands where the enemy can see");
    assert!(!seen, "the enemy saw the spy without a detector");
    let ecity = p.capital_of(1);
    assert_ne!(p.e(ecity).target, Some(spy), "the city does not shoot a hidden spy");
    assert!(p.e(spy).hp >= p.w().max_hp(&d, p.e(spy)) - 0.01);

    // sabotage halts the barracks' production (the enemy queues a fresh batch)
    p.cmd_as(1, Command::Train { building: eb, line: heavy, count: 5 });
    p.run(3.0);
    let prog0 = p.e(eb).b().prod_progress;
    let queued = p.e(eb).b().queue.len();
    assert!(queued > 0, "enemy is training");
    p.cmd(Command::UseAbility { units: vec![spy], ability: sab, target: Some(bp) });
    let dis = p.e(eb).b().disabled;
    assert!(dis > 25.0, "barracks disabled for the sabotage duration ({dis})");
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::Notice { player: 1, .. })), "victim notified");
    let trained1 = p.units_of(1, "heavy_inf").len();
    p.run(20.0);
    assert_eq!(p.units_of(1, "heavy_inf").len(), trained1, "no units while sabotaged");
    assert!(p.e(eb).b().prod_progress <= prog0 + 0.06, "production frozen: {prog0} -> {}", p.e(eb).b().prod_progress);
    assert!(p.e(spy).u().ability_cooldown > 0.0, "sabotage on cooldown");
    let ok = p.run_until(20.0, |p| p.e(eb).b().disabled <= 0.0);
    assert!(ok);
    p.run(5.0);
    assert!(p.e(eb).b().prod_progress > 0.5 || p.units_of(1, "heavy_inf").len() > trained1, "production resumes");

    // an enemy scout (detector) next to the spy reveals it
    let spos = p.pos(spy);
    p.cmd_as(1, Command::Move { units: vec![escout], target: walkable_near(p.w(), spos + Vec2::new(2.0, 0.0)), queue: false, attack_move: false });
    let ok = p.run_until(120.0, |p| fog::is_entity_visible(&d, p.w(), 1, p.e(spy)));
    assert!(ok, "detector did not reveal the spy");
    assert!(p.pos(escout).distance(p.pos(spy)) <= 8.5, "revealed by the scout's detection radius");
}
