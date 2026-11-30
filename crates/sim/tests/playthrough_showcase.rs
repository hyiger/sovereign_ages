//! A human-style opening played through `Game::command` only, as a smoke test
//! of a real session and a source of save files for screenshots.
//!
//! `cargo test -p sovereign-sim --release --test playthrough_showcase -- --ignored --nocapture`
//! plays ~12 game-minutes (farms, lumber, ore, more workers, barracks and
//! infantry, academy and two techs, the Bronze Era, a second city) and, when
//! `SHOWCASE_SAVE` is set, writes the game there in the client's save format
//! (`sovereign-app --load <file>` opens it).

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::production;

/// Workers not busy building (idle or gathering), most-idle first.
fn free_workers(p: &Pilot, n: usize) -> Vec<EntityId> {
    let mut ws: Vec<(u8, EntityId)> = p
        .my_units("worker")
        .into_iter()
        .filter_map(|w| match p.e(w).u().order {
            Order::Build { .. } => None,
            Order::Idle => Some((0, w)),
            _ => Some((1, w)),
        })
        .collect();
    ws.sort();
    ws.into_iter().take(n).map(|(_, w)| w).collect()
}

/// Place a building without panicking; logs and returns None on failure.
fn try_build(p: &mut Pilot, id: &str, origin: Option<IVec2>, n: usize, log: &mut Vec<String>) -> Option<EntityId> {
    let ws = free_workers(p, n);
    let Some(o) = origin else {
        log.push(format!("{:>6.0}s  no site for {id}", p.time()));
        return None;
    };
    let bt = p.bt(id);
    match p.try_cmd(Command::Build { units: ws, building: bt, origin: o, queue: false }) {
        Ok(()) => {
            let b = p.last_tick.iter().rev().find_map(|e| match e {
                GameEvent::BuildingPlaced { player: 0, id } => Some(*id),
                _ => None,
            });
            log.push(format!("{:>6.0}s  placed {id} at {o}", p.time()));
            b
        }
        Err(e) => {
            log.push(format!("{:>6.0}s  {id} refused: {e:?}", p.time()));
            None
        }
    }
}

fn try_cmd(p: &mut Pilot, what: &str, c: Command, log: &mut Vec<String>) -> bool {
    match p.try_cmd(c) {
        Ok(()) => {
            log.push(format!("{:>6.0}s  {what}", p.time()));
            true
        }
        Err(e) => {
            log.push(format!("{:>6.0}s  {what} refused: {e:?}", p.time()));
            false
        }
    }
}

fn status(p: &Pilot) -> String {
    let pl = p.p();
    let r = pl.res;
    format!(
        "t={:.0}s era={} pop={}/{} food={:.0} timber={:.0} ore={:.0} gold={:.0} know={:.0} workers={} inf={} buildings={}",
        p.time(),
        pl.era,
        pl.pop,
        pl.mods.pop_cap,
        r.food,
        r.timber,
        r.ore,
        r.gold,
        r.knowledge,
        p.my_units("worker").len(),
        p.my_units("light_inf").len(),
        p.w().owned(0).filter(|e| e.is_building()).count()
    )
}

