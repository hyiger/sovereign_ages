//! Scripted playthroughs: the opening economy on real generated maps.
//! Player 0 is driven with `Command`s only; the opponent is idle.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::economy;

/// Build a farm, a lumber camp and a mine with the starting workers, then check
/// that each resource's income appears and the stockpiles grow.
fn opening(kind: MapKind, seed: u64) -> Pilot {
    let mut p = Pilot::new(setup(kind, MapSize::Small, seed, StartResources::Standard));
    let city = p.capital();
    let cpos = p.pos(city);
    let workers = p.my_units("worker");
    assert!(workers.len() >= 5, "{kind:?}: start workers {}", workers.len());

    let farm = p.build("farm", cpos, workers[0..2].to_vec());
    let camp_o = p.lumber_site(cpos, 8).unwrap_or_else(|| panic!("{kind:?} seed {seed}: no lumber site with full forest"));
    let camp = p.build_at("lumber_camp", camp_o, workers[2..4].to_vec());
    let mine_o = p.mine_site(cpos).unwrap_or_else(|| panic!("{kind:?} seed {seed}: no mine site"));
    let mine = p.build_at("mine", mine_o, workers[4..6.min(workers.len())].to_vec());
    for b in [farm, camp, mine] {
        p.wait_built(b, 90.0);
    }
    // builders switch to gathering at the building they finished
    let ok = p.run_until(30.0, |p| [farm, camp, mine].iter().all(|b| economy::worker_count(p.w(), *b) >= 1));
    assert!(ok, "{kind:?} seed {seed}: builders did not start working: farm {} camp {} mine {}",
        economy::worker_count(p.w(), farm), economy::worker_count(p.w(), camp), economy::worker_count(p.w(), mine));
    let before = p.p().res;
    let gathered0 = p.p().stats.gathered;
    p.run(60.0);
    let after = p.p().res;
    let g = p.p().stats.gathered - gathered0;
    let rate = p.p().income_rate;
    // farm: 2 workers × 0.35/s; camp and mine: 1-2 workers each
    assert!(g.food > 30.0 && g.timber > 15.0 && g.ore > 15.0, "{kind:?} seed {seed}: gathered in 60 s {g:?}");
    assert!(after.timber > before.timber && after.ore > before.ore && after.food > before.food, "{kind:?}: {before:?} -> {after:?}");
    assert!(rate.food > 20.0 && rate.timber > 10.0 && rate.ore > 10.0, "{kind:?}: income rate {rate:?}");
    assert!(rate.gold > 15.0, "{kind:?}: city gold trickle in income rate {rate:?}");
    p
}

#[test]
fn opening_economy_on_many_maps() {
    for (kind, seed) in [
        (MapKind::Continental, 1),
        (MapKind::Highlands, 2),
        (MapKind::Steppe, 3),
        (MapKind::Desert, 4),
        (MapKind::Tundra, 5),
        (MapKind::Rivers, 6),
        (MapKind::Peninsula, 7),
        (MapKind::Lakes, 8),
        (MapKind::Islands, 9),
        (MapKind::Archipelago, 10),
    ] {
        opening(kind, seed);
    }
}

/// Two full farms (8 workers) out-gather the Founding Food cap: the raw rate
/// exceeds the cap, the credited rate does not (trickle aside), and the HUD's
/// at-cap indicator lights up.
#[test]
fn gather_cap_clips_food_income() {
    let mut p = opening(MapKind::Continental, 21);
    let city = p.capital();
    let cpos = p.pos(city);
    let farm1 = p.my_buildings("farm")[0];
    // train workers for a second farm and to fill the first one
    let new = p.train_wait(city, "worker", 5, 200.0);
    let farm2 = p.build("farm", cpos, new[0..2].to_vec());
    p.wait_built(farm2, 60.0);
    p.cmd(Command::Gather { units: new[2..4].to_vec(), building: farm1, queue: false });
    p.cmd(Command::Gather { units: vec![new[4]], building: farm2, queue: false });
    // one more worker to fill farm 2
    let extra = p.train_wait(city, "worker", 1, 60.0);
    p.cmd(Command::Gather { units: extra, building: farm2, queue: false });
    let full = p.run_until(60.0, |p| economy::worker_count(p.w(), farm1) == 4 && economy::worker_count(p.w(), farm2) == 4);
    assert!(full, "farms {} / {}", economy::worker_count(p.w(), farm1), economy::worker_count(p.w(), farm2));
    // a fifth worker cannot join a full farm
    let spare = p.train_wait(city, "worker", 1, 60.0)[0];
    p.cmd(Command::Gather { units: vec![spare], building: farm1, queue: false });
    p.run(20.0);
    assert_eq!(economy::worker_count(p.w(), farm1), 4, "farm capacity is 4");
    assert!(!p.w().entities.get(farm1).unwrap().b().workers.contains(&spare) || economy::worker_count(p.w(), farm1) <= 4);

    p.run(30.0);
    let cap = p.p().mods.gather_cap[Resource::Food.idx()];
    let trickle = p.p().mods.income[Resource::Food.idx()];
    let raw = economy::raw_gather_rate(p.w(), 0).food;
    let credited = p.p().income_rate.food;
    assert!(raw > cap * 1.1, "8 farm workers (raw {raw:.1}/min) should exceed the cap {cap}");
    assert!(credited <= cap + trickle + 2.0, "credited {credited:.1}/min exceeds cap {cap} + trickle {trickle}");
    assert!(credited >= cap * 0.9, "credited {credited:.1}/min should sit at the cap {cap}");
    assert!(economy::at_cap(p.w(), 0, Resource::Food), "HUD at-cap flag");
    // over one minute exactly the cap (+ trickle) is credited
    let f0 = p.p().stats.gathered.food;
    p.run(60.0);
    let got = p.p().stats.gathered.food - f0;
    assert!((got - (cap + trickle)).abs() < 3.0, "gathered {got:.1} in 60 s, expected cap {cap} + trickle {trickle}");
}

/// Idle workers find work by themselves; a worker ordered to stop goes idle and
/// (after the auto-gather delay) re-joins a nearby gather building with room.
#[test]
fn idle_workers_auto_gather() {
    let mut p = opening(MapKind::Steppe, 31);
    let farm = p.my_buildings("farm")[0];
    let w = p.e(farm).b().workers.clone();
    let u = w[0];
    p.cmd(Command::Stop { units: vec![u] });
    assert_eq!(p.e(u).u().order, Order::Idle);
    let ok = p.run_until(20.0, |p| matches!(p.e(u).u().order, Order::Gather { .. }));
    assert!(ok, "stopped worker did not look for work: {:?}", p.e(u).u().order);
}
