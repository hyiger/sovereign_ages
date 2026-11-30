//! Scripted playthroughs of everyday player actions: shift-queued construction,
//! repair, cancelling queues, garrisons, deleting a city, towers pushing borders,
//! a leader slain in battle, and capturing a lone enemy building.
//! Player 0 is driven with `Command`s only; the opponent acts only where scripted.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{combat, economy, production, territory};

fn workers(p: &Pilot, player: PlayerId, n: usize) -> Vec<EntityId> {
    p.units_of(player, "worker").into_iter().take(n).collect()
}

fn build_for(p: &mut Pilot, player: PlayerId, id: &str, near: Vec2, n: usize) -> EntityId {
    let o = p.find_site_for(player, id, near, 22, |_, _| true).unwrap_or_else(|| panic!("P{player}: no site for {id}"));
    let bt = p.bt(id);
    p.cmd_as(player, Command::Build { units: workers(p, player, n), building: bt, origin: o, queue: false });
    let b = p.w().building_at(o).expect("foundation placed");
    p.wait_built(b, 240.0);
    b
}

#[test]
fn shift_queued_builds_repair_and_cancel_refunds() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 91, StartResources::High));
    let d = p.d();
    let city = p.capital();
    let c = p.pos(city);
    let builder = workers(&p, 0, 1);
    // one worker, three farms queued with shift
    let farm = p.bt("farm");
    let mut farms = Vec::new();
    for k in 0..3 {
        let o = p.find_site("farm", c + Vec2::new(-6.0 + 6.0 * k as f32, 6.0), 6).expect("farm site");
        p.cmd(Command::Build { units: builder.clone(), building: farm, origin: o, queue: k > 0 });
        farms.push(p.w().building_at(o).unwrap());
    }
    let ok = p.run_until(200.0, |p| farms.iter().all(|f| p.e(*f).is_constructed()));
    assert!(ok, "queued farms: {:?}", farms.iter().map(|f| p.e(*f).b().build_progress).collect::<Vec<_>>());
    // the builder ends up farming at the last one (nothing else queued)
    let ok = p.run_until(10.0, |p| p.e(builder[0]).u().order == Order::Gather { building: farms[2] });
    assert!(ok, "builder order {:?}", p.e(builder[0]).u().order);

    // repair: the enemy sends spearmen to damage our barracks, we beat them off and repair
    let barracks = build_for(&mut p, 0, "barracks", c, 3);
    let max = p.w().max_hp(&d, p.e(barracks));
    let spears = {
        let eb = { let ec = p.pos(p.capital_of(1)); build_for(&mut p, 1, "barracks", ec, 3) };
        let l = p.line("heavy_inf");
        p.cmd_as(1, Command::Train { building: eb, line: l, count: 3 });
        p.run_until(120.0, |p| p.units_of(1, "heavy_inf").len() >= 3);
        p.units_of(1, "heavy_inf")
    };
    p.cmd_as(1, Command::Attack { units: spears.clone(), target: barracks, queue: false });
    let ok = p.run_until(240.0, |p| p.e(barracks).hp < max * 0.8);
    assert!(ok, "enemy did not damage the barracks");
    // our city and units drive them off
    let defenders = p.train_wait(barracks, "heavy_inf", 4, 120.0);
    for s in &spears {
        if p.alive(*s) {
            p.cmd(Command::Attack { units: defenders.clone(), target: *s, queue: true });
        }
    }
    p.run_until(120.0, |p| spears.iter().all(|s| !p.alive(*s)));
    assert!(spears.iter().all(|s| !p.alive(*s)), "attackers killed");
    let damaged = p.e(barracks).hp;
    assert!(damaged < max);
    let fixers = workers(&p, 0, 2);
    let res0 = p.p().res;
    p.cmd(Command::Repair { units: fixers.clone(), target: barracks, queue: false });
    let ok = p.run_until(120.0, |p| p.e(barracks).hp >= max - 0.01);
    assert!(ok, "repair: {} / {max}", p.e(barracks).hp);
    assert!((p.p().res.timber - res0.timber) > -1.0, "repairs are free");
    // the repairers go back to idle/gathering afterwards
    p.run(5.0);
    assert!(fixers.iter().all(|f| !matches!(p.e(*f).u().order, Order::Build { .. })));

    // cancelling refunds exactly what was paid, and frees the reserved pop
    let res1 = p.p().res;
    let pop1 = p.p().pop;
    let hl = p.line("heavy_inf");
    p.cmd(Command::Train { building: barracks, line: hl, count: 3 });
    p.cmd(Command::Research { building: barracks, tech: p.tech("drill") });
    assert_eq!(p.e(barracks).b().queue.len(), 4);
    for _ in 0..4 {
        p.cmd(Command::CancelQueue { building: barracks, index: 0 });
    }
    assert!(p.e(barracks).b().queue.is_empty());
    let diff = p.p().res - res1;
    for r in Resource::ALL {
        assert!(diff[r].abs() < 3.0, "refund mismatch on {r:?}: {diff:?}");
    }
    assert_eq!(p.p().pop, pop1);
    assert!(production::tech_status(&d, p.w(), 0, p.tech("drill")).is_ok(), "cancelled research can be queued again");
}

