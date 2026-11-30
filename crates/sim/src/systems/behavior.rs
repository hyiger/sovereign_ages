//! Unit behaviour: executes each unit's current `Order` as a state machine,
//! delegating to movement (paths), combat (targets), economy (gathering) and
//! production (construction progress).
//!
//! Public API:
//! * `issue(world, unit, order, queue)` — replace or append an order.
//! * `update(defs, world)` — per tick order execution, idle auto-behaviour
//!   (idle workers auto-gather nearby, scouts explore when ordered), defensive
//!   leash, patrol, follow, garrison entry, capture, trade routes.
//! * `approach_point(defs, from, radius, building, attempt) -> Vec2` — where a unit
//!   stands to work at / enter / hit a building.
//! * `is_adjacent(defs, world, unit, building) -> bool`
//!
//! Orders (see `entity::Order`):
//! * Idle — civilians with a gather rate look for work (`economy::find_gather_building`)
//!   after `AUTO_GATHER_DELAY` s. Military units react to a target set by combat's
//!   auto-acquire according to stance: Aggressive chases within sight, Defensive
//!   chases targets within `DEFENSIVE_LEASH` tiles of `home` and then returns (a home
//!   that cannot be reached any more is moved to where the unit stopped), StandGround
//!   and Passive never move.
//! * Move — walk to the point (group moves share the slowest speed); with
//!   `attack_move`, engage combat's target and resume afterwards.
//! * Attack — chase until `combat::in_attack_range`, then hold; re-path when the
//!   target moved > `RETARGET_DIST`; done when the target is dead/invalid/unreachable.
//! * Gather — walk to the building edge, `economy::join_workers`, stay; if the
//!   building is full, `economy::find_gather_building` picks an alternative.
//! * Build — walk adjacent, `production::add_build_progress(build_rate × dt)`; when
//!   complete, gather there if possible (and nothing is queued), else next order.
//! * Garrison — walk adjacent and enter if capacity allows. Entering clears `home`, so
//!   an ejected Defensive unit holds where it was put back on the map.
//! * Patrol — attack-move back and forth. Follow — stay within `FOLLOW_DIST` of a unit
//!   (or next to a building).
//! * Capture — walk adjacent and hold (combat performs the capture).
//! * Trade — shuttle between two buildings, `economy::trade_arrived` at each end. A leg
//!   only pays when the caravan started it at the other end and actually walked it
//!   (ends adjacent to each other cannot pay every tick).
//! * WorkRare — walk next to the tile and stay. Leaving a WorkRare order flags the
//!   owner's mods dirty (rare bonuses are counted from WorkRare orders).
//! * Explore — walk the route `explore::pick` planned (around known danger zones) to
//!   the target tile it chose; pick the next one as soon as the target is explored
//!   (seen before arriving), when the walk fails or the unit stood at the end of its
//!   route `EXPLORE_ARRIVE_WAIT` s without seeing the target (that target is avoided
//!   from then on), when a newly remembered enemy building's zone lies across the rest
//!   of the route, when another explorer of the owner nearer to the target is heading
//!   there (`explore::yields`, checked every `EXPLORE_YIELD_TICKS`), after a
//!   self-defense fight, when an enemy army in sight stands across the next
//!   `explore::ARMY_AHEAD` tiles of the way (`explore::route_meets_army`, checked every
//!   `EXPLORE_ARMY_TICKS`), or when the unit is hit while not fighting back (these two
//!   at most every `EXPLORE_FLEE_COOLDOWN` s: it re-plans around the armies it can
//!   see). Picks run under the tick's `explore::Budget` (a deferred pick keeps the
//!   unit on its way and retries next tick; after `EXPLORE_FORCE_AFTER` deferrals in
//!   a row it runs whole). `EXPLORE_MAX_FAILS` picks in a row without the unit getting
//!   anywhere end exploring as below (not complete). When nothing is left:
//!   `GameEvent::ExploreFinished` (once), then the queued order if any, else walk home
//!   along the planned route (`returning`; re-planned when the walk is cut short or an
//!   enemy army in sight stands across it) and go Idle there (Idle at once when there
//!   is no home or the unit is already there). Explorers never chase; combat gives an
//!   Aggressive military explorer (also one walking home) a target only after it was
//!   hit, and it fights within `DEFENSIVE_LEASH` of where the fight began, then resumes.
//!
//! Approaches to buildings aim at the nearest perimeter point the unit can stand on
//! (`approach_goal`), re-try around the perimeter when the walk ended short, and give
//! up after `MAX_ATTEMPTS` tries or `MAX_PARTIAL` paths that could not reach the goal.
//! Orders with a non-finite point (NaN) end immediately.
//!
//! When an order completes the next queued order (or Idle) becomes current.

use crate::defs::{BuildingStat, Defs, Domain, DepositKind, UnitStat};
use crate::entity::{Entity, Order, Stance};
use crate::events::GameEvent;
use crate::ids::{EntityId, NEUTRAL};
use crate::map::Map;
use crate::systems::movement::{self, MoveState};
use crate::systems::explore::{self, Pick};
use crate::systems::{combat, economy, pathfind, production};
use crate::world::World;
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

