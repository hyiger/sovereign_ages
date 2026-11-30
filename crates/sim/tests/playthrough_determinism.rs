//! Determinism of full scripted matches: two identical runs produce identical
//! state hashes (also across rayon thread counts), and saving mid-game, loading
//! and continuing gives exactly the state of the uninterrupted run.
//!
//! The script issues commands as a pure function of the current world state, so
//! a run continued from a save receives exactly the same commands.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{fog, production};

/// One scripted decision step for player 0 (and a little for player 1), queued
/// with `Game::command` for the next tick. Never steps the game itself.
fn act(p: &mut Pilot) {
    let t = p.w().tick;
    let d = p.d();
    let me = 0;
    let city = match p.pl(me).capital {
        Some(c) => c,
        None => return,
    };
    let cpos = p.pos(city);
    let built = |p: &Pilot, id: &str| p.my_buildings(id).into_iter().find(|b| p.e(*b).is_constructed());
    let idle_workers = |p: &Pilot| p.idle("worker");
    match t {
        1 => {
            let ws = p.my_units("worker");
            for (k, (b, n)) in [("farm", 2usize), ("lumber_camp", 2), ("academy", 2), ("barracks", 1)].into_iter().enumerate() {
                let o = if b == "lumber_camp" { p.lumber_site(cpos, 6) } else { p.find_site(b, cpos, 20) };
                let Some(o) = o else { continue };
                let units: Vec<EntityId> = ws.iter().skip(k * 2).take(n).copied().collect();
                p.g.command(me, Command::Build { units, building: p.bt(b), origin: o, queue: false });
                // one placement per tick: later sites see the new foundation
                return;
            }
        }
        2..=4 => {
            // remaining opening buildings, one per tick
            let order = ["lumber_camp", "academy", "barracks"];
            let b = order[(t - 2) as usize];
            let o = if b == "lumber_camp" { p.lumber_site(cpos, 6) } else { p.find_site(b, cpos, 20) };
            if let Some(o) = o {
                let ws = p.my_units("worker");
                let units: Vec<EntityId> = ws.iter().skip(2 + (t as usize - 2) * 2).take(2).copied().collect();
                p.g.command(me, Command::Build { units, building: p.bt(b), origin: o, queue: false });
            }
        }
        _ => {}
    }
    if t % 40 == 0 {
        // keep the economy busy
        if let Some(farm) = built(p, "farm") {
            let idle = idle_workers(p);
            if !idle.is_empty() {
                p.g.command(me, Command::Gather { units: idle, building: farm, queue: false });
            }
        }
        if p.e(city).b().queue.is_empty() && p.my_units("worker").len() < 14 {
            p.g.command(me, Command::Train { building: city, line: p.line("worker"), count: 2 });
        }
        if let Some(a) = built(p, "academy") {
            if p.e(a).b().queue.is_empty() {
                let mut avail = production::available_techs(&d, p.w(), me, a);
                avail.sort();
                if let Some(tech) = avail.first() {
                    p.g.command(me, Command::Research { building: a, tech: *tech });
                } else if p.my_units("scholar").len() < 3 {
                    p.g.command(me, Command::Train { building: a, line: p.line("scholar"), count: 1 });
                }
            }
        }
        if p.pl(me).era == 0 && p.pl(me).non_upgrade_techs(&d) >= 2 && !p.pl(me).era_researching {
            p.g.command(me, Command::AdvanceEra { building: city });
        }
        if let Some(b) = built(p, "barracks") {
            if p.e(b).b().queue.len() < 2 {
                let line = if (t / 40) % 2 == 0 { "light_inf" } else { "heavy_inf" };
                p.g.command(me, Command::Train { building: b, line: p.line(line), count: 2 });
            }
        }
    }
    if t % 200 == 100 && p.pl(me).era >= 1 && p.my_buildings("market").is_empty() {
        if let Some(o) = p.find_site("market", cpos + Vec2::new(8.0, 8.0), 14) {
            let ws: Vec<EntityId> = p.my_units("worker").into_iter().take(3).collect();
            p.g.command(me, Command::Build { units: ws, building: p.bt("market"), origin: o, queue: false });
        }
    }
    if t % 200 == 150 {
        if let Some(m) = built(p, "market") {
            let cars = p.my_units("caravan");
            if cars.len() < 2 && p.e(m).b().queue.is_empty() {
                p.g.command(me, Command::Train { building: m, line: p.line("caravan"), count: 1 });
            }
            let idle: Vec<EntityId> = cars.into_iter().filter(|c| p.e(*c).u().order == Order::Idle).collect();
            if !idle.is_empty() {
                p.g.command(me, Command::Trade { units: idle, from: city, to: m });
            }
            if p.pl(me).res.food > 200.0 {
                p.g.command(me, Command::MarketSell { res: Resource::Food, amount: 100.0 });
            }
        }
    }
    // every 30 s the army attack-moves on the enemy capital
    if t % 600 == 300 {
        if let Some(ec) = p.pl(1).capital {
            let army: Vec<EntityId> = p
                .w()
                .owned(me)
                .filter(|e| e.unit_type().is_some_and(|u| d.unit(u).class.is_military()) && e.on_map())
                .map(|e| e.id)
                .collect();
            if army.len() >= 4 {
                p.g.command(me, Command::Attack { units: army, target: ec, queue: false });
            }
        }
    }
    // the opponent trains a few defenders and keeps them home
    if t == 200 {
        let ec = p.pl(1).capital.unwrap();
        p.g.command(1, Command::Train { building: ec, line: p.line("worker"), count: 3 });
    }
}

