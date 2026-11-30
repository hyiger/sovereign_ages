//! Pathfinding on the tile grid.
//!
//! Public API:
//! * `find_path(map, domain, from, to, allow_embark) -> Option<Vec<Vec2>>` — A* with
//!   octile heuristic over walkable tiles; returns waypoints (smoothed, the start
//!   tile excluded), ending at the reachable tile closest to `to` when `to` is
//!   blocked or unreachable. The last waypoint is `to` itself when it is reachable.
//! * `find_path_ex(map, domain, from, to, allow_embark, max_nodes) -> Option<PathResult>`
//!   — same, also reporting whether the path gets near the goal. Both return `None` for
//!   non-finite endpoints.
//! * `nearest_walkable(map, domain, p) -> Option<IVec2>` /
//!   `nearest_passable(map, domain, allow_embark, p, max_r, toward)`
//! * `passable(map, domain, allow_embark, tile)` / `tile_cost(...)` — the passability
//!   rules used by the search (shared with movement).
//! * `line_clear(map, domain, allow_embark, a, b, max_cost)` — walkability raycast.
//! * `find_path_counted(...) -> (Option<PathResult>, expanded)` — `find_path_ex` plus the
//!   (deterministic) number of A* nodes expanded, for work budgets.
//! * `PathRequest` / `solve_batch` / `solve_batch_ex` / `solve_batch_counted` — compute
//!   many paths in parallel with rayon.
//! * `follow_path(map, domain, allow_embark, leader, from, goal)` — derive a groupmate's
//!   path from a leader path (cheap line checks instead of a full search).
//!
//! Rules
//! * Land: `Map::land_walkable`, step cost `Map::land_cost` (forest/rough terrain).
//!   With `allow_embark` land units may also cross free water tiles at
//!   `EMBARK_COST` per tile ("auto-embark" on transport boats).
//! * Water: `Map::water_navigable`, uniform cost.
//! * Air: any in-bounds tile; paths are straight lines.
//! * 8-neighbour moves; diagonal moves never cut the corner of a blocked tile.
//! * Searches expand at most `max_nodes` tiles (`MAX_EXPANDED` by default); when the
//!   goal is not reached the path leads to the expanded tile closest to the goal.
//!
//! Determinism: the search is a pure function of the map and the request. Scratch
//! buffers are thread-local and fully reset per search, so batch results do not
//! depend on which rayon thread solved them.

use crate::defs::Domain;
use crate::map::Map;
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Default bound on expanded nodes per search.
pub const MAX_EXPANDED: usize = 30_000;
/// Bound on the short link searches of `follow_path`.
pub const LINK_NODES: usize = 1_024;
/// Step cost multiplier for land units crossing water (auto-embark).
pub const EMBARK_COST: f32 = 2.5;
/// Half-width of the swept corridor used by line-of-sight checks (tiles).
pub const LOS_CLEARANCE: f32 = 0.3;
/// A path that ends within this distance (tiles) of the requested goal counts as reaching it.
pub const REACH_TOLERANCE: f32 = 1.5;
/// How far (Chebyshev tiles) to look for a passable substitute for a blocked goal tile.
const GOAL_SEARCH_RADIUS: i32 = 12;
/// How far to look for a passable tile when the start tile itself is blocked.
const START_SEARCH_RADIUS: i32 = 8;
/// Smoothing looks at most this many waypoints ahead of the current anchor.
const SMOOTH_LOOKAHEAD: usize = 64;

/// Heuristic weight > 1 (weighted A*): far fewer expansions on costly terrain for paths at
/// most a few percent longer; smoothing straightens them out.
const HEURISTIC_WEIGHT: f32 = 1.1;
const SQRT2: f32 = std::f32::consts::SQRT_2;
const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

pub struct PathRequest {
    pub domain: Domain,
    pub from: Vec2,
    pub to: Vec2,
    /// Allow land paths to cross water (auto-embark) when true.
    pub allow_embark: bool,
}

/// Result of a path search.
#[derive(Clone, Debug, PartialEq)]
pub struct PathResult {
    /// Waypoints to walk through in order (the start position is not included).
    /// Empty when the unit cannot get any closer to the goal than it already is.
    pub waypoints: Vec<Vec2>,
    /// True when the path ends at the goal or within `REACH_TOLERANCE` of it.
    pub reached: bool,
}

