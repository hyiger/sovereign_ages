//! Regression tests for issues found in review of territory / fog / victory.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::fog::{self, Fog};
use sovereign_sim::systems::{territory, victory};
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

/// `n` players on separate teams, each with a city and a worker; time past the 60 s guard.
fn arena(d: &Defs, n: usize) -> World {
    let mut w = World::new_flat(d, 128, 96, n);
    for p in 0..n {
        let c = Vec2::new(14.0 + 32.0 * (p % 4) as f32, 14.0 + 48.0 * (p / 4) as f32);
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

fn fogged(d: &Defs, w: u32, h: u32, n: usize) -> World {
    let mut world = World::new_flat(d, w, h, n);
    world.setup.reveal_map = false;
    world.fog = Fog::new(w, h, n, false);
    world
}

// ---------------------------------------------------------------------------
// victory
// ---------------------------------------------------------------------------

/// Bug: the sample index was `floor(time / 30)` compared to the history length,
/// so a match whose victory system first ran at t = 100 s pushed one sample
/// per tick until the history had 4 entries.
#[test]
fn score_history_one_sample_per_window_even_when_starting_late() {
    let d = defs();
    let mut w = arena(&d, 2);
    run(&d, &mut w, 5.0);
    assert_eq!(w.players[0].stats.score_history.len(), 1, "{:?}", w.players[0].stats.score_history);
    run(&d, &mut w, 20.0); // crosses t = 120
    let h = &w.players[0].stats.score_history;
    assert_eq!(h.len(), 2, "{h:?}");
    assert!(h[1].0 >= 120.0 && h[1].0 < 120.2);
    // windows strictly increase
    for pair in h.windows(2) {
        assert!((pair[1].0 / 30.0).floor() > (pair[0].0 / 30.0).floor());
    }
}

/// Bug: with `capital_loss`, the loss was only noticed while `PlayerState::capital`
/// still pointed at the captured city. Capture code that clears or reassigns
/// `capital` itself (as `cleanup_dead` does for destroyed cities) hid the loss.
#[test]
fn capital_loss_detected_even_if_capture_code_updates_capital() {
    let d = defs();
    for variant in 0..3 {
        let mut w = arena(&d, 2);
        w.setup.victory.capital_loss = true;
        let cap = w.players[0].capital.unwrap();
        let spare = city(&d, &mut w, 0, Vec2::new(40.0, 70.0));
        tick(&d, &mut w);
        assert_eq!(w.players[0].last_capital, Some(cap));
        // the capture: city changes owner; the capture code may also fix up state
        w.entities.get_mut(cap).unwrap().owner = 1;
        match variant {
            0 => {}
            1 => {
                w.players[0].capital = None;
                w.entities.get_mut(cap).unwrap().b_mut().is_capital = false;
            }
            _ => w.players[0].capital = Some(spare),
        }
        tick(&d, &mut w);
        assert!(!w.players[0].alive, "variant {variant}: capital loss eliminates");
        let o = w.outcome.clone().expect("match over");
        assert_eq!(o.winning_team, Some(w.players[1].team));
        assert_eq!(o.reason, victory::REASON_CONQUEST);
    }

    // Without the setting the capital simply moves to the spare city.
    let mut w = arena(&d, 2);
    let cap = w.players[0].capital.unwrap();
    let spare = city(&d, &mut w, 0, Vec2::new(40.0, 70.0));
    tick(&d, &mut w);
    w.entities.get_mut(cap).unwrap().owner = 1;
    w.players[0].capital = None;
    tick(&d, &mut w);
    assert!(w.players[0].alive);
    assert_eq!(w.players[0].capital, Some(spare));
    assert_eq!(w.players[0].last_capital, Some(spare));
    // and a later, unrelated tick does not count as a capital loss
    w.setup.victory.capital_loss = true;
    run(&d, &mut w, 1.0);
    assert!(w.players[0].alive);
}

/// Bug: an eliminated player's borders (and `territory_frac`) lingered until the
/// next throttled territory check.
#[test]
fn eliminated_players_borders_vanish_at_once() {
    let d = defs();
    let mut w = arena(&d, 3);
    w.setup.victory.capital_loss = true;
    let cap = w.players[1].capital.unwrap();
    let spare = city(&d, &mut w, 1, Vec2::new(50.0, 70.0));
    territory::rebuild(&d, &mut w);
    let spare_tile = Map::tile_of(w.entities.get(spare).unwrap().pos);
    assert_eq!(territory::owner_at(&w, spare_tile), 1);
    assert!(w.players[1].territory_frac > 0.0);
    tick(&d, &mut w);
    w.entities.get_mut(cap).unwrap().owner = 0; // captured by P0
    let v = w.territory.version;
    tick(&d, &mut w);
    assert!(!w.players[1].alive);
    assert!(w.outcome.is_none(), "P2 is still in the game");
    assert!(w.territory.version > v, "rebuilt on elimination");
    assert_eq!(territory::owner_at(&w, spare_tile), NEUTRAL);
    assert_eq!(w.players[1].territory_frac, 0.0);
    // the captured capital now projects for its new owner
    let cap_tile = Map::tile_of(w.entities.get(cap).unwrap().pos);
    assert_eq!(territory::owner_at(&w, cap_tile), 0);
    assert!(w.territory.owner.iter().all(|&o| o != 1));
}

#[test]
fn team_territory_ignores_eliminated_members() {
    let d = defs();
    let mut w = arena(&d, 3);
    w.players[2].team = w.players[0].team;
    w.players[0].territory_frac = 0.2;
    w.players[2].territory_frac = 0.3;
    let team = w.players[0].team;
    assert!((victory::team_territory(&w, team) - 0.5).abs() < 1e-6);
    w.players[2].alive = false; // e.g. resigned this tick; borders not yet rebuilt
    assert!((victory::team_territory(&w, team) - 0.2).abs() < 1e-6);
}

#[test]
fn territory_countdown_is_announced_and_exposed() {
    let d = defs();
    let mut w = arena(&d, 3);
    w.players[2].team = w.players[0].team;
    w.setup.victory.territory_frac = Some(0.5);
    w.setup.victory.territory_hold = 10.0;
    let team = w.players[0].team;
    assert_eq!(victory::territory_countdown(&d, &w, team), None);
    w.players[0].territory_frac = 0.3;
    w.players[2].territory_frac = 0.25;
    w.drain_events();
    tick(&d, &mut w);
    let notices: Vec<(PlayerId, String)> = w
        .drain_events()
        .into_iter()
        .filter_map(|e| match e {
            GameEvent::Notice { player, text } => Some((player, text)),
            _ => None,
        })
        .collect();
    assert_eq!(notices.iter().map(|n| n.0).collect::<Vec<_>>(), vec![0, 1, 2], "every player is told");
    assert!(notices[0].1.contains("Your team"), "{}", notices[0].1);
    assert!(notices[1].1.contains("P0 & P2") && notices[1].1.contains("55%"), "{}", notices[1].1);
    let left = victory::territory_countdown(&d, &w, team).expect("holding");
    assert!((left - (10.0 - w.dt(&d))).abs() < 1e-4);
    assert_eq!(victory::territory_countdown(&d, &w, w.players[1].team), None);

    // no repeated notices while holding
    run(&d, &mut w, 2.0);
    assert!(!w.drain_events().iter().any(|e| matches!(e, GameEvent::Notice { .. })));

    // losing the share stops the countdown and says so
    w.players[2].territory_frac = 0.0;
    tick(&d, &mut w);
    let stopped = w.drain_events().iter().filter(|e| matches!(e, GameEvent::Notice { .. })).count();
    assert_eq!(stopped, 3);
    assert_eq!(victory::territory_countdown(&d, &w, team), None);
    assert!(w.outcome.is_none());

    // turned off: no countdown
    w.setup.victory.territory_frac = None;
    assert_eq!(victory::territory_countdown(&d, &w, team), None);
}

// ---------------------------------------------------------------------------
// territory / attrition
// ---------------------------------------------------------------------------

/// Bug: borders of a player who just resigned / was eliminated (buildings dead
/// but territory not yet rebuilt) still dealt attrition for up to a second.
#[test]
fn no_attrition_from_an_eliminated_owner() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 3);
    let c = city(&d, &mut w, 1, Vec2::new(32.0, 32.0));
    territory::update(&d, &mut w);
    w.tick = 10;
    let inside = Vec2::new(36.5, 32.5);
    assert_eq!(territory::owner_at_pos(&w, inside), 1);
    let inf = line_unit(&d, "heavy_inf");
    let u = w.spawn_unit(&d, 2, inf, inside);
    w.entities.get_mut(u).unwrap().u_mut().hostile_time = d.rules.attrition_grace + 1.0;
    let max = w.max_hp(&d, w.entities.get(u).unwrap());
    // the owner is gone (resigned): the city is dead but borders not yet rebuilt
    w.players[1].alive = false;
    w.kill(c, None);
    for _ in 0..5 {
        territory::update(&d, &mut w);
    }
    assert_eq!(territory::owner_at_pos(&w, inside), 1, "still within the throttle interval");
    assert_eq!(w.entities.get(u).unwrap().hp, max);
    assert_eq!(w.entities.get(u).unwrap().u().hostile_time, 0.0);

    // a living owner does deal attrition
    w.players[1].alive = true;
    w.entities.get_mut(u).unwrap().u_mut().hostile_time = d.rules.attrition_grace + 1.0;
    territory::update(&d, &mut w);
    assert!(w.entities.get(u).unwrap().hp < max);
}

