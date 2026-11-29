//! Victory: score, capitals, elimination timing, conquest/territory/wonder/time/capital-loss.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::victory::{self, score};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap_or_else(|| panic!("line {line}")).idx()][0]
}

fn city(d: &Defs, w: &mut World, owner: PlayerId, c: Vec2) -> EntityId {
    let b = d.building_id("city").unwrap();
    w.spawn_building(d, owner, b, Map::footprint_origin(c, d.building(b).footprint), true)
}

/// `n` players on separate teams, each with a city and a worker. Time starts past the 60 s guard.
fn arena(d: &Defs, n: usize) -> World {
    let mut w = World::new_flat(d, 96, 96, n);
    for p in 0..n {
        let c = Vec2::new(12.0 + 22.0 * (p % 4) as f32, 12.0 + 40.0 * (p / 4) as f32);
        city(d, &mut w, p as PlayerId, c);
        w.spawn_unit(d, p as PlayerId, line_unit(d, "worker"), c + Vec2::new(4.0, 0.0));
    }
    w.time = 100.0;
    w.tick = 2000;
    w
}

fn tick(d: &Defs, w: &mut World) {
    w.tick += 1;
    w.time += w.dt(d);
    victory::update(d, w);
    w.cleanup_dead(d);
}

fn run(d: &Defs, w: &mut World, secs: f32) {
    let n = (secs * d.rules.ticks_per_second as f32).round() as usize;
    for _ in 0..n {
        tick(d, w);
    }
}

fn kill_all(d: &Defs, w: &mut World, p: PlayerId, keep: impl Fn(&Entity) -> bool) {
    let ids: Vec<EntityId> = w.owned(p).filter(|e| !keep(e)).map(|e| e.id).collect();
    for id in ids {
        w.kill(id, None);
    }
    w.cleanup_dead(d);
}

fn is_capital(w: &World, id: EntityId) -> bool {
    w.entities.get(id).unwrap().b().is_capital
}

fn match_over_events(w: &mut World) -> usize {
    w.drain_events().iter().filter(|e| matches!(e, GameEvent::MatchOver { .. })).count()
}

#[test]
fn score_formula() {
    let d = defs();
    let mut w = arena(&d, 2);
    {
        let p = &mut w.players[0];
        p.stats.gathered = Res { food: 300.0, timber: 200.0, ore: 100.0, gold: 50.0, knowledge: 40.0, fuel: 10.0 };
        p.stats.units_killed = 7;
        p.stats.buildings_razed = 3;
        p.era = 2;
        p.territory_frac = 0.25;
        p.wonder_points = 4;
    }
    let want = 700.0 / 10.0 + 5.0 * 7.0 + 25.0 * 3.0 + 100.0 * 2.0 + 25.0 * 5.0 + 20.0 * 4.0;
    assert!((score(&d, &w, 0) - want).abs() < 1e-3);
    assert_eq!(score(&d, &w, 1), 0.0);
    assert_eq!(score(&d, &w, 200), 0.0);
    // update() writes the score (wonder points recomputed from standing wonders: none here)
    tick(&d, &mut w);
    assert_eq!(w.players[0].wonder_points, 0);
    assert!((w.players[0].score - (want - 80.0)).abs() < 1e-3);
    assert_eq!(victory::team_score(&d, &w, w.players[0].team), w.players[0].score);
}

#[test]
fn wonder_points_count_only_standing_constructed_wonders() {
    let d = defs();
    let mut w = arena(&d, 2);
    let wb = d.building_id("wonder_ziggurat").unwrap();
    let wp = d.building(wb).wonder_points;
    assert!(wp > 0);
    let found = w.spawn_building(&d, 0, wb, IVec2::new(40, 60), false);
    tick(&d, &mut w);
    assert_eq!(w.players[0].wonder_points, 0, "foundation does not count");
    let built = w.spawn_building(&d, 0, wb, IVec2::new(60, 60), true);
    tick(&d, &mut w);
    assert_eq!(w.players[0].wonder_points, wp);
    assert_eq!(victory::team_wonder_points(&w, w.players[0].team), wp);
    w.kill(built, None);
    w.kill(found, None);
    tick(&d, &mut w);
    assert_eq!(w.players[0].wonder_points, 0);
}