#[test]
#[ignore]
fn human_opening() {
    let mut s = setup(MapKind::Continental, MapSize::Medium, 7, StartResources::Standard);
    s.players[0].name = "You".into();
    s.players[1].name = "Rival".into();
    let mut p = Pilot::new(s);
    let mut log = Vec::new();
    let city = p.capital();
    let c = p.pos(city);
    println!("start: {}", status(&p));

    // opening: two farms, a lumber camp, more workers from the city
    let o = p.find_site("farm", c, 9);
    let f1 = try_build(&mut p, "farm", o, 2, &mut log);
    let o = p.lumber_site(c, 12);
    try_build(&mut p, "lumber_camp", o, 2, &mut log);
    { let l = p.line("worker"); try_cmd(&mut p, "train 5 workers", Command::Train { building: city, line: l, count: 5 }, &mut log); }
    let scout = p.my_units("scout");
    let enemy = p.pos(p.capital_of(1));
    try_cmd(&mut p, "scout toward the rival", Command::Move { units: scout, target: (c + enemy) * 0.5, queue: false, attack_move: false }, &mut log);
    if let Some(f) = f1 {
        p.run_until(60.0, |p| p.e(f).is_constructed());
    }
    let o = p.find_site("farm", c, 9);
    try_build(&mut p, "farm", o, 2, &mut log);
    p.run(40.0);
    println!("{}", status(&p));

    // ore, a third farm, more workers
    let o = p.mine_site(c);
    try_build(&mut p, "mine", o, 3, &mut log);
    { let l = p.line("worker"); try_cmd(&mut p, "train 4 workers", Command::Train { building: city, line: l, count: 4 }, &mut log); }
    p.run(50.0);
    let o = p.find_site("farm", c, 9);
    try_build(&mut p, "farm", o, 2, &mut log);
    p.run(60.0);
    println!("{}", status(&p));

    // military and research
    let o = p.find_site("barracks", c + Vec2::new(0.0, 8.0), 14);
    let barracks = try_build(&mut p, "barracks", o, 3, &mut log);
    let o = p.find_site("academy", c - Vec2::new(0.0, 8.0), 14);
    let academy = try_build(&mut p, "academy", o, 3, &mut log);
    if let Some(b) = barracks {
        p.run_until(120.0, |p| p.e(b).is_constructed());
        { let l = p.line("light_inf"); try_cmd(&mut p, "train 5 light infantry", Command::Train { building: b, line: l, count: 5 }, &mut log); }
    }
    if let Some(a) = academy {
        p.run_until(90.0, |p| p.e(a).is_constructed());
        { let l = p.line("scholar"); try_cmd(&mut p, "train 2 scholars", Command::Train { building: a, line: l, count: 2 }, &mut log); }
    }
    p.run(60.0);
    println!("{}", status(&p));

    // two techs, then the next era
    if let Some(a) = academy {
        let mut done = 0;
        for _ in 0..6 {
            if done >= 2 {
                break;
            }
            let mut avail = production::available_techs(&p.d(), p.w(), 0, a);
            let d = p.d();
            avail.sort_by(|x, y| p.w().tech_cost(&d, 0, *x).total().total_cmp(&p.w().tech_cost(&d, 0, *y).total()));
            let Some(&t) = avail.first() else { break };
            let name = d.tech(t).id.clone();
            if try_cmd(&mut p, &format!("research {name}"), Command::Research { building: a, tech: t }, &mut log) {
                p.run_until(150.0, |p| p.p().has_tech(t));
                done += 1;
            } else {
                p.run(30.0);
            }
        }
    }
    let era0 = p.p().era;
    for _ in 0..6 {
        if try_cmd(&mut p, "advance era", Command::AdvanceEra { building: city }, &mut log) {
            p.run_until(180.0, |p| p.p().era > era0);
            break;
        }
        p.run(30.0);
    }
    println!("{}", status(&p));

    // expand: a second city toward the map centre
    let centre = Vec2::new(p.w().map.w as f32, p.w().map.h as f32) * 0.5;
    let toward = c + (centre - c).normalize_or_zero() * 24.0;
    let o = p.find_site("city", toward, 14);
    if let Some(nc) = try_build(&mut p, "city", o, 4, &mut log) {
        p.run_until(150.0, |p| p.e(nc).is_constructed());
    }
    // gather the infantry in front of the capital
    let inf = p.my_units("light_inf");
    let rally = walkable_near(p.w(), c + (enemy - c).normalize_or_zero() * 10.0);
    try_cmd(&mut p, "army to the front", Command::Move { units: inf, target: rally, queue: false, attack_move: true }, &mut log);
    p.run(30.0);
    println!("{}", status(&p));
    for l in &log {
        println!("{l}");
    }

    let pl = p.p();
    assert!(pl.era >= 1, "reached the Bronze Era");
    assert!(p.my_units("worker").len() >= 10, "grew the workforce");
    assert!(!p.my_units("light_inf").is_empty(), "trained an army");

    if let Ok(path) = std::env::var("SHOWCASE_SAVE") {
        let body = p.g.save().expect("save");
        std::fs::write(&path, format!("// sovereign-ages-save v1 viewer=0\n{body}")).expect("write save");
        println!("saved to {path}");
    }
}
