//! Headless AI-vs-AI matches for integration testing, balance and profiling.
//!
//!   cargo run --release -p sovereign-sim --example autoplay -- [--players 4] [--minutes 30]
//!       [--seed 1] [--map continental] [--size medium] [--difficulty hard] [--games 1] [--quiet]
//!       [--difficulties hard,easy] [--personalities balanced,rusher] [--detail] [--profile-ai] [--every 300]
//!
//! `--difficulties` / `--personalities` set players one by one (comma-separated,
//! repeating the last entry); without them every player gets `--difficulty` and
//! personalities cycle through all five. `--detail` prints building counts with
//! each report. `--profile-ai` additionally times every AI think on a cloned
//! brain (results discarded) and reports the average cost per AI per tick.
//! The end of each game prints a milestone table per player.

use sovereign_sim::ai;
use sovereign_sim::prelude::*;
use std::sync::Arc;
use std::time::Instant;

fn parse<T: Copy + std::fmt::Debug>(all: &[T], v: &str) -> Option<T> {
    let v = v.to_lowercase();
    all.iter().copied().find(|k| format!("{k:?}").to_lowercase() == v)
}

fn main() {
    let mut players = 2usize;
    let mut minutes = 30.0f32;
    let mut seed = 1u64;
    let mut games = 1u32;
    let mut map = MapKind::Continental;
    let mut size = MapSize::Small;
    let mut difficulty = Difficulty::Hard;
    let mut difficulties: Vec<Difficulty> = Vec::new();
    let mut personalities: Vec<Personality> = Vec::new();
    let mut quiet = false;
    let mut detail = false;
    let mut profile = false;
    let mut every = 300.0f32;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--players" => players = it.next().and_then(|v| v.parse().ok()).unwrap_or(2),
            "--minutes" => minutes = it.next().and_then(|v| v.parse().ok()).unwrap_or(30.0),
            "--seed" => seed = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--games" => games = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--quiet" => quiet = true,
            "--detail" => detail = true,
            "--profile-ai" => profile = true,
            "--every" => every = it.next().and_then(|v| v.parse().ok()).unwrap_or(300.0),
            "--map" => map = parse(&MapKind::ALL, &it.next().unwrap_or_default()).unwrap_or(map),
            "--size" => size = parse(&MapSize::ALL, &it.next().unwrap_or_default()).unwrap_or(size),
            "--difficulty" => difficulty = parse(&Difficulty::ALL, &it.next().unwrap_or_default()).unwrap_or(difficulty),
            "--difficulties" => {
                difficulties = it.next().unwrap_or_default().split(',').filter_map(|v| parse(&Difficulty::ALL, v)).collect();
            }
            "--personalities" => {
                personalities = it.next().unwrap_or_default().split(',').filter_map(|v| parse(&Personality::ALL, v)).collect();
            }
            _ => eprintln!("unknown arg {a}"),
        }
    }
    let defs = Arc::new(sovereign_sim::data::load_embedded());
    let mut wins: Vec<u32> = vec![0; players];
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
                    difficulty: difficulties.get(i).or(difficulties.last()).copied().unwrap_or(difficulty),
                    personality: personalities
                        .get(i)
                        .or(personalities.last())
                        .copied()
                        .unwrap_or(Personality::ALL[i % Personality::ALL.len()]),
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
        let mut ai_secs = 0.0f64;
        let mut ai_worst = 0.0f64;
        let mut last_report = 0.0f32;
        for _ in 0..ticks {
            if profile {
                for b in game.ai.iter().flatten() {
                    if !game.world.players[b.player as usize].alive {
                        continue;
                    }
                    let mut clone = b.clone();
                    let ts = Instant::now();
                    let _ = ai::think(&defs, &game.world, &mut clone);
                    let el = ts.elapsed().as_secs_f64();
                    ai_secs += el;
                    ai_worst = ai_worst.max(el * 1000.0);
                }
            }
            let ts = Instant::now();
            game.step();
            worst_ms = worst_ms.max(ts.elapsed().as_secs_f64() * 1000.0);
            let _ = game.world.drain_events();
            if !quiet && game.world.time - last_report >= every {
                last_report = game.world.time;
                report(&defs, &game, false, detail);
            }
            if game.is_over() {
                break;
            }
        }
        let run_s = t1.elapsed().as_secs_f64() - if profile { ai_secs } else { 0.0 };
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
        if profile {
            let n_ai = game.ai.iter().flatten().count().max(1);
            println!(
                "   AI think cost: {:.4} ms per AI per tick on average, worst single think {:.2} ms",
                ai_secs * 1000.0 / (game.world.tick.max(1) as f64 * n_ai as f64),
                ai_worst
            );
        }
        report(&defs, &game, true, detail);
        milestones(&game);
        match &game.world.outcome {
            Some(o) => {
                println!("   outcome: team {:?} wins by {} at {:.0}s", o.winning_team, o.reason, o.time);
                if let Some(t) = o.winning_team {
                    for p in &game.world.players {
                        if p.team == t {
                            wins[p.id as usize] += 1;
                        }
                    }
                }
            }
            None => println!("   outcome: none (time limit of autoplay reached)"),
        }
    }
    if games > 1 {
        println!("== wins per player over {games} games: {wins:?}");
    }
}