// ---------------------------------------------------------------------------
// Passability
// ---------------------------------------------------------------------------

/// Step cost multiplier of a tile for a domain, or `None` when it cannot be entered.
#[inline]
pub fn tile_cost(map: &Map, domain: Domain, allow_embark: bool, x: i32, y: i32) -> Option<f32> {
    if !map.in_bounds(x, y) {
        return None;
    }
    match domain {
        Domain::Air => Some(1.0),
        Domain::Water => {
            if map.water_navigable(x, y) {
                Some(1.0)
            } else {
                None
            }
        }
        Domain::Land => {
            let i = map.idx(x, y);
            if map.occupied[i] != 0 {
                return None;
            }
            let t = map.tiles[i].terrain;
            if t.land_passable() {
                Some(map.land_cost(x, y))
            } else if allow_embark && t.is_water() {
                Some(EMBARK_COST)
            } else {
                None
            }
        }
    }
}

/// Can a unit of `domain` stand on / enter tile `t`?
#[inline]
pub fn passable(map: &Map, domain: Domain, allow_embark: bool, t: IVec2) -> bool {
    tile_cost(map, domain, allow_embark, t.x, t.y).is_some()
}

#[inline]
fn octile(a: IVec2, b: IVec2) -> f32 {
    let dx = (a.x - b.x).abs() as f32;
    let dy = (a.y - b.y).abs() as f32;
    let (lo, hi) = if dx < dy { (dx, dy) } else { (dy, dx) };
    (hi - lo) + SQRT2 * lo
}

// ---------------------------------------------------------------------------
// Nearest passable tile
// ---------------------------------------------------------------------------

/// Nearest tile a land unit can stand on (no water crossing), within 32 tiles.
pub fn nearest_walkable(map: &Map, domain: Domain, p: Vec2) -> Option<IVec2> {
    nearest_passable(map, domain, false, p, 32, None)
}

/// Nearest passable tile to world point `p` (Euclidean distance to the tile centre),
/// searching up to `max_r` rings out. Ties are broken by distance to `toward` (if
/// given), then by tile index, so the result is deterministic.
pub fn nearest_passable(map: &Map, domain: Domain, allow_embark: bool, p: Vec2, max_r: i32, toward: Option<Vec2>) -> Option<IVec2> {
    if map.w == 0 || map.h == 0 {
        return None;
    }
    let c = Map::tile_of(p);
    // (quantized distance, tie distance, index)
    let mut best: Option<(i64, f32, usize, IVec2)> = None;
    for r in 0..=max_r {
        if let Some((bd, _, _, _)) = best {
            // every tile in ring r is at least (r - 0.71) from p
            let ring_min = (r as f32 - 0.71).max(0.0);
            if (ring_min * 1000.0) as i64 > bd {
                break;
            }
        }
        let mut visit = |x: i32, y: i32| {
            if !map.in_bounds(x, y) || tile_cost(map, domain, allow_embark, x, y).is_none() {
                return;
            }
            let t = IVec2::new(x, y);
            let cc = Map::center(t);
            let d = ((cc.distance(p)) * 1000.0).round() as i64;
            let tie = toward.map_or(0.0, |q| cc.distance_squared(q));
            let idx = map.idx(x, y);
            let better = match best {
                None => true,
                Some((bd, bt, bi, _)) => d < bd || (d == bd && (tie < bt || (tie == bt && idx < bi))),
            };
            if better {
                best = Some((d, tie, idx, t));
            }
        };
        if r == 0 {
            visit(c.x, c.y);
        } else {
            for dx in -r..=r {
                visit(c.x + dx, c.y - r);
                visit(c.x + dx, c.y + r);
            }
            for dy in (-r + 1)..r {
                visit(c.x - r, c.y + dy);
                visit(c.x + r, c.y + dy);
            }
        }
    }
    best.map(|b| b.3)
}

// ---------------------------------------------------------------------------
// Line of sight (walkability raycast)
// ---------------------------------------------------------------------------