#[test]
fn score_history_every_30s() {
    let d = defs();
    let mut w = arena(&d, 2);
    w.time = 0.0;
    w.tick = 0;
    run(&d, &mut w, 95.0);
    let h = &w.players[0].stats.score_history;
    assert_eq!(h.len(), 4, "{h:?}");
    for (i, (t, _)) in h.iter().enumerate() {
        assert!((*t - 30.0 * i as f32).abs() < 0.2, "sample {i} at {t}");
    }
    assert!(w.outcome.is_none());
}

#[test]
fn capital_moves_to_oldest_remaining_city() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 96, 2);
    w.time = 100.0;
    // P1 alive so the match continues
    city(&d, &mut w, 1, Vec2::new(85.0, 85.0));
    w.spawn_unit(&d, 1, line_unit(&d, "worker"), Vec2::new(80.0, 80.0));
    let filler = w.spawn_unit(&d, 0, line_unit(&d, "worker"), Vec2::new(50.0, 50.0));
    let a = city(&d, &mut w, 0, Vec2::new(12.0, 12.0));
    let b = city(&d, &mut w, 0, Vec2::new(40.0, 12.0));
    assert_eq!(w.players[0].capital, Some(a));
    tick(&d, &mut w);
    assert_eq!(w.players[0].city_order, vec![a, b]);
    // free a low slot so the newest city gets a lower slot index than `b`
    w.kill(filler, None);
    w.cleanup_dead(&d);
    let c = city(&d, &mut w, 0, Vec2::new(12.0, 40.0));
    assert!(c.index < b.index, "scenario needs the newest city in a lower slot");
    tick(&d, &mut w);
    assert_eq!(w.players[0].city_order, vec![a, b, c]);

    w.kill(a, None);
    tick(&d, &mut w);
    assert_eq!(w.players[0].capital, Some(b), "oldest remaining city, not lowest slot");
    assert!(is_capital(&w, b));
    assert!(!is_capital(&w, c));
    assert!(w.players[0].alive);

    // capture: the city changes owner; old owner reassigns, new owner's flags are fixed
    w.entities.get_mut(b).unwrap().owner = 1;
    tick(&d, &mut w);
    assert_eq!(w.players[0].capital, Some(c));
    assert!(is_capital(&w, c));
    assert!(!is_capital(&w, b), "a captured city is not the captor's capital");
    assert_ne!(w.players[1].capital, Some(b));
    assert_eq!(w.players[1].city_order.last(), Some(&b));
    assert!(w.outcome.is_none());
}

#[test]
fn missing_or_foundation_capital_is_repaired() {
    let d = defs();
    let mut w = arena(&d, 2);
    let b = d.building_id("city").unwrap();
    let a = w.players[0].capital.unwrap();
    w.players[0].capital = None;
    w.entities.get_mut(a).unwrap().b_mut().is_capital = false;
    tick(&d, &mut w);
    assert_eq!(w.players[0].capital, Some(a));
    assert!(is_capital(&w, a));
    // a foundation never displaces a constructed city
    let f = w.spawn_building(&d, 0, b, IVec2::new(50, 50), false);
    w.players[0].capital = Some(f);
    tick(&d, &mut w);
    assert_eq!(w.players[0].capital, Some(a));
    assert!(!is_capital(&w, f));
}

#[test]
fn wiped_out_player_is_eliminated_immediately_and_conquest_ends_match() {
    let d = defs();
    let mut w = arena(&d, 2);
    w.time = 5.0; // conquest is allowed in the first minute
    let soldier = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(60.0, 60.0));
    kill_all(&d, &mut w, 1, |e| e.id == soldier);
    w.drain_events();
    tick(&d, &mut w);
    assert!(!w.players[1].alive);
    let ev = w.drain_events();
    assert!(ev.iter().any(|e| matches!(e, GameEvent::PlayerEliminated { player: 1 })));
    assert!(ev.iter().any(|e| matches!(e, GameEvent::MatchOver { winning_team: Some(0) })));
    assert!(!w.entities.contains(soldier), "eliminated players' units die");
    let o = w.outcome.clone().unwrap();
    assert_eq!(o.winning_team, Some(w.players[0].team));
    assert_eq!(o.reason, victory::REASON_CONQUEST);
    assert!((o.time - w.time).abs() < 1e-6);
    // nothing more happens after the match is over
    tick(&d, &mut w);
    assert_eq!(match_over_events(&mut w), 0);
    assert_eq!(w.outcome, Some(o));
}