/// Seconds an idle civilian waits before looking for work.
pub const AUTO_GATHER_DELAY: f32 = 3.0;
/// Defensive units chase at most this far from their post.
pub const DEFENSIVE_LEASH: f32 = 8.0;
/// Following units stay within this distance of their target.
pub const FOLLOW_DIST: f32 = 3.0;
/// Chasers re-path when the target moved this far from the current path goal.
pub const RETARGET_DIST: f32 = 2.0;
/// A unit is adjacent to a building when its centre is within radius + this of the edge.
const ADJ_MARGIN: f32 = 0.75;
/// Gap between a unit's edge and the building edge at an approach point.
const APPROACH_GAP: f32 = 0.2;
/// A unit has reached a point goal within radius + this.
const POINT_TOL: f32 = 1.0;
/// Approach re-tries before an order is abandoned as unreachable.
const MAX_ATTEMPTS: u8 = 6;
/// Approach paths that could not get near the goal before the order is abandoned.
const MAX_PARTIAL: u8 = 2;
/// Seconds an unreachable auto-acquired target is ignored.
const UNREACHABLE_MEMORY: f32 = 10.0;
/// A Defensive unit also drops its target when it is this much beyond the leash itself.
const LEASH_SLACK: f32 = 2.0;
/// An idle Defensive unit walks back when it is further than this from home.
const HOME_TOL: f32 = 1.5;
/// Spacing (tiles) of the perimeter samples `approach_goal` tries.
const PERIMETER_STEP: f32 = 0.5;
/// Explore: seconds standing at an unexplored target (the fog has not caught up) before re-picking.
pub const EXPLORE_ARRIVE_WAIT: f32 = 1.0;
/// Explore: minimum seconds between re-plans caused by being hit.
pub const EXPLORE_FLEE_COOLDOWN: f32 = 4.0;
/// Explore: an explorer hit this recently (`UnitState::since_combat`) re-plans its way.
const EXPLORE_HIT_SECS: f32 = 0.3;
/// Explore: picks in a row whose walk ended within `EXPLORE_PROGRESS` tiles of where
/// the pick was made end the order (no spinning in place).
pub const EXPLORE_MAX_FAILS: u8 = 3;
const EXPLORE_PROGRESS: f32 = 2.0;
/// Explore: a unit this close to its home when it finishes just goes Idle.
const EXPLORE_HOME_TOL: f32 = 3.0;
/// Explore: ticks between checks whether another explorer nearer to the target is
/// heading there (staggered by unit).
const EXPLORE_YIELD_TICKS: u64 = 20;
/// Explore: ticks between checks whether an enemy army in sight stands across the next
/// `explore::ARMY_AHEAD` tiles of the way (staggered by unit; a re-plan for it waits
/// `EXPLORE_FLEE_COOLDOWN` like one for being hit). Against two Hard computer opponents
/// (explore benchmark, tuning seeds, 6 random streams) it cut the deaths of a lone
/// scout from 29 to 13 and of two scouts from 5 to 0; checking every 10 ticks, or not
/// on the way home, left 18 deaths of a lone scout.
const EXPLORE_ARMY_TICKS: u64 = 5;
/// Explore: a unit whose searches were deferred by the tick budget this many times in
/// a row runs its next one whole (no unit waits for long behind busy ticks).
const EXPLORE_FORCE_AFTER: u8 = 3;

/// Behaviour-system bookkeeping stored on each unit (`UnitState::bh`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviorState {
    /// The order the fields below belong to; when `UnitState::order` differs the
    /// order is (re)started from scratch.
    pub active: Option<Order>,
    /// Seconds spent idle (civilians auto-gather).
    pub idle_time: f32,
    /// Destinations requested for the current order (approach re-tries).
    pub attempts: u8,
    /// Attack-move / patrol: currently engaging combat's target.
    pub engaging: bool,
    /// Target the current chase path was requested for.
    pub chase: Option<EntityId>,
    /// Auto-acquired target found unreachable, ignored for the remaining seconds.
    pub ignore: Option<(EntityId, f32)>,
    /// Point goal of the current order (fishing spot).
    pub spot: Option<Vec2>,
    /// Trade: the current leg started at a trade end and pays on arrival.
    pub leg_ok: bool,
    /// Approach paths of the current order that ended short of their goal.
    pub fails: u8,
    /// Trade: legs of the current route paid via `economy::trade_arrived`.
    pub trips: u32,
    /// Explore: where the unit stood when the current target was picked.
    pub pick_pos: Option<Vec2>,
    /// Explore: where an Aggressive explorer's self-defense fight began (its leash).
    pub leash: Option<Vec2>,
    /// Explore: seconds spent standing at the target waiting for the fog.
    pub wait: f32,
    /// Explore: seconds until being hit may trigger another re-plan.
    pub cooldown: f32,
    /// Explore: targets the unit failed to reach (at most `explore::MAX_AVOID`, oldest first).
    pub avoid: Vec<IVec2>,
    /// Explore: enemy buildings the owner remembered when the route was planned.
    pub threats_known: u32,
    /// Explore: searches in a row deferred by the tick's budget (the next is forced
    /// after `EXPLORE_FORCE_AFTER`).
    pub deferred: u8,
}

pub fn issue(world: &mut World, unit: EntityId, order: Order, queue: bool) {
    let Some(e) = world.entities.get(unit) else { return };
    let Some(u) = e.unit.as_ref() else { return };
    if queue && u.order != Order::Idle {
        world.entities.get_mut(unit).unwrap().u_mut().queue.push_back(order);
        return;
    }
    leave_order(world, unit);
    let Some(e) = world.entities.get_mut(unit) else { return };
    e.target = None;
    let u = e.u_mut();
    u.queue.clear();
    u.order = order;
    u.path.clear();
    u.path_idx = 0;
    u.path_goal = None;
    u.vel = Vec2::ZERO;
    u.repath_cooldown = 0;
    u.stuck_ticks = 0;
    u.mv = MoveState { embark_path: u.mv.embark_path, ..Default::default() };
    u.bh.active = None;
}

pub fn update(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    let mut budget = explore::Budget::new();
    for i in 0..world.entities.capacity() {
        let id = match world.entities.by_index(i) {
            Some(e) if e.is_unit() && e.on_map() => e.id,
            _ => continue,
        };
        step_unit(defs, world, id, dt, &mut budget);
    }
}

