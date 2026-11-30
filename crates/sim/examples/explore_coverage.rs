//! Coverage of the Explore order against scripted scouts.
//!
//!   cargo run --release -p sovereign-sim --example explore_coverage -- [--size medium] [--minutes 10]
//!       [--seeds 11,12,13] [--scouts 1] [--maps continental,islands] [--strategies naive,frontier,explore]
//!       [--trail DIR]
//!
//! For each map kind, player 0's starting scout (plus `--scouts N-1` more spawned
//! next to it) explores for `--minutes` game minutes while the opponent (a passive
//! human) does nothing. Strategies:
//! * naive:    a script that moves each scout to `fog::nearest_unexplored` (a 4-tile
//!   lattice, straight-line nearest, any terrain) whenever its last target has been
//!   seen or its walk ended — what a simple script would do;
//! * frontier: the classic greedy frontier explorer: move to the unexplored tile with
//!   the shortest path the scout can walk (a flood fill over its own domain), re-planned
//!   on the same triggers;
//! * explore:  one `Command::Explore`.
//!
//! Reported per run: explored share of the whole map at 1, 2, 5 and 10 minutes; the
//! share of the tiles the scouts could reach (their own domain, no ferrying) that
//! got explored, and the minutes until 50 / 75 / 90 % of them were explored; the
//! revisit ratio — the share of the distance walked over tiles that had been
//! explored more than `REVISIT_SECS` before the scout stepped on them (known land
//! crossed again, not land it was just discovering), until 90 % of the reachable
//! tiles were explored and over the whole run; the time the first `ExploreFinished`
//! arrived (explore only); the worst tick. Rows average over the seeds. `--trail DIR`
//! also writes a picture per run (`DIR/<map>-<strategy>.ppm`): explored terrain
//! bright, unexplored dark, the scouts' trails from yellow (start) to red (end),
//! magenta where they walked over land known before (revisits).

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{fog, movement, pathfind};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

/// A step lands on "already known" land when its tile was explored this long before.
const REVISIT_SECS: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    Naive,
    Frontier,
    Explore,
}

impl Strategy {
    const ALL: [Strategy; 3] = [Strategy::Naive, Strategy::Frontier, Strategy::Explore];
}

fn parse<T: Copy + std::fmt::Debug>(all: &[T], v: &str) -> Option<T> {
    let v = v.to_lowercase();
    all.iter().copied().find(|k| format!("{k:?}").to_lowercase() == v)
}

fn setup(defs: &Defs, kind: MapKind, size: MapSize, seed: u64) -> MatchSetup {
    let nation = defs.nations.first().map(|n| n.id.clone());
    MatchSetup {
        seed,
        map_kind: kind,
        map_size: size,
        players: (0..2)
            .map(|i| PlayerSetup { name: format!("P{i}"), nation: nation.clone(), team: i as u8, color: PLAYER_COLORS[i], controller: Controller::Human, ..Default::default() })
            .collect(),
        ..Default::default()
    }
}

const DIRS4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Tiles reachable from `from` for `domain` (no ferrying).
fn reachable(map: &Map, domain: Domain, from: Vec2) -> Vec<bool> {
    let (w, h) = (map.w as i32, map.h as i32);
    let mut seen = vec![false; (w * h) as usize];
    let Some(s) = pathfind::nearest_passable(map, domain, false, from, 16, None) else { return seen };
    let mut stack = vec![s];
    seen[(s.y * w + s.x) as usize] = true;
    while let Some(t) = stack.pop() {
        for (dx, dy) in DIRS4 {
            let n = IVec2::new(t.x + dx, t.y + dy);
            if n.x < 0 || n.y < 0 || n.x >= w || n.y >= h {
                continue;
            }
            let i = (n.y * w + n.x) as usize;
            if !seen[i] && pathfind::passable(map, domain, false, n) {
                seen[i] = true;
                stack.push(n);
            }
        }
    }
    seen
}

/// Nearest (by 4-connected walk) unexplored tile the unit can reach.
fn nearest_frontier(w: &World, domain: Domain, from: Vec2) -> Option<IVec2> {
    let map = &w.map;
    let (mw, mh) = (map.w as i32, map.h as i32);
    let s = pathfind::nearest_passable(map, domain, false, from, 16, None)?;
    let vis = &w.fog.vis[0];
    let mut seen = vec![false; (mw * mh) as usize];
    let mut q = VecDeque::from([s]);
    seen[(s.y * mw + s.x) as usize] = true;
    while let Some(t) = q.pop_front() {
        if vis[(t.y * mw + t.x) as usize] == fog::UNEXPLORED {
            return Some(t);
        }
        for (dx, dy) in DIRS4 {
            let n = IVec2::new(t.x + dx, t.y + dy);
            if n.x < 0 || n.y < 0 || n.x >= mw || n.y >= mh {
                continue;
            }
            let i = (n.y * mw + n.x) as usize;
            if !seen[i] && pathfind::passable(map, domain, false, n) {
                seen[i] = true;
                q.push_back(n);
            }
        }
    }
    None
}