#[test]
fn cityless_player_with_workers_survives_60s() {
    let d = defs();
    let mut w = arena(&d, 3);
    let worker_ut = line_unit(&d, "worker");
    kill_all(&d, &mut w, 1, |e| e.unit_type() == Some(worker_ut));
    tick(&d, &mut w);
    assert!(w.players[1].alive);
    run(&d, &mut w, 58.0);
    assert!(w.players[1].alive, "still within the grace minute");
    run(&d, &mut w, 2.5);
    assert!(!w.players[1].alive, "no city for 60 s");
    assert!(w.owned(1).next().is_none());
    assert!(w.outcome.is_none(), "two teams remain");

    // a city founded in time resets the timer
    kill_all(&d, &mut w, 2, |e| e.unit_type() == Some(worker_ut));
    run(&d, &mut w, 50.0);
    assert!(w.players[2].no_city_time > 49.0);
    city(&d, &mut w, 2, Vec2::new(60.0, 60.0));
    tick(&d, &mut w);
    assert_eq!(w.players[2].no_city_time, 0.0);
    run(&d, &mut w, 20.0);
    assert!(w.players[2].alive);
}

#[test]
fn draw_when_everyone_is_gone() {
    let d = defs();
    let mut w = arena(&d, 2);
    kill_all(&d, &mut w, 0, |_| false);
    kill_all(&d, &mut w, 1, |_| false);
    tick(&d, &mut w);
    let o = w.outcome.clone().unwrap();
    assert_eq!(o.winning_team, None);
    assert!(!w.players[0].alive && !w.players[1].alive);
}

#[test]
fn teams_survive_while_any_member_lives() {
    let d = defs();
    let mut w = arena(&d, 3);
    w.players[2].team = w.players[1].team;
    kill_all(&d, &mut w, 1, |_| false);
    tick(&d, &mut w);
    assert!(!w.players[1].alive);
    assert!(w.outcome.is_none());
    kill_all(&d, &mut w, 0, |_| false);
    tick(&d, &mut w);
    assert_eq!(w.outcome.as_ref().unwrap().winning_team, Some(w.players[1].team));
}

#[test]
fn single_team_sandbox_never_ends_by_conquest() {
    let d = defs();
    let mut w = arena(&d, 2);
    w.players[1].team = w.players[0].team;
    run(&d, &mut w, 5.0);
    assert!(w.outcome.is_none());
    let mut w = arena(&d, 1);
    run(&d, &mut w, 5.0);
    assert!(w.outcome.is_none());
}

#[test]
fn territory_victory_needs_hold_and_first_minute_passed() {
    let d = defs();
    let mut w = arena(&d, 3);
    w.players[2].team = w.players[0].team;
    w.setup.victory.territory_frac = Some(0.5);
    w.setup.victory.territory_hold = 2.0;
    w.time = 50.0;
    // team share = 0.3 + 0.25 (allies add up)
    w.players[0].territory_frac = 0.3;
    w.players[2].territory_frac = 0.25;
    run(&d, &mut w, 5.0);
    assert!(w.outcome.is_none(), "no non-conquest victory in the first minute");
    assert!(w.players[0].territory_hold >= 4.9);
    assert_eq!(w.players[0].territory_hold, w.players[2].territory_hold);
    // dropping below resets the hold
    w.players[2].territory_frac = 0.1;
    tick(&d, &mut w);
    assert_eq!(w.players[0].territory_hold, 0.0);
    w.players[2].territory_frac = 0.25;
    w.time = 100.0;
    run(&d, &mut w, 1.5);
    assert!(w.outcome.is_none());
    run(&d, &mut w, 0.6);
    let o = w.outcome.clone().expect("territory victory");
    assert_eq!(o.winning_team, Some(w.players[0].team));
    assert_eq!(o.reason, victory::REASON_TERRITORY);
    assert_eq!(w.players[1].territory_hold, 0.0);
}

