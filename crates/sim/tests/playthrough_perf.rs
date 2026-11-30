//! Per-tick cost of a large battle on a real generated map: 8 players with ~150
//! units each march at each other and fight, driven by `Command`s through the
//! normal pipeline. Ignored by default (timing); run with
//! `cargo test -p sovereign-sim --release --test playthrough_perf -- --ignored --nocapture`.
//!
//! The armies are spawned directly (training 1200 units would take an hour of game
//! time); everything after that goes through `Command`s and `Game::step` (or, for
//! the per-system breakdown, the same system sequence called one by one).

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{self, commands};
use std::time::Instant;

const PLAYERS: usize = 8;
const UNITS: usize = 150;

fn battle(seed: u64) -> Pilot {
    let d = defs();
    let mut s = setup(MapKind::Continental, MapSize::Large, seed, StartResources::Deathmatch);
    s.players = (0..PLAYERS)
        .map(|i| PlayerSetup {
            name: format!("P{i}"),
            nation: d.nations.first().map(|n| n.id.clone()),
            team: i as u8,
            color: PLAYER_COLORS[i],
            controller: Controller::Human,
            ..Default::default()
        })
        .collect();
    let mut p = Pilot::new(s);
    let lines = ["heavy_inf", "light_inf", "ranged_inf", "ranged_inf", "light_cav", "heavy_cav", "siege"];
    for pl in 0..PLAYERS as u8 {
        p.g.world.players[pl as usize].era = 1;
        let c = p.pos(p.capital_of(pl));
        for k in 0..UNITS {
            let line = d.line_id(lines[k % lines.len()]).unwrap();
            let tiers = &d.line_tiers[line.idx()];
            let ut = *tiers.iter().find(|t| d.unit(**t).era <= 1).unwrap_or(&tiers[0]);
            let a = k as f32 * 0.61;
            let r = 4.0 + (k / 12) as f32 * 0.9;
            let pos = walkable_near(p.w(), c + Vec2::new(a.cos(), a.sin()) * r);
            p.g.world.spawn_unit(&d, pl, ut, pos);
        }
        p.g.world.players[pl as usize].mods_dirty = true;
    }
    p.g.world.refresh_mods(&d);
    p
}

/// Every army attack-moves toward the capital of its neighbour (0↔1, 2↔3, …).
fn orders(p: &Pilot) -> Vec<(PlayerId, Command)> {
    let d = p.d();
    let mut out = Vec::new();
    for pl in 0..PLAYERS as u8 {
        let foe = pl ^ 1;
        let a = p.pos(p.capital_of(pl));
        let b = p.pos(p.capital_of(foe));
        let target = walkable_near(p.w(), a + (b - a) * 0.55);
        let units: Vec<EntityId> = p
            .w()
            .owned(pl)
            .filter(|e| e.unit_type().is_some_and(|u| d.unit(u).class.is_military()))
            .map(|e| e.id)
            .collect();
        out.push((pl, Command::Move { units, target, queue: false, attack_move: true }));
    }
    out
}

fn army(w: &mut World, d: &Defs, owner: PlayerId, origin: Vec2, n: usize) -> Vec<EntityId> {
    let ut = d.line_tiers[d.line_id("heavy_inf").unwrap().idx()][0];
    (0..n).map(|i| w.spawn_unit(d, owner, ut, origin + Vec2::new((i % 15) as f32 * 0.9, (i / 15) as f32 * 0.9))).collect()
}

fn pending(w: &World, ids: &[EntityId]) -> usize {
    ids.iter().filter(|&&u| w.entities.get(u).unwrap().u().mv.pending).count()
}

fn tick(d: &Defs, w: &mut World) {
    w.tick += 1;
    w.rebuild_spatial(d);
    systems::behavior::update(d, w);
    systems::movement::update(d, w);
}

