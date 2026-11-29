//! Movement: path following, steering, separation, terrain speed, embarking.
//!
//! Public API:
//! * `set_destination(world, unit, goal)` — request a path to `goal` (computed in
//!   the next `update` batch, in parallel). Calling it again with the same goal is a no-op.
//! * `set_destination_group(world, unit, goal)` — same, and marks the request as part
//!   of a group move: units that start together (same owner, same tick, nearby starts
//!   and goals) move at the group's slowest speed, and groups of `SHARE_MIN`+ solve one
//!   leader path that the others join (`pathfind::follow_path`).
//! * `stop(world, unit)` — drop the path and halt.
//! * `arrived(world, unit, radius) -> bool` — no active path, or within `radius` of its goal.
//! * `is_moving(world, unit) -> bool` — the unit has an active (or pending) destination.
//! * `path_failed(world, unit) -> bool` — the unit stopped without getting near its last goal.
//! * `can_embark(defs, world, player) -> bool` — owner has a constructed coastal building
//!   (land units may then cross water, see pathfind).
//! * `update(defs, world)` — resolve pending path requests in parallel, advance
//!   units along paths, separate overlapping units, push units out of building
//!   footprints, stuck detection, update facing, `vel` and `embarked`.
//!
//! Path state lives in `UnitState::{path, path_idx, path_goal, repath_cooldown,
//! stuck_ticks}` plus `UnitState::mv` (`MoveState`). A unit is moving while
//! `path_goal` is `Some`; it is cleared when the path is finished (or abandoned).

use crate::defs::{Defs, Domain, UnitStat};
use crate::entity::Entity;
use crate::ids::*;
use crate::map::Map;
use crate::systems::pathfind::{self, PathRequest, PathResult};
use crate::world::World;
use glam::Vec2;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Speed multiplier for land units while embarked (crossing water).
pub const EMBARKED_SPEED: f32 = 0.8;
/// At most this many path requests are solved per tick (the rest wait, round-robin).
pub const MAX_SOLVES_PER_TICK: usize = 96;
/// Intermediate waypoints count as passed within this distance.
const WAYPOINT_TOLERANCE: f32 = 0.25;
/// ... growing by 0.1 per stuck tick up to this.
const WAYPOINT_TOLERANCE_MAX: f32 = 1.5;
/// Ticks without progress before re-pathing (and every multiple after).
const STUCK_REPATH: u16 = 15;
/// Ticks without progress before abandoning the path.
const STUCK_GIVE_UP: u16 = 80;
/// Path solves that fail outright before the destination is abandoned.
const MAX_FAILS: u8 = 3;
/// Ticks to wait before re-solving after a failed or partial solve.
const FAIL_COOLDOWN: u16 = 20;
/// Max separation displacement per tick (tiles).
const SEPARATION_MAX_PUSH: f32 = 0.08;
/// Facing turn rate (radians/second).
const TURN_RATE: f32 = 14.0;
/// Units of one group move: starts and goals within this distance of a groupmate.
const GROUP_RADIUS: f32 = 16.0;
/// Upper bound on group-candidate units per owner examined per tick (pairwise test).
const GROUP_MAX: usize = 512;
/// Groups at least this large share one leader path (see `share_group_paths`).
const SHARE_MIN: usize = 3;

/// Movement-system bookkeeping stored on each unit (`UnitState::mv`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoveState {
    /// A path request for `UnitState::path_goal` waits for the next solve batch.
    pub pending: bool,
    /// The pending request belongs to a group move (see `set_destination_group`).
    pub group_request: bool,
    /// Speed cap (tiles/s, before terrain) while moving with a group.
    pub group_speed: Option<f32>,
    /// The current path was computed allowing water crossing.
    pub embark_path: bool,
    /// The last solved path does not get near its goal (or was abandoned).
    pub partial: bool,
    /// Consecutive failed solves for the current destination.
    pub fails: u8,
}

// ---------------------------------------------------------------------------
// Requests (called by behavior)
// ---------------------------------------------------------------------------

