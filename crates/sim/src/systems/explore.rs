//! Exploration: where a unit with `Order::Explore` heads next. The order's state
//! machine lives in `behavior` (`do_explore`); this module answers "which tile
//! now?" and, once nothing is left, "where is home?".
//!
//! Public API:
//! * `pick(defs, world, unit, heading, budget) -> Pick` — one search from the unit:
//!   `Target(tile)` (an unexplored tile it can reach), `Done { home }` (nothing it can
//!   reach is unexplored; `home` is where to return, `None` = stay put) or
//!   `Deferred` (this tick's search budget is spent; ask again next tick).
//! * `Budget` — the per-tick search budget shared by every explorer: a search starts
//!   only while fewer than `TICK_NODES` tiles have been expanded in the tick (the
//!   first search of a tick always runs, and a started search always completes).
//! * `roll(seed, unit, picks) -> f32` — the deterministic random number in [0, 1) of
//!   a unit's `picks`-th choice (match seed, unit id, counter; no shared RNG state).
//! * `threats(defs, world, player) -> Vec<Threat>` — dangers the player knows of:
//!   armed enemy buildings and cities seen or remembered (`Fog::threats`), and enemy
//!   military units in sight, each with its reach (attack range + `DANGER_MARGIN`).
//!
//! The search is a Dijkstra (Dial's bucket queue, step cost 2 straight / 3 diagonal,
//! no corner cutting, tiles inside a known danger zone cost `DANGER_COST`×) over the
//! tiles the unit can stand on in its own domain (the rules of `pathfind::passable`
//! without auto-embarking: land units over land, fords and bridges; ships over
//! water; aircraft anywhere), from the unit's tile (a land unit afloat starts from
//! the nearest land). It runs through explored land and on
//! into the unexplored, and stops `EXTRA_SIGHTS` sight radii (at least `MIN_EXTRA`
//! tiles) of path beyond the first unexplored tile it meets, or after
//! `MAX_CANDIDATES` candidates. Candidates are the unexplored tiles reached on a
//! `LATTICE`-tile lattice (plus the nearest unexplored tile, so small pockets are
//! not missed). When no unexplored tile is reached the search has covered every
//! tile the unit can reach: exploring is done.
//!
//! Each candidate is scored (all factors multiply):
//! * information gain: the share of the tiles (within the map) of a disc of the
//!   unit's sight radius around it that are still unexplored, squared (deep, wholly
//!   unknown areas win; strips along the map edge count as much as open country);
//! * path distance: `1 / (1 + d / (DIST_SIGHTS × sight))` (closer wins);
//! * known land on the way: `1 / (1 + k / (KNOWN_SIGHTS × sight))`, `k` the part of
//!   the path over explored tiles beyond the unit's own sight radius (walking over
//!   discovered land again is the main waste, so it weighs most);
//! * heading: kept going roughly the way it was going (no zig-zag back across
//!   known land): `0.2 + 0.8 × ((1 + cos)/2)^1.5` of the turn;
//! * other explorers of the same player: × (1 − 0.9 e^{−(r/2s)²}) per target they
//!   are heading to, `r` its distance (scouts fan out instead of following);
//! * danger: × `DANGER_FACTOR` inside a known danger zone;
//! * territory: where the path leaves explored land in an enemy's territory,
//!   × 0.5 for units that suffer attrition there, × 0.8 for others.
//!
//! The best candidates at least one sight radius apart (up to `TOP`, scoring at
//! least `KEEP_FRACTION` of the best) are kept and one is drawn with weights
//! score^`DRAW_POWER` using `roll`, so explorers wander instead of sweeping in a
//! fixed pattern while still making good choices.
//!
//! Home (when done): the reachable tile nearest to the center of the owner's
//! constructed city with the shortest path; a land unit whose owner can embark
//! and whose cities are all across water heads for the nearest city by straight
//! distance (movement ferries it); otherwise the nearest reachable tile of the
//! owner's territory; otherwise nowhere (stay put).
//!
//! Determinism: the search is a pure function of the world and the unit; scratch
//! buffers are thread-local and generation-stamped. Searches run sequentially in
//! slot order inside `behavior::update`, so picks of explorers in the same tick see
//! each other's targets.