#[derive(Default, Clone)]
struct Run {
    at: Vec<f32>,
    reach_frac: f32,
    /// Minutes until 50 / 75 / 90 % of the reachable tiles were explored (None: never).
    reach_t: [Option<f32>; 3],
    revisit: f32,
    revisit90: f32,
    finished: Option<f32>,
    worst_ms: f32,
}

#[allow(clippy::too_many_arguments)]
fn run(defs: &Arc<Defs>, kind: MapKind, size: MapSize, seed: u64, minutes: f32, scouts: usize, strategy: Strategy, trail_dir: Option<&str>) -> Run {
    let mut g = Game::new(defs.clone(), setup(defs, kind, size, seed));
    let scout_line = defs.line_id("scout").unwrap();
    let mut ids: Vec<EntityId> =
        g.world.owned(0).filter(|e| e.unit_type().is_some_and(|u| defs.unit_line[u.idx()] == scout_line)).map(|e| e.id).collect();
    let first = ids[0];
    let start = g.world.entities.get(first).unwrap().pos;
    let ut = g.world.entities.get(first).unwrap().unit_type().unwrap();
    for k in 1..scouts {
        let p = start + Vec2::new((k as f32 * 1.3).cos(), (k as f32 * 1.3).sin()) * 1.5;
        let id = g.world.spawn_unit(defs, 0, ut, p);
        ids.push(id);
    }
    let domain = defs.unit(ut).domain;
    let reach = reachable(&g.world.map, domain, start);
    let reach_n = reach.iter().filter(|r| **r).count().max(1);
    let n = (g.world.map.w * g.world.map.h) as usize;
    let tps = defs.rules.ticks_per_second as f32;
    let mut first_seen = vec![u32::MAX; n];
    let mut fog_ver = u64::MAX;
    if strategy == Strategy::Explore {
        g.command(0, Command::Explore { units: ids.clone(), queue: false });
    }
    let mut targets: Vec<Option<IVec2>> = vec![None; ids.len()];
    let mut prev: Vec<Vec2> = ids.iter().map(|i| g.world.entities.get(*i).unwrap().pos).collect();
    let (mut dist, mut revisit) = (0.0f32, 0.0f32);
    let mut reach_t: [Option<f32>; 3] = [None; 3];
    let (mut dist90, mut revisit90) = (0.0f32, 0.0f32);
    let mut reach_got = 0usize;
    let mut finished = None;
    let mut at = Vec::new();
    let marks = [1.0f32, 2.0, 5.0, 10.0];
    let total = (minutes * 60.0 * tps) as u32;
    let mut worst = 0.0f32;
    let mut trail: Vec<Vec<(Vec2, bool)>> = vec![Vec::new(); ids.len()];
    for tick in 0..total {
        if strategy != Strategy::Explore {
            for (k, id) in ids.iter().enumerate() {
                let Some(e) = g.world.entities.get(*id) else { continue };
                let seen = targets[k].is_some_and(|t| g.world.fog.explored(0, t));
                if targets[k].is_none() || seen || !movement::is_moving(&g.world, *id) {
                    let t = match strategy {
                        Strategy::Naive => fog::nearest_unexplored(&g.world, 0, e.pos),
                        _ => nearest_frontier(&g.world, domain, e.pos),
                    };
                    if let Some(t) = t {
                        targets[k] = Some(t);
                        g.command(0, Command::Move { units: vec![*id], target: Map::center(t), queue: false, attack_move: false });
                    }
                }
            }
        }
        let t0 = Instant::now();
        g.step();
        worst = worst.max(t0.elapsed().as_secs_f32() * 1000.0);
        for ev in g.world.drain_events() {
            if let GameEvent::ExploreFinished { .. } = ev {
                finished.get_or_insert(g.world.time);
            }
        }
        if g.world.fog.version != fog_ver {
            fog_ver = g.world.fog.version;
            for (i, v) in g.world.fog.vis[0].iter().enumerate() {
                if *v != fog::UNEXPLORED && first_seen[i] == u32::MAX {
                    first_seen[i] = tick;
                    reach_got += reach[i] as usize;
                }
            }
            let frac = reach_got as f32 / reach_n as f32;
            for (k, lim) in [0.5f32, 0.75, 0.9].iter().enumerate() {
                if frac >= *lim && reach_t[k].is_none() {
                    reach_t[k] = Some(g.world.time / 60.0);
                }
            }
        }
        for (k, id) in ids.iter().enumerate() {
            let Some(e) = g.world.entities.get(*id) else { continue };
            let d = e.pos.distance(prev[k]);
            prev[k] = e.pos;
            dist += d;
            let t = Map::tile_of(e.pos);
            let i = (t.y as u32 * g.world.map.w + t.x as u32) as usize;
            let again = first_seen[i] != u32::MAX && (tick - first_seen[i].min(tick)) as f32 > REVISIT_SECS * tps;
            if tick % 4 == 0 {
                trail[k].push((e.pos, again && d > 0.0));
            }
            if again {
                revisit += d;
            }
            if reach_t[2].is_none() {
                dist90 += d;
                if again {
                    revisit90 += d;
                }
            }
        }
        let minute = (tick + 1) as f32 / tps / 60.0;
        if marks.iter().any(|m| (minute - m).abs() < 0.5 / tps / 60.0) {
            at.push(fog::explored_frac(&g.world, 0));
        }
    }
    let v = &g.world.fog.vis[0];
    let got = (0..n).filter(|&i| reach[i] && v[i] != fog::UNEXPLORED).count();
    if let Some(dir) = trail_dir {
        write_trail(dir, &g.world, kind, strategy, &trail);
    }
    let ratio = |a: f32, b: f32| if b > 0.0 { a / b } else { 0.0 };
    Run { at, reach_frac: got as f32 / reach_n as f32, reach_t, revisit: ratio(revisit, dist), revisit90: ratio(revisit90, dist90), finished, worst_ms: worst }
}