// ---------------------------------------------------------------------------
// fog / stealth
// ---------------------------------------------------------------------------

fn stealth_defs(detect_extra: f32) -> (Arc<Defs>, UnitTypeId, UnitTypeId, f32) {
    let mut d = sovereign_sim::data::load_embedded();
    let sneaky = line_unit(&d, "scout");
    let det = line_unit(&d, "ranged_inf");
    let r = d.unit(det).sight + detect_extra;
    d.units[sneaky.idx()].abilities.push(Ability::Stealth);
    d.units[det.idx()].abilities.push(Ability::Detector { radius: r });
    (Arc::new(d), sneaky, det, r)
}

/// Bug: a detected stealth unit was reported visible even on a fogged tile
/// (detector radius larger than the viewer's vision there).
#[test]
fn detected_stealth_unit_still_needs_a_visible_tile() {
    let (d, sneaky, det, r) = stealth_defs(6.0);
    let mut w = fogged(&d, 96, 64, 2);
    let detector = w.spawn_unit(&d, 0, det, Vec2::new(20.5, 30.5));
    let sight = w.sight(&d, w.entities.get(detector).unwrap());
    assert!(r > sight + 3.0);
    let spy_pos = Vec2::new(20.5 + sight + 3.0, 30.5);
    let spy = w.spawn_unit(&d, 1, sneaky, spy_pos);
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 10.0;
    w.rebuild_spatial(&d);
    fog::recompute(&d, &mut w);
    assert!(!w.fog.visible_pos(0, spy_pos), "spy stands in fog");
    assert!(!fog::is_entity_visible(&d, &w, 0, w.entities.get(spy).unwrap()), "fog hides even detected units");
    // recent combat in fog does not reveal either
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 0.5;
    assert!(!fog::is_entity_visible(&d, &w, 0, w.entities.get(spy).unwrap()));
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 10.0;

    // once the tile is seen (a plain scout walks up), the detector reveals it
    w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), spy_pos + Vec2::new(1.0, 0.0));
    w.rebuild_spatial(&d);
    fog::recompute(&d, &mut w);
    assert!(w.fog.visible_pos(0, spy_pos));
    assert!(fog::is_entity_visible(&d, &w, 0, w.entities.get(spy).unwrap()));
    // ...but not without the detector
    w.entities.get_mut(detector).unwrap().pos = Vec2::new(80.5, 10.5);
    w.rebuild_spatial(&d);
    assert!(!fog::is_entity_visible(&d, &w, 0, w.entities.get(spy).unwrap()));
}