/// Visit the tiles crossed by segment a→b (supercover: both side tiles when the
/// segment passes exactly through a grid corner). Stops early when `f` returns false.
fn traverse(a: Vec2, b: Vec2, mut f: impl FnMut(i32, i32) -> bool) -> bool {
    let mut x = a.x.floor() as i32;
    let mut y = a.y.floor() as i32;
    let end = Map::tile_of(b);
    if !f(x, y) {
        return false;
    }
    let d = b - a;
    let step_x = if d.x > 0.0 { 1 } else if d.x < 0.0 { -1 } else { 0 };
    let step_y = if d.y > 0.0 { 1 } else if d.y < 0.0 { -1 } else { 0 };
    let t_delta_x = if step_x != 0 { 1.0 / d.x.abs() } else { f32::INFINITY };
    let t_delta_y = if step_y != 0 { 1.0 / d.y.abs() } else { f32::INFINITY };
    let mut t_max_x = match step_x {
        1 => (x as f32 + 1.0 - a.x) / d.x,
        -1 => (a.x - x as f32) / -d.x,
        _ => f32::INFINITY,
    };
    let mut t_max_y = match step_y {
        1 => (y as f32 + 1.0 - a.y) / d.y,
        -1 => (a.y - y as f32) / -d.y,
        _ => f32::INFINITY,
    };
    let max_steps = (end.x - x).abs() + (end.y - y).abs() + 4;
    for _ in 0..max_steps {
        if x == end.x && y == end.y {
            break;
        }
        let t_next = t_max_x.min(t_max_y);
        if t_next > 1.0 {
            break;
        }
        if (t_max_x - t_max_y).abs() < 1e-5 {
            // exactly through a corner: both side tiles must be clear
            if !f(x + step_x, y) || !f(x, y + step_y) {
                return false;
            }
            x += step_x;
            y += step_y;
            t_max_x += t_delta_x;
            t_max_y += t_delta_y;
        } else if t_max_x < t_max_y {
            x += step_x;
            t_max_x += t_delta_x;
        } else {
            y += step_y;
            t_max_y += t_delta_y;
        }
        if !f(x, y) {
            return false;
        }
    }
    true
}

/// Is the corridor from `a` to `b` (half-width `LOS_CLEARANCE`) passable, with no
/// tile costlier than `max_cost`? Used for path smoothing and direct moves.
pub fn line_clear(map: &Map, domain: Domain, allow_embark: bool, a: Vec2, b: Vec2, max_cost: f32) -> bool {
    if domain == Domain::Air {
        return true;
    }
    let limit = max_cost + 1e-3;
    let ok = |x: i32, y: i32| tile_cost(map, domain, allow_embark, x, y).map_or(false, |c| c <= limit);
    if !traverse(a, b, ok) {
        return false;
    }
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return true;
    }
    let n = Vec2::new(-d.y, d.x) / len * LOS_CLEARANCE;
    traverse(a + n, b + n, ok) && traverse(a - n, b - n, ok)
}

// ---------------------------------------------------------------------------
// A*
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Open {
    f: f32,
    h: f32,
    idx: u32,
}

impl PartialEq for Open {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Open {
    /// Max-heap order: lowest f first, then lowest h, then lowest index.
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.total_cmp(&self.f).then_with(|| o.h.total_cmp(&self.h)).then_with(|| o.idx.cmp(&self.idx))
    }
}

/// Reusable per-thread search buffers (generation-stamped so no clearing is needed).
#[derive(Default)]
struct Scratch {
    gen: u32,
    seen: Vec<u32>,
    closed: Vec<u32>,
    g: Vec<f32>,
    parent: Vec<u32>,
    heap: BinaryHeap<Open>,
}