fn request(world: &mut World, unit: EntityId, goal: Vec2, group: bool) {
    let Some(e) = world.entities.get_mut(unit) else { return };
    let Some(u) = e.unit.as_mut() else { return };
    if let Some(g) = u.path_goal {
        if g.distance_squared(goal) < 1e-4 && (u.mv.pending || u.path_idx < u.path.len()) {
            if group {
                u.mv.group_request = true;
            }
            return;
        }
        if g.distance_squared(goal) > 0.25 {
            u.mv.fails = 0;
        }
    } else {
        u.mv.fails = 0;
    }
    u.path_goal = Some(goal);
    u.mv.pending = true;
    u.mv.group_request = group;
    u.mv.group_speed = None;
    u.mv.partial = false;
    u.stuck_ticks = 0;
    // the previous path (if any) is followed until the new one is solved
}

pub fn set_destination(world: &mut World, unit: EntityId, goal: Vec2) {
    request(world, unit, goal, false);
}

/// Like `set_destination`, for units given the same Move command together.
pub fn set_destination_group(world: &mut World, unit: EntityId, goal: Vec2) {
    request(world, unit, goal, true);
}

pub fn stop(world: &mut World, unit: EntityId) {
    if let Some(e) = world.entities.get_mut(unit) {
        if let Some(u) = e.unit.as_mut() {
            u.path.clear();
            u.path_idx = 0;
            u.path_goal = None;
            u.vel = Vec2::ZERO;
            u.mv.pending = false;
            u.mv.group_request = false;
            u.mv.group_speed = None;
            u.stuck_ticks = 0;
        }
    }
}

pub fn arrived(world: &World, unit: EntityId, radius: f32) -> bool {
    world.entities.get(unit).map_or(true, |e| match e.unit.as_ref().and_then(|u| u.path_goal) {
        None => true,
        Some(g) => e.pos.distance(g) <= radius,
    })
}

pub fn is_moving(world: &World, unit: EntityId) -> bool {
    world.entities.get(unit).and_then(|e| e.unit.as_ref()).map_or(false, |u| u.path_goal.is_some())
}

/// The unit has stopped and its last path could not get near the goal.
pub fn path_failed(world: &World, unit: EntityId) -> bool {
    world.entities.get(unit).and_then(|e| e.unit.as_ref()).map_or(false, |u| u.path_goal.is_none() && u.mv.partial)
}

/// May `player`'s land units cross water? (They own a constructed coastal building.)
pub fn can_embark(defs: &Defs, world: &World, player: PlayerId) -> bool {
    world.entities.iter().any(|e| {
        e.owner == player && !e.dead && e.is_constructed() && e.building_type().map_or(false, |bt| defs.building(bt).placement.coastal)
    })
}

fn embark_flags(defs: &Defs, world: &World) -> Vec<bool> {
    let mut v = vec![false; world.players.len()];
    for e in world.entities.iter() {
        if let Some(bt) = e.building_type() {
            if !e.dead && e.is_constructed() && (e.owner as usize) < v.len() && defs.building(bt).placement.coastal {
                v[e.owner as usize] = true;
            }
        }
    }
    v
}

#[inline]
fn domain_of(defs: &Defs, e: &Entity) -> Domain {
    e.unit_type().map_or(Domain::Land, |ut| defs.unit(ut).domain)
}

#[inline]
fn on_water(map: &Map, p: Vec2) -> bool {
    let t = Map::tile_of(p);
    map.in_bounds(t.x, t.y) && map.tile(t.x, t.y).terrain.is_water()
}

/// Terrain speed multiplier at a position.
pub fn terrain_speed(map: &Map, domain: Domain, p: Vec2) -> f32 {
    if domain != Domain::Land {
        return 1.0;
    }
    let t = Map::tile_of(p);
    if !map.in_bounds(t.x, t.y) {
        return 1.0;
    }
    if map.tile(t.x, t.y).terrain.is_water() {
        EMBARKED_SPEED
    } else {
        1.0 / map.land_cost(t.x, t.y)
    }
}

/// Can a unit stand at `p`? Land units may stand on water only when `water_ok`.
#[inline]
fn standable(map: &Map, domain: Domain, water_ok: bool, p: Vec2) -> bool {
    pathfind::passable(map, domain, water_ok, Map::tile_of(p))
}