/// Bug: the detector lookup used the exact radius on the spatial index, which
/// is rebuilt before movement; a detector that crossed a cell boundary this
/// tick could be missed.
#[test]
fn detector_found_despite_one_tick_stale_spatial_index() {
    let (d, sneaky, det, _) = stealth_defs(0.0);
    let mut d2 = (*d).clone();
    // small detection radius so the query box edge falls just short of a cell boundary
    for a in d2.units[det.idx()].abilities.iter_mut() {
        if let Ability::Detector { radius } = a {
            *radius = 4.0;
        }
    }
    let d = Arc::new(d2);
    let mut w = fogged(&d, 64, 64, 2);
    let spy_pos = Vec2::new(19.9, 10.5);
    let spy = w.spawn_unit(&d, 1, sneaky, spy_pos);
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 10.0;
    // indexed at x = 24.05 (cell 6), then moves 0.2 tiles to x = 23.85 (cell 5)
    let detector = w.spawn_unit(&d, 0, det, Vec2::new(24.05, 10.5));
    w.rebuild_spatial(&d);
    w.entities.get_mut(detector).unwrap().pos = Vec2::new(23.85, 10.5);
    fog::recompute(&d, &mut w);
    assert!(w.fog.visible_pos(0, spy_pos));
    assert!(fog::is_entity_visible(&d, &w, 0, w.entities.get(spy).unwrap()));
}

