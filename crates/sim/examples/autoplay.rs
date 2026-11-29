//! Headless AI-vs-AI matches for integration testing, balance and profiling.
//!
//!   cargo run --release -p sovereign-sim --example autoplay -- [--players 4] [--minutes 30]
//!       [--seed 1] [--map continental] [--size medium] [--difficulty hard] [--games 1] [--quiet]

use sovereign_sim::prelude::*;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let mut players = 2usize;
    let mut minutes = 30.0f32;
    let mut seed = 1u64;
    let mut games = 1u32;
    let mut map = MapKind::Continental;
    let mut size = MapSize::Small;
    let mut difficulty = Difficulty::Hard;
    let mut quiet = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--players" => players = it.next().and_then(|v| v.parse().ok()).unwrap_or(2),
            "--minutes" => minutes = it.next().and_then(|v| v.parse().ok()).unwrap_or(30.0),
            "--seed" => seed = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--games" => games = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--quiet" => quiet = true,
            "--map" => {
                let v = it.next().unwrap_or_default().to_lowercase();
                map = MapKind::ALL.iter().copied().find(|k| format!("{k:?}").to_lowercase() == v).unwrap_or(map);
            }
            "--size" => {
                let v = it.next().unwrap_or_default().to_lowercase();
                size = MapSize::ALL.iter().copied().find(|k| format!("{k:?}").to_lowercase() == v).unwrap_or(size);
            }
            "--difficulty" => {
                let v = it.next().unwrap_or_default().to_lowercase();
                difficulty = Difficulty::ALL.iter().copied().find(|k| format!("{k:?}").to_lowercase() == v).unwrap_or(difficulty);
            }
            _ => eprintln!("unknown arg {a}"),
        }
    }
    let defs = Arc::new(sovereign_sim::data::load_embedded());
    for g in 0..games {
        let s = seed + g as u64;
        let mut setup = MatchSetup { seed: s, map_kind: map, map_size: size, ..Default::default() };
        setup.players = (0..players)
            .map(|i| PlayerSetup {
                name: format!("AI {}", i + 1),
                nation: None,
                team: i as u8,
                color: PLAYER_COLORS[i % 8],
                controller: Controller::Ai {
                    difficulty,
                    personality: Personality::ALL[i % Personality::ALL.len()],
                },
                ..Default::default()
            })
            .collect();
        let t0 = Instant::now();
        let mut game = Game::new(defs.clone(), setup);
        let setup_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let ticks = (minutes * 60.0 * defs.rules.ticks_per_second as f32) as u64;
        let t1 = Instant::now();
        let mut worst_ms = 0.0f64;
        let mut last_report = 0.0f32;
        for _ in 0..ticks {
            let ts = Instant::now();
            game.step();
            worst_ms = worst_ms.max(ts.elapsed().as_secs_f64() * 1000.0);
            let _ = game.world.drain_events();
            if !quiet && game.world.time - last_report >= 300.0 {
                last_report = game.world.time;
                report(&defs, &game, false);
            }
            if game.is_over() {
                break;
            }
        }
        let run_s = t1.elapsed().as_secs_f64();
        println!(
            "== game {} seed {} map {:?}/{:?}: {:.0} game-s in {:.2} real-s ({:.0}x), mapgen+setup {:.0} ms, avg tick {:.3} ms, worst {:.2} ms, entities {}",
            g + 1,
            s,
            map,
            size,
            game.world.time,
            run_s,
            game.world.time as f64 / run_s.max(1e-9),
            setup_ms,
            run_s * 1000.0 / game.world.tick.max(1) as f64,
            worst_ms,
            game.world.entities.len()
        );
        report(&defs, &game, true);
        match &game.world.outcome {
            Some(o) => println!("   outcome: team {:?} wins by {} at {:.0}s", o.winning_team, o.reason, o.time),
            None => println!("   outcome: none (time limit of autoplay reached)"),
        }
    }
}

fn report(defs: &Defs, game: &Game, full: bool) {
    let w = &game.world;
    println!("-- t={:.0}s", w.time);
    for p in &w.players {
        let units = w.owned(p.id).filter(|e| e.is_unit()).count();
        let mil = w
            .owned(p.id)
            .filter(|e| e.unit_type().map_or(false, |u| defs.unit(u).class.is_military()))
            .count();
        let blds = w.owned(p.id).filter(|e| e.is_building()).count();
        println!(
            "   P{} {:<14} {:<18} alive={} era={} pop={}/{} units={} mil={} bld={} cities={} terr={:.0}% res=[F{:.0} T{:.0} O{:.0} G{:.0} K{:.0} U{:.0}] rate/min=[F{:.0} T{:.0} O{:.0} G{:.0} K{:.0}] score={:.0}",
            p.id,
            p.name,
            defs.nation(p.nation).name,
            p.alive,
            p.era,
            p.pop,
            p.mods.pop_cap,
            units,
            mil,
            blds,
            p.city_count,
            p.territory_frac * 100.0,
            p.res.food,
            p.res.timber,
            p.res.ore,
            p.res.gold,
            p.res.knowledge,
            p.res.fuel,
            p.income_rate.food,
            p.income_rate.timber,
            p.income_rate.ore,
            p.income_rate.gold,
            p.income_rate.knowledge,
            p.score
        );
        if full {
            let s = &p.stats;
            println!(
                "      trained={} killed={} lost={} built={} razed={} bld_lost={} captured={} techs={} gathered={:.0}",
                s.units_trained,
                s.units_killed,
                s.units_lost,
                s.buildings_built,
                s.buildings_razed,
                s.buildings_lost,
                s.cities_captured,
                s.techs_researched,
                s.gathered.total()
            );
        }
    }
}