use crate::defs::{Defs, Domain, UnitStat};
use crate::entity::{Entity, Order};
use crate::ids::*;
use crate::map::Map;
use crate::systems::{combat, fog, movement, pathfind};
use crate::world::World;
use glam::{IVec2, Vec2};
use std::cell::RefCell;

/// A search starts only while all explorer searches of the tick have expanded fewer
/// tiles than this (the first always runs, so a map-wide search still completes).
pub const TICK_NODES: usize = 30_000;
/// The search stops this many sight radii of path beyond the first unexplored tile.
pub const EXTRA_SIGHTS: f32 = 3.0;
/// ... and never less than this many tiles beyond it.
pub const MIN_EXTRA: f32 = 32.0;
/// Candidates are unexplored tiles on this lattice (tiles).
pub const LATTICE: i32 = 3;
/// The search stops after this many candidates.
pub const MAX_CANDIDATES: usize = 900;
/// Kept candidates for the weighted draw.
pub const TOP: usize = 4;
/// Kept candidates score at least this fraction of the best.
pub const KEEP_FRACTION: f32 = 0.5;
/// The draw among kept candidates is weighted by score^DRAW_POWER.
pub const DRAW_POWER: i32 = 3;
/// Path distance halves a candidate's score at this many sight radii.
pub const DIST_SIGHTS: f32 = 4.0;
/// Path over explored land (beyond the unit's own sight) halves its score at this
/// many sight radii: crossing known land again is what exploring should avoid.
pub const KNOWN_SIGHTS: f32 = 0.5;
/// Extra tiles of safety around a threat's attack range.
pub const DANGER_MARGIN: f32 = 4.0;
/// Score factor of a candidate inside a danger zone.
pub const DANGER_FACTOR: f32 = 0.02;
/// Step-cost multiplier inside a danger zone.
pub const DANGER_COST: u32 = 4;
/// Spacing (tiles) of the fog samples that estimate a candidate's information gain.
const GAIN_STEP: i32 = 2;
/// How far around a city its home tile may be (ships stop at the nearest water).
const HOME_RADIUS: i32 = 12;
const ORTHO: u32 = 2;
const DIAG: u32 = 3;
/// Bucket count of the circular bucket queue (> the largest step cost).
const BUCKETS: usize = 16;
const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

/// Result of `pick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Head for this unexplored tile.
    Target(IVec2),
    /// Nothing the unit can reach is unexplored; return to `home` (None: stay put).
    Done { home: Option<IVec2> },
    /// The tick's search budget is spent: ask again next tick.
    Deferred,
}

/// Per-tick search budget (see `TICK_NODES`).
#[derive(Clone, Debug, Default)]
pub struct Budget {
    /// Tiles expanded by this tick's searches.
    pub spent: usize,
    /// Searches run this tick.
    pub searches: usize,
}

impl Budget {
    pub fn new() -> Budget {
        Budget::default()
    }
    /// May another search run this tick?
    pub fn allows(&self) -> bool {
        self.searches == 0 || self.spent < TICK_NODES
    }
}

/// A known danger: keep candidates out of the disc (`pos`, `radius`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threat {
    pub pos: Vec2,
    pub radius: f32,
}