/// Bug: a viewer id outside the player list (spectator) panicked in
/// `World::relation`.
#[test]
fn non_player_viewers_do_not_panic() {
    let d = defs();
    let mut w = fogged(&d, 32, 32, 2);
    let u = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    fog::recompute(&d, &mut w);
    for viewer in [2u8, 7, NEUTRAL] {
        assert!(!fog::is_entity_visible(&d, &w, viewer, w.entities.get(u).unwrap()));
    }
    // with the map revealed a spectator sees everything
    let mut r = World::new_flat(&d, 32, 32, 2);
    let u = r.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let b = city(&d, &mut r, 0, Vec2::new(20.0, 20.0));
    for viewer in [5u8, NEUTRAL] {
        assert!(fog::is_entity_visible(&d, &r, viewer, r.entities.get(u).unwrap()));
        assert!(fog::is_entity_visible(&d, &r, viewer, r.entities.get(b).unwrap()));
    }
    // ...except units inside buildings, which are off the map
    r.entities.get_mut(u).unwrap().u_mut().garrisoned_in = Some(b);
    assert!(!fog::is_entity_visible(&d, &r, NEUTRAL, r.entities.get(u).unwrap()));
}

/// Full games stay deterministic with the review changes (notices, rebuilds).
#[test]
fn full_game_with_elimination_is_deterministic() {
    let d = defs();
    let mk = || {
        let mut g = sovereign_sim::game::quick_game(d.clone(), 21);
        g.world.setup.victory.capital_loss = true;
        g.run_ticks(60 * 20 + 10);
        // P1 loses its capital to P0 after the first minute
        let cap = g.world.players[1].capital.unwrap();
        g.world.entities.get_mut(cap).unwrap().owner = 0;
        g.run_ticks(5);
        g
    };
    let (a, b) = (mk(), mk());
    assert!(!a.world.players[1].alive);
    let o = a.world.outcome.clone().expect("conquest by capital loss");
    assert_eq!(o.winning_team, Some(a.world.players[0].team));
    assert_eq!(a.world.outcome, b.world.outcome);
    assert_eq!(a.world.territory.owner, b.world.territory.owner);
    assert_eq!(a.world.fog.vis, b.world.fog.vis);
    let sa: Vec<_> = a.world.players.iter().map(|p| (p.score.to_bits(), p.stats.score_history.len())).collect();
    let sb: Vec<_> = b.world.players.iter().map(|p| (p.score.to_bits(), p.stats.score_history.len())).collect();
    assert_eq!(sa, sb);
    // samples at ~0, 30, 60 plus the final one
    assert_eq!(a.world.players[0].stats.score_history.len(), 4, "{:?}", a.world.players[0].stats.score_history);
}