fn step_unit(defs: &Defs, world: &mut World, id: EntityId, dt: f32, budget: &mut explore::Budget) {
    let (order, fresh) = {
        let e = world.entities.get_mut(id).unwrap();
        let pos = e.pos;
        let u = e.u_mut();
        if let Some((_, t)) = &mut u.bh.ignore {
            *t -= dt;
            if *t <= 0.0 {
                u.bh.ignore = None;
            }
        }
        let fresh = u.bh.active.as_ref() != Some(&u.order);
        if fresh {
            let ignore = u.bh.ignore.take();
            u.bh = BehaviorState { active: Some(u.order.clone()), ignore, ..Default::default() };
            if u.order == Order::Idle && u.stance == Stance::Defensive {
                u.home = Some(pos);
            }
        }
        (u.order.clone(), fresh)
    };
    match order {
        Order::Idle => idle(defs, world, id, dt),
        Order::Move { target, attack_move } => do_move(defs, world, id, target, attack_move),
        Order::Attack { target } => do_attack(defs, world, id, target),
        Order::Gather { building } => do_gather(defs, world, id, building, fresh),
        Order::Build { target } => do_build(defs, world, id, target, dt),
        Order::Garrison { target } => do_garrison(defs, world, id, target),
        Order::Patrol { a, b, to_b } => do_patrol(defs, world, id, a, b, to_b),
        Order::Follow { target } => do_follow(defs, world, id, target),
        Order::Capture { target } => do_capture(defs, world, id, target),
        Order::Trade { from, to, to_dest } => do_trade(defs, world, id, from, to, to_dest, fresh),
        Order::WorkRare { tile } => do_work_rare(defs, world, id, tile),
        Order::Explore { target, picks, returning } => do_explore(defs, world, id, target, picks, returning, dt, budget),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[inline]
fn ent(world: &World, id: EntityId) -> &Entity {
    world.entities.get(id).expect("behavior: unit vanished")
}

#[inline]
fn radius(defs: &Defs, e: &Entity) -> f32 {
    e.unit_type().map_or(0.3, |ut| defs.unit(ut).radius)
}

fn face(world: &mut World, id: EntityId, p: Vec2) {
    if let Some(e) = world.entities.get_mut(id) {
        let d = p - e.pos;
        if d.length_squared() > 1e-6 {
            e.facing = d.y.atan2(d.x);
        }
    }
}

fn clear_target(world: &mut World, id: EntityId) {
    if let Some(e) = world.entities.get_mut(id) {
        e.target = None;
    }
}

#[inline]
fn domain_of(defs: &Defs, e: &Entity) -> Domain {
    e.unit_type().map_or(Domain::Land, |ut| defs.unit(ut).domain)
}

/// Bookkeeping for leaving the current order (before it is replaced): gatherers
/// leave the worker list; a rare deposit stops being worked (mods are recomputed).
fn leave_order(world: &mut World, id: EntityId) {
    let Some(e) = world.entities.get(id) else { return };
    let Some(u) = e.unit.as_ref() else { return };
    let owner = e.owner;
    match u.order {
        Order::Gather { .. } => economy::leave_workers(world, id),
        Order::WorkRare { .. } if owner != NEUTRAL => {
            if let Some(p) = world.players.get_mut(owner as usize) {
                p.mods_dirty = true;
            }
        }
        _ => {}
    }
}

/// Finish the current order and start the next queued one (or Idle).
fn next_order(world: &mut World, id: EntityId) {
    if world.entities.get(id).is_none() {
        return;
    }
    leave_order(world, id);
    movement::stop(world, id);
    let Some(e) = world.entities.get_mut(id) else { return };
    e.target = None;
    let u = e.u_mut();
    u.order = u.queue.pop_front().unwrap_or_default();
    u.bh.active = None;
}

/// Replace the current order, keeping the queue.
fn switch_order(world: &mut World, id: EntityId, order: Order) {
    if world.entities.get(id).is_none() {
        return;
    }
    leave_order(world, id);
    movement::stop(world, id);
    let Some(e) = world.entities.get_mut(id) else { return };
    e.target = None;
    let u = e.u_mut();
    u.order = order;
    u.bh.active = None;
}

/// Mutate the current order in place (patrol/trade direction) without restarting it.
fn retarget_order(world: &mut World, id: EntityId, order: Order) {
    let Some(u) = world.entities.get_mut(id).and_then(|e| e.unit.as_mut()) else { return };
    u.order = order.clone();
    u.bh.active = Some(order);
    u.bh.attempts = 0;
}

/// Where a unit of `radius` coming from `from` should stand next to building `b`:
/// the closest point of the footprint pushed out by the unit radius plus a small gap.
/// Re-tries (`attempt >= 2`) walk around the perimeter in sixths.
pub fn approach_point(defs: &Defs, from: Vec2, radius: f32, b: &Entity, attempt: u8) -> Vec2 {
    let half = half_extents(defs, b);
    let off = radius + APPROACH_GAP;
    let mut q = project_out(half, off, from - b.pos);
    if attempt >= 2 {
        let ext = half + Vec2::splat(off);
        let per = 4.0 * (ext.x + ext.y);
        let t = rect_param(ext, q) + (attempt - 1) as f32 * per / 6.0;
        q = project_out(half, off, rect_point(ext, t));
    }
    b.pos + q
}

fn half_extents(defs: &Defs, b: &Entity) -> Vec2 {
    let fp = b.building_type().map_or((1, 1), |bt| defs.building(bt).footprint);
    Vec2::new(fp.0 as f32, fp.1 as f32) * 0.5
}

/// Push a point (relative to a footprint of half-extents `half`) out to `off` beyond
/// the footprint edge: the closest footprint point plus `off` along the outward direction.
fn project_out(half: Vec2, off: f32, rel: Vec2) -> Vec2 {
    let c = rel.clamp(-half, half);
    let d = rel - c;
    if d.length_squared() > 1e-8 {
        return c + d.normalize() * off;
    }
    // inside the footprint: leave through the nearest edge
    let to_edge = [half.x - rel.x, rel.x + half.x, half.y - rel.y, rel.y + half.y];
    let mut k = 0;
    for i in 1..4 {
        if to_edge[i] < to_edge[k] {
            k = i;
        }
    }
    match k {
        0 => Vec2::new(half.x + off, rel.y),
        1 => Vec2::new(-half.x - off, rel.y),
        2 => Vec2::new(rel.x, half.y + off),
        _ => Vec2::new(rel.x, -half.y - off),
    }
}

/// `approach_point` adjusted to a spot the unit can stand on: when that point lies on a
/// tile the unit cannot enter (another building, water for land units, land for ships),
/// the nearest perimeter point (along the perimeter, both directions) on an enterable
/// tile is used instead. Falls back to `approach_point` when the whole ring is blocked.
fn approach_goal(defs: &Defs, world: &World, unit: &Entity, b: &Entity, attempt: u8) -> Vec2 {
    let r = radius(defs, unit);
    let base = approach_point(defs, unit.pos, r, b, attempt);
    let domain = domain_of(defs, unit);
    let map = &world.map;
    let ok = |p: Vec2| p.is_finite() && pathfind::passable(map, domain, false, Map::tile_of(p));
    if domain == Domain::Air || ok(base) {
        return base;
    }
    let half = half_extents(defs, b);
    let off = r + APPROACH_GAP;
    let ext = half + Vec2::splat(off);
    let per = 4.0 * (ext.x + ext.y);
    let steps = (per / PERIMETER_STEP).ceil().max(4.0) as i32;
    let ds = per / steps as f32;
    let t0 = rect_param(ext, base - b.pos);
    for k in 1..=steps / 2 {
        for sign in [1.0f32, -1.0] {
            let p = b.pos + project_out(half, off, rect_point(ext, t0 + sign * k as f32 * ds));
            if ok(p) {
                return p;
            }
        }
    }
    base
}

/// Perimeter parameter of point `p` (on or near the rectangle of half-extents `ext`).
fn rect_param(ext: Vec2, p: Vec2) -> f32 {
    let (w, h) = (2.0 * ext.x, 2.0 * ext.y);
    let dx = [(p.y + ext.y).abs(), (ext.x - p.x).abs(), (ext.y - p.y).abs(), (p.x + ext.x).abs()];
    let mut k = 0;
    for i in 1..4 {
        if dx[i] < dx[k] {
            k = i;
        }
    }
    match k {
        0 => (p.x + ext.x).clamp(0.0, w),
        1 => w + (p.y + ext.y).clamp(0.0, h),
        2 => w + h + (ext.x - p.x).clamp(0.0, w),
        _ => 2.0 * w + h + (ext.y - p.y).clamp(0.0, h),
    }
}

/// Point on the rectangle perimeter at parameter `t` (starting at the -x,-y corner, going +x).
fn rect_point(ext: Vec2, t: f32) -> Vec2 {
    let (w, h) = (2.0 * ext.x, 2.0 * ext.y);
    let mut t = t.rem_euclid(2.0 * (w + h));
    if t < w {
        return Vec2::new(-ext.x + t, -ext.y);
    }
    t -= w;
    if t < h {
        return Vec2::new(ext.x, -ext.y + t);
    }
    t -= h;
    if t < w {
        return Vec2::new(ext.x - t, ext.y);
    }
    t -= w;
    Vec2::new(-ext.x, ext.y - t)
}

/// Is the unit standing next to the building (close enough to work, enter or build)?
pub fn is_adjacent(defs: &Defs, world: &World, unit: EntityId, building: EntityId) -> bool {
    match (world.entities.get(unit), world.entities.get(building)) {
        (Some(u), Some(b)) => world.edge_distance(defs, u.pos, b) <= radius(defs, u) + ADJ_MARGIN,
        _ => false,
    }
}

#[derive(Clone, Copy)]
enum Site {
    Building(EntityId),
    Point(Vec2),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Approach {
    Arrived,
    Walking,
    Unreachable,
}

/// Walk to a site; re-plan when the path ended short, give up when unreachable.
fn approach(defs: &Defs, world: &mut World, id: EntityId, site: Site) -> Approach {
    let e = ent(world, id);
    let r = radius(defs, e);
    let arrived = match site {
        Site::Building(b) => match world.entities.get(b) {
            Some(be) => world.edge_distance(defs, e.pos, be) <= r + ADJ_MARGIN,
            None => return Approach::Unreachable,
        },
        Site::Point(p) => e.pos.distance(p) <= r + POINT_TOL,
    };
    let u = e.u();
    if arrived {
        if u.bh.attempts != 0 || u.bh.fails != 0 {
            let bh = &mut world.entities.get_mut(id).unwrap().u_mut().bh;
            bh.attempts = 0;
            bh.fails = 0;
        }
        return Approach::Arrived;
    }
    if u.path_goal.is_some() {
        return Approach::Walking;
    }
    // the last walk ended short: count paths that could not reach the goal (another
    // region, or stuck for good) and re-try from around the perimeter
    let fails = u.bh.fails + (u.bh.attempts > 0 && u.mv.partial) as u8;
    if fails >= MAX_PARTIAL || u.bh.attempts >= MAX_ATTEMPTS {
        return Approach::Unreachable;
    }
    let attempt = u.bh.attempts;
    let goal = match site {
        Site::Building(b) => approach_goal(defs, world, e, ent(world, b), attempt),
        Site::Point(p) => p,
    };
    movement::set_destination(world, id, goal);
    let bh = &mut world.entities.get_mut(id).unwrap().u_mut().bh;
    bh.attempts = attempt + 1;
    bh.fails = fails;
    Approach::Walking
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Engage {
    InRange,
    Chasing,
    Lost,
}

/// Chase `target` until combat says it is in range. Auto-acquired targets are
/// dropped beyond sight, beyond the leash (home, radius: the target is further than
/// `radius` from home, or the chaser itself strayed `LEASH_SLACK` beyond it) or when
/// unreachable. Judging the leash by the target keeps a Defensive unit at home instead
/// of jittering on the leash boundary while an enemy sits just outside it.
fn engage(defs: &Defs, world: &mut World, id: EntityId, target: EntityId, auto: bool, leash: Option<(Vec2, f32)>) -> Engage {
    let e = ent(world, id);
    let Some(t) = world.entities.get(target).filter(|t| !t.dead && t.on_map() && t.id != id) else {
        clear_target(world, id);
        return Engage::Lost;
    };
    if combat::in_attack_range(defs, world, e, t) {
        let tp = t.pos;
        movement::stop(world, id);
        face(world, id, tp);
        return Engage::InRange;
    }
    let u = e.u();
    let r = radius(defs, e);
    let gap = world.edge_distance(defs, e.pos, t);
    if auto {
        let beyond_leash =
            leash.map_or(false, |(home, max)| world.edge_distance(defs, home, t) > max || e.pos.distance(home) > max + LEASH_SLACK);
        let beyond_sight = gap > world.sight(defs, e) + 1.0;
        let ignored = matches!(u.bh.ignore, Some((x, _)) if x == target);
        if beyond_leash || beyond_sight || ignored {
            clear_target(world, id);
            return Engage::Lost;
        }
    }
    if u.bh.chase == Some(target) && u.path_goal.is_none() && u.mv.partial {
        // the last chase path could not get near the target
        let eu = world.entities.get_mut(id).unwrap();
        eu.target = None;
        let bh = &mut eu.u_mut().bh;
        bh.chase = None;
        if auto {
            bh.ignore = Some((target, UNREACHABLE_MEMORY));
        }
        return Engage::Lost;
    }
    let goal = if t.is_building() { approach_goal(defs, world, e, t, 0) } else { t.pos };
    let touching = gap <= r + 0.5;
    let need = match u.path_goal {
        None => !touching,
        Some(g) => g.distance(goal) > RETARGET_DIST || u.bh.chase != Some(target),
    };
    if need {
        movement::set_destination(world, id, goal);
        world.entities.get_mut(id).unwrap().u_mut().bh.chase = Some(target);
    }
    Engage::Chasing
}

/// Attack-move / patrol: engage the target combat acquired. True while engaging.
fn engage_auto(defs: &Defs, world: &mut World, id: EntityId) -> bool {
    let e = ent(world, id);
    let Some(t) = e.target else { return false };
    let passive = e.u().stance == Stance::Passive || e.unit_type().map_or(true, |ut| !defs.unit(ut).class.is_military());
    if passive {
        return false;
    }
    if engage(defs, world, id, t, true, None) == Engage::Lost {
        return false;
    }
    world.entities.get_mut(id).unwrap().u_mut().bh.engaging = true;
    true
}

// ---------------------------------------------------------------------------
// Orders
// ---------------------------------------------------------------------------

fn idle(defs: &Defs, world: &mut World, id: EntityId, dt: f32) {
    let e = ent(world, id);
    let Some(ut) = e.unit_type() else { return };
    let ud = defs.unit(ut);
    let u = e.u();
    let stance = u.stance;
    let pos = e.pos;
    let moving = u.path_goal.is_some();

    if let Some(t) = e.target {
        let stays = !ud.class.is_military() || matches!(stance, Stance::Passive | Stance::StandGround);
        if !stays {
            let leash = if stance == Stance::Defensive { Some((u.home.unwrap_or(pos), DEFENSIVE_LEASH)) } else { None };
            if engage(defs, world, id, t, true, leash) == Engage::Lost {
                end_chase(world, id, stance);
            }
            return;
        }
        if world.entities.get(t).map_or(false, |te| !te.dead && te.on_map()) {
            return; // never move on own initiative; combat fires at what is in range
        }
        // a stale target (dead / gone) must not keep a civilian from going back to work
        clear_target(world, id);
    }
    let u = ent(world, id).u();
    if u.bh.chase.is_some() {
        // combat dropped the target (dead / out of reach): the chase is over
        end_chase(world, id, stance);
        return;
    }

    if stance == Stance::Defensive {
        match u.home {
            None => world.entities.get_mut(id).unwrap().u_mut().home = Some(pos),
            // the way home is blocked for good (e.g. built over): hold here instead
            Some(_) if !moving && movement::path_failed(world, id) => world.entities.get_mut(id).unwrap().u_mut().home = Some(pos),
            Some(_) if !moving => return_home(world, id),
            _ => {}
        }
    }

    if ud.class.is_civilian() && ud.gather_rate > 0.0 && !moving {
        let u = world.entities.get_mut(id).unwrap().u_mut();
        u.bh.idle_time += dt;
        if u.bh.idle_time >= AUTO_GATHER_DELAY {
            u.bh.idle_time = 0.0;
            if let Some(b) = economy::find_gather_building(defs, world, id, pos) {
                switch_order(world, id, Order::Gather { building: b });
            }
        }
    }
}

/// An idle unit's chase ended: defensive units walk back to their post, others halt.
fn end_chase(world: &mut World, id: EntityId, stance: Stance) {
    world.entities.get_mut(id).unwrap().u_mut().bh.chase = None;
    if stance == Stance::Defensive {
        return_home(world, id);
    } else {
        movement::stop(world, id);
    }
}

fn return_home(world: &mut World, id: EntityId) {
    let e = ent(world, id);
    let Some(home) = e.u().home else { return };
    if e.pos.distance(home) > HOME_TOL {
        movement::set_destination(world, id, home);
    }
}

fn do_move(defs: &Defs, world: &mut World, id: EntityId, target: Vec2, attack_move: bool) {
    if !target.is_finite() {
        next_order(world, id); // garbage destination (e.g. NaN from a script)
        return;
    }
    if attack_move && engage_auto(defs, world, id) {
        return;
    }
    let u = ent(world, id).u();
    if u.bh.attempts == 0 || u.bh.engaging {
        let resume = u.bh.engaging;
        let bh = &mut world.entities.get_mut(id).unwrap().u_mut().bh;
        bh.engaging = false;
        bh.chase = None;
        bh.attempts = 1;
        if resume {
            movement::set_destination(world, id, target);
        } else {
            movement::set_destination_group(world, id, target);
        }
        return;
    }
    if !movement::is_moving(world, id) {
        let e = world.entities.get_mut(id).unwrap();
        let pos = e.pos;
        let u = e.u_mut();
        if u.stance == Stance::Defensive {
            u.home = Some(pos);
        }
        next_order(world, id);
    }
}

fn do_attack(defs: &Defs, world: &mut World, id: EntityId, target: EntityId) {
    let valid = target != id && world.entities.get(target).map_or(false, |t| !t.dead && t.on_map());
    if !valid {
        next_order(world, id);
        return;
    }
    world.entities.get_mut(id).unwrap().target = Some(target);
    if engage(defs, world, id, target, false, None) == Engage::Lost {
        next_order(world, id);
    }
}

/// Fishing boats work the fish shoal nearest their dock (within its work radius).
fn fish_spot(defs: &Defs, world: &World, building: &Entity) -> Option<Vec2> {
    let bt = building.building_type()?;
    let bd = defs.building(bt);
    let gs = bd.gather.as_ref()?;
    if gs.needs != Some(DepositKind::Fish) {
        return None;
    }
    let reach = gs.work_radius + bd.footprint.0.max(bd.footprint.1) as f32 * 0.5;
    let c = Map::tile_of(building.pos);
    let r = reach.ceil() as i32;
    let mut best: Option<(f32, IVec2)> = None;
    for y in (c.y - r)..=(c.y + r) {
        for x in (c.x - r)..=(c.x + r) {
            if !world.map.in_bounds(x, y) || world.map.tile(x, y).deposit != Some(DepositKind::Fish) || !world.map.water_navigable(x, y) {
                continue;
            }
            let t = IVec2::new(x, y);
            let d = world.edge_distance(defs, Map::center(t), building);
            if d <= gs.work_radius && best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, t));
            }
        }
    }
    best.map(|(_, t)| Map::center(t))
}

fn do_gather(defs: &Defs, world: &mut World, id: EntityId, building: EntityId, fresh: bool) {
    let owner = ent(world, id).owner;
    // a gather building that was destroyed or captured by someone else ends the order
    let Some(b) = world.entities.get(building).filter(|b| !b.dead && b.is_building() && world.is_friendly(owner, b.owner)) else {
        next_order(world, id);
        return;
    };
    if b.b().workers.contains(&id) {
        return; // working
    }
    if fresh {
        let water = ent(world, id).unit_type().map_or(false, |ut| defs.unit(ut).domain == Domain::Water);
        if water {
            let spot = fish_spot(defs, world, b);
            world.entities.get_mut(id).unwrap().u_mut().bh.spot = spot;
        }
    }
    let site = match ent(world, id).u().bh.spot {
        Some(p) => Site::Point(p),
        None => Site::Building(building),
    };
    match approach(defs, world, id, site) {
        Approach::Arrived => {
            movement::stop(world, id);
            if economy::join_workers(defs, world, id, building) {
                if let Some(bp) = world.entities.get(building).map(|b| b.pos) {
                    face(world, id, bp);
                }
                return;
            }
            let Some(pos) = world.entities.get(id).map(|e| e.pos) else { return };
            match economy::find_gather_building(defs, world, id, pos) {
                Some(alt) if alt != building => switch_order(world, id, Order::Gather { building: alt }),
                _ => next_order(world, id),
            }
        }
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

fn build_complete(defs: &Defs, world: &World, b: &Entity) -> bool {
    b.is_constructed() && b.hp >= world.max_hp(defs, b) - 0.01
}

/// Construction finished: work there if it is a gather building with room and
/// nothing else is queued, otherwise continue with the queue.
fn finish_build(defs: &Defs, world: &mut World, id: EntityId, target: EntityId) {
    let Some(e) = world.entities.get(id) else { return };
    let queued = !e.u().queue.is_empty();
    let gatherer = e.unit_type().map_or(false, |ut| defs.unit(ut).gather_rate > 0.0);
    let room = world.entities.get(target).map_or(false, |b| {
        b.building_type().and_then(|bt| defs.building(bt).gather.as_ref()).map_or(false, |g| (b.b().workers.len()) < g.max_workers as usize)
    });
    if !queued && gatherer && room && economy::can_work_at(defs, world, id, target) {
        switch_order(world, id, Order::Gather { building: target });
    } else {
        next_order(world, id);
    }
}

fn do_build(defs: &Defs, world: &mut World, id: EntityId, target: EntityId, dt: f32) {
    let owner = ent(world, id).owner;
    let Some(b) = world.entities.get(target).filter(|b| !b.dead && b.is_building() && world.is_friendly(owner, b.owner)) else {
        next_order(world, id);
        return;
    };
    if build_complete(defs, world, b) {
        finish_build(defs, world, id, target);
        return;
    }
    match approach(defs, world, id, Site::Building(target)) {
        Approach::Arrived => {
            movement::stop(world, id);
            let bp = ent(world, target).pos;
            face(world, id, bp);
            let rate = world.unit_stat(defs, ent(world, id), UnitStat::BuildRate);
            if rate <= 0.0 {
                next_order(world, id);
                return;
            }
            if production::add_build_progress(defs, world, target, rate * dt) {
                finish_build(defs, world, id, target);
            }
        }
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

fn garrison_room(defs: &Defs, world: &World, b: &Entity) -> bool {
    let Some(bt) = b.building_type() else { return false };
    let cap = world.building_type_stat(defs, b.owner, bt, BuildingStat::Garrison).floor().max(0.0) as usize;
    b.b().garrison.len() < cap
}

fn do_garrison(defs: &Defs, world: &mut World, id: EntityId, target: EntityId) {
    let owner = ent(world, id).owner;
    let ok = world
        .entities
        .get(target)
        .map_or(false, |b| !b.dead && b.is_building() && b.is_constructed() && world.is_friendly(owner, b.owner) && garrison_room(defs, world, b));
    if !ok {
        next_order(world, id);
        return;
    }
    match approach(defs, world, id, Site::Building(target)) {
        Approach::Arrived => enter(world, id, target),
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

/// Put a unit inside a building's garrison (off the map).
fn enter(world: &mut World, id: EntityId, building: EntityId) {
    movement::stop(world, id);
    let bpos = ent(world, building).pos;
    let e = world.entities.get_mut(id).unwrap();
    e.pos = bpos;
    e.target = None;
    let u = e.u_mut();
    u.garrisoned_in = Some(building);
    u.embarked = false;
    u.order = Order::Idle;
    u.queue.clear();
    // the unit left its post: once ejected it starts afresh where it is put down
    // (Defensive units take that spot as their new home)
    u.home = None;
    u.bh = BehaviorState::default();
    world.entities.get_mut(building).unwrap().b_mut().garrison.push(id);
}

fn do_patrol(defs: &Defs, world: &mut World, id: EntityId, a: Vec2, b: Vec2, to_b: bool) {
    if !(a.is_finite() && b.is_finite()) {
        next_order(world, id);
        return;
    }
    if engage_auto(defs, world, id) {
        return;
    }
    let u = ent(world, id).u();
    let dest = if to_b { b } else { a };
    if u.bh.attempts == 0 || u.bh.engaging {
        let bh = &mut world.entities.get_mut(id).unwrap().u_mut().bh;
        bh.engaging = false;
        bh.chase = None;
        bh.attempts = 1;
        movement::set_destination(world, id, dest);
        return;
    }
    if !movement::is_moving(world, id) {
        retarget_order(world, id, Order::Patrol { a, b, to_b: !to_b });
        world.entities.get_mut(id).unwrap().u_mut().bh.attempts = 1;
        movement::set_destination(world, id, if to_b { a } else { b });
    }
}

fn do_follow(defs: &Defs, world: &mut World, id: EntityId, target: EntityId) {
    let Some(t) = world.entities.get(target).filter(|t| !t.dead && target != id) else {
        next_order(world, id);
        return;
    };
    if t.is_building() {
        // "following" a building means waiting next to it
        match approach(defs, world, id, Site::Building(target)) {
            Approach::Arrived => movement::stop(world, id),
            Approach::Walking => {}
            Approach::Unreachable => next_order(world, id),
        }
        return;
    }
    if !t.on_map() {
        movement::stop(world, id); // target went inside a building: wait
        return;
    }
    let tp = t.pos;
    let e = ent(world, id);
    let dist = e.pos.distance(tp);
    let u = e.u();
    if dist > FOLLOW_DIST {
        if u.path_goal.map_or(true, |g| g.distance(tp) > 1.5) {
            movement::set_destination(world, id, tp);
        }
    } else if dist <= FOLLOW_DIST - 1.0 && u.path_goal.is_some() {
        movement::stop(world, id);
    }
}

fn do_capture(defs: &Defs, world: &mut World, id: EntityId, target: EntityId) {
    let owner = ent(world, id).owner;
    let ok = world.entities.get(target).map_or(false, |b| !b.dead && b.is_building() && !world.is_friendly(owner, b.owner));
    if !ok {
        next_order(world, id); // invalid, or captured
        return;
    }
    match approach(defs, world, id, Site::Building(target)) {
        Approach::Arrived => {
            movement::stop(world, id);
            let bp = ent(world, target).pos;
            face(world, id, bp);
        }
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

#[allow(clippy::too_many_arguments)]
fn do_trade(defs: &Defs, world: &mut World, id: EntityId, from: EntityId, to: EntityId, to_dest: bool, fresh: bool) {
    let owner = ent(world, id).owner;
    let ok = |b: EntityId| world.entities.get(b).map_or(false, |b| !b.dead && b.is_building() && world.is_friendly(owner, b.owner));
    if from == to || !ok(from) || !ok(to) {
        next_order(world, id);
        return;
    }
    let (origin, dest) = if to_dest { (from, to) } else { (to, from) };
    if fresh {
        // the first leg only pays when it starts at the origin
        let e = ent(world, id);
        let near = world.edge_distance(defs, e.pos, ent(world, origin)) <= radius(defs, e) + ADJ_MARGIN + 2.0;
        world.entities.get_mut(id).unwrap().u_mut().bh.leg_ok = near;
    }
    // a leg is only a trip when the caravan had to walk to `dest` (when it stands next
    // to both ends it would otherwise "arrive" and get paid on every tick)
    let walked = ent(world, id).u().bh.attempts > 0;
    match approach(defs, world, id, Site::Building(dest)) {
        Approach::Arrived => {
            movement::stop(world, id);
            if walked && ent(world, id).u().bh.leg_ok {
                economy::trade_arrived(defs, world, id, origin, dest);
                if let Some(u) = world.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
                    u.bh.trips = u.bh.trips.saturating_add(1);
                }
            }
            retarget_order(world, id, Order::Trade { from, to, to_dest: !to_dest });
            if let Some(u) = world.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
                u.bh.leg_ok = true;
            }
        }
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

fn do_work_rare(defs: &Defs, world: &mut World, id: EntityId, tile: IVec2) {
    if !world.map.in_bounds(tile.x, tile.y) {
        next_order(world, id);
        return;
    }
    match approach(defs, world, id, Site::Point(Map::center(tile))) {
        Approach::Arrived => movement::stop(world, id),
        Approach::Walking => {}
        Approach::Unreachable => next_order(world, id),
    }
}

// ---------------------------------------------------------------------------
// Explore
// ---------------------------------------------------------------------------

/// Why an explorer needs a new target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Repick {
    /// No target yet (fresh order).
    Fresh,
    /// The target has been seen.
    Seen,
    /// The walk ended without seeing the target (no way through, stuck, fog lagging).
    Failed,
    /// Hit while not fighting back.
    Hit,
    /// A self-defense fight ended (the way there was dropped for the chase).
    Resume,
    /// A newly remembered enemy building's zone lies across the rest of the way.
    Danger,
    /// Another explorer nearer to the target is heading there.
    Yield,
    /// An enemy army in sight stands across the next stretch of the way.
    Army,
}

#[allow(clippy::too_many_arguments)]
fn do_explore(defs: &Defs, world: &mut World, id: EntityId, target: Option<IVec2>, picks: u16, returning: bool, dt: f32, budget: &mut explore::Budget) {
    if defend_while_exploring(defs, world, id) {
        return;
    }
    let (owner, pos, since_combat, fighter) = {
        let e = ent(world, id);
        let u = e.u();
        let mil = e.unit_type().is_some_and(|ut| defs.unit(ut).class.is_military());
        (e.owner, e.pos, u.since_combat, mil && u.stance == Stance::Aggressive)
    };
    let resume = {
        let u = world.entities.get_mut(id).unwrap().u_mut();
        u.bh.cooldown = (u.bh.cooldown - dt).max(0.0);
        let r = u.bh.engaging;
        u.bh.engaging = false;
        u.bh.leash = None;
        r
    };
    if returning {
        walk_home(defs, world, id, target, picks, resume, budget);
        return;
    }
    let moving = movement::is_moving(world, id);
    let reason = match target {
        None => Some(Repick::Fresh),
        Some(t) if world.fog.explored(owner, t) => Some(Repick::Seen),
        Some(_) if resume => Some(Repick::Resume),
        Some(_) if !moving => {
            if movement::path_failed(world, id) {
                Some(Repick::Failed)
            } else {
                // at the end of the route: the fog catches up within a recompute
                let u = world.entities.get_mut(id).unwrap().u_mut();
                u.bh.wait += dt;
                (u.bh.wait >= EXPLORE_ARRIVE_WAIT).then_some(Repick::Failed)
            }
        }
        Some(_) => {
            let bh = &ent(world, id).u().bh;
            let hit = !fighter && since_combat < EXPLORE_HIT_SECS && bh.cooldown <= 0.0;
            // an enemy army in sight across the next stretch of the way (checked often:
            // armies move; a re-plan for one waits the cooldown, like one for a hit)
            let army_check = (world.tick + id.index as u64).is_multiple_of(EXPLORE_ARMY_TICKS) && bh.cooldown <= 0.0;
            // a newly remembered tower, fort or city across the rest of the way
            let known = explore::known_threat_count(world, owner) as u32;
            let new_threat = known > bh.threats_known;
            if known != bh.threats_known {
                world.entities.get_mut(id).unwrap().u_mut().bh.threats_known = known;
            }
            let check = (world.tick + id.index as u64).is_multiple_of(EXPLORE_YIELD_TICKS);
            if hit {
                Some(Repick::Hit)
            } else if new_threat && explore::route_endangered(defs, world, id) {
                Some(Repick::Danger)
            } else if army_check && explore::route_meets_army(defs, world, id, budget) {
                Some(Repick::Army)
            } else if check && target.is_some_and(|t| explore::yields(defs, world, id, t, budget)) {
                Some(Repick::Yield)
            } else {
                None
            }
        }
    };
    let Some(reason) = reason else { return };
    // picks in a row whose walk got nowhere, and the targets it failed to reach (both
    // stored only once a pick really runs: a pick deferred by the tick budget is not
    // counted again on the next tick)
    let (fails, avoid) = {
        let bh = &ent(world, id).u().bh;
        let mut avoid = bh.avoid.clone();
        let fails = match reason {
            Repick::Failed => {
                if let Some(t) = target {
                    if avoid.len() >= explore::MAX_AVOID {
                        avoid.remove(0);
                    }
                    avoid.push(t);
                }
                if bh.pick_pos.is_some_and(|p| p.distance(pos) < EXPLORE_PROGRESS) {
                    bh.fails.saturating_add(1)
                } else {
                    0
                }
            }
            Repick::Seen => 0,
            Repick::Fresh | Repick::Hit | Repick::Resume | Repick::Danger | Repick::Yield | Repick::Army => bh.fails,
        };
        (fails, avoid)
    };
    let give_up = fails >= EXPLORE_MAX_FAILS;
    let heading = target.map(|t| (Map::center(t) - pos).normalize_or_zero()).filter(|h| h.length_squared() > 0.5);
    let force = ent(world, id).u().bh.deferred >= EXPLORE_FORCE_AFTER;
    let req = explore::Request { heading, avoid: &avoid, home_only: give_up, force };
    let pick = explore::pick(defs, world, id, &req, budget);
    count_deferral(world, id, &pick);
    match pick {
        Pick::Deferred => {}
        Pick::Target { tile, route } => {
            retarget_order(world, id, Order::Explore { target: Some(tile), picks: picks.wrapping_add(1), returning: false });
            let known = explore::known_threat_count(world, owner) as u32;
            let u = world.entities.get_mut(id).unwrap().u_mut();
            u.bh.pick_pos = Some(pos);
            u.bh.wait = 0.0;
            u.bh.fails = fails;
            u.bh.avoid = avoid;
            u.bh.threats_known = known;
            if reason == Repick::Hit || reason == Repick::Army {
                u.bh.cooldown = EXPLORE_FLEE_COOLDOWN;
            }
            movement::set_route(world, id, route);
        }
        // giving up after failing over and over: it could not get to what is left
        Pick::Done { home, route, complete } => finish_explore(world, id, home, route, picks, complete && !give_up),
    }
}

/// Exploring is over: tell the owner (once per order), then continue with the queue,
/// walk home along `route` (or a path movement finds when the search did not reach
/// home), or go Idle where the unit stands.
fn finish_explore(world: &mut World, id: EntityId, home: Option<IVec2>, route: Option<Vec<Vec2>>, picks: u16, complete: bool) {
    let Some(e) = world.entities.get(id) else { return };
    let (owner, pos) = (e.owner, e.pos);
    let queued = !e.u().queue.is_empty();
    let home = home.filter(|h| !queued && Map::center(*h).distance(pos) > EXPLORE_HOME_TOL);
    world.push_event(GameEvent::ExploreFinished { player: owner, unit: id, returning: home.is_some(), complete });
    match home {
        Some(h) => {
            movement::stop(world, id);
            retarget_order(world, id, Order::Explore { target: Some(h), picks, returning: true });
            // the walk home is a fresh walk (exploring counted its own failures here)
            if let Some(u) = world.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
                u.bh.fails = 0;
                u.bh.pick_pos = Some(pos);
            }
            follow(world, id, h, route);
        }
        None => next_order(world, id),
    }
}

/// Walk to `home` along `route`, or let movement find the way when there is none
/// (e.g. by ferry to a city across water).
fn follow(world: &mut World, id: EntityId, home: IVec2, route: Option<Vec<Vec2>>) {
    match route {
        Some(r) => movement::set_route(world, id, r),
        None => movement::set_destination(world, id, Map::center(home)),
    }
}

/// The walk home of a unit that finished exploring: Idle on arrival; a walk cut short
/// (a fight, a blocked way) is planned again from where the unit stands, at most
/// `EXPLORE_MAX_FAILS` times in a row without getting anywhere (then Idle there); so is
/// one with an enemy army in sight across the next stretch of the way (at most every
/// `EXPLORE_FLEE_COOLDOWN` s).
fn walk_home(defs: &Defs, world: &mut World, id: EntityId, target: Option<IVec2>, picks: u16, resume: bool, budget: &mut explore::Budget) {
    let Some(home) = target.filter(|t| world.map.in_bounds(t.x, t.y)) else {
        next_order(world, id);
        return;
    };
    let mut army = false;
    if movement::is_moving(world, id) && !resume {
        // an enemy army in sight across the next stretch of the way: plan again around it
        let check = (world.tick + id.index as u64).is_multiple_of(EXPLORE_ARMY_TICKS) && ent(world, id).u().bh.cooldown <= 0.0;
        if !(check && explore::route_meets_army(defs, world, id, budget)) {
            return;
        }
        army = true;
    }
    let pos = ent(world, id).pos;
    if pos.distance(Map::center(home)) <= EXPLORE_HOME_TOL {
        next_order(world, id);
        return;
    }
    let fails = {
        let bh = &ent(world, id).u().bh;
        let stuck = !resume && !army && bh.pick_pos.is_some_and(|p| p.distance(pos) < EXPLORE_PROGRESS);
        if stuck {
            bh.fails.saturating_add(1)
        } else {
            0
        }
    };
    if fails >= EXPLORE_MAX_FAILS {
        next_order(world, id);
        return;
    }
    let force = ent(world, id).u().bh.deferred >= EXPLORE_FORCE_AFTER;
    let pick = explore::pick(defs, world, id, &explore::Request { home_only: true, force, ..Default::default() }, budget);
    count_deferral(world, id, &pick);
    match pick {
        Pick::Deferred => {}
        Pick::Done { home: Some(h), route, .. } => {
            retarget_order(world, id, Order::Explore { target: Some(h), picks, returning: true });
            let u = world.entities.get_mut(id).unwrap().u_mut();
            u.bh.fails = fails;
            u.bh.pick_pos = Some(pos);
            if army {
                u.bh.cooldown = EXPLORE_FLEE_COOLDOWN;
            }
            follow(world, id, h, route);
        }
        _ => next_order(world, id),
    }
}

/// Searches of the unit deferred in a row by the tick's budget.
fn count_deferral(world: &mut World, id: EntityId, pick: &Pick) {
    if let Some(u) = world.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
        u.bh.deferred = if *pick == Pick::Deferred { u.bh.deferred.saturating_add(1) } else { 0 };
    }
}

/// An Aggressive military explorer that was attacked fights back (combat sets its
/// target only then): chase within `DEFENSIVE_LEASH` of where the fight began.
/// True while fighting.
fn defend_while_exploring(defs: &Defs, world: &mut World, id: EntityId) -> bool {
    let e = ent(world, id);
    let Some(t) = e.target else { return false };
    let fighter = e.unit_type().is_some_and(|ut| defs.unit(ut).class.is_military()) && e.u().stance == Stance::Aggressive;
    if !fighter {
        clear_target(world, id);
        return false;
    }
    let anchor = e.u().bh.leash.unwrap_or(e.pos);
    if engage(defs, world, id, t, true, Some((anchor, DEFENSIVE_LEASH))) == Engage::Lost {
        return false;
    }
    let bh = &mut world.entities.get_mut(id).unwrap().u_mut().bh;
    bh.leash = Some(anchor);
    bh.engaging = true;
    true
}