impl Scratch {
    fn begin(&mut self, n: usize) {
        if self.seen.len() != n {
            self.seen = vec![0; n];
            self.closed = vec![0; n];
            self.g = vec![0.0; n];
            self.parent = vec![u32::MAX; n];
            self.gen = 0;
        }
        self.gen = self.gen.wrapping_add(1);
        if self.gen == 0 {
            self.seen.iter_mut().for_each(|v| *v = 0);
            self.closed.iter_mut().for_each(|v| *v = 0);
            self.gen = 1;
        }
        self.heap.clear();
    }
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

/// Raw A* between two passable tiles. Returns the tile sequence start..=end where
/// `end` is the goal or (when unreachable / out of budget) the expanded tile closest to
/// it, and the number of nodes expanded.
fn astar(map: &Map, domain: Domain, embark: bool, start: IVec2, goal: IVec2, max_nodes: usize) -> (Vec<IVec2>, usize) {
    SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        let s = &mut *s;
        let n = (map.w * map.h) as usize;
        s.begin(n);
        let gen = s.gen;
        let w = map.w as i32;
        let si = map.idx(start.x, start.y);
        s.seen[si] = gen;
        s.g[si] = 0.0;
        s.parent[si] = u32::MAX;
        let h0 = octile(start, goal);
        s.heap.push(Open { f: h0 * HEURISTIC_WEIGHT, h: h0, idx: si as u32 });
        let mut best = si;
        let mut best_h = h0;
        let mut best_g = 0.0f32;
        let gi = map.idx(goal.x, goal.y);
        let mut expanded = 0usize;
        let mut end = None;
        while let Some(o) = s.heap.pop() {
            let ci = o.idx as usize;
            if s.closed[ci] == gen {
                continue;
            }
            s.closed[ci] = gen;
            if ci == gi {
                end = Some(ci);
                break;
            }
            let cg = s.g[ci];
            if o.h < best_h || (o.h == best_h && cg < best_g) {
                best = ci;
                best_h = o.h;
                best_g = cg;
            }
            expanded += 1;
            if expanded > max_nodes {
                break;
            }
            let cx = (ci as i32) % w;
            let cy = (ci as i32) / w;
            let ccost = tile_cost(map, domain, embark, cx, cy).unwrap_or(1.0);
            // neighbour costs once per expansion; the corner-cutting test of a diagonal
            // reuses its two orthogonal neighbours (DIRS: +x, -x, +y, -y, then diagonals)
            let mut ncosts = [None; 8];
            for (k, &(dx, dy)) in DIRS.iter().enumerate() {
                ncosts[k] = tile_cost(map, domain, embark, cx + dx, cy + dy);
            }
            for (k, &(dx, dy)) in DIRS.iter().enumerate() {
                let Some(ncost) = ncosts[k] else { continue };
                let nx = cx + dx;
                let ny = cy + dy;
                let diag = dx != 0 && dy != 0;
                if diag {
                    let ox = if dx > 0 { 0 } else { 1 };
                    let oy = if dy > 0 { 2 } else { 3 };
                    if ncosts[ox].is_none() || ncosts[oy].is_none() {
                        continue; // no corner cutting
                    }
                }
                let ni = (ny * w + nx) as usize;
                if s.closed[ni] == gen {
                    continue;
                }
                let step = (ccost + ncost) * 0.5 * if diag { SQRT2 } else { 1.0 };
                let ng = cg + step;
                if s.seen[ni] != gen || ng < s.g[ni] {
                    s.seen[ni] = gen;
                    s.g[ni] = ng;
                    s.parent[ni] = ci as u32;
                    let h = octile(IVec2::new(nx, ny), goal);
                    s.heap.push(Open { f: ng + h * HEURISTIC_WEIGHT, h, idx: ni as u32 });
                }
            }
        }
        let end = end.unwrap_or(best);
        let mut tiles = Vec::new();
        let mut c = end as u32;
        loop {
            tiles.push(IVec2::new(c as i32 % w, c as i32 / w));
            if c as usize == si {
                break;
            }
            c = s.parent[c as usize];
            if c == u32::MAX {
                break;
            }
        }
        tiles.reverse();
        (tiles, expanded)
    })
}

