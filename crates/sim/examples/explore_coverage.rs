//! Exploration benchmark: how well the Explore order covers a map, how much of its
//! walk goes over land it already knew, and how random its routes are, measured
//! against scripted scouts.
//!
//!   cargo run --release -p sovereign-sim --example explore_coverage -- [options]
//!
//! The fixed benchmark (what attempts at the order are compared on):
//!
//!   --suite tuning|holdout [--salt 0,1,2] [--csv FILE] [--threads N]
//!
//! runs, on Medium maps, with the seed set's seeds (TUNING = 11..=16, HOLDOUT =
//! 101..=106; tune on TUNING only, judge on HOLDOUT), each run once per salt (below;
//! default 0,1,2):
//! * passive: all 10 map kinds, 1, 2 and 3 explorers of player 0, one opponent that
//!   does nothing, `--minutes` (default 20) game minutes (land units on the water maps
//!   explore their own island: the reachable-tile measures handle that);
//! * frontier: the same with the greedy frontier script and 1 explorer, as a reference;
//! * diversity: all 10 map kinds, 1 explorer, passive, two extra 3-minute runs per map
//!   and seed in which only the explorer's random draws differ (below);
//! * hard: `LAND_MAPS` (the 8 kinds without the island maps), 1 and 2 explorers, two
//!   Hard computer opponents (a Rusher and a Builder) that build towers, forts and
//!   armies and send their own scouts exploring, `--minutes`.
//!
//! `scripts/explore_bench.sh tuning|holdout` wraps it, and
//! `python3 -I scripts/compare_explore.py BASE.csv NEW.csv` compares two result files.
//!
//! Free-form runs pick the jobs by hand:
//!
//!   [--set tuning|holdout | --seeds 11,12] [--maps continental,islands] [--size medium]
//!   [--minutes 20] [--scouts 1,2,3] [--opponents passive,hard] [--rivals N]
//!   [--strategies naive,frontier,explore] [--diversity] [--variants seed,id,same]
//!   [--salt 0] [--threads N] [--csv FILE] [--trail DIR]
//!
//! `--perf [--repeat 7] [--minutes 5] [--explorers 20] [--threads 1]` times 20 explorers
//! on a Huge Continental map against the same 20 scouts standing idle, one game at a
//! time (see `perf`). Compare the exploring mean tick (median and lowest of the
//! repeats) of two builds run back to back, and the worst exploring tick against the
//! 50 ms tick period.
//!
//! `--salt N[,M..]` XORs N into the match seed once the map is made: the same maps and
//! opponents, other random draws of the explorers. Every run is repeated for each salt
//! (the scripts, which draw nothing, only for the first). The difference between two
//! salts of the same code is what chance alone moves the numbers (compare them with
//! `compare_explore.py --ignore-salt`); more salts make a comparison steadier (the
//! compare script pairs runs by map, seed and salt). `--salt 0` alone runs a suite in a
//! third of the time, for quick checks while tuning.
//!
//! Each run: player 0's starting scout, plus `scouts - 1` more spawned next to it,
//! explores the map (no ferrying: the "reachable" tiles are those of the scout's own
//! domain connected to its start). Strategies:
//! * naive:    a script that moves each scout to `fog::nearest_unexplored` (a 4-tile
//!   lattice, straight-line nearest, any terrain) whenever its last target has been
//!   seen or its walk ended;
//! * frontier: the classic greedy frontier explorer: move to the unexplored tile with
//!   the shortest path the scout can walk (a flood fill over its own domain), re-planned
//!   on the same triggers (it walks into enemy cities: a reference for coverage only);
//! * explore:  one `Command::Explore`.
//!
//! A run ends at the time limit, when the game is over, or once every explorer is done
//! (dead, or finished and no longer holding the Explore order: home and idle).
//!
//! Measures (per run; "reach" = share of the reachable tiles player 0 has explored):
//! * reach at 2, 5 and 10 minutes and at the end; t50 / t75 / t90: minutes until 50 /
//!   75 / 90 % of the reachable tiles were explored (never: the limit, shown with "+");
//! * rev90 / rev_all: the share of the distance walked over tiles that had been
//!   explored more than `REVISIT_SECS` before the explorer stepped on them (known land
//!   crossed again, not land it was just discovering), until t90 (the whole run when
//!   never reached) / until each explorer's first `ExploreFinished` (or its death, or
//!   the end). The walk after `ExploreFinished` (home) is excluded from both and from
//!   every other walking measure, and reported on its own as `home` (tiles, summed over
//!   the explorers);
//! * walk/100: tiles walked (before finishing) per 100 reachable tiles newly explored
//!   during the run (does not depend on the 8 s threshold); walk90/100 the same until
//!   t90;
//! * fin: minutes until each explorer's first `ExploreFinished` (the scripts: until
//!   their target search found nothing), the mean over those that finished and how
//!   many did; picks: explore targets picked (sum over explorers);
//! * deaths: explorers that died while holding the Explore order (exploring or on the
//!   way home), listed with the time, the phase, whose territory they died in and what
//!   hit them last; deaths after it (idle at home) are counted apart; hits / damage:
//!   hits taken while holding the order;
//! * turnbacks: 2 s windows of exploring in which the explorer reversed (> 120°) the
//!   direction of the window before (zig-zags), per explorer-minute of exploring;
//! * diversity (1 explorer, passive, explore): the same map and opponents run twice
//!   more for 3 minutes where only the explorer's random draws differ: `seed` changes
//!   the match seed after the map was made (the seed `explore::roll` reads; nothing
//!   else in the game reads it after setup), `id` gives the same scout another entity
//!   id (removed and re-inserted before the first tick: its slot's generation moves on,
//!   everything else is unchanged). `div` = |A Δ B| / |A ∪ B| of the tiles newly
//!   explored (beyond the starting view) by minute 3, A the benchmark run; `sep1/2/3`
//!   the distance (tiles) between the two scouts at minutes 1, 2 and 3. Both are means
//!   over the two variants. `--variants same` adds an unchanged rerun as a check of the
//!   harness (must give 0). Zero would mean the order is a fixed function of the map.
//!   On the island maps a land scout has explored its island within a minute, so its
//!   diversity there is near 0 whatever the order does (see the LAND row);
//! * mean_ms / worst_ms: tick times (noisy when runs share the machine; use `--perf`).
//!
//! Output: a table per group (opponents, strategy, explorers) with a row per map, a LAND
//! row (the 8 kinds without the island maps, where a land scout only has its own small
//! island to explore) and an ALL row (means over the runs; ratios are means of per-run
//! ratios), the runs with deaths, and with `--csv FILE` one row per run (see
//! `CSV_HEADER`). Runs are spread over `--threads` worker threads (default: all cores);
//! each game runs whole on one worker inside its own one-thread pool, so every game is
//! deterministic and the same whatever the thread count.
//!
//! `--trail DIR` writes a picture per run (`DIR/<map>-<seed>-<strategy>-<n>s-<opp>[-variant][-saltN].png`,
//! 3 pixels per tile, uncompressed PNG): explored terrain bright, unexplored dark,
//! buildings white, the explorers' trails from yellow (start) to red (end), magenta
//! where they walked over land known for more than `REVISIT_SECS` (revisits), cyan the
//! walk after finishing, a white cross where one died.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{fog, movement, pathfind, territory};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// A step lands on "already known" land when its tile was explored this long before.
const REVISIT_SECS: f32 = 8.0;
/// Seed sets: attempts tune on TUNING; the judge decides on HOLDOUT.
const TUNING: [u64; 6] = [11, 12, 13, 14, 15, 16];
const HOLDOUT: [u64; 6] = [101, 102, 103, 104, 105, 106];
/// Land maps (the hard-opponents pass): every kind but the island maps.
const LAND_MAPS: [MapKind; 8] = [
    MapKind::Continental,
    MapKind::Highlands,
    MapKind::Lakes,
    MapKind::Steppe,
    MapKind::Desert,
    MapKind::Tundra,
    MapKind::Peninsula,
    MapKind::Rivers,
];
/// Minutes at which the reachable share is recorded.
const MARKS: [f32; 3] = [2.0, 5.0, 10.0];
/// Length (minutes) of the diversity runs; scout positions are compared at each minute.
const DIV_MINUTES: usize = 3;
/// XORed into the match seed by the `seed` diversity variant.
const SEED_SALT: u64 = 0x5EED_D1CE_0BAD_F00D;
/// Window (seconds) of the turnback count.
const TURN_WINDOW_SECS: f32 = 2.0;
/// A window reverses the one before when the angle between them exceeds this.
const TURN_DEG: f32 = 120.0;
const NEVER: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    Naive,
    Frontier,
    Explore,
}