/// Move from `from` toward `to` (already a short step), sliding along blocked axes.
fn try_move(map: &Map, domain: Domain, water_ok: bool, from: Vec2, to: Vec2) -> Option<Vec2> {
    let to = map.clamp_pos(to);
    if standable(map, domain, water_ok, to) {
        return Some(to);
    }
    let a = Vec2::new(to.x, from.y);
    let b = Vec2::new(from.x, to.y);
    let da = (a - from).length_squared();
    let db = (b - from).length_squared();
    let (first, second) = if da >= db { (a, b) } else { (b, a) };
    if standable(map, domain, water_ok, first) && first.distance_squared(from) > 1e-8 {
        Some(first)
    } else if standable(map, domain, water_ok, second) && second.distance_squared(from) > 1e-8 {
        Some(second)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Update
// ---------------------------------------------------------------------------

/// Result of advancing one unit along its path (computed in parallel).
struct Step {
    idx: usize,
    pos: Vec2,
    path_idx: usize,
    vel: Vec2,
    done: bool,
    wp_before: usize,
    dist_before: f32,
    expected: f32,
}

pub fn update(defs: &Defs, world: &mut World) {
    if world.map.w == 0 || world.map.h == 0 {
        return;
    }
    let dt = world.dt(defs);
    let embark = embark_flags(defs, world);
    solve_requests(defs, world, &embark);
    let steps = compute_steps(defs, world, dt);
    for s in &steps {
        let Some(e) = world.entities.by_index_mut(s.idx) else { continue };
        e.pos = s.pos;
        let u = e.u_mut();
        u.path_idx = s.path_idx;
        u.vel = s.vel;
        if s.done {
            u.path.clear();
            u.path_idx = 0;
            u.path_goal = None;
            u.vel = Vec2::ZERO;
            u.mv.group_speed = None;
            u.stuck_ticks = 0;
        }
    }
    separate(defs, world);
    resolve_blocked(defs, world, &embark);
    detect_stuck(defs, world, &steps);
    finish(defs, world, dt);
}

/// Gather pending requests, detect group moves, solve in parallel and assign paths.
fn solve_requests(defs: &Defs, world: &mut World, embark: &[bool]) {
    let mut cands: Vec<usize> = Vec::new();
    for (i, slot) in world.entities.slots_mut().iter_mut().enumerate() {
        let Some(e) = slot else { continue };
        let Some(u) = e.unit.as_mut() else { continue };
        if u.repath_cooldown > 0 {
            u.repath_cooldown -= 1;
        }
        if e.dead || u.garrisoned_in.is_some() {
            continue;
        }
        if u.mv.pending {
            if u.path_goal.is_none() {
                u.mv.pending = false;
            } else if u.repath_cooldown == 0 {
                cands.push(i);
            }
        }
    }
    if cands.is_empty() {
        return;
    }
    let groups = assign_groups(defs, world, &cands);
    let shared = share_group_paths(defs, world, embark, &groups);
    if !shared.is_empty() {
        cands.retain(|i| shared.binary_search(i).is_err());
    }
    if cands.is_empty() {
        return;
    }

    // round-robin window when there are too many requests this tick
    let selected: Vec<usize> = if cands.len() > MAX_SOLVES_PER_TICK {
        let start = (world.tick as usize).wrapping_mul(MAX_SOLVES_PER_TICK) % cands.len();
        let mut v: Vec<usize> = (0..MAX_SOLVES_PER_TICK).map(|k| cands[(start + k) % cands.len()]).collect();
        v.sort_unstable();
        v
    } else {
        cands
    };
    let reqs: Vec<PathRequest> = selected.iter().map(|&i| path_request(defs, world, embark, i)).collect();
    let results: Vec<Option<PathResult>> = pathfind::solve_batch_ex(&world.map, &reqs, pathfind::MAX_EXPANDED);
    for ((&i, req), res) in selected.iter().zip(reqs.iter()).zip(results) {
        apply_solve(world, i, req.allow_embark, res);
    }
}

fn path_request(defs: &Defs, world: &World, embark: &[bool], i: usize) -> PathRequest {
    let e = world.entities.by_index(i).unwrap();
    let domain = domain_of(defs, e);
    let allow = domain == Domain::Land && embark.get(e.owner as usize).copied().unwrap_or(false);
    PathRequest { domain, from: e.pos, to: e.u().path_goal.unwrap_or(e.pos), allow_embark: allow }
}

/// Store a solve result on the unit.
fn apply_solve(world: &mut World, i: usize, allow_embark: bool, res: Option<PathResult>) {
    let Some(e) = world.entities.by_index_mut(i) else { return };
    let u = e.u_mut();
    u.mv.pending = false;
    match res {
        Some(r) => {
            u.path = r.waypoints;
            u.path_idx = 0;
            u.mv.embark_path = allow_embark;
            u.mv.partial = !r.reached;
            if r.reached {
                u.mv.fails = 0;
            } else {
                u.mv.fails = u.mv.fails.saturating_add(1);
                u.repath_cooldown = FAIL_COOLDOWN;
            }
            if u.path.is_empty() {
                u.path_goal = None;
                u.vel = Vec2::ZERO;
                u.mv.group_speed = None;
            }
        }
        None => {
            u.mv.fails = u.mv.fails.saturating_add(1);
            u.repath_cooldown = FAIL_COOLDOWN;
            if u.mv.fails >= MAX_FAILS {
                u.path.clear();
                u.path_idx = 0;
                u.path_goal = None;
                u.vel = Vec2::ZERO;
                u.mv.partial = true;
                u.mv.group_speed = None;
            } else {
                u.mv.pending = true;
            }
        }
    }
}

/// Units whose group-move requests arrived in the same tick, with nearby starts and
/// goals and the same owner, share the slowest member's speed. Returns the groups
/// (slot indices, ascending) with at least two members.
fn assign_groups(defs: &Defs, world: &mut World, cands: &[usize]) -> Vec<Vec<usize>> {
    let mut members: Vec<(usize, PlayerId, Vec2, Vec2, f32)> = cands
        .iter()
        .filter_map(|&i| {
            let e = world.entities.by_index(i)?;
            let u = e.unit.as_ref()?;
            if !u.mv.group_request {
                return None;
            }
            Some((i, e.owner, e.pos, u.path_goal?, world.unit_stat(defs, e, UnitStat::Speed)))
        })
        .collect();
    for &i in cands {
        if let Some(u) = world.entities.by_index_mut(i).and_then(|e| e.unit.as_mut()) {
            u.mv.group_request = false;
        }
    }
    // groups never mix owners: bucket by owner (stable, so slot order is kept within a bucket)
    members.sort_by_key(|m| m.1);
    let n = members.len();
    if n < 2 {
        return Vec::new();
    }
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let r2 = GROUP_RADIUS * GROUP_RADIUS;
    let mut lo = 0;
    while lo < n {
        let mut hi = lo;
        while hi < n && members[hi].1 == members[lo].1 {
            hi += 1;
        }
        let end = hi.min(lo + GROUP_MAX);
        for a in lo..end {
            for b in (a + 1)..end {
                let (ma, mb) = (&members[a], &members[b]);
                if ma.2.distance_squared(mb.2) <= r2 && ma.3.distance_squared(mb.3) <= r2 {
                    let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
            }
        }
        lo = hi;
    }
    let mut min_speed = vec![f32::INFINITY; n];
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); n];
    for k in 0..n {
        let r = find(&mut parent, k);
        min_speed[r] = min_speed[r].min(members[k].4);
        groups[r].push(members[k].0);
    }
    for k in 0..n {
        let r = find(&mut parent, k);
        let size = groups[r].len();
        if let Some(u) = world.entities.by_index_mut(members[k].0).and_then(|e| e.unit.as_mut()) {
            u.mv.group_speed = if size >= 2 { Some(min_speed[r]) } else { None };
        }
    }
    groups.retain(|g| g.len() >= 2);
    for g in &mut groups {
        g.sort_unstable();
    }
    groups
}

/// Large groups solve one leader path (the member nearest the group's centre) and
/// derive the others from it with `pathfind::follow_path`. Returns the slots whose
/// requests were answered (ascending); the rest are solved individually.
fn share_group_paths(defs: &Defs, world: &mut World, embark: &[bool], groups: &[Vec<usize>]) -> Vec<usize> {
    let mut leaders: Vec<(usize, usize)> = Vec::new(); // (group, leader slot)
    for (g, members) in groups.iter().enumerate() {
        if members.len() < SHARE_MIN {
            continue;
        }
        let mut c = Vec2::ZERO;
        for &m in members {
            c += world.entities.by_index(m).unwrap().pos;
        }
        c /= members.len() as f32;
        let dist = |m: usize| world.entities.by_index(m).unwrap().pos.distance_squared(c);
        let leader = *members.iter().min_by(|&&a, &&b| dist(a).total_cmp(&dist(b)).then(a.cmp(&b))).unwrap();
        leaders.push((g, leader));
    }
    if leaders.is_empty() {
        return Vec::new();
    }
    let reqs: Vec<PathRequest> = leaders.iter().map(|&(_, l)| path_request(defs, world, embark, l)).collect();
    let results = pathfind::solve_batch_ex(&world.map, &reqs, pathfind::MAX_EXPANDED);

    // members follow a leader path that reached its goal
    let mut jobs: Vec<(usize, usize)> = Vec::new(); // (member slot, leader index)
    for (k, &(g, l)) in leaders.iter().enumerate() {
        if results[k].as_ref().map_or(false, |r| r.reached && r.waypoints.len() >= 2) {
            jobs.extend(groups[g].iter().filter(|&&m| m != l).map(|&m| (m, k)));
        }
    }
    let derived: Vec<Option<Vec<Vec2>>> = {
        let w: &World = world;
        jobs.par_iter()
            .with_min_len(16)
            .map(|&(m, k)| {
                let req = path_request(defs, w, embark, m);
                if req.domain != reqs[k].domain || req.allow_embark != reqs[k].allow_embark {
                    return None;
                }
                let leader = &results[k].as_ref()?.waypoints;
                pathfind::follow_path(&w.map, req.domain, req.allow_embark, leader, req.from, req.to)
            })
            .collect()
    };
    let mut done: Vec<usize> = Vec::with_capacity(jobs.len() + leaders.len());
    for (&(m, k), path) in jobs.iter().zip(derived) {
        if let Some(waypoints) = path {
            apply_solve(world, m, reqs[k].allow_embark, Some(PathResult { waypoints, reached: true }));
            done.push(m);
        }
    }
    for ((&(_, l), req), res) in leaders.iter().zip(reqs.iter()).zip(results) {
        apply_solve(world, l, req.allow_embark, res);
        done.push(l);
    }
    done.sort_unstable();
    done
}

/// Advance every unit with a path (read-only, parallel).
fn compute_steps(defs: &Defs, world: &World, dt: f32) -> Vec<Step> {
    let map = &world.map;
    world
        .entities
        .slots()
        .par_iter()
        .enumerate()
        .with_min_len(64)
        .filter_map(|(idx, slot)| {
            let e = slot.as_ref()?;
            let u = e.unit.as_ref()?;
            if e.dead || u.garrisoned_in.is_some() || u.path_goal.is_none() {
                return None;
            }
            if u.path_idx >= u.path.len() {
                // nothing to follow: finished unless a new path is on its way
                return if u.mv.pending {
                    None
                } else {
                    Some(Step { idx, pos: e.pos, path_idx: u.path_idx, vel: Vec2::ZERO, done: true, wp_before: 0, dist_before: 0.0, expected: 0.0 })
                };
            }
            let domain = domain_of(defs, e);
            let water_ok = u.mv.embark_path || on_water(map, e.pos);
            let mut speed = world.unit_stat(defs, e, UnitStat::Speed);
            if let Some(gs) = u.mv.group_speed {
                speed = speed.min(gs);
            }
            let step = speed.max(0.0) * terrain_speed(map, domain, e.pos) * dt;
            let wp_before = u.path_idx;
            let dist_before = e.pos.distance(u.path[wp_before]);
            let mut pos = e.pos;
            let mut pi = u.path_idx;
            let mut remaining = step;
            // a unit jammed in a crowd short of an intermediate waypoint lets it go sooner
            let tolerance = (WAYPOINT_TOLERANCE + 0.1 * u.stuck_ticks as f32).min(WAYPOINT_TOLERANCE_MAX);
            while remaining > 1e-6 && pi < u.path.len() {
                let wp = u.path[pi];
                let d = wp - pos;
                let dist = d.length();
                let last = pi + 1 == u.path.len();
                if dist <= remaining {
                    match try_move(map, domain, water_ok, pos, wp) {
                        Some(np) if np.distance_squared(wp) < 1e-8 => {
                            pos = np;
                            remaining -= dist;
                            pi += 1;
                        }
                        Some(np) => {
                            pos = np;
                            break;
                        }
                        None => break,
                    }
                } else if !last && dist <= tolerance {
                    pi += 1;
                } else {
                    if let Some(np) = try_move(map, domain, water_ok, pos, pos + d / dist * remaining) {
                        pos = np;
                    }
                    break;
                }
            }
            let done = pi >= u.path.len() && !u.mv.pending;
            let vel = (pos - e.pos) / dt;
            Some(Step { idx, pos, path_idx: pi, vel, done, wp_before, dist_before, expected: step })
        })
        .collect()
}

/// Deterministic pseudo-random unit direction for two exactly coincident units.
fn tie_dir(a: usize, b: usize) -> Vec2 {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let h = (lo as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (hi as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    let ang = ((h >> 40) as f32 / (1u64 << 24) as f32) * std::f32::consts::TAU;
    let v = Vec2::new(ang.cos(), ang.sin());
    if a < b {
        v
    } else {
        -v
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Land,
    Water,
    Air,
}

fn layer(d: Domain) -> Layer {
    match d {
        Domain::Land => Layer::Land,
        Domain::Water => Layer::Water,
        Domain::Air => Layer::Air,
    }
}

/// Push overlapping units apart (offsets computed in parallel, applied in slot order).
fn separate(defs: &Defs, world: &mut World) {
    if world.spatial.cw == 0 || world.spatial.ch == 0 {
        return;
    }
    let max_r = defs.units.iter().map(|u| u.radius).fold(0.0f32, f32::max);
    let slots = world.entities.slots();
    let grid = &world.spatial;
    let pushes: Vec<(usize, Vec2)> = slots
        .par_iter()
        .enumerate()
        .with_min_len(64)
        .filter_map(|(i, slot)| {
            let e = slot.as_ref()?;
            let ut = e.unit_type()?;
            if !e.on_map() {
                return None;
            }
            let ud = defs.unit(ut);
            let ri = ud.radius;
            if ri <= 0.0 {
                return None;
            }
            let li = layer(ud.domain);
            let moving_i = e.u().path_goal.is_some();
            let mut push = Vec2::ZERO;
            // grid cells are from the start of the tick; units move < 0.6 tiles per tick
            grid.query(e.pos, ri + max_r + 0.6, |j| {
                if j == i {
                    return;
                }
                let Some(o) = slots.get(j).and_then(|s| s.as_ref()) else { return };
                let Some(ot) = o.unit_type() else { return };
                if !o.on_map() {
                    return;
                }
                let od = defs.unit(ot);
                if layer(od.domain) != li {
                    return;
                }
                let min = ri + od.radius;
                let d = e.pos - o.pos;
                let d2 = d.length_squared();
                if d2 >= min * min {
                    return;
                }
                let dist = d2.sqrt();
                let dir = if dist > 1e-4 { d / dist } else { tie_dir(i, j) };
                let moving_j = o.u().path_goal.is_some();
                let share = match (moving_i, moving_j) {
                    (true, false) => 0.2,
                    (false, true) => 0.8,
                    _ => 0.5,
                };
                push += dir * (min - dist) * share;
            });
            if push.length_squared() < 1e-10 {
                return None;
            }
            Some((i, push.clamp_length_max(SEPARATION_MAX_PUSH)))
        })
        .collect();
    for (i, push) in pushes {
        let domain;
        let pos;
        {
            let Some(e) = world.entities.by_index(i) else { continue };
            domain = domain_of(defs, e);
            pos = e.pos;
        }
        // never push a unit into a tile it cannot stand on (land units stay on land
        // unless they are already afloat)
        let water_ok = on_water(&world.map, pos);
        if let Some(np) = try_move(&world.map, domain, water_ok, pos, pos + push) {
            if let Some(e) = world.entities.by_index_mut(i) {
                e.pos = np;
            }
        }
    }
}

/// Units standing where they cannot be (inside a building footprint, ships on land,
/// land units afloat without a boat) are moved to the nearest valid tile.
fn resolve_blocked(defs: &Defs, world: &mut World, embark: &[bool]) {
    let mut fixes: Vec<(usize, Vec2)> = Vec::new();
    for (i, slot) in world.entities.slots().iter().enumerate() {
        let Some(e) = slot else { continue };
        let Some(u) = e.unit.as_ref() else { continue };
        if !e.on_map() {
            continue;
        }
        let domain = domain_of(defs, e);
        if domain == Domain::Air {
            continue;
        }
        let water_ok = u.mv.embark_path || embark.get(e.owner as usize).copied().unwrap_or(false);
        if standable(&world.map, domain, water_ok, e.pos) {
            continue;
        }
        // land units are put back on land; ships on water
        let Some(t) = pathfind::nearest_passable(&world.map, domain, false, e.pos, 24, None) else { continue };
        let lo = Vec2::new(t.x as f32 + 0.05, t.y as f32 + 0.05);
        let hi = Vec2::new(t.x as f32 + 0.95, t.y as f32 + 0.95);
        fixes.push((i, e.pos.clamp(lo, hi)));
    }
    for (i, p) in fixes {
        if let Some(e) = world.entities.by_index_mut(i) {
            e.pos = p;
            let u = e.u_mut();
            if u.path_goal.is_some() {
                u.mv.pending = true; // re-plan from the new spot
            }
        }
    }
}

/// Stuck detection: no progress toward the current waypoint → re-path, give up later.
fn detect_stuck(defs: &Defs, world: &mut World, steps: &[Step]) {
    for s in steps {
        if s.done || s.expected < 1e-5 {
            continue;
        }
        let Some(e) = world.entities.by_index_mut(s.idx) else { continue };
        let radius = e.unit_type().map_or(0.3, |ut| defs.unit(ut).radius);
        let pos = e.pos;
        let u = e.u_mut();
        if u.path_goal.is_none() || u.path.is_empty() {
            continue;
        }
        let progressed = if u.path_idx > s.wp_before {
            true
        } else {
            let wp = u.path[s.wp_before.min(u.path.len() - 1)];
            s.dist_before - pos.distance(wp) >= 0.25 * s.expected
        };
        if progressed {
            u.stuck_ticks = 0;
            continue;
        }
        u.stuck_ticks = u.stuck_ticks.saturating_add(1);
        let final_wp = *u.path.last().unwrap();
        let near_goal = pos.distance(final_wp) <= 1.0 + 2.0 * radius;
        if u.stuck_ticks >= STUCK_GIVE_UP || (near_goal && u.stuck_ticks >= STUCK_REPATH / 2) {
            // close enough (crowded goal) or hopeless: stop here
            u.path.clear();
            u.path_idx = 0;
            u.path_goal = None;
            u.vel = Vec2::ZERO;
            u.mv.group_speed = None;
            u.mv.pending = false;
            u.mv.partial = !near_goal;
            u.stuck_ticks = 0;
        } else if u.stuck_ticks % STUCK_REPATH == 0 {
            u.mv.pending = true;
        }
    }
}

/// Facing toward velocity, `embarked` flag.
fn finish(defs: &Defs, world: &mut World, dt: f32) {
    let max_turn = TURN_RATE * dt;
    let map = &world.map;
    for slot in world.entities.slots_mut().iter_mut() {
        let Some(e) = slot else { continue };
        let Some(ut) = e.unit_type() else { continue };
        let land = defs.unit(ut).domain == Domain::Land;
        let pos = e.pos;
        let Some(u) = e.unit.as_mut() else { continue };
        if u.garrisoned_in.is_some() {
            continue;
        }
        u.embarked = land && on_water(map, pos);
        let v = u.vel;
        if v.length_squared() > 1e-6 {
            let want = v.y.atan2(v.x);
            let mut diff = want - e.facing;
            while diff > std::f32::consts::PI {
                diff -= std::f32::consts::TAU;
            }
            while diff < -std::f32::consts::PI {
                diff += std::f32::consts::TAU;
            }
            let mut f = e.facing + diff.clamp(-max_turn, max_turn);
            while f > std::f32::consts::PI {
                f -= std::f32::consts::TAU;
            }
            while f <= -std::f32::consts::PI {
                f += std::f32::consts::TAU;
            }
            e.facing = f;
        }
    }
}