fn write_trail(dir: &str, w: &World, kind: MapKind, strategy: Strategy, trail: &[Vec<(Vec2, bool)>]) {
    const S: usize = 3;
    let (mw, mh) = (w.map.w as usize, w.map.h as usize);
    let (iw, ih) = (mw * S, mh * S);
    let mut img = vec![0u8; iw * ih * 3];
    let vis = &w.fog.vis[0];
    for y in 0..mh {
        for x in 0..mw {
            let t = w.map.tile(x as i32, y as i32);
            let mut c: [f32; 3] = match t.terrain {
                Terrain::DeepWater => [30.0, 60.0, 130.0],
                Terrain::ShallowWater => [50.0, 100.0, 170.0],
                Terrain::Mountain => [130.0, 120.0, 110.0],
                Terrain::Hills => [140.0, 150.0, 90.0],
                Terrain::Desert | Terrain::Sand => [200.0, 180.0, 120.0],
                Terrain::Snow | Terrain::Tundra => [210.0, 215.0, 220.0],
                Terrain::Marsh => [90.0, 120.0, 90.0],
                _ => [90.0, 160.0, 70.0],
            };
            if t.forest > 0 {
                c = [c[0] * 0.6, c[1] * 0.75, c[2] * 0.6];
            }
            if w.map.occupied[y * mw + x] != 0 {
                c = [240.0, 240.0, 240.0];
            }
            if vis[y * mw + x] == fog::UNEXPLORED {
                c = [c[0] * 0.25, c[1] * 0.25, c[2] * 0.25];
            }
            for dy in 0..S {
                for dx in 0..S {
                    let i = ((y * S + dy) * iw + x * S + dx) * 3;
                    img[i] = c[0] as u8;
                    img[i + 1] = c[1] as u8;
                    img[i + 2] = c[2] as u8;
                }
            }
        }
    }
    for tr in trail {
        let n = tr.len().max(2) as f32;
        for (k, (p, again)) in tr.iter().enumerate() {
            let f = k as f32 / (n - 1.0);
            let col = if *again { [255u8, 0, 255] } else { [255u8, (230.0 * (1.0 - f)) as u8, 0] };
            let (px, py) = ((p.x * S as f32) as usize, (p.y * S as f32) as usize);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (px + dx, py + dy);
                if x < iw && y < ih {
                    let i = (y * iw + x) * 3;
                    img[i..i + 3].copy_from_slice(&col);
                }
            }
        }
    }
    let name = format!("{dir}/{}-{}.ppm", format!("{kind:?}").to_lowercase(), format!("{strategy:?}").to_lowercase());
    let mut out = format!("P6\n{iw} {ih}\n255\n").into_bytes();
    out.extend_from_slice(&img);
    if let Err(e) = std::fs::write(&name, out) {
        eprintln!("write {name}: {e}");
    }
}