/// String-pull a tile path: from each anchor, jump to a far later tile with a clear
/// corridor whose tiles are no costlier than the path tiles it replaces.
///
/// The jump target is found by galloping (anchor+2, +4, +8, … up to `SMOOTH_LOOKAHEAD`)
/// and then bisecting between the last clear and the first blocked candidate: about a
/// dozen raycasts per anchor instead of one per path tile (the linear scan made
/// smoothing, not A*, the dominant cost of a long path). Every chosen segment is
/// verified clear, so the result is as valid as the linear scan's.
fn smooth(map: &Map, domain: Domain, embark: bool, first: Vec2, tiles: &[IVec2]) -> Vec<Vec2> {
    let n = tiles.len();
    let mut out = Vec::new();
    if n <= 1 {
        return out;
    }
    let costs: Vec<f32> = tiles.iter().map(|t| tile_cost(map, domain, embark, t.x, t.y).unwrap_or(1.0)).collect();
    // running max of the path costs from the current anchor (reused buffer)
    let mut pmax: Vec<f32> = Vec::with_capacity(SMOOTH_LOOKAHEAD + 1);
    let mut anchor = 0usize;
    let mut anchor_pos = first;
    while anchor < n - 1 {
        let last = (anchor + SMOOTH_LOOKAHEAD).min(n - 1);
        pmax.clear();
        let mut m = costs[anchor];
        for &c in &costs[anchor..=last] {
            m = m.max(c);
            pmax.push(m);
        }
        let clear = |k: usize| line_clear(map, domain, embark, anchor_pos, Map::center(tiles[k]), pmax[k - anchor]);
        let mut lo = anchor + 1; // the next path tile is always reachable
        let mut hi = last + 1; // first known-blocked candidate (exclusive bound)
        let mut step = 1;
        while lo < last {
            let k = (lo + step).min(last);
            if clear(k) {
                lo = k;
                step *= 2;
            } else {
                hi = k;
                break;
            }
        }
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if clear(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        anchor = lo;
        anchor_pos = Map::center(tiles[lo]);
        out.push(anchor_pos);
    }
    out
}

/// Find a path; see the module docs. `None` only when no passable tile exists near the start.
pub fn find_path(map: &Map, domain: Domain, from: Vec2, to: Vec2, allow_embark: bool) -> Option<Vec<Vec2>> {
    find_path_ex(map, domain, from, to, allow_embark, MAX_EXPANDED).map(|r| r.waypoints)
}

/// Find a path, reporting whether it reaches (gets near) the goal.
pub fn find_path_ex(map: &Map, domain: Domain, from: Vec2, to: Vec2, allow_embark: bool, max_nodes: usize) -> Option<PathResult> {
    find_path_counted(map, domain, from, to, allow_embark, max_nodes).0
}

/// Like `find_path_ex`, also returning the number of A* nodes expanded (0 when no
/// search was needed). The count is deterministic, so callers can budget work by it.
pub fn find_path_counted(map: &Map, domain: Domain, from: Vec2, to: Vec2, allow_embark: bool, max_nodes: usize) -> (Option<PathResult>, usize) {
    if map.w == 0 || map.h == 0 || !from.is_finite() || !to.is_finite() {
        return (None, 0);
    }
    let to = map.clamp_pos(to);
    let embark = allow_embark && domain == Domain::Land;
    if domain == Domain::Air {
        return (Some(PathResult { waypoints: vec![to], reached: true }), 0);
    }
    let from_tile = Map::tile_of(from);
    let (start, start_moved) = if passable(map, domain, embark, from_tile) {
        (from_tile, false)
    } else {
        match nearest_passable(map, domain, embark, from, START_SEARCH_RADIUS, Some(to)) {
            Some(t) => (t, true),
            None => return (None, 0),
        }
    };
    let goal_tile = Map::tile_of(to);
    let (goal, goal_exact) = if passable(map, domain, embark, goal_tile) {
        (goal_tile, true)
    } else {
        match nearest_passable(map, domain, embark, to, GOAL_SEARCH_RADIUS, Some(Map::center(start))) {
            Some(t) => (t, false),
            None => (goal_tile, false),
        }
    };
    let goal_passable = goal_exact || goal != goal_tile;
    let goal_point = if goal_exact { to } else { Map::center(goal) };
    let reached_at = |t: IVec2| (t == goal && goal_exact) || Map::center(t).distance(to) <= REACH_TOLERANCE;

    if start == goal && goal_passable {
        let waypoints = if goal_exact {
            vec![to]
        } else if start_moved {
            vec![Map::center(start)]
        } else {
            Vec::new() // already standing on the closest passable tile
        };
        return (Some(PathResult { waypoints, reached: reached_at(goal) }), 0);
    }

    // Direct line when nothing in between is blocked or costlier than the endpoints.
    if !start_moved && goal_passable {
        let c0 = tile_cost(map, domain, embark, start.x, start.y).unwrap_or(1.0);
        let c1 = tile_cost(map, domain, embark, goal.x, goal.y).unwrap_or(1.0);
        if line_clear(map, domain, embark, from, goal_point, c0.max(c1)) {
            return (Some(PathResult { waypoints: vec![goal_point], reached: reached_at(goal) }), 0);
        }
    }

    let (tiles, expanded) = astar(map, domain, embark, start, goal, max_nodes);
    let end = *tiles.last().unwrap_or(&start);
    let first = if start_moved { Map::center(start) } else { from };
    let mut wps = Vec::with_capacity(8);
    if start_moved {
        wps.push(Map::center(start));
    }
    wps.extend(smooth(map, domain, embark, first, &tiles));
    if end == goal && goal_exact {
        if let Some(last) = wps.last_mut() {
            *last = to;
        } else {
            wps.push(to);
        }
    }
    (Some(PathResult { waypoints: wps, reached: reached_at(end) }), expanded)
}

/// Reuse a groupmate's path: join `leader` (waypoints of a reached path) at the
/// furthest of its first waypoints visible from `from`, follow it, and leave it for
/// `goal` from one of its last two waypoints. When no straight connection exists,
/// short searches (at most `LINK_NODES` expansions) link to the leader's first and from
/// its last waypoint. A one-waypoint leader path (a straight walk over open ground)
/// means: walk straight to `goal` when that corridor is passable.
/// Returns `None` when that fails (solve the request on its own).
pub fn follow_path(map: &Map, domain: Domain, allow_embark: bool, leader: &[Vec2], from: Vec2, goal: Vec2) -> Option<Vec<Vec2>> {
    let n = leader.len();
    if n == 0 {
        return None;
    }
    let embark = allow_embark && domain == Domain::Land;
    let cost = |p: Vec2| {
        let t = Map::tile_of(p);
        tile_cost(map, domain, embark, t.x, t.y)
    };
    let c_from = cost(from)?;
    let c_goal = cost(goal)?;
    if n == 1 {
        // the leader walks a straight line over open ground: a groupmate walks its own
        // parallel line when that corridor is passable (crossing a grove or a hill is
        // slower, but the group moves at its slowest member's pace anyway); otherwise
        // it is solved on its own (a link search toward a far goal rarely pays off);
        // both ends are passable (checked just above)
        return line_clear(map, domain, embark, from, goal, f32::INFINITY).then(|| vec![goal]);
    }
    let mut path: Vec<Vec2> = Vec::with_capacity(n + 2);
    let entry = (0..3.min(n - 1)).rev().find(|&i| cost(leader[i]).map_or(false, |c| line_clear(map, domain, embark, from, leader[i], c_from.max(c))));
    let k = match entry {
        Some(k) => k,
        None => {
            let r = find_path_ex(map, domain, from, leader[0], allow_embark, LINK_NODES)?;
            if !r.reached || r.waypoints.last() != Some(&leader[0]) {
                return None;
            }
            path.extend_from_slice(&r.waypoints[..r.waypoints.len() - 1]);
            0
        }
    };
    path.extend_from_slice(&leader[k..]);
    let pen = leader[n - 2];
    let last = leader[n - 1];
    if k <= n - 2 && cost(pen).map_or(false, |c| line_clear(map, domain, embark, pen, goal, c.max(c_goal))) {
        path.pop();
        path.push(goal);
    } else if cost(last).map_or(false, |c| line_clear(map, domain, embark, last, goal, c.max(c_goal))) {
        path.push(goal);
    } else {
        let r = find_path_ex(map, domain, last, goal, allow_embark, LINK_NODES)?;
        if !r.reached || r.waypoints.last() != Some(&goal) {
            return None;
        }
        path.extend_from_slice(&r.waypoints);
    }
    Some(path)
}

/// Solve many requests in parallel (order of results matches `reqs`).
pub fn solve_batch(map: &Map, reqs: &[PathRequest]) -> Vec<Option<Vec<Vec2>>> {
    use rayon::prelude::*;
    reqs.par_iter().map(|r| find_path(map, r.domain, r.from, r.to, r.allow_embark)).collect()
}

/// Like `solve_batch`, returning full `PathResult`s.
pub fn solve_batch_ex(map: &Map, reqs: &[PathRequest], max_nodes: usize) -> Vec<Option<PathResult>> {
    use rayon::prelude::*;
    reqs.par_iter().with_min_len(2).map(|r| find_path_ex(map, r.domain, r.from, r.to, r.allow_embark, max_nodes)).collect()
}

/// Like `solve_batch_ex`, with each result's expanded-node count (`find_path_counted`).
pub fn solve_batch_counted(map: &Map, reqs: &[PathRequest], max_nodes: usize) -> Vec<(Option<PathResult>, usize)> {
    use rayon::prelude::*;
    reqs.par_iter().with_min_len(2).map(|r| find_path_counted(map, r.domain, r.from, r.to, r.allow_embark, max_nodes)).collect()
}