/// Regression (perf): a group move over open ground has a one-waypoint (straight)
/// leader path, which members could not share, so every member ran its own A* and a
/// 150-unit order took two ticks of up to 96 full solves. Members now walk parallel
/// straight lines and are all answered in the order's tick.
#[test]
fn straight_group_move_is_shared_in_one_tick() {
    let d = defs();
    let mut w = World::new_flat(&d, 160, 160, 1);
    let units = army(&mut w, &d, 0, Vec2::new(10.5, 10.5), 150);
    commands::apply(&d, &mut w, 0, &Command::Move { units: units.clone(), target: Vec2::new(120.0, 100.0), queue: false, attack_move: false }).unwrap();
    tick(&d, &mut w);
    assert_eq!(pending(&w, &units), 0, "every member answered in the order's tick");
    // straight paths: one waypoint each, to the member's own formation slot
    for &u in &units {
        let us = w.entities.get(u).unwrap().u();
        assert_eq!(us.path.len(), 1, "straight line");
        assert!(us.mv.group_speed.is_some(), "moves with the group");
    }
    for _ in 0..1600 {
        tick(&d, &mut w);
    }
    let arrived = units.iter().filter(|&&u| w.entities.get(u).unwrap().pos.distance(Vec2::new(120.0, 100.0)) < 12.0).count();
    assert_eq!(arrived, units.len());
}

/// Regression (perf): orders to many large armies in one tick derived every member's
/// path at once (1200 units: a 15+ ms tick). At most `SHARE_BUDGET` members are served
/// per tick; later armies wait a tick and still move as groups.
#[test]
fn burst_of_army_orders_is_spread_over_ticks() {
    use sovereign_sim::systems::movement::SHARE_BUDGET;
    let d = defs();
    let mut w = World::new_flat(&d, 200, 200, 4);
    // four players (pop caps keep any one player far below a thousand units)
    let armies: Vec<Vec<EntityId>> = (0..4).map(|k| army(&mut w, &d, k as PlayerId, Vec2::new(10.5 + 45.0 * k as f32, 10.5), 150)).collect();
    for (k, a) in armies.iter().enumerate() {
        let target = Vec2::new(20.0 + 45.0 * k as f32, 170.0);
        commands::apply(&d, &mut w, k as PlayerId, &Command::Move { units: a.clone(), target, queue: false, attack_move: false }).unwrap();
    }
    tick(&d, &mut w);
    let waiting: Vec<usize> = armies.iter().map(|a| pending(&w, a)).collect();
    let served: usize = waiting.iter().map(|p| 150 - p).sum();
    assert!(served <= SHARE_BUDGET, "served {served} > budget: {waiting:?}");
    assert!(waiting.iter().any(|p| *p == 150), "a whole army waits: {waiting:?}");
    for _ in 0..4 {
        tick(&d, &mut w);
    }
    for a in &armies {
        assert_eq!(pending(&w, a), 0, "served within a few ticks");
        for &u in a {
            assert!(w.entities.get(u).unwrap().u().mv.group_speed.is_some(), "deferred armies still move as groups");
        }
    }
}

#[test]
#[ignore]
fn eight_armies_battle_tick_cost() {
    battle_tick_cost("all threads");
}

/// The same on one thread: the total work per tick, an upper bound for the
/// multi-threaded tick that is far less sensitive to other load on the machine.
#[test]
#[ignore]
fn eight_armies_battle_tick_cost_single_thread() {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    pool.install(|| battle_tick_cost("1 thread"));
}

fn battle_tick_cost(label: &str) {
    println!("[{label}]");
    let mut p = battle(81);
    let d = p.d();
    let units0 = p.w().entities.iter().filter(|e| e.is_unit()).count();
    println!("map {}x{}, entities {}, units {units0}", p.w().map.w, p.w().map.h, p.w().entities.len());
    for (pl, c) in orders(&p) {
        p.g.command(pl, c);
    }
    let ticks = 2400;
    let mut times = Vec::with_capacity(ticks);
    for t in 0..ticks {
        if t % 400 == 399 {
            // re-issue: survivors keep pressing on
            for (pl, c) in orders(&p) {
                p.g.command(pl, c);
            }
        }
        let t0 = Instant::now();
        p.g.step();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        p.g.world.drain_events();
    }
    let killed: u32 = p.w().players.iter().map(|pl| pl.stats.units_killed).sum();
    let units1 = p.w().entities.iter().filter(|e| e.is_unit()).count();
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    let p95 = sorted[sorted.len() * 95 / 100];
    let worst = sorted[sorted.len() - 1];
    for (k, chunk) in times.chunks(400).enumerate() {
        let a = chunk.iter().sum::<f64>() / chunk.len() as f64;
        let w = chunk.iter().copied().fold(0.0, f64::max);
        println!("  ticks {:>4}-{:>4}: avg {a:.3} ms, worst {w:.3} ms", k * 400, k * 400 + chunk.len());
    }
    let over = times.iter().filter(|t| **t > 4.0).count();
    let p99 = sorted[sorted.len() * 99 / 100];
    println!(
        "Game::step: avg {avg:.3} ms, p95 {p95:.3} ms, p99 {p99:.3} ms, worst {worst:.3} ms, ticks > 4 ms: {over}/{ticks}; units {units0} -> {units1}, killed {killed}"
    );
    assert!(killed > 100, "the armies fought ({killed} kills)");
    let _ = d;
}