fn main() {
    let mut size = MapSize::Medium;
    let mut minutes = 10.0f32;
    let mut seeds: Vec<u64> = vec![11, 12, 13];
    let mut scouts = 1usize;
    let mut maps: Vec<MapKind> = MapKind::ALL.to_vec();
    let mut strategies: Vec<Strategy> = Strategy::ALL.to_vec();
    let mut trail: Option<String> = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--size" => size = parse(&MapSize::ALL, &it.next().unwrap_or_default()).unwrap_or(size),
            "--minutes" => minutes = it.next().and_then(|v| v.parse().ok()).unwrap_or(minutes),
            "--seeds" | "--seed" => seeds = it.next().unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect(),
            "--scouts" => scouts = it.next().and_then(|v| v.parse().ok()).unwrap_or(1).max(1),
            "--maps" => maps = it.next().unwrap_or_default().split(',').filter_map(|v| parse(&MapKind::ALL, v)).collect(),
            "--strategies" => strategies = it.next().unwrap_or_default().split(',').filter_map(|v| parse(&Strategy::ALL, v)).collect(),
            "--trail" => trail = it.next(),
            _ => eprintln!("unknown argument {a}"),
        }
    }
    let defs = Arc::new(sovereign_sim::data::load_embedded());
    println!("{} scout(s), {:?} maps, seeds {seeds:?}, {minutes} min. map%: explored share of the whole map at 1/2/5/10 min;", scouts, size);
    println!("reach: share of the tiles the scouts can reach explored at the end; t50/t75/t90: minutes until 50/75/90 % of them were;");
    println!("rev90 / rev: share of the distance walked on land known > {REVISIT_SECS} s before, until t90 / over the whole run\n");
    println!(
        "{:<14} {:<9} {:>6} {:>6} {:>6} {:>6} {:>7} {:>5} {:>5} {:>5} {:>6} {:>6} {:>9} {:>8}",
        "map", "scout", "1m", "2m", "5m", "10m", "reach", "t50", "t75", "t90", "rev90", "rev", "finished", "worst"
    );
    let mut grand: Vec<(Strategy, Vec<Run>)> = strategies.iter().map(|s| (*s, Vec::new())).collect();
    for kind in maps {
        for &st in &strategies {
            let runs: Vec<Run> = seeds.iter().map(|&seed| run(&defs, kind, size, seed, minutes, scouts, st, trail.as_deref())).collect();
            print_row(kind.name(), st, &runs);
            grand.iter_mut().find(|g| g.0 == st).unwrap().1.extend(runs);
        }
    }
    println!();
    for (st, runs) in &grand {
        print_row("ALL", *st, runs);
    }
}

fn print_row(name: &str, st: Strategy, runs: &[Run]) {
    let n = runs.len().max(1) as f32;
    let avg = |f: &dyn Fn(&Run) -> f32| runs.iter().map(f).sum::<f32>() / n;
    let at = |k: usize| {
        let v: Vec<f32> = runs.iter().filter_map(|r| r.at.get(k).copied()).collect();
        if v.is_empty() {
            "-".to_string()
        } else {
            format!("{:.1}%", v.iter().sum::<f32>() / v.len() as f32 * 100.0)
        }
    };
    // a run that never got there counts as the whole run (10+)
    let t = |k: usize| {
        let never = runs.iter().filter(|r| r.reach_t[k].is_none()).count();
        let v = avg(&|r: &Run| r.reach_t[k].unwrap_or(10.0));
        if never > 0 {
            format!("{v:.1}+")
        } else {
            format!("{v:.1}")
        }
    };
    let fin: Vec<f32> = runs.iter().filter_map(|r| r.finished).collect();
    let fin = if fin.is_empty() { "-".to_string() } else { format!("{:.0}s({})", fin.iter().sum::<f32>() / fin.len() as f32, fin.len()) };
    println!(
        "{:<14} {:<9} {:>6} {:>6} {:>6} {:>6} {:>6.1}% {:>5} {:>5} {:>5} {:>5.1}% {:>5.1}% {:>9} {:>6.2}ms",
        name,
        format!("{st:?}").to_lowercase(),
        at(0),
        at(1),
        at(2),
        at(3),
        avg(&|r: &Run| r.reach_frac) * 100.0,
        t(0),
        t(1),
        t(2),
        avg(&|r: &Run| r.revisit90) * 100.0,
        avg(&|r: &Run| r.revisit) * 100.0,
        fin,
        runs.iter().map(|r| r.worst_ms).fold(0.0, f32::max)
    );
}