#[test]
fn wonder_victory() {
    let d = defs();
    let mut w = arena(&d, 2);
    let wb = d.building_id("wonder_ziggurat").unwrap();
    let wp = d.building(wb).wonder_points;
    w.setup.victory.wonder_points = Some(wp);
    w.spawn_building(&d, 1, wb, IVec2::new(60, 60), false);
    run(&d, &mut w, 1.0);
    assert!(w.outcome.is_none());
    w.spawn_building(&d, 1, wb, IVec2::new(70, 70), true);
    tick(&d, &mut w);
    let o = w.outcome.clone().expect("wonder victory");
    assert_eq!(o.winning_team, Some(w.players[1].team));
    assert_eq!(o.reason, victory::REASON_WONDER);
    assert!(w.players[1].score >= 20.0 * wp as f32);
    assert_eq!(match_over_events(&mut w), 1);

    // early wonder: waits for the first minute
    let mut w = arena(&d, 2);
    w.setup.victory.wonder_points = Some(wp);
    w.time = 10.0;
    w.spawn_building(&d, 0, wb, IVec2::new(60, 60), true);
    run(&d, &mut w, 49.0);
    assert!(w.outcome.is_none());
    run(&d, &mut w, 1.5);
    assert_eq!(w.outcome.as_ref().unwrap().reason, victory::REASON_WONDER);
}

#[test]
fn time_limit_victory_and_tie() {
    let d = defs();
    let mut w = arena(&d, 2);
    w.setup.victory.time_limit = Some(110.0);
    w.players[1].stats.units_killed = 4;
    run(&d, &mut w, 9.0);
    assert!(w.outcome.is_none());
    run(&d, &mut w, 1.5);
    let o = w.outcome.clone().expect("time limit");
    assert_eq!(o.reason, victory::REASON_TIME_LIMIT);
    assert_eq!(o.winning_team, Some(w.players[1].team));
    // final score sample recorded
    assert_eq!(w.players[1].stats.score_history.last().unwrap().0, o.time);

    let mut w = arena(&d, 2);
    w.setup.victory.time_limit = Some(100.0);
    tick(&d, &mut w);
    let o = w.outcome.clone().unwrap();
    assert_eq!(o.reason, victory::REASON_TIME_LIMIT);
    assert_eq!(o.winning_team, None, "equal scores draw");
}

#[test]
fn capital_loss_setting() {
    let d = defs();
    for enabled in [false, true] {
        let mut w = arena(&d, 2);
        w.setup.victory.capital_loss = enabled;
        let cap = w.players[0].capital.unwrap();
        let spare = city(&d, &mut w, 0, Vec2::new(40.0, 60.0));
        tick(&d, &mut w);
        w.entities.get_mut(cap).unwrap().owner = 1; // captured
        tick(&d, &mut w);
        if enabled {
            assert!(!w.players[0].alive);
            let o = w.outcome.clone().unwrap();
            assert_eq!(o.winning_team, Some(w.players[1].team));
            assert_eq!(o.reason, victory::REASON_CONQUEST);
        } else {
            assert!(w.players[0].alive);
            assert_eq!(w.players[0].capital, Some(spare));
            assert!(w.outcome.is_none());
        }
    }
    // not in the first minute
    let mut w = arena(&d, 2);
    w.setup.victory.capital_loss = true;
    w.time = 20.0;
    let cap = w.players[0].capital.unwrap();
    city(&d, &mut w, 0, Vec2::new(40.0, 60.0));
    tick(&d, &mut w);
    w.entities.get_mut(cap).unwrap().owner = 1;
    tick(&d, &mut w);
    assert!(w.players[0].alive);
}

#[test]
fn resignation_ends_match_any_time() {
    let d = defs();
    let mut g = sovereign_sim::game::quick_game(d.clone(), 4);
    g.run_ticks(5);
    g.command(1, Command::Resign);
    g.step();
    let o = g.world.outcome.clone().expect("resign ends the match");
    assert_eq!(o.winning_team, Some(g.world.players[0].team));
    assert!(o.time < 60.0);
    let before = g.world.tick;
    g.step();
    assert_eq!(g.world.tick, before, "game stops stepping after the outcome");
}

#[test]
fn quick_game_runs_without_ending() {
    let d = defs();
    let mut g = sovereign_sim::game::quick_game(d.clone(), 9);
    g.run_ticks(600);
    assert!(g.world.outcome.is_none());
    for p in &g.world.players {
        assert!(p.alive);
        assert!(p.capital.is_some());
        assert!(!p.stats.score_history.is_empty());
        assert!(p.score > 0.0, "territory contributes to score");
    }
}