/// The same battle, stepping the systems one by one to see where the time goes.
#[test]
#[ignore]
fn eight_armies_battle_system_breakdown() {
    let mut p = battle(81);
    let d = p.d();
    let names = ["commands", "spatial", "production", "behavior", "movement", "combat", "economy", "territory", "fog", "mods", "victory", "cleanup", "spatial-end"];
    let mut acc = vec![0.0f64; names.len()];
    let mut worst = vec![0.0f64; names.len()];
    let ticks = 2400;
    let mut pending: Vec<PlayerCommand> = orders(&p).into_iter().map(|(player, cmd)| PlayerCommand { player, cmd }).collect();
    for t in 0..ticks {
        if t % 400 == 399 {
            pending = orders(&p).into_iter().map(|(player, cmd)| PlayerCommand { player, cmd }).collect();
        }
        let w = &mut p.g.world;
        w.tick += 1;
        w.time += w.dt(&d);
        for e in w.entities.iter_mut() {
            e.prev_pos = e.pos;
        }
        let mut lap = Instant::now();
        let mut k = 0;
        let mut this = vec![0.0f64; names.len()];
        let mut mark = |k: &mut usize, lap: &mut Instant| {
            let ms = lap.elapsed().as_secs_f64() * 1000.0;
            acc[*k] += ms;
            worst[*k] = worst[*k].max(ms);
            this[*k] = ms;
            *k += 1;
            *lap = Instant::now();
        };
        commands::apply_all(&d, w, &std::mem::take(&mut pending));
        mark(&mut k, &mut lap);
        w.rebuild_spatial(&d);
        mark(&mut k, &mut lap);
        systems::production::update(&d, w);
        mark(&mut k, &mut lap);
        systems::behavior::update(&d, w);
        mark(&mut k, &mut lap);
        systems::movement::update(&d, w);
        mark(&mut k, &mut lap);
        systems::combat::update(&d, w);
        mark(&mut k, &mut lap);
        systems::economy::update(&d, w);
        mark(&mut k, &mut lap);
        systems::territory::update(&d, w);
        mark(&mut k, &mut lap);
        systems::fog::update(&d, w);
        mark(&mut k, &mut lap);
        w.refresh_mods(&d);
        mark(&mut k, &mut lap);
        systems::victory::update(&d, w);
        mark(&mut k, &mut lap);
        w.cleanup_dead(&d);
        mark(&mut k, &mut lap);
        w.rebuild_spatial(&d);
        mark(&mut k, &mut lap);
        w.drain_events();
        let sum: f64 = this.iter().sum();
        if sum > 4.0 {
            let top: Vec<String> = names.iter().zip(&this).filter(|(_, ms)| **ms > 0.5).map(|(n, ms)| format!("{n} {ms:.2}")).collect();
            println!("  slow tick {}: {sum:.2} ms ({})", w.tick, top.join(", "));
        }
    }
    let total: f64 = acc.iter().sum::<f64>() / ticks as f64;
    for (i, n) in names.iter().enumerate() {
        println!("  {n:<12} avg {:>7.3} ms  worst {:>7.3} ms", acc[i] / ticks as f64, worst[i]);
    }
    println!("  total        avg {total:>7.3} ms");
}
