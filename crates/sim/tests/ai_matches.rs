//! Headless AI-vs-AI matches asserting milestones (run in release; each test is
//! well under a minute there):
//! * Moderate AIs of four personalities reach the Feudal Era, found a second
//!   city, keep their workers busy, field armies and fight within 30 minutes.
//! * Hard beats Easy by conquest well before the hour.
//! * On water maps the AIs keep developing (docks, boats, eras) without stalls.
//! * Matches are deterministic and survive a save/load round trip mid-game.

use sovereign_sim::prelude::*;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn ai_match(seed: u64, map: MapKind, players: &[(Difficulty, Personality)]) -> MatchSetup {
    let mut setup = MatchSetup { seed, map_kind: map, map_size: MapSize::Small, ..Default::default() };
    setup.players = players
        .iter()
        .enumerate()
        .map(|(i, &(difficulty, personality))| PlayerSetup {
            name: format!("AI {i}"),
            team: i as u8,
            color: PLAYER_COLORS[i],
            controller: Controller::Ai { difficulty, personality },
            ..Default::default()
        })
        .collect();
    setup
}

fn run_minutes(g: &mut Game, minutes: f32) {
    let ticks = (minutes * 60.0 * g.defs.rules.ticks_per_second as f32) as u64;
    for _ in 0..ticks {
        if g.is_over() {
            break;
        }
        g.step();
        g.world.drain_events();
    }
}

fn brain(g: &Game, p: usize) -> &sovereign_sim::ai::AiBrain {
    g.ai[p].as_ref().expect("AI player")
}

#[test]
fn moderate_ais_reach_feudal_expand_and_fight() {
    let d = defs();
    let ps = [
        (Difficulty::Moderate, Personality::Balanced),
        (Difficulty::Moderate, Personality::Rusher),
        (Difficulty::Moderate, Personality::Builder),
        (Difficulty::Moderate, Personality::Expansionist),
    ];
    let mut g = Game::new(d.clone(), ai_match(7, MapKind::Continental, &ps));
    run_minutes(&mut g, 30.0);
    let mut kills = 0;
    // a free-for-all may knock one player out; the milestones are checked from
    // what each AI recorded, so an eliminated player still has to have made them
    let alive = (0..ps.len()).filter(|&p| g.world.players[p].alive).count();
    assert!(alive >= 3, "at most one of four Moderate AIs is eliminated in 30 minutes ({alive} alive)");
    for p in 0..ps.len() {
        let pl = &g.world.players[p];
        let b = brain(&g, p);
        let s = &b.stats;
        let feudal = s.era_reached.get(3).copied();
        assert!(feudal.is_some_and(|t| t <= 30.0 * 60.0), "P{p} ({:?}) reached the Feudal Era in 30 minutes (era {})", b.personality, pl.era);
        assert!(s.cities_reached.len() >= 2, "P{p} ({:?}) founded a second city", b.personality);
        let idle = s.idle_worker_sum as f64 / s.worker_sum.max(1) as f64;
        assert!(idle < 0.05, "P{p} keeps its workers employed (idle {:.1} %)", idle * 100.0);
        assert!(s.max_military >= 10, "P{p} fielded an army (max {})", s.max_military);
        assert!(pl.stats.techs_researched >= 10, "P{p} researched ({} techs)", pl.stats.techs_researched);
        kills += pl.stats.units_killed;
    }
    assert!(kills > 20, "the AIs fought ({kills} kills)");
    assert!(ps.iter().enumerate().any(|(p, _)| brain(&g, p).army.waves > 0), "attack waves were launched");
}

#[test]
fn hard_beats_easy_by_conquest() {
    let d = defs();
    let ps = [(Difficulty::Hard, Personality::Balanced), (Difficulty::Easy, Personality::Balanced)];
    let mut g = Game::new(d.clone(), ai_match(3, MapKind::Continental, &ps));
    run_minutes(&mut g, 45.0);
    let o = g.world.outcome.clone().expect("the match is decided within 45 minutes");
    assert_eq!(o.winning_team, Some(0), "Hard wins: {o:?}");
    assert!(o.time < 45.0 * 60.0);
    assert!(g.world.players[0].stats.cities_captured >= 1, "by capturing cities");
}

#[test]
fn water_maps_keep_developing() {
    let d = defs();
    let ps = [
        (Difficulty::Hard, Personality::Admiral),
        (Difficulty::Hard, Personality::Balanced),
        (Difficulty::Hard, Personality::Builder),
    ];
    for map in [MapKind::Islands, MapKind::Archipelago] {
        let mut g = Game::new(d.clone(), ai_match(5, map, &ps));
        run_minutes(&mut g, 16.0);
        let dock = d.building_id("dock").unwrap();
        for p in 0..ps.len() {
            let pl = &g.world.players[p];
            let s = &brain(&g, p).stats;
            assert!(pl.alive, "{map:?} P{p} alive");
            assert!(pl.era >= 2, "{map:?} P{p} reached era {} in 16 minutes", pl.era);
            let docks = g.world.owned(p as PlayerId).filter(|e| e.building_type() == Some(dock)).count();
            assert!(docks >= 1, "{map:?} P{p} built a dock");
            let idle = s.idle_worker_sum as f64 / s.worker_sum.max(1) as f64;
            assert!(idle < 0.05, "{map:?} P{p} keeps workers employed (idle {:.1} %)", idle * 100.0);
            let workers = g.world.owned(p as PlayerId).filter(|e| e.unit_type().is_some_and(|u| d.unit(u).class == UnitClass::Worker)).count();
            assert!(workers >= 15, "{map:?} P{p} grew its workforce ({workers})");
        }
    }
}

/// A digest of everything the AI's commands can influence.
fn digest(g: &Game) -> Vec<u64> {
    let mut v = vec![g.world.tick, g.world.entities.len() as u64];
    for e in g.world.entities.iter() {
        v.push(((e.id.index as u64) << 32) | e.id.generation as u64);
        v.push(e.pos.x.to_bits() as u64 | ((e.pos.y.to_bits() as u64) << 32));
        v.push(e.hp.to_bits() as u64);
    }
    for p in &g.world.players {
        for r in Resource::ALL {
            v.push(p.res[r].to_bits() as u64);
        }
        v.push(p.era as u64);
        v.push(p.pop as u64);
    }
    v
}

#[test]
fn ai_matches_are_deterministic_and_resume_after_load() {
    let d = defs();
    let ps = [
        (Difficulty::Toughest, Personality::Rusher),
        (Difficulty::Hard, Personality::Expansionist),
        (Difficulty::Moderate, Personality::Builder),
        (Difficulty::Easy, Personality::Admiral),
    ];
    let setup = ai_match(11, MapKind::Lakes, &ps);
    let mut a = Game::new(d.clone(), setup.clone());
    let mut b = Game::new(d.clone(), setup);
    run_minutes(&mut a, 5.0);
    run_minutes(&mut b, 5.0);
    assert_eq!(digest(&a), digest(&b), "same seed, same match");
    // save, load and continue: the loaded match must follow the original exactly
    let saved = a.save().expect("save");
    let mut c = Game::load(d.clone(), &saved).expect("load");
    run_minutes(&mut a, 3.0);
    run_minutes(&mut c, 3.0);
    assert_eq!(digest(&a), digest(&c), "a loaded match continues identically");
    let cmds: u64 = (0..ps.len()).map(|p| brain(&a, p).stats.commands).sum();
    assert!(cmds > 200, "the AIs were busy ({cmds} commands)");
}