/// splitmix64 finalizer.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The random number in [0, 1) of a unit's `picks`-th explore choice.
pub fn roll(seed: u64, unit: EntityId, picks: u16) -> f32 {
    let h = mix(mix(seed ^ 0x6578_706C_6F72_6521) ^ ((unit.index as u64) << 32 | unit.generation as u64) ^ ((picks as u64) << 17));
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Dangers `player` knows of (see the module docs).
pub fn threats(defs: &Defs, world: &World, player: PlayerId) -> Vec<Threat> {
    let mut out = Vec::new();
    if (player as usize) >= world.players.len() {
        return out;
    }
    if world.fog.reveal_all {
        for e in world.entities.iter() {
            if !e.dead && e.owner != NEUTRAL && world.is_enemy(player, e.owner) && fog::is_threat_building(defs, e) {
                if let Some(t) = fog::threat_of(defs, world, e) {
                    out.push(Threat { pos: t.pos, radius: t.range + t.half + DANGER_MARGIN });
                }
            }
        }
    } else {
        for t in world.fog.threats(player) {
            if (t.owner as usize) < world.players.len() && world.is_enemy(player, t.owner) {
                out.push(Threat { pos: t.pos, radius: t.range + t.half + DANGER_MARGIN });
            }
        }
    }
    for e in world.entities.iter() {
        let Some(ut) = e.unit_type() else { continue };
        if e.owner == NEUTRAL || !e.on_map() || !world.is_enemy(player, e.owner) {
            continue;
        }
        let ud = defs.unit(ut);
        if !ud.class.is_military() || ud.attack.is_none() || !fog::is_entity_visible(defs, world, player, e) {
            continue;
        }
        out.push(Threat { pos: e.pos, radius: combat::attack_range(defs, world, e) + ud.radius + DANGER_MARGIN });
    }
    out
}

/// Per-tile search state (one record per tile keeps a search's memory traffic local).
#[derive(Clone, Copy, Default)]
struct Node {
    /// `== gen`: `dist`/`entry`/`known` hold this search's values.
    seen: u32,
    /// `== gen`: settled.
    closed: u32,
    /// `== gen`: inside a known danger zone.
    danger: u32,
    dist: u32,
    /// Last explored tile on the best path to the tile (u32::MAX: none yet).
    entry: u32,
    /// Path cost spent on explored tiles on the best path to the tile.
    known: u32,
}

/// Reusable per-thread search buffers (generation-stamped, so no clearing).
#[derive(Default)]
struct Scratch {
    gen: u32,
    n: Vec<Node>,
    buckets: Vec<Vec<u32>>,
}

impl Scratch {
    fn begin(&mut self, n: usize) {
        if self.n.len() != n {
            self.n = vec![Node::default(); n];
            self.gen = 0;
        }
        self.gen = self.gen.wrapping_add(1);
        if self.gen == 0 {
            self.n.fill(Node::default());
            self.gen = 1;
        }
        self.buckets.resize_with(BUCKETS, Vec::new);
        for b in &mut self.buckets {
            b.clear();
        }
    }
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

#[derive(Clone, Copy)]
struct Cand {
    idx: u32,
    dist: u32,
    entry: u32,
}

/// `pathfind::passable(map, domain, false, (x, y))` without the step cost: in
/// bounds, no building; land units on land-passable terrain (no auto-embark),
/// ships on water, aircraft anywhere.
#[inline]
fn can_enter(map: &Map, domain: Domain, x: i32, y: i32) -> bool {
    if !map.in_bounds(x, y) {
        return false;
    }
    let i = map.idx(x, y);
    match domain {
        Domain::Air => true,
        Domain::Water => map.occupied[i] == 0 && map.tiles[i].terrain.is_water(),
        Domain::Land => map.occupied[i] == 0 && map.tiles[i].terrain.land_passable(),
    }
}

#[inline]
fn domain_of(defs: &Defs, e: &Entity) -> Domain {
    e.unit_type().map_or(Domain::Land, |ut| defs.unit(ut).domain)
}

/// Does this unit lose hp in enemy territory (military land units)?
fn suffers_attrition(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|ut| {
        let ud = defs.unit(ut);
        ud.domain == Domain::Land && ud.class.is_military()
    })
}

/// One explore decision for `unit` (see the module docs). `heading`: the direction
/// it was going (unit vector), if any.
pub fn pick(defs: &Defs, world: &World, unit: EntityId, heading: Option<Vec2>, budget: &mut Budget) -> Pick {
    let Some(e) = world.entities.get(unit).filter(|e| e.on_map()) else { return Pick::Done { home: None } };
    if !budget.allows() {
        return Pick::Deferred;
    }
    let (pick, expanded) = search(defs, world, e, heading);
    budget.spent += expanded;
    budget.searches += 1;
    pick
}

fn search(defs: &Defs, world: &World, e: &Entity, heading: Option<Vec2>) -> (Pick, usize) {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    if w == 0 || h == 0 {
        return (Pick::Done { home: None }, 0);
    }
    let owner = e.owner;
    let domain = domain_of(defs, e);
    let passable = |x: i32, y: i32| can_enter(map, domain, x, y);
    let here = Map::tile_of(e.pos);
    let start = if passable(here.x, here.y) {
        here
    } else {
        // e.g. a land unit afloat on a transport: start from the nearest land
        match pathfind::nearest_passable(map, domain, false, e.pos, 32, None) {
            Some(t) => t,
            None => return (Pick::Done { home: None }, 0),
        }
    };
    let vis: Option<&[u8]> = if world.fog.reveal_all { None } else { world.fog.vis.get(owner as usize).map(|v| v.as_slice()) };
    let Some(vis) = vis else {
        // the whole map is in view (or no fog for this owner): nothing to explore
        return SCRATCH.with(|cell| {
            let mut s = cell.borrow_mut();
            let s = &mut *s;
            let expanded = flood(map, s, start, passable, |_| false, &[], &mut |_, _, _| Flow::Go);
            (Pick::Done { home: home(defs, world, e, s) }, expanded)
        });
    };
    let unexplored = |i: usize| vis[i] == fog::UNEXPLORED;
    let sight = world.unit_stat(defs, e, UnitStat::Sight).clamp(4.0, 24.0);
    let extra = ((EXTRA_SIGHTS * sight).max(MIN_EXTRA) * ORTHO as f32) as u32;
    let threats = threats(defs, world, owner);

    SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        let s = &mut *s;
        let mut cands: Vec<Cand> = Vec::new();
        let mut nearest: Option<Cand> = None;
        let mut limit = u32::MAX;
        let expanded = flood(map, s, start, passable, |i| !unexplored(i), &threats, &mut |idx, d, entry| {
            if d > limit {
                return Flow::Stop;
            }
            if unexplored(idx as usize) {
                let c = Cand { idx, dist: d, entry };
                if nearest.is_none() {
                    nearest = Some(c);
                    limit = d.saturating_add(extra);
                }
                let (x, y) = (idx as i32 % w, idx as i32 / w);
                if x % LATTICE == 0 && y % LATTICE == 0 {
                    cands.push(c);
                    if cands.len() >= MAX_CANDIDATES {
                        return Flow::Stop;
                    }
                }
            }
            Flow::Go
        });
        let Some(nearest) = nearest else {
            // every tile the unit can reach has been explored
            return (Pick::Done { home: home(defs, world, e, s) }, expanded);
        };
        if !cands.iter().any(|c| c.idx == nearest.idx) {
            cands.push(nearest);
        }
        let target = choose(defs, world, e, s, &cands, vis, sight, heading);
        (Pick::Target(IVec2::new(target as i32 % w, target as i32 / w)), expanded)
    })
}