fn scripted_game(seed: u64) -> Pilot {
    Pilot::new(setup(MapKind::Continental, MapSize::Tiny, seed, StartResources::High))
}

fn run_script(p: &mut Pilot, until_tick: u64) {
    while p.w().tick < until_tick && !p.g.is_over() {
        act(p);
        p.step();
    }
}

#[test]
fn identical_runs_give_identical_hashes() {
    let mut a = scripted_game(71);
    let mut b = scripted_game(71);
    assert_eq!(state_hash(&a.g), state_hash(&b.g));
    for checkpoint in [600u64, 2400, 4800] {
        run_script(&mut a, checkpoint);
        run_script(&mut b, checkpoint);
        assert_eq!(state_hash(&a.g), state_hash(&b.g), "runs diverged by tick {checkpoint}");
    }
    // the script really played: buildings, research, an era, trade and fighting
    let w = &a.g.world;
    assert!(a.p().stats.buildings_built >= 4, "built {}", a.p().stats.buildings_built);
    assert!(a.p().stats.techs_researched >= 2);
    assert!(a.p().era >= 1, "reached the Bronze Era");
    assert!(a.p().stats.units_trained >= 8);
    assert!(a.events.iter().any(|e| matches!(e, GameEvent::UnderAttack { player: 1, .. })), "the army fought at the enemy city");
    assert!(w.entities.len() > 20);
    // a different seed gives a different game
    let mut c = scripted_game(72);
    run_script(&mut c, 600);
    run_script(&mut a, 4800);
    assert_ne!(state_hash(&c.g), state_hash(&a.g));
}

#[test]
fn results_do_not_depend_on_the_thread_count() {
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let many = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let ha = one.install(|| {
        let mut a = scripted_game(73);
        run_script(&mut a, 3600);
        state_hash(&a.g)
    });
    let hb = many.install(|| {
        let mut b = scripted_game(73);
        run_script(&mut b, 3600);
        state_hash(&b.g)
    });
    assert_eq!(ha, hb, "1-thread and 4-thread runs diverged");
}

#[test]
fn save_load_continue_matches_the_uninterrupted_run() {
    let mut a = scripted_game(74);
    // save while production, research, caravans and combat are in flight
    run_script(&mut a, 3300);
    let saved = a.g.save().expect("save");
    let mut b = Pilot::from_game(Game::load(defs(), &saved).expect("load"));
    assert_eq!(state_hash(&a.g), state_hash(&b.g), "loaded state equals the saved one");
    for checkpoint in [3301u64, 3320, 3600, 4200, 5400] {
        run_script(&mut a, checkpoint);
        run_script(&mut b, checkpoint);
        assert_eq!(state_hash(&a.g), state_hash(&b.g), "save/load run diverged by tick {checkpoint}");
    }
    assert!(a.w().tick == 5400 || a.g.is_over());
}

/// Regression: the spatial index is not saved; observers between ticks (the UI,
/// and the AI at the start of the next tick) must see the same stealth detection
/// in a loaded game as in the original one.
#[test]
fn stealth_detection_is_identical_after_load() {
    let mut p = Pilot::new(setup(MapKind::Steppe, MapSize::Tiny, 75, StartResources::Deathmatch));
    p.advance_to(3);
    let c = p.pos(p.capital());
    let o = p.find_site("capitol", c, 20).unwrap();
    let ws: Vec<EntityId> = p.my_units("worker").into_iter().take(5).collect();
    let cap = p.build_at("capitol", o, ws);
    p.wait_built(cap, 200.0);
    let spy = p.train_wait(cap, "spy", 1, 100.0)[0];
    // the enemy's scout (a detector) and the spy meet on neutral ground between the capitals
    let escout = p.units_of(1, "scout")[0];
    let mid = walkable_near(p.w(), (c + p.pos(p.capital_of(1))) * 0.5);
    assert_eq!(p.owner_at(mid), NEUTRAL);
    p.cmd_as(1, Command::Move { units: vec![escout], target: mid, queue: false, attack_move: false });
    let near = walkable_near(p.w(), mid + Vec2::new(3.0, 0.0));
    p.move_wait(vec![spy], near, 1.5, 300.0);
    p.run_until(120.0, |p| p.pos(escout).distance(mid) < 1.5);
    p.run(1.0);
    let d = p.d();
    assert!(p.e(spy).u().since_combat > 5.0, "the spy is out of combat");
    let seen = fog::is_entity_visible(&d, p.w(), 1, p.e(spy));
    assert!(seen, "the scout detects the spy");
    let g2 = Game::load(defs(), &p.g.save().unwrap()).unwrap();
    let e2 = g2.world.entities.get(spy).unwrap();
    assert_eq!(fog::is_entity_visible(&d, &g2.world, 1, e2), seen, "detection differs after load");
}