impl Strategy {
    const ALL: [Strategy; 3] = [Strategy::Naive, Strategy::Frontier, Strategy::Explore];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opponents {
    /// Human players that do nothing.
    Passive,
    /// Hard computer opponents.
    Hard,
}

impl Opponents {
    const ALL: [Opponents; 2] = [Opponents::Passive, Opponents::Hard];
}

/// What differs from the benchmark run (diversity runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Main,
    /// The match seed changed after setup.
    Seed,
    /// The scout re-inserted under another entity id.
    Id,
    /// Nothing changed (a check of the harness: must match the benchmark run).
    Same,
}

impl Variant {
    const ALL: [Variant; 4] = [Variant::Main, Variant::Seed, Variant::Id, Variant::Same];
}

fn name<T: std::fmt::Debug>(v: T) -> String {
    format!("{v:?}").to_lowercase()
}

fn parse<T: Copy + std::fmt::Debug>(all: &[T], v: &str) -> Option<T> {
    let v = v.trim().to_lowercase();
    let found = all.iter().copied().find(|k| name(k) == v);
    if found.is_none() && !v.is_empty() {
        eprintln!("unknown value {v:?}");
    }
    found
}

fn parse_list<T: Copy + std::fmt::Debug>(all: &[T], v: &str) -> Vec<T> {
    v.split(',').filter_map(|s| parse(all, s)).collect()
}

#[derive(Clone, Copy, Debug)]
struct Job {
    kind: MapKind,
    size: MapSize,
    seed: u64,
    scouts: usize,
    opponents: Opponents,
    rivals: usize,
    strategy: Strategy,
    variant: Variant,
    minutes: f32,
    /// XORed into the match seed after setup (`--salt`): the same maps and opponents
    /// with other random draws of the explorers.
    salt: u64,
}