enum Flow {
    Go,
    Stop,
}

/// Dijkstra over passable tiles from `start` (see the module docs). `explored(i)`
/// tells whether tile `i` counts as explored (for `entry`); `visit(idx, dist, entry)`
/// is called once per settled tile in distance order and may stop the search.
/// Returns the number of settled tiles.
fn flood(
    map: &Map,
    s: &mut Scratch,
    start: IVec2,
    passable: impl Fn(i32, i32) -> bool,
    explored: impl Fn(usize) -> bool,
    threats: &[Threat],
    visit: &mut dyn FnMut(u32, u32, u32) -> Flow,
) -> usize {
    let (w, h) = (map.w as i32, map.h as i32);
    let n = (w * h) as usize;
    s.begin(n);
    let gen = s.gen;
    // stamp the danger zones
    for t in threats {
        let r = t.radius.max(0.0);
        let c = Map::tile_of(t.pos);
        let ri = r.ceil() as i32;
        for y in (c.y - ri).max(0)..=(c.y + ri).min(h - 1) {
            for x in (c.x - ri).max(0)..=(c.x + ri).min(w - 1) {
                if Map::center(IVec2::new(x, y)).distance_squared(t.pos) <= r * r {
                    s.n[(y * w + x) as usize].danger = gen;
                }
            }
        }
    }
    let si = (start.y * w + start.x) as usize;
    s.n[si].seen = gen;
    s.n[si].dist = 0;
    s.n[si].entry = if explored(si) { si as u32 } else { u32::MAX };
    s.n[si].known = 0;
    s.buckets[0].push(si as u32);
    let mut pending = 1usize;
    let mut cur: u32 = 0;
    let mut settled = 0usize;
    while pending > 0 {
        let b = cur as usize % BUCKETS;
        let Some(ci) = s.buckets[b].pop() else {
            cur += 1;
            continue;
        };
        pending -= 1;
        let ci = ci as usize;
        if s.n[ci].closed == gen || s.n[ci].dist != cur {
            continue; // settled already, or a stale entry
        }
        s.n[ci].closed = gen;
        settled += 1;
        let entry = s.n[ci].entry;
        if let Flow::Stop = visit(ci as u32, cur, entry) {
            break;
        }
        let (cx, cy) = (ci as i32 % w, ci as i32 / w);
        let mut ok = [false; 8];
        for (k, &(dx, dy)) in DIRS.iter().enumerate() {
            ok[k] = passable(cx + dx, cy + dy);
        }
        let here_explored = explored(ci);
        for (k, &(dx, dy)) in DIRS.iter().enumerate() {
            if !ok[k] {
                continue;
            }
            let diag = dx != 0 && dy != 0;
            if diag {
                let ox = if dx > 0 { 0 } else { 1 };
                let oy = if dy > 0 { 2 } else { 3 };
                if !ok[ox] || !ok[oy] {
                    continue; // no corner cutting (as pathfind)
                }
            }
            let ni = ((cy + dy) * w + cx + dx) as usize;
            if s.n[ni].closed == gen {
                continue;
            }
            let base = if diag { DIAG } else { ORTHO };
            let step = if s.n[ni].danger == gen { base * DANGER_COST } else { base };
            let nd = cur + step;
            if s.n[ni].seen != gen || nd < s.n[ni].dist {
                s.n[ni].seen = gen;
                s.n[ni].dist = nd;
                s.n[ni].entry = if here_explored { ci as u32 } else { entry };
                s.n[ni].known = s.n[ci].known + if explored(ni) { base } else { 0 };
                s.buckets[nd as usize % BUCKETS].push(ni as u32);
                pending += 1;
            }
        }
    }
    settled
}