#[test]
fn garrison_ungarrison_and_city_volleys() {
    let mut p = Pilot::new(setup(MapKind::Steppe, MapSize::Small, 92, StartResources::Standard));
    let city = p.capital();
    let ws = workers(&p, 0, 5);
    p.cmd(Command::Garrison { units: ws.clone(), target: city });
    let ok = p.run_until(30.0, |p| p.e(city).b().garrison.len() == 5);
    assert!(ok, "garrisoned {}", p.e(city).b().garrison.len());
    assert!(ws.iter().all(|w| !p.e(*w).on_map()));
    // garrisoned units cannot be ordered around
    let r = p.try_cmd(Command::Move { units: ws.clone(), target: p.pos(city) + Vec2::new(8.0, 0.0), queue: false, attack_move: false });
    assert!(r.is_ok());
    assert!(ws.iter().all(|w| !p.e(*w).on_map()), "move does not pull units out");
    // the city shoots more arrows per volley with a garrison (enemy scout comes close)
    let escout = p.units_of(1, "scout")[0];
    let near = walkable_near(p.w(), p.pos(city) + Vec2::new(7.0, 0.0));
    p.cmd_as(1, Command::Move { units: vec![escout], target: near, queue: false, attack_move: false });
    p.clear_events();
    let ok = p.run_until(120.0, |p| {
        p.w().projectiles.iter().filter(|pr| pr.source == city).count() >= 2
    });
    assert!(ok, "garrisoned city fires a multi-arrow volley");
    p.cmd(Command::Ungarrison { building: city });
    assert!(p.e(city).b().garrison.is_empty());
    for w in &ws {
        let e = p.e(*w);
        assert!(e.on_map(), "ejected");
        let t = Map::tile_of(e.pos);
        assert!(!p.w().map.is_occupied(t.x, t.y) || p.w().building_at(t) != Some(city), "ejected outside the footprint");
    }
    // ejected workers go back to work by themselves once there is work
    let farm_o = p.find_site("farm", p.pos(city), 12).unwrap();
    let f = p.build_at("farm", farm_o, vec![ws[0]]);
    p.wait_built(f, 60.0);
    let ok = p.run_until(20.0, |p| economy::worker_count(p.w(), f) >= 2);
    assert!(ok, "idle ejected workers auto-gather at the new farm");
}

#[test]
fn deleting_the_capital_moves_it_and_towers_push_borders() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 93, StartResources::Deathmatch));
    let d = p.d();
    let capital = p.capital();
    let cpos = p.pos(capital);
    let mid = Vec2::new(p.w().map.w as f32, p.w().map.h as f32) * 0.5;
    let dir = (mid - cpos).normalize();
    // a tower at the border extends the territory beyond the city's radius
    let edge = (0..40)
        .map(|k| cpos + dir * (10.0 + k as f32 * 0.25))
        .filter(|q| territory::owner_at_pos(p.w(), *q) == 0)
        .last()
        .unwrap();
    let probe = edge + dir * 4.0;
    assert_ne!(p.owner_at(probe), 0, "beyond the city's borders");
    let o = p.find_site_for(0, "tower", edge - dir * 1.5, 3, |_, _| true).expect("tower site at the border");
    let tower = p.build_at("tower", o, workers(&p, 0, 4));
    p.wait_built(tower, 120.0);
    p.run(2.0);
    let r = territory::influence_radius(&d, p.w(), p.e(tower));
    assert!(r > 0.0);
    assert_eq!(p.owner_at(p.pos(tower) + dir * (r - 1.0)), 0, "tower projects borders (radius {r})");

    // a second city, then delete the capital: the other city becomes the capital
    let site = p
        .find_site_for(0, "city", cpos + dir * 24.0, 14, |_, o| Map::footprint_center(o, (4, 4)).distance(cpos) >= 20.0)
        .expect("second city site");
    let c2 = p.build_at("city", site, workers(&p, 0, 5));
    p.wait_built(c2, 200.0);
    p.cmd(Command::Delete { entities: vec![capital] });
    p.run(2.0);
    assert!(!p.alive(capital));
    assert_eq!(p.p().capital, Some(c2), "the remaining city is the capital");
    assert!(p.e(c2).b().is_capital);
    assert_eq!(p.p().city_count, 1);
    assert!(p.p().alive, "still in the game");
    p.run(2.0);
    assert_ne!(p.owner_at(cpos), 0, "the old capital's borders are gone");
}