fn fmt_t(t: Option<f32>) -> String {
    t.map_or("-".into(), |t| format!("{:.1}", t / 60.0))
}

fn milestones(game: &Game) {
    println!("   milestones (game minutes): player | diff/pers | era1 era2 era3 era4 era5 | city2 city3 | 1st wave waves raids | max mil | idle% maxidle | kills lost razed capt | sites placed/failed");
    for (i, b) in game.ai.iter().enumerate() {
        let Some(b) = b else { continue };
        let p = &game.world.players[i];
        let s = &b.stats;
        let era = |k: usize| fmt_t(s.era_reached.get(k).copied().filter(|_| k > 0));
        let city = |k: usize| fmt_t(s.cities_reached.get(k).copied());
        let idle = if s.worker_sum > 0 { s.idle_worker_sum as f64 * 100.0 / s.worker_sum as f64 } else { 0.0 };
        println!(
            "   P{} | {:?}/{:?} | {} {} {} {} {} | {} {} | {} {} {} | {} | {:.1}% {} | {} {} {} {} | {}/{}",
            i,
            b.difficulty,
            b.personality,
            era(1),
            era(2),
            era(3),
            era(4),
            era(5),
            city(1),
            city(2),
            fmt_t(b.army.first_wave),
            b.army.waves,
            b.army.raids,
            s.max_military,
            idle,
            s.max_idle,
            p.stats.units_killed,
            p.stats.units_lost,
            p.stats.buildings_razed,
            p.stats.cities_captured,
            s.cities_placed,
            s.site_failures
        );
    }
}

fn report(defs: &Defs, game: &Game, full: bool, detail: bool) {
    let w = &game.world;
    println!("-- t={:.0}s", w.time);
    for p in &w.players {
        let units = w.owned(p.id).filter(|e| e.is_unit()).count();
        let mil = w.owned(p.id).filter(|e| e.unit_type().map_or(false, |u| defs.unit(u).class.is_military())).count();
        let workers = w.owned(p.id).filter(|e| e.unit_type().map_or(false, |u| defs.unit(u).class == UnitClass::Worker)).count();
        let blds = w.owned(p.id).filter(|e| e.is_building()).count();
        println!(
            "   P{} {:<14} {:<18} alive={} era={} pop={}/{} units={} wrk={} mil={} bld={} cities={} terr={:.0}% res=[F{:.0} T{:.0} O{:.0} G{:.0} K{:.0} U{:.0}] rate/min=[F{:.0} T{:.0} O{:.0} G{:.0} K{:.0}] score={:.0}",
            p.id,
            p.name,
            defs.nation(p.nation).name,
            p.alive,
            p.era,
            p.pop,
            p.mods.pop_cap,
            units,
            workers,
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
        if detail {
            let mut counts: Vec<(String, usize)> = Vec::new();
            for e in w.owned(p.id) {
                let name = match e.kind {
                    EntityKind::Building(bt) => format!("{}{}", defs.building(bt).id, if e.is_constructed() { "" } else { "*" }),
                    EntityKind::Unit(ut) => defs.unit(ut).id.clone(),
                };
                match counts.iter_mut().find(|c| c.0 == name) {
                    Some(c) => c.1 += 1,
                    None => counts.push((name, 1)),
                }
            }
            counts.sort();
            let line: Vec<String> = counts.iter().map(|(n, c)| format!("{n}:{c}")).collect();
            println!("      {}", line.join(" "));
            let techs: Vec<&str> = defs.techs.iter().enumerate().filter(|(i, _)| p.techs[*i]).map(|(_, t)| t.id.as_str()).collect();
            println!("      techs: {}", techs.join(" "));
        }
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