/// Score the candidates and draw one (see the module docs). Returns a tile index.
#[allow(clippy::too_many_arguments)]
fn choose(defs: &Defs, world: &World, e: &Entity, s: &Scratch, cands: &[Cand], vis: &[u8], sight: f32, heading: Option<Vec2>) -> u32 {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    let gen = s.gen;
    // fog samples of a sight disc
    let r = sight.round() as i32;
    let mut offs: Vec<(i32, i32)> = Vec::new();
    let mut y = -r;
    while y <= r {
        let mut x = -r;
        while x <= r {
            if x * x + y * y <= r * r {
                offs.push((x, y));
            }
            x += GAIN_STEP;
        }
        y += GAIN_STEP;
    }
    // targets of the owner's other explorers
    let others: Vec<Vec2> = world
        .entities
        .iter()
        .filter(|o| o.owner == e.owner && o.id != e.id && o.on_map())
        .filter_map(|o| match o.unit.as_ref().map(|u| &u.order) {
            Some(Order::Explore { target: Some(t), returning: false, .. }) => Some(Map::center(*t)),
            _ => None,
        })
        .collect();
    let attrition = suffers_attrition(defs, e);
    // every factor but the information gain (cheap), which is at most 1
    let mut bound: Vec<(f32, u32)> = Vec::with_capacity(cands.len());
    for c in cands {
        let (cx, cy) = (c.idx as i32 % w, c.idx as i32 / w);
        let p = Map::center(IVec2::new(cx, cy));
        let d = c.dist as f32 / ORTHO as f32;
        // path over explored land beyond the unit's own sight disc: walking known land again
        let known = (s.n[c.idx as usize].known as f32 / ORTHO as f32 - sight).max(0.0);
        let mut u = 1.0 / (1.0 + d / (DIST_SIGHTS * sight)) / (1.0 + known / (KNOWN_SIGHTS * sight));
        if let Some(hd) = heading {
            let dir = (p - e.pos).normalize_or_zero();
            let k = ((1.0 + hd.dot(dir)) * 0.5).clamp(0.0, 1.0);
            u *= 0.2 + 0.8 * k * k.sqrt();
        }
        for o in &others {
            let q = p.distance(*o) / (2.0 * sight);
            u *= 1.0 - 0.9 * (-q * q).exp();
        }
        if s.n[c.idx as usize].danger == gen {
            u *= DANGER_FACTOR;
        }
        if c.entry != u32::MAX {
            let t = IVec2::new(c.entry as i32 % w, c.entry as i32 / w);
            let o = world.territory.get(t);
            if o != NEUTRAL && (o as usize) < world.players.len() && world.is_enemy(e.owner, o) {
                u *= if attrition { 0.5 } else { 0.8 };
            }
        }
        bound.push((u, c.idx));
    }
    // exact scores (× gain²) in decreasing order of the bound, until no remaining
    // candidate could reach `KEEP_FRACTION` of the best: the kept set is exactly the
    // one scoring every candidate would give
    bound.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut scored: Vec<(f32, u32)> = Vec::new();
    let mut top = 0.0f32;
    for &(ub, idx) in &bound {
        if ub < top * KEEP_FRACTION {
            break;
        }
        let (cx, cy) = (idx as i32 % w, idx as i32 / w);
        let (mut unknown, mut inside) = (0u32, 0u32);
        for &(dx, dy) in &offs {
            let (x, y) = (cx + dx, cy + dy);
            if x >= 0 && y >= 0 && x < w && y < h {
                inside += 1;
                unknown += (vis[(y * w + x) as usize] == fog::UNEXPLORED) as u32;
            }
        }
        // the share of the disc's tiles within the map: the edge of the map is not
        // "known land", so strips along it are worth as much as open country (left
        // for later they cost a long walk back)
        let gain = unknown as f32 / inside.max(1) as f32;
        let u = ub * gain * gain;
        top = top.max(u);
        scored.push((u, idx));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let best = scored.first().map_or(0.0, |x| x.0);
    let mut keep: Vec<(f32, u32)> = Vec::with_capacity(TOP);
    for &(u, idx) in &scored {
        if keep.len() >= TOP || u < best * KEEP_FRACTION {
            break;
        }
        let p = Map::center(IVec2::new(idx as i32 % w, idx as i32 / w));
        if keep.iter().all(|&(_, k)| Map::center(IVec2::new(k as i32 % w, k as i32 / w)).distance(p) >= sight) {
            keep.push((u, idx));
        }
    }
    let Some(&(_, first)) = keep.first() else { return cands[0].idx };
    let picks = match e.unit.as_ref().map(|u| &u.order) {
        Some(Order::Explore { picks, .. }) => *picks,
        _ => 0,
    };
    let sum: f32 = keep.iter().map(|(u, _)| u.powi(DRAW_POWER)).sum();
    if !(sum > 0.0) {
        return first;
    }
    let mut x = roll(world.setup.seed, e.id, picks) * sum;
    for &(u, idx) in &keep {
        x -= u.powi(DRAW_POWER);
        if x < 0.0 {
            return idx;
        }
    }
    keep.last().map_or(first, |k| k.1)
}

/// Where a unit that finished exploring returns to (see the module docs), using
/// the completed search in `s` (every reachable tile settled).
fn home(defs: &Defs, world: &World, e: &Entity, s: &Scratch) -> Option<IVec2> {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    let gen = s.gen;
    let reached = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && s.n[(y * w + x) as usize].closed == gen;
    // own constructed cities: the reached tile nearest the center, then the shortest path
    let mut best: Option<(u32, i64, IVec2)> = None; // (path dist, center dist ×1000, tile)
    let mut cities: Vec<Vec2> = Vec::new();
    for c in world.cities(defs, e.owner).filter(|c| c.is_constructed()) {
        cities.push(c.pos);
        let ct = Map::tile_of(c.pos);
        let mut spot: Option<(i64, u32, IVec2)> = None;
        for y in (ct.y - HOME_RADIUS)..=(ct.y + HOME_RADIUS) {
            for x in (ct.x - HOME_RADIUS)..=(ct.x + HOME_RADIUS) {
                if !reached(x, y) {
                    continue;
                }
                let t = IVec2::new(x, y);
                let cd = (Map::center(t).distance(c.pos) * 1000.0).round() as i64;
                let d = s.n[(y * w + x) as usize].dist;
                if spot.is_none_or(|(bc, bd, _)| (cd, d) < (bc, bd)) {
                    spot = Some((cd, d, t));
                }
            }
        }
        if let Some((cd, d, t)) = spot {
            if best.is_none_or(|(bd, bc, _)| (d, cd) < (bd, bc)) {
                best = Some((d, cd, t));
            }
        }
    }
    if let Some((_, _, t)) = best {
        return Some(t);
    }
    // cities only across water: a land unit whose owner has boats is ferried there
    if domain_of(defs, e) == Domain::Land && !cities.is_empty() && movement::can_embark(defs, world, e.owner) {
        let c = cities.iter().copied().min_by(|a, b| a.distance_squared(e.pos).total_cmp(&b.distance_squared(e.pos)))?;
        return pathfind::nearest_passable(map, Domain::Land, false, c, HOME_RADIUS, Some(e.pos));
    }
    // the nearest reached tile of own territory
    let mut terr: Option<(u32, usize)> = None;
    let n = (w * h) as usize;
    for i in 0..n {
        if s.n[i].closed == gen && world.territory.owner.get(i) == Some(&e.owner) {
            let d = s.n[i].dist;
            if terr.is_none_or(|(bd, bi)| (d, i) < (bd, bi)) {
                terr = Some((d, i));
            }
        }
    }
    terr.map(|(_, i)| IVec2::new(i as i32 % w, i as i32 / w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_are_deterministic_and_spread() {
        let id = EntityId { index: 7, generation: 2 };
        assert_eq!(roll(5, id, 3), roll(5, id, 3));
        let v: Vec<f32> = (0..200).map(|k| roll(5, id, k)).collect();
        assert!(v.iter().all(|x| (0.0..1.0).contains(x)));
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        assert!((0.4..0.6).contains(&mean), "mean {mean}");
        assert_ne!(roll(5, id, 0), roll(6, id, 0));
        assert_ne!(roll(5, id, 0), roll(5, EntityId { index: 8, generation: 2 }, 0));
    }
}