#[test]
fn leader_slain_in_battle_returns() {
    let mut p = Pilot::new(setup(MapKind::Steppe, MapSize::Small, 94, StartResources::Deathmatch));
    let d = p.d();
    p.advance_to(1);
    let c = p.pos(p.capital());
    let capitol = build_for(&mut p, 0, "capitol", c, 5);
    let academy = p.my_buildings("academy")[0];
    if !p.p().has_tech(p.tech("civic_1")) {
        p.research_wait(academy, "civic_1", 60.0);
    }
    let warhost = d.government_id("warhost").unwrap();
    p.cmd(Command::ChooseGovernment { government: warhost });
    let leader = p.p().leader.unwrap();
    // the enemy kills our leader with an army
    let eb = { let ec = p.pos(p.capital_of(1)); build_for(&mut p, 1, "barracks", ec, 3) };
    let l = p.line("heavy_inf");
    p.cmd_as(1, Command::Train { building: eb, line: l, count: 5 });
    p.run_until(150.0, |p| p.units_of(1, "heavy_inf").len() >= 5);
    let foes = p.units_of(1, "heavy_inf");
    let meet = walkable_near(p.w(), (c + p.pos(p.capital_of(1))) * 0.5);
    p.cmd(Command::Move { units: vec![leader], target: meet, queue: false, attack_move: false });
    p.cmd(Command::SetStance { units: vec![leader], stance: Stance::StandGround });
    p.cmd_as(1, Command::Attack { units: foes, target: leader, queue: false });
    let ok = p.run_until(400.0, |p| !p.alive(leader));
    assert!(ok, "leader survived: hp {}", p.e(leader).hp);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::Died { id, killer: Some(1), .. } if *id == leader)));
    assert!(p.pl(1).stats.units_killed >= 1);
    let ok = p.run_until(70.0, |p| p.p().leader.is_some_and(|l| p.alive(l)));
    assert!(ok, "leader returned within 60 s (+ margin)");
    let l2 = p.p().leader.unwrap();
    assert!(p.pos(l2).distance(p.pos(capitol)) < 5.0, "at the Capitol");
    assert_eq!(d.unit(p.e(l2).unit_type().unwrap()).id, "warlord");
}

#[test]
fn capturing_a_lone_enemy_building() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 95, StartResources::Deathmatch));
    let d = p.d();
    // the enemy builds barracks; our siege knocks it below the threshold and infantry take it
    let eb = { let ec = p.pos(p.capital_of(1)); build_for(&mut p, 1, "barracks", ec, 3) };
    p.advance_to(1);
    let c = p.pos(p.capital());
    let ws = build_for(&mut p, 0, "workshop", c, 4);
    let bar = build_for(&mut p, 0, "barracks", c, 4);
    let rams = p.train_wait(ws, "siege", 3, 200.0);
    let raiders = p.train_wait(bar, "light_inf", 4, 200.0);
    let mut army = rams.clone();
    army.extend(&raiders);
    let stage = walkable_near(p.w(), p.pos(eb) + (c - p.pos(eb)).normalize() * 14.0);
    p.move_wait(army, stage, 6.0, 300.0);
    let max = p.w().max_hp(&d, p.e(eb));
    p.cmd(Command::Attack { units: rams.clone(), target: eb, queue: false });
    let ok = p.run_until(300.0, |p| !p.alive(eb) || p.e(eb).hp < 0.2 * max);
    assert!(ok && p.alive(eb), "barracks reduced (not destroyed)");
    p.cmd(Command::Stop { units: rams.clone() });
    assert!(combat::can_capture(&d, p.w(), 0, p.e(eb)));
    p.cmd(Command::Capture { units: raiders.clone(), target: eb });
    let ok = p.run_until(120.0, |p| p.alive(eb) && p.e(eb).owner == 0);
    assert!(ok, "capture: owner {} progress {:?}", p.e(eb).owner, p.e(eb).b().capture);
    // it trains for us now
    let l = p.line("light_inf");
    p.cmd(Command::Train { building: eb, line: l, count: 1 });
    let ok = p.run_until(60.0, |p| p.my_units("light_inf").len() > raiders.iter().filter(|r| p.alive(**r)).count());
    assert!(ok, "captured barracks trains for its new owner");
    // the enemy city still stands and keeps its owner
    assert_eq!(p.e(p.capital_of(1)).owner, 1);
}