fn setup(defs: &Defs, job: &Job) -> MatchSetup {
    let nation = defs.nations.first().map(|n| n.id.clone());
    MatchSetup {
        seed: job.seed,
        map_kind: job.kind,
        map_size: job.size,
        players: (0..=job.rivals)
            .map(|i| PlayerSetup {
                name: format!("P{i}"),
                nation: nation.clone(),
                team: i as u8,
                color: PLAYER_COLORS[i % PLAYER_COLORS.len()],
                controller: match job.opponents {
                    Opponents::Hard if i > 0 => Controller::Ai { difficulty: Difficulty::Hard, personality: Personality::ALL[i % Personality::ALL.len()] },
                    _ => Controller::Human,
                },
                ..Default::default()
            })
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

/// Measures of one run (see the module docs). Times in minutes, distances in tiles.
#[derive(Default, Clone, Debug)]
struct Run {
    job: Option<Job>,
    /// Game minutes simulated (less than the limit when every explorer was done).
    ended: f32,
    reach_tiles: usize,
    /// Reachable tiles explored at the start (the starting view).
    reach_init: usize,
    /// Reachable share at `MARKS` and at the end.
    reach_at: [f32; 3],
    reach_end: f32,
    /// Whole-map share at `MARKS` and at the end.
    map_at: [f32; 3],
    map_end: f32,
    /// Minutes until 50 / 75 / 90 % of the reachable tiles were explored.
    reach_t: [Option<f32>; 3],
    /// Distance walked before finishing, and the part of it over known land.
    dist: f32,
    rev_dist: f32,
    /// The same until t90.
    dist90: f32,
    rev90_dist: f32,
    /// Reachable tiles newly explored over the run / until t90.
    new_tiles: usize,
    new90_tiles: usize,
    /// Distance walked after finishing (home).
    home: f32,
    /// First `ExploreFinished` of each explorer.
    fin: Vec<Option<f32>>,
    picks: u32,
    turnbacks: u32,
    /// Explorer-minutes of exploring (before finishing, while alive).
    explore_min: f32,
    /// (minute, "exploring" / "returning", whose territory it died in ("own", "none",
    /// "p<N>"), what hit it last)
    deaths: Vec<(f32, &'static str, String, String)>,
    deaths_idle: u32,
    hits: u32,
    damage: f32,
    mean_ms: f32,
    worst_ms: f32,
    /// Diversity: reachable-or-not tiles newly explored by `DIV_MINUTES` (sorted), and
    /// the first explorer's position at each minute up to it.
    div_tiles: Vec<u32>,
    div_pos: Vec<Option<Vec2>>,
    /// Filled in for benchmark runs from their diversity variants.
    div: Vec<(Variant, f32, Vec<f32>)>,
}

impl Run {
    fn ratio(a: f32, b: f32) -> f32 {
        if b > 0.0 {
            a / b
        } else {
            0.0
        }
    }
    fn rev90(&self) -> f32 {
        Self::ratio(self.rev90_dist, self.dist90)
    }
    fn rev_all(&self) -> f32 {
        Self::ratio(self.rev_dist, self.dist)
    }
    fn walk100(&self) -> f32 {
        Self::ratio(self.dist, self.new_tiles as f32) * 100.0
    }
    fn walk90_100(&self) -> f32 {
        Self::ratio(self.dist90, self.new90_tiles as f32) * 100.0
    }
    fn fin_mean(&self) -> Option<f32> {
        let v: Vec<f32> = self.fin.iter().flatten().copied().collect();
        (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
    }
    fn fin_last(&self) -> Option<f32> {
        if self.fin.iter().all(|f| f.is_some()) {
            self.fin.iter().flatten().copied().reduce(f32::max)
        } else {
            None
        }
    }
    fn turns_per_min(&self) -> f32 {
        Self::ratio(self.turnbacks as f32, self.explore_min)
    }
    /// Mean diversity over the seed and id variants: (div, sep at each minute).
    fn diversity(&self) -> Option<(f32, Vec<f32>)> {
        let v: Vec<&(Variant, f32, Vec<f32>)> = self.div.iter().filter(|d| d.0 != Variant::Same).collect();
        if v.is_empty() {
            return None;
        }
        let n = v.len() as f32;
        let div = v.iter().map(|d| d.1).sum::<f32>() / n;
        let sep = (0..DIV_MINUTES).map(|m| v.iter().map(|d| d.2.get(m).copied().unwrap_or(0.0)).sum::<f32>() / n).collect();
        Some((div, sep))
    }
}

/// How a step of an explorer counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    New,
    Again,
    Home,
}

fn run(defs: &Arc<Defs>, job: Job, trail_dir: Option<&str>) -> Run {
    let mut g = Game::new(defs.clone(), setup(defs, &job));
    let scout_line = defs.line_id("scout").expect("scout line");
    let mut first = g
        .world
        .owned(0)
        .find(|e| e.unit_type().is_some_and(|u| defs.unit_line[u.idx()] == scout_line))
        .map(|e| e.id)
        .expect("a starting scout");
    g.world.setup.seed ^= job.salt;
    match job.variant {
        Variant::Seed => g.world.setup.seed ^= SEED_SALT,
        Variant::Id => {
            let e = g.world.entities.remove(first).expect("scout");
            first = g.world.entities.insert(e);
        }
        Variant::Main | Variant::Same => {}
    }
    let start = g.world.entities.get(first).unwrap().pos;
    let ut = g.world.entities.get(first).unwrap().unit_type().unwrap();
    let mut ids = vec![first];
    for k in 1..job.scouts {
        let p = start + Vec2::new((k as f32 * 1.3).cos(), (k as f32 * 1.3).sin()) * 1.5;
        ids.push(g.world.spawn_unit(defs, 0, ut, p));
    }
    let ns = ids.len();
    let domain = defs.unit(ut).domain;
    let reach = reachable(&g.world.map, domain, start);
    let reach_n = reach.iter().filter(|r| **r).count().max(1);
    let mw = g.world.map.w;
    let n = (g.world.map.w * g.world.map.h) as usize;
    let tps = defs.rules.ticks_per_second as f32;
    let revisit_ticks = REVISIT_SECS * tps;
    let mut first_seen = vec![NEVER; n];
    let mut got = 0usize;
    let mut map_got = 0usize;
    let scan = |vis: &[u8], tick: u32, first_seen: &mut [u32], got: &mut usize, map_got: &mut usize| {
        for (i, v) in vis.iter().enumerate() {
            if *v != fog::UNEXPLORED && first_seen[i] == NEVER {
                first_seen[i] = tick;
                *map_got += 1;
                *got += reach[i] as usize;
            }
        }
    };
    scan(&g.world.fog.vis[0], 0, &mut first_seen, &mut got, &mut map_got);
    let mut fog_ver = g.world.fog.version;
    let mut r = Run { job: Some(job), reach_tiles: reach_n, reach_init: got, fin: vec![None; ns], div_pos: vec![None; DIV_MINUTES], ..Default::default() };
    if job.strategy == Strategy::Explore {
        g.command(0, Command::Explore { units: ids.clone(), queue: false });
    }
    let mut targets: Vec<Option<IVec2>> = vec![None; ns];
    let mut prev: Vec<Vec2> = ids.iter().map(|i| g.world.entities.get(*i).unwrap().pos).collect();
    let mut alive = vec![true; ns];
    // whether each explorer held the Explore order (scripts: had not finished) after the last tick
    let mut active = vec![true; ns];
    let mut picks = vec![0u16; ns];
    let win = ((TURN_WINDOW_SECS * tps) as u64).max(1);
    let mut win_start = prev.clone();
    let mut last_dir: Vec<Option<Vec2>> = vec![None; ns];
    let turn_cos = TURN_DEG.to_radians().cos();
    let total = (job.minutes * 60.0 * tps).round() as u64;
    let minute_ticks = (60.0 * tps).round() as u64;
    let mut marks_done = 0;
    let (mut total_ms, mut steps) = (0.0f64, 0u64);
    let mut trail: Vec<Vec<(Vec2, Step)>> = vec![Vec::new(); ns];
    let mut died_at: Vec<Option<Vec2>> = vec![None; ns];
    let mut last_hit: Vec<Option<String>> = vec![None; ns];
    while g.world.tick < total && !g.is_over() {
        if job.strategy != Strategy::Explore {
            for (k, id) in ids.iter().enumerate() {
                let Some(e) = g.world.entities.get(*id).filter(|e| !e.dead) else { continue };
                if r.fin[k].is_some() {
                    continue;
                }
                let seen = targets[k].is_some_and(|t| g.world.fog.explored(0, t));
                if targets[k].is_none() || seen || !movement::is_moving(&g.world, *id) {
                    let t = match job.strategy {
                        Strategy::Naive => fog::nearest_unexplored(&g.world, 0, e.pos),
                        _ => nearest_frontier(&g.world, domain, e.pos),
                    };
                    match t {
                        Some(t) => {
                            targets[k] = Some(t);
                            picks[k] = picks[k].wrapping_add(1);
                            g.command(0, Command::Move { units: vec![*id], target: Map::center(t), queue: false, attack_move: false });
                        }
                        None => r.fin[k] = Some(g.world.time / 60.0),
                    }
                }
            }
        }
        let t0 = Instant::now();
        g.step();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        total_ms += ms;
        steps += 1;
        r.worst_ms = r.worst_ms.max(ms as f32);
        let tick = g.world.tick;
        let minutes = g.world.time / 60.0;
        for ev in g.world.drain_events() {
            match ev {
                GameEvent::ExploreFinished { unit, .. } => {
                    if let Some(k) = ids.iter().position(|i| *i == unit) {
                        r.fin[k].get_or_insert(minutes);
                    }
                }
                GameEvent::Attack { attacker, target, .. } => {
                    if let Some(k) = ids.iter().position(|i| *i == target) {
                        last_hit[k] = g.world.entities.get(attacker).map(|a| {
                            let what = match (a.unit_type(), a.building_type()) {
                                (Some(u), _) => defs.unit(u).id.clone(),
                                (_, Some(b)) => defs.building(b).id.clone(),
                                _ => "?".into(),
                            };
                            format!("{what} of player {}", a.owner)
                        });
                    }
                }
                GameEvent::Hit { target, damage, .. } => {
                    if let Some(k) = ids.iter().position(|i| *i == target) {
                        if active[k] {
                            r.hits += 1;
                            r.damage += damage;
                        }
                    }
                }
                _ => {}
            }
        }
        if g.world.fog.version != fog_ver {
            fog_ver = g.world.fog.version;
            scan(&g.world.fog.vis[0], tick as u32, &mut first_seen, &mut got, &mut map_got);
            let frac = got as f32 / reach_n as f32;
            for (k, lim) in [0.5f32, 0.75, 0.9].iter().enumerate() {
                if frac >= *lim && r.reach_t[k].is_none() {
                    r.reach_t[k] = Some(minutes);
                    if k == 2 {
                        r.new90_tiles = got - r.reach_init;
                    }
                }
            }
        }
        let window_end = tick.is_multiple_of(win);
        for (k, id) in ids.iter().enumerate() {
            if !alive[k] {
                continue;
            }
            let Some(e) = g.world.entities.get(*id).filter(|e| !e.dead) else {
                alive[k] = false;
                died_at[k] = Some(prev[k]);
                if active[k] {
                    let phase = if r.fin[k].is_none() { "exploring" } else { "returning" };
                    let land = match territory::owner_at_pos(&g.world, prev[k]) {
                        0 => "own".to_string(),
                        NEUTRAL => "none".to_string(),
                        p => format!("p{p}"),
                    };
                    r.deaths.push((minutes, phase, land, last_hit[k].clone().unwrap_or_else(|| "?".into())));
                } else {
                    r.deaths_idle += 1;
                }
                continue;
            };
            let exploring = r.fin[k].is_none();
            active[k] = match job.strategy {
                Strategy::Explore => matches!(e.unit.as_ref().map(|u| &u.order), Some(Order::Explore { .. })),
                _ => exploring,
            };
            if let Some(Order::Explore { picks: p, returning: false, .. }) = e.unit.as_ref().map(|u| &u.order) {
                picks[k] = picks[k].max(*p);
            }
            if !e.on_map() {
                continue;
            }
            let d = e.pos.distance(prev[k]);
            prev[k] = e.pos;
            let t = Map::tile_of(e.pos);
            let i = (t.y as u32 * mw + t.x as u32) as usize;
            let again = first_seen[i] != NEVER && (tick as u32).saturating_sub(first_seen[i]) as f32 > revisit_ticks;
            let kind = if !exploring {
                Step::Home
            } else if again {
                Step::Again
            } else {
                Step::New
            };
            match kind {
                Step::Home => r.home += d,
                _ => {
                    r.dist += d;
                    r.explore_min += 1.0 / tps / 60.0;
                    if again {
                        r.rev_dist += d;
                    }
                    if r.reach_t[2].is_none() {
                        r.dist90 += d;
                        if again {
                            r.rev90_dist += d;
                        }
                    }
                }
            }
            if trail_dir.is_some() && tick.is_multiple_of(4) {
                trail[k].push((e.pos, if d > 0.0 || kind == Step::Home { kind } else { Step::New }));
            }
            if window_end {
                let v = e.pos - win_start[k];
                win_start[k] = e.pos;
                if !exploring {
                    last_dir[k] = None;
                } else if v.length() > 2.0 {
                    let dir = v.normalize();
                    if last_dir[k].is_some_and(|l| l.dot(dir) < turn_cos) {
                        r.turnbacks += 1;
                    }
                    last_dir[k] = Some(dir);
                }
            }
        }
        if tick.is_multiple_of(minute_ticks) {
            let m = (tick / minute_ticks) as usize;
            if (1..=DIV_MINUTES).contains(&m) {
                r.div_pos[m - 1] = g.world.entities.get(ids[0]).filter(|e| !e.dead).map(|e| e.pos);
            }
            if m == DIV_MINUTES {
                r.div_tiles = (0..n as u32).filter(|&i| first_seen[i as usize] != NEVER && first_seen[i as usize] >= 1).collect();
            }
        }
        while marks_done < MARKS.len() && minutes >= MARKS[marks_done] - 1e-4 {
            r.reach_at[marks_done] = got as f32 / reach_n as f32;
            r.map_at[marks_done] = map_got as f32 / n as f32;
            marks_done += 1;
        }
        // every explorer done: nothing the run measures changes any more
        if (0..ns).all(|k| !alive[k] || (r.fin[k].is_some() && !active[k])) {
            break;
        }
    }
    // done before the diversity minutes (a small island): it stays as it is now
    let m_end = (g.world.tick / minute_ticks) as usize;
    if m_end < DIV_MINUTES {
        let last = g.world.entities.get(ids[0]).filter(|e| !e.dead).map(|e| e.pos);
        r.div_pos[m_end..].fill(last);
        r.div_tiles = (0..n as u32).filter(|&i| first_seen[i as usize] != NEVER && first_seen[i as usize] >= 1).collect();
    }
    r.ended = g.world.time / 60.0;
    r.reach_end = got as f32 / reach_n as f32;
    r.map_end = map_got as f32 / n as f32;
    for k in marks_done..MARKS.len() {
        r.reach_at[k] = r.reach_end;
        r.map_at[k] = r.map_end;
    }
    r.new_tiles = got - r.reach_init;
    if r.reach_t[2].is_none() {
        r.new90_tiles = r.new_tiles;
    }
    r.picks = picks.iter().map(|p| *p as u32).sum();
    r.mean_ms = if steps > 0 { (total_ms / steps as f64) as f32 } else { 0.0 };
    if let Some(dir) = trail_dir {
        write_trail(dir, &g.world, &job, &trail, &died_at);
    }
    r
}

/// |A Δ B| / |A ∪ B| of two sorted tile lists.
fn sym_diff_share(a: &[u32], b: &[u32]) -> f32 {
    let (mut i, mut j, mut both, mut union) = (0, 0, 0usize, 0usize);
    while i < a.len() || j < b.len() {
        union += 1;
        if j >= b.len() || (i < a.len() && a[i] < b[j]) {
            i += 1;
        } else if i >= a.len() || b[j] < a[i] {
            j += 1;
        } else {
            both += 1;
            i += 1;
            j += 1;
        }
    }
    if union == 0 {
        0.0
    } else {
        (union - both) as f32 / union as f32
    }
}

// ----- pictures ---------------------------------------------------------------

fn write_trail(dir: &str, w: &World, job: &Job, trail: &[Vec<(Vec2, Step)>], died: &[Option<Vec2>]) {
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
    let mut put = |x: i64, y: i64, col: [u8; 3]| {
        if x >= 0 && y >= 0 && (x as usize) < iw && (y as usize) < ih {
            let i = (y as usize * iw + x as usize) * 3;
            img[i..i + 3].copy_from_slice(&col);
        }
    };
    for tr in trail {
        let n = tr.len().max(2) as f32;
        for (k, (p, step)) in tr.iter().enumerate() {
            let f = k as f32 / (n - 1.0);
            let col = match step {
                Step::Again => [255u8, 0, 255],
                Step::Home => [0u8, 230, 255],
                Step::New => [255u8, (230.0 * (1.0 - f)) as u8, 0],
            };
            let (px, py) = ((p.x * S as f32) as i64, (p.y * S as f32) as i64);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                put(px + dx, py + dy, col);
            }
        }
    }
    for p in died.iter().flatten() {
        let (px, py) = ((p.x * S as f32) as i64, (p.y * S as f32) as i64);
        for d in -6..=6 {
            for o in 0..2 {
                put(px + d + o, py + d, [255, 255, 255]);
                put(px + d + o, py - d, [255, 255, 255]);
            }
        }
    }
    let mut variant = if job.variant == Variant::Main { String::new() } else { format!("-{}", name(job.variant)) };
    if job.salt != 0 {
        variant += &format!("-salt{}", job.salt);
    }
    let file = format!(
        "{dir}/{}-{}-{}-{}s-{}{variant}.png",
        name(job.kind),
        job.seed,
        name(job.strategy),
        job.scouts,
        name(job.opponents)
    );
    if let Err(e) = std::fs::write(&file, png(iw, ih, &img)) {
        eprintln!("write {file}: {e}");
    }
}

/// An RGB PNG with stored (uncompressed) deflate blocks: no dependency needed.
fn png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks(w * 3) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (k, b) in blocks.iter().enumerate() {
        z.push((k + 1 == blocks.len()) as u8);
        let len = b.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in &raw {
        a = (a + *x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (ty, data) in [(b"IHDR", &ihdr[..]), (b"IDAT", &z[..]), (b"IEND", &[][..])] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(ty);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for b in bytes {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

// ----- jobs ----------------------------------------------------------------------

/// Run the jobs on `threads` workers, each game whole on one worker inside its own
/// one-thread pool (deterministic whatever the thread count). Results in job order.
fn run_all(defs: &Arc<Defs>, jobs: &[Job], threads: usize, trail_dir: Option<&str>) -> Vec<Run> {
    let next = Mutex::new(0usize);
    let results: Mutex<Vec<Option<Run>>> = Mutex::new(vec![None; jobs.len()]);
    let done = Mutex::new(0usize);
    let t0 = Instant::now();
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1).min(jobs.len().max(1)) {
            sc.spawn(|| {
                let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("pool");
                loop {
                    let k = {
                        let mut n = next.lock().unwrap();
                        let k = *n;
                        *n += 1;
                        k
                    };
                    let Some(job) = jobs.get(k) else { break };
                    let r = pool.install(|| run(defs, *job, trail_dir));
                    let d = {
                        let mut d = done.lock().unwrap();
                        *d += 1;
                        *d
                    };
                    eprintln!(
                        "[{d}/{}] {:.0}s {} seed {} salt {} {} {}s {} {}: reach {:.1}% rev90 {:.1}% fin {:?} deaths {}",
                        jobs.len(),
                        t0.elapsed().as_secs_f32(),
                        job.kind.name(),
                        job.seed,
                        job.salt,
                        name(job.strategy),
                        job.scouts,
                        name(job.opponents),
                        name(job.variant),
                        r.reach_end * 100.0,
                        r.rev90() * 100.0,
                        r.fin_mean().map(|f| (f * 10.0).round() / 10.0),
                        r.deaths.len()
                    );
                    results.lock().unwrap()[k] = Some(r);
                }
            });
        }
    });
    results.into_inner().unwrap().into_iter().map(|r| r.expect("every job ran")).collect()
}

/// Attach the diversity variants to their benchmark runs; returns the benchmark runs.
fn pair_diversity(runs: Vec<Run>) -> Vec<Run> {
    let (mut main, variants): (Vec<Run>, Vec<Run>) = runs.into_iter().partition(|r| r.job.unwrap().variant == Variant::Main);
    for v in &variants {
        let vj = v.job.unwrap();
        let Some(m) = main.iter_mut().find(|m| {
            let mj = m.job.unwrap();
            mj.kind == vj.kind && mj.seed == vj.seed && mj.salt == vj.salt && mj.size == vj.size && mj.scouts == vj.scouts && mj.opponents == vj.opponents && mj.rivals == vj.rivals && mj.strategy == vj.strategy
        }) else {
            eprintln!("variant without its benchmark run: {vj:?}");
            continue;
        };
        let div = sym_diff_share(&m.div_tiles, &v.div_tiles);
        let sep = (0..DIV_MINUTES)
            .map(|k| match (m.div_pos[k], v.div_pos[k]) {
                (Some(a), Some(b)) => a.distance(b),
                _ => f32::NAN,
            })
            .collect();
        m.div.push((vj.variant, div, sep));
    }
    main
}

// ----- output ----------------------------------------------------------------------

const CSV_HEADER: &str = "set,salt,size,map,seed,opponents,rivals,strategy,scouts,minutes,ended,reach_tiles,reach_init,\
reach_2m,reach_5m,reach_10m,reach_end,map_2m,map_5m,map_10m,map_end,t50,t75,t90,dist,rev_dist,dist90,rev90_dist,\
rev90,rev_all,new_tiles,new90_tiles,walk_per_100,walk90_per_100,home,fins,fin_mean,fin_last,finished,picks,\
turnbacks,turns_per_min,deaths,deaths_10m,deaths_exploring,death_times,death_phases,deaths_idle,hits,damage,mean_ms,worst_ms,div,div_seed,div_id,div_same,sep1,sep2,sep3";

fn opt(v: Option<f32>) -> String {
    v.map_or(String::new(), |v| format!("{v:.4}"))
}

fn csv_row(set: &str, r: &Run) -> String {
    let j = r.job.unwrap();
    let div_of = |v: Variant| opt(r.div.iter().find(|d| d.0 == v).map(|d| d.1));
    let dv = r.diversity();
    let sep = |k: usize| opt(dv.as_ref().map(|d| d.1[k]).filter(|v| v.is_finite()));
    let list = |v: Vec<String>| v.join(";");
    [
        set.to_string(),
        j.salt.to_string(),
        name(j.size),
        name(j.kind),
        j.seed.to_string(),
        name(j.opponents),
        j.rivals.to_string(),
        name(j.strategy),
        j.scouts.to_string(),
        format!("{}", j.minutes),
        format!("{:.4}", r.ended),
        r.reach_tiles.to_string(),
        r.reach_init.to_string(),
        format!("{:.5}", r.reach_at[0]),
        format!("{:.5}", r.reach_at[1]),
        format!("{:.5}", r.reach_at[2]),
        format!("{:.5}", r.reach_end),
        format!("{:.5}", r.map_at[0]),
        format!("{:.5}", r.map_at[1]),
        format!("{:.5}", r.map_at[2]),
        format!("{:.5}", r.map_end),
        opt(r.reach_t[0]),
        opt(r.reach_t[1]),
        opt(r.reach_t[2]),
        format!("{:.2}", r.dist),
        format!("{:.2}", r.rev_dist),
        format!("{:.2}", r.dist90),
        format!("{:.2}", r.rev90_dist),
        format!("{:.5}", r.rev90()),
        format!("{:.5}", r.rev_all()),
        r.new_tiles.to_string(),
        r.new90_tiles.to_string(),
        format!("{:.4}", r.walk100()),
        format!("{:.4}", r.walk90_100()),
        format!("{:.2}", r.home),
        list(r.fin.iter().map(|f| opt(*f)).collect()),
        opt(r.fin_mean()),
        opt(r.fin_last()),
        r.fin.iter().filter(|f| f.is_some()).count().to_string(),
        r.picks.to_string(),
        r.turnbacks.to_string(),
        format!("{:.4}", r.turns_per_min()),
        r.deaths.len().to_string(),
        r.deaths.iter().filter(|d| d.0 <= 10.0).count().to_string(),
        r.deaths.iter().filter(|d| d.1 == "exploring").count().to_string(),
        list(r.deaths.iter().map(|d| format!("{:.2}", d.0)).collect()),
        list(r.deaths.iter().map(|d| format!("{}/{}", d.1, d.2)).collect()),
        r.deaths_idle.to_string(),
        r.hits.to_string(),
        format!("{:.1}", r.damage),
        format!("{:.4}", r.mean_ms),
        format!("{:.3}", r.worst_ms),
        opt(dv.as_ref().map(|d| d.0)),
        div_of(Variant::Seed),
        div_of(Variant::Id),
        div_of(Variant::Same),
        sep(0),
        sep(1),
        sep(2),
    ]
    .join(",")
}

fn mean(v: impl Iterator<Item = f32>) -> Option<f32> {
    let (mut s, mut n) = (0.0f32, 0usize);
    for x in v {
        s += x;
        n += 1;
    }
    (n > 0).then(|| s / n as f32)
}

fn print_header() {
    println!(
        "{:<14} {:>5} {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>11} {:>5} {:>5} {:>4} {:>5} | {:>5} {:>5} {:>5} {:>5}",
        "map", "r2m", "r5m", "r10m", "rEnd", "t50", "t75", "t90", "rev90", "revAl", "w/100", "w90", "turn", "home", "fin(n)", "picks", "death", "hits", "ms", "div", "sep1", "sep2", "sep3"
    );
}

fn print_row(label: &str, runs: &[Run]) {
    if runs.is_empty() {
        return;
    }
    let limit = runs[0].job.unwrap().minutes;
    let pct = |f: &dyn Fn(&Run) -> f32| format!("{:.1}", mean(runs.iter().map(f)).unwrap_or(0.0) * 100.0);
    let num = |f: &dyn Fn(&Run) -> f32, p: usize| format!("{:.*}", p, mean(runs.iter().map(f)).unwrap_or(0.0));
    let t = |k: usize| {
        let never = runs.iter().any(|r| r.reach_t[k].is_none());
        let v = mean(runs.iter().map(|r| r.reach_t[k].unwrap_or(limit))).unwrap_or(0.0);
        format!("{v:.1}{}", if never { "+" } else { "" })
    };
    let scouts: usize = runs.iter().map(|r| r.fin.len()).sum();
    let fins: Vec<f32> = runs.iter().flat_map(|r| r.fin.iter().flatten().copied()).collect();
    let fin = match mean(fins.iter().copied()) {
        Some(m) => format!("{m:.1}({}/{scouts})", fins.len()),
        None => format!("-(0/{scouts})"),
    };
    let dv: Vec<(f32, Vec<f32>)> = runs.iter().filter_map(|r| r.diversity()).collect();
    let (div, sep) = if dv.is_empty() {
        ("-".to_string(), vec!["-".to_string(); DIV_MINUTES])
    } else {
        let d = mean(dv.iter().map(|d| d.0)).unwrap_or(0.0);
        let s = (0..DIV_MINUTES).map(|k| mean(dv.iter().map(|d| d.1[k]).filter(|v| v.is_finite())).map_or("-".into(), |v| format!("{v:.1}"))).collect();
        (format!("{:.1}", d * 100.0), s)
    };
    let deaths: usize = runs.iter().map(|r| r.deaths.len()).sum();
    let hits: u32 = runs.iter().map(|r| r.hits).sum();
    println!(
        "{:<14} {:>5} {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>11} {:>5} {:>5} {:>4} {:>5} | {:>5} {:>5} {:>5} {:>5}",
        label,
        pct(&|r| r.reach_at[0]),
        pct(&|r| r.reach_at[1]),
        pct(&|r| r.reach_at[2]),
        pct(&|r| r.reach_end),
        t(0),
        t(1),
        t(2),
        pct(&|r| r.rev90()),
        pct(&|r| r.rev_all()),
        num(&|r| r.walk100(), 2),
        num(&|r| r.walk90_100(), 2),
        num(&|r| r.turns_per_min(), 2),
        num(&|r| r.home, 0),
        fin,
        num(&|r| r.picks as f32, 0),
        deaths,
        hits,
        num(&|r| r.mean_ms, 2),
        div,
        sep[0],
        sep[1],
        sep[2],
    );
}

fn report(runs: &[Run], csv: Option<&str>, set: &str) {
    println!(
        "Explore benchmark ({set}). Columns: r2m/r5m/r10m/rEnd = % of the reachable tiles explored at 2/5/10 min and at the end; \
         t50/t75/t90 = minutes until 50/75/90 % (\"+\": some runs never; counted as the limit); rev90/revAl = % of the distance \
         walked over land known > {REVISIT_SECS} s, until t90 / until finishing (walk home excluded); w/100, w90 = tiles walked per \
         100 newly explored reachable tiles (whole run / until t90); turn = turnbacks per explorer-minute; home = tiles walked \
         after finishing (sum over explorers); fin(n) = mean minutes until ExploreFinished (finished/explorers); picks = targets \
         picked; death/hits = explorer deaths and hits taken while holding the order; ms = mean tick; div = % of the tiles newly \
         explored by minute {DIV_MINUTES} that differ between two runs whose only difference is the explorer's random draws; \
         sep1-3 = tiles between those two scouts at minutes 1-3. Means over the runs; LAND = the 8 kinds without the island maps."
    );
    let mut groups: Vec<(Opponents, usize, Strategy, usize)> = Vec::new();
    for r in runs {
        let j = r.job.unwrap();
        let key = (j.opponents, j.rivals, j.strategy, j.scouts);
        if !groups.contains(&key) {
            groups.push(key);
        }
    }
    for (opp, rivals, st, scouts) in &groups {
        let g: Vec<&Run> = runs
            .iter()
            .filter(|r| {
                let j = r.job.unwrap();
                (j.opponents, j.rivals, j.strategy, j.scouts) == (*opp, *rivals, *st, *scouts)
            })
            .collect();
        let j0 = g[0].job.unwrap();
        let list = |f: fn(&Job) -> u64| {
            let mut s: Vec<u64> = g.iter().map(|r| f(&r.job.unwrap())).collect();
            s.sort();
            s.dedup();
            s
        };
        let (seeds, salts) = (list(|j| j.seed), list(|j| j.salt));
        println!(
            "\n== {} x{scouts}, {} ({rivals} opponent{}), {:?}, {} min, seeds {seeds:?}, salts {salts:?}",
            name(*st),
            name(*opp),
            if *rivals == 1 { "" } else { "s" },
            j0.size,
            j0.minutes
        );
        print_header();
        let mut kinds: Vec<MapKind> = g.iter().map(|r| r.job.unwrap().kind).collect();
        kinds.dedup();
        let mut seen = Vec::new();
        for k in kinds {
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            let rs: Vec<Run> = g.iter().filter(|r| r.job.unwrap().kind == k).map(|r| (*r).clone()).collect();
            print_row(k.name(), &rs);
        }
        let all: Vec<Run> = g.iter().map(|r| (*r).clone()).collect();
        let land: Vec<Run> = all.iter().filter(|r| LAND_MAPS.contains(&r.job.unwrap().kind)).cloned().collect();
        if !land.is_empty() && land.len() < all.len() {
            print_row("LAND", &land);
        }
        print_row("ALL", &all);
    }
    let dead: Vec<&Run> = runs.iter().filter(|r| !r.deaths.is_empty()).collect();
    if !dead.is_empty() {
        println!("\nexplorer deaths while holding the order:");
        for r in dead {
            let j = r.job.unwrap();
            let salt = if j.salt != 0 { format!(" salt {}", j.salt) } else { String::new() };
            let what: Vec<String> = r
                .deaths
                .iter()
                .map(|(t, phase, land, by)| {
                    let land = match land.as_str() {
                        "own" => "in its own territory".to_string(),
                        "none" => "outside any territory".to_string(),
                        p => format!("in the territory of player {}", &p[1..]),
                    };
                    format!("{t:.1} min, {phase}, {land}, last hit by {by}")
                })
                .collect();
            println!("  {} seed {}{salt} {} x{} {}: {}", j.kind.name(), j.seed, name(j.strategy), j.scouts, name(j.opponents), what.join("; "));
        }
    }
    let same: Vec<f32> = runs.iter().flat_map(|r| r.div.iter().filter(|d| d.0 == Variant::Same).map(|d| d.1)).collect();
    if !same.is_empty() {
        let worst = same.iter().copied().fold(0.0, f32::max);
        println!("\nharness check: unchanged reruns differ by at most {:.3} % of their tiles (must be 0)", worst * 100.0);
    }
    if let Some(path) = csv {
        let mut out = String::from(CSV_HEADER);
        out.push('\n');
        for r in runs {
            out.push_str(&csv_row(set, r));
            out.push('\n');
        }
        match std::fs::write(path, out) {
            Ok(()) => println!("\nwrote {} rows to {path}", runs.len()),
            Err(e) => eprintln!("write {path}: {e}"),
        }
    }
}

// ----- perf -------------------------------------------------------------------------

/// 20 (`explorers`) scouts on a Huge Continental map (seed 31, as the ignored test in
/// tests/explore.rs), idle and exploring, `repeat` times each alternately; tick times
/// per run and the medians. The games run one at a time in a pool of `threads` threads
/// (default 1: the steadiest measure of the work done; a tick of the real game spreads
/// some systems over more threads).
fn perf(defs: &Arc<Defs>, repeat: usize, minutes: f32, explorers: usize, threads: usize) {
    let job = Job {
        kind: MapKind::Continental,
        size: MapSize::Huge,
        seed: 31,
        scouts: explorers,
        opponents: Opponents::Passive,
        rivals: 1,
        strategy: Strategy::Explore,
        variant: Variant::Main,
        minutes,
        salt: 0,
    };
    let one = |explore: bool| -> (f64, f64, f64, usize, f32) {
        let mut g = Game::new(defs.clone(), setup(defs, &job));
        let scout_line = defs.line_id("scout").unwrap();
        let s = g.world.owned(0).find(|e| e.unit_type().is_some_and(|u| defs.unit_line[u.idx()] == scout_line)).map(|e| e.id).unwrap();
        let (pos, ut) = {
            let e = g.world.entities.get(s).unwrap();
            (e.pos, e.unit_type().unwrap())
        };
        let mut ids = vec![s];
        for k in 1..explorers {
            let a = k as f32 * 0.7;
            ids.push(g.world.spawn_unit(defs, 0, ut, pos + Vec2::new(a.cos(), a.sin()) * (1.0 + k as f32 * 0.1)));
        }
        if explore {
            g.command(0, Command::Explore { units: ids.clone(), queue: false });
        }
        let ticks = (minutes * 60.0 * defs.rules.ticks_per_second as f32) as usize;
        let mut times = Vec::with_capacity(ticks);
        let mut finished = 0;
        for _ in 0..ticks {
            let t0 = Instant::now();
            g.step();
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
            finished += g.world.drain_events().iter().filter(|e| matches!(e, GameEvent::ExploreFinished { .. })).count();
        }
        let mean = times.iter().sum::<f64>() / times.len().max(1) as f64;
        times.sort_by(f64::total_cmp);
        let p99 = times[(times.len() * 99 / 100).min(times.len() - 1)];
        (mean, p99, *times.last().unwrap(), finished, fog::explored_frac(&g.world, 0))
    };
    println!(
        "perf: {explorers} scouts on a Huge Continental map (seed 31), {minutes} game minutes, idle vs exploring, {repeat} repeats, {threads} thread(s)"
    );
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("pool");
    let (mut idle, mut expl) = (Vec::new(), Vec::new());
    for k in 0..repeat {
        for explore in [false, true] {
            let (mean, p99, worst, fin, frac) = pool.install(|| one(explore));
            println!(
                "  run {} {:<9} mean {mean:.3} ms  p99 {p99:.2} ms  worst {worst:.2} ms{}",
                k + 1,
                if explore { "exploring" } else { "idle" },
                if explore { format!("  ({fin} finished, {:.0}% of the map explored)", frac * 100.0) } else { String::new() }
            );
            (if explore { &mut expl } else { &mut idle }).push((mean, p99, worst));
        }
    }
    let med = |v: &[(f64, f64, f64)], f: fn(&(f64, f64, f64)) -> f64| {
        let mut x: Vec<f64> = v.iter().map(f).collect();
        x.sort_by(f64::total_cmp);
        x[x.len() / 2]
    };
    let (mi, me) = (med(&idle, |x| x.0), med(&expl, |x| x.0));
    println!(
        "median: idle mean {mi:.3} ms, p99 {:.2}, worst {:.2}; exploring mean {me:.3} ms, p99 {:.2}, worst {:.2}; exploring costs {:.3} ms per tick",
        med(&idle, |x| x.1),
        med(&idle, |x| x.2),
        med(&expl, |x| x.1),
        med(&expl, |x| x.2),
        me - mi
    );
    let low = |v: &[(f64, f64, f64)]| v.iter().map(|x| x.0).fold(f64::MAX, f64::min);
    println!(
        "lowest mean (least disturbed by other load): idle {:.3} ms, exploring {:.3} ms; worst tick of all exploring runs {:.2} ms (the tick period is 50 ms)",
        low(&idle),
        low(&expl),
        expl.iter().map(|x| x.2).fold(0.0, f64::max)
    );
}

// ----- main --------------------------------------------------------------------------

fn main() {
    let mut size = MapSize::Medium;
    let mut minutes = 20.0f32;
    let mut seeds: Vec<u64> = TUNING.to_vec();
    let mut set = String::from("tuning");
    let mut scouts: Vec<usize> = vec![1];
    let mut maps: Vec<MapKind> = MapKind::ALL.to_vec();
    let mut strategies: Vec<Strategy> = vec![Strategy::Explore];
    let mut opponents: Vec<Opponents> = vec![Opponents::Passive];
    let mut rivals: Option<usize> = None;
    let mut diversity = false;
    let mut variants: Vec<Variant> = vec![Variant::Seed, Variant::Id];
    let mut threads: Option<usize> = None;
    let mut csv: Option<String> = None;
    let mut trail: Option<String> = None;
    let mut suite: Option<String> = None;
    let mut perf_mode = false;
    let mut repeat = 7usize;
    let mut explorers = 20usize;
    let mut minutes_set = false;
    let mut salts: Option<Vec<u64>> = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_default();
        match a.as_str() {
            "--size" => size = parse(&MapSize::ALL, &val()).unwrap_or(size),
            "--minutes" => {
                minutes = val().parse().unwrap_or(minutes);
                minutes_set = true;
            }
            "--seeds" | "--seed" => {
                seeds = val().split(',').filter_map(|v| v.trim().parse().ok()).collect();
                set = "custom".into();
            }
            "--set" => {
                let v = val().to_lowercase();
                match v.as_str() {
                    "tuning" => seeds = TUNING.to_vec(),
                    "holdout" => seeds = HOLDOUT.to_vec(),
                    _ => eprintln!("unknown set {v} (tuning, holdout)"),
                }
                set = v;
            }
            "--suite" => suite = Some(val().to_lowercase()),
            "--scouts" => scouts = val().split(',').filter_map(|v| v.trim().parse().ok()).filter(|n| *n >= 1).collect(),
            "--maps" => maps = parse_list(&MapKind::ALL, &val()),
            "--strategies" => strategies = parse_list(&Strategy::ALL, &val()),
            "--opponents" => opponents = parse_list(&Opponents::ALL, &val()),
            "--rivals" => rivals = val().parse().ok().map(|n: usize| n.clamp(1, 7)),
            "--diversity" => diversity = true,
            "--variants" => {
                variants = parse_list(&Variant::ALL, &val()).into_iter().filter(|v| *v != Variant::Main).collect();
                diversity = true;
            }
            "--threads" => threads = val().parse().ok().map(|n: usize| n.max(1)),
            "--csv" => csv = Some(val()),
            "--trail" => trail = Some(val()),
            "--salt" | "--salts" => {
                let v: Vec<u64> = val().split(',').filter_map(|v| v.trim().parse().ok()).collect();
                salts = (!v.is_empty()).then_some(v);
            }
            "--perf" => perf_mode = true,
            "--repeat" => repeat = val().parse().unwrap_or(repeat).max(1),
            "--explorers" => explorers = val().parse().unwrap_or(explorers).max(1),
            _ => eprintln!("unknown argument {a}"),
        }
    }
    let defs = Arc::new(sovereign_sim::data::load_embedded());
    if perf_mode {
        perf(&defs, repeat, if minutes_set { minutes } else { 5.0 }, explorers, threads.unwrap_or(1));
        return;
    }
    let threads = threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let rivals_for = |o: Opponents| rivals.unwrap_or(if o == Opponents::Hard { 2 } else { 1 });
    let job = |kind, seed, scouts, opponents, strategy, variant, minutes| Job {
        kind,
        size,
        seed,
        scouts,
        opponents,
        rivals: rivals_for(opponents),
        strategy,
        variant,
        minutes,
        salt: 0,
    };
    let mut jobs: Vec<Job> = Vec::new();
    if let Some(s) = &suite {
        seeds = match s.as_str() {
            "tuning" => TUNING.to_vec(),
            "holdout" => HOLDOUT.to_vec(),
            _ => {
                eprintln!("unknown suite {s} (tuning, holdout)");
                return;
            }
        };
        set = s.clone();
        // longest first, so the workers finish together
        for n in [1, 2] {
            for &kind in &LAND_MAPS {
                for &seed in &seeds {
                    jobs.push(job(kind, seed, n, Opponents::Hard, Strategy::Explore, Variant::Main, minutes));
                }
            }
        }
        for (n, st) in [(1, Strategy::Explore), (2, Strategy::Explore), (3, Strategy::Explore), (1, Strategy::Frontier)] {
            for &kind in &MapKind::ALL {
                for &seed in &seeds {
                    jobs.push(job(kind, seed, n, Opponents::Passive, st, Variant::Main, minutes));
                }
            }
        }
        for &kind in &MapKind::ALL {
            for &seed in &seeds {
                for &v in &variants {
                    jobs.push(job(kind, seed, 1, Opponents::Passive, Strategy::Explore, v, DIV_MINUTES as f32));
                }
            }
        }
    } else {
        for &opp in &opponents {
            for &n in &scouts {
                for &st in &strategies {
                    for &kind in &maps {
                        for &seed in &seeds {
                            jobs.push(job(kind, seed, n, opp, st, Variant::Main, minutes));
                            if diversity && n == 1 && opp == Opponents::Passive && st == Strategy::Explore {
                                for &v in &variants {
                                    jobs.push(job(kind, seed, 1, opp, st, v, DIV_MINUTES as f32));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // every job once per salt, keeping the longest-first order
    let salts = salts.unwrap_or_else(|| if suite.is_some() { vec![0, 1, 2] } else { vec![0] });
    let jobs: Vec<Job> = jobs
        .iter()
        .flat_map(|j| {
            let n = if j.strategy == Strategy::Frontier || j.strategy == Strategy::Naive { 1 } else { salts.len() };
            salts[..n].iter().map(move |s| Job { salt: *s, ..*j })
        })
        .collect();
    if let Some(dir) = &trail {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("create {dir}: {e}");
        }
    }
    let t0 = Instant::now();
    eprintln!("{} runs on {threads} threads", jobs.len());
    let runs = pair_diversity(run_all(&defs, &jobs, threads, trail.as_deref()));
    report(&runs, csv.as_deref(), &set);
    println!("\n{} runs in {:.0} s wall time on {threads} threads", jobs.len(), t0.elapsed().as_secs_f32());
}
