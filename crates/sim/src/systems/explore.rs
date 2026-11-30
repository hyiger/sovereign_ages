//! Exploration: where a unit with `Order::Explore` heads next, and the way it walks
//! there. The order's state machine lives in `behavior` (`do_explore`); this module
//! answers "which tile now, and by which way?" and, once nothing is left, "where is
//! home, and by which way?".
//!
//! Public API:
//! * `pick(defs, world, unit, request, budget) -> Pick` — one search from the unit:
//!   `Target { tile, route }` (an unexplored tile it can reach, and the waypoints to
//!   walk), `Done { home, route, complete }` (nothing left it should go to; `home` is
//!   where to return, `None` = stay put; `route` the way there when the search reached
//!   it, `None` = let movement find a way, e.g. by ferry; `complete` = false when
//!   unexplored land it could reach is left because it is guarded or the unit failed
//!   to get there) or `Deferred` (this tick's search budget is spent; ask again next
//!   tick). `Request::home_only` skips the frontier and only plans the way home. A
//!   search for home only (and every search when nothing is left to explore) stops at
//!   the first tile next to one of the owner's cities: that is the nearest by path.
//! * `Budget` — the per-tick search budget shared by every explorer: a search starts
//!   only while less than `TICK_NODES` of work has been done in the tick (or it is the
//!   tick's first) and settles at most what is left (at least `MIN_SEARCH` tiles; cut
//!   short before it found anything, it is `Deferred`). The first search of a tick and
//!   a forced one (`Request::force`, for a unit deferred several ticks in a row) run
//!   whole, as long as no search of the tick has settled more than `TICK_NODES` tiles:
//!   a tick runs at most one big (map-wide) search. It also caches, per player and
//!   tick, the known dangers and the player's explorers.
//! * `roll(seed, unit, picks) -> f32` — the deterministic random number in [0, 1) of
//!   a unit's `picks`-th choice (match seed, unit id, counter; no shared RNG state);
//!   `roll(seed ^ HAND_SALT, unit, 0)` also draws the unit's hand (see below).
//! * `threats(defs, world, player) -> Vec<Threat>` — dangers the player knows of:
//!   armed enemy buildings and cities seen or remembered (`Fog::threats`; `fixed`),
//!   and enemy military units in sight, each with its reach (attack range +
//!   `DANGER_MARGIN`).
//! * `yields(defs, world, unit, target, budget)` — whether another explorer of the
//!   owner claims the unit's target (see claims below): leave it and pick another.
//! * `known_threat_count(world, player)` / `route_endangered(defs, world, unit)` — the number
//!   of remembered threats (cheap, to notice new ones) and whether the rest of the
//!   unit's path crosses the zone of a remembered enemy threat.
//! * `route_meets_army(defs, world, unit, budget)` — whether the next `ARMY_AHEAD`
//!   tiles of the unit's path run into the zone of an enemy army in sight (armies
//!   move: `behavior` checks this a few times a second and plans again around them).
//!
//! How it sweeps. An explorer covers the map the way a wall follower or a lawnmower
//! does: it walks along the edge of the land explored before (or the map's edge), a
//! sight radius away from it, keeping it on one side, its "hand" (left or right, drawn
//! for each unit with `roll`), so its sight disc just touches the last lane and no
//! strip is left between lanes. On open land that peels the unexplored area from its
//! rim inward in tight loops; at a coast, the map's edge or a dead end it turns along
//! the new edge. Small unexplored pockets it passes (behind a lake, in a corner, a gap
//! between two lanes) are finished at once instead of being fetched later by a long
//! walk back. Measured with `examples/explore_coverage.rs` (`scripts/explore_bench.sh`)
//! on the 8 land map kinds against the order before the lane sweeps (1 scout, Medium,
//! tuning seeds, 3 random streams): the share of the walk over land explored more than
//! 8 s before fell from 40 % to 21 %, tiles walked per 100 discovered from 8.7 to 6.9
//! (the greedy nearest-frontier script: 33 %, 8.1), and it finishes 2.6 minutes sooner,
//! with the 75 % mark 0.2 minute later and the 90 % mark 0.4 minute sooner; two and
//! three scouts gain about as much. The first minutes are its weak spot: it reaches
//! 50 % of the land about 10 % later, as it finishes the land around home first.
//!
//! The search is a Dijkstra (Dial's bucket queue; step cost 5 straight / 7 diagonal
//! times the mean terrain cost of the two tiles, as `pathfind`; no corner cutting;
//! tiles inside a known danger zone cost `DANGER_COST`× more) over the tiles the unit
//! can stand on in its own domain (the rules of `pathfind::passable` without
//! auto-embarking: land units over land, fords and bridges; ships over water;
//! aircraft anywhere), from the unit's tile (a land unit afloat starts from the
//! nearest land). It runs through explored land and on into the unexplored, and stops
//! `EXTRA_SIGHTS` sight radii (at least `MIN_EXTRA` tiles) of path beyond the first
//! candidate it meets, or after `MAX_CANDIDATES` candidates. Candidates are the
//! nearest unexplored tile reached in each `LATTICE`×`LATTICE` cell (so a pocket of a
//! few tiles is never missed), except tiles
//! * claimed by another explorer of the same player: within `CLAIM_SIGHTS` of its
//!   sight radius from the target it is heading to, when it is nearer to the tile
//!   (straight line) than this unit — the rest is left to it;
//! * within a sight radius of a target this unit failed to reach (`Request::avoid`);
//! * guarded: the best path to them goes through the zone of a known enemy building
//!   (a tower, fort or city) and out again, or they lie inside one farther than
//!   `SEE_FRACTION` of a sight radius from the last tile of the path outside it (from
//!   which the unit would see them).
//!
//! When no candidate is reached the search has covered every tile the unit can
//! reach: exploring is done (`complete` unless guarded or failed tiles were skipped;
//! tiles left to other explorers count as done).
//!
//! Each candidate is scored (all factors multiply):
//! * pocket: a candidate in a pocket (its 4-connected area of unexplored tiles of the
//!   unit's domain has at most `POCKET_AREA` sight radii squared of tiles: a corner, a
//!   cove, a gap between lanes; the area is searched from the candidate, and areas
//!   met before in the same pick are not searched again) keeps its score; every other
//!   candidate × `OPEN_FACTOR`, so a pocket in reach is finished before the unit moves
//!   on;
//! * wall following (not for pockets, which are finished wherever the explored land
//!   lies): `x` the distance from the candidate, across the way to it on the unit's
//!   hand side, to the first explored tile or the map's edge, in sight radii (unexplored
//!   water counts as open: the coast is a wall once seen). Nearer than `WALL_NEAR`:
//!   × `1 − OVERLAP_WEIGHT × (WALL_NEAR − x) / WALL_NEAR` (the lanes' sight discs would
//!   overlap); farther than `WALL_FAR`: × `1 − WALL_WEIGHT × min(1, (x − WALL_FAR) /
//!   WALL_SPAN)` (the lane would drift from the last one and leave a strip); in
//!   between × 1. Measured: the hand rule alone brought the 90 % mark a minute sooner
//!   but left the pockets (the revisits fell 4 points); the pockets alone cut the
//!   revisits by 13 points but slowed the sweep (the 75 % mark half a minute later);
//!   together they do both. A weaker overlap penalty left more strips, a stronger one
//!   more pockets; counting unexplored impassable tiles (water) as wall hugged the
//!   coasts and did worse;
//! * information gain, mildly: `1 − GAIN_WEIGHT + GAIN_WEIGHT × g`, `g` the share of
//!   the tiles (within the map) of a disc of the unit's sight radius around it that are
//!   still unexplored (strips along the map edge count as much as open country). A
//!   strong preference for wholly unknown areas left small pockets behind, which later
//!   cost long walks back over explored land;
//! * path distance: `1 / (1 + d / (DIST_SIGHTS × sight))` (closer wins);
//! * known land on the way: `1 / (1 + k / (KNOWN_SIGHTS × sight))`, `k` the part of
//!   the path over explored tiles beyond the unit's own sight radius (walking over
//!   discovered land again is the main waste, so it weighs most);
//! * heading: kept going roughly the way it was going (no zig-zag back across
//!   known land): `HEADING_MIN + (1 − HEADING_MIN) × ((1 + cos)/2)^1.5` of the turn;
//! * other explorers of the same player: × (1 − 0.9 e^{−(r/2s)²}) per target they
//!   are heading to, `r` its distance (scouts fan out instead of following);
//! * danger: × `DANGER_FACTOR` inside the zone of an enemy army in sight;
//! * territory: where the path leaves explored land in an enemy's territory,
//!   × 0.5 for units that suffer attrition there, × 0.8 for others.
//!
//! The cheap factors are computed for every candidate; the pocket, wall and gain
//! factors (each at most 1) only in decreasing order of the others while a candidate
//! can still reach `KEEP_FRACTION` of the best, which gives the same choice as scoring
//! every candidate. The best candidates at least one sight radius apart (up to `TOP`,
//! scoring at least `KEEP_FRACTION` of the best) are kept and one is drawn with weights
//! score^`DRAW_POWER` using `roll` (match seed, unit id, pick counter): the draw is
//! among near-equal options only, and the hand is drawn per unit, so two scouts or two
//! games take different routes while each sweeps without gaps. (Next to home the hand
//! rule leaves little choice: in one to five games in a hundred, two runs that differ
//! only in the draws explore nearly the same land in their first three minutes.)
//!
//! Measured and dropped (tuning seeds, against the rules above): pockets scored twice
//! (not three times) an open candidate's score (1.9 points more of a scout's walk over
//! known land, 5 more on the Islands map) or counted up to three sight radii squared
//! (no better); an enclosure bonus for candidates whose sight disc is mostly explored,
//! off the map or impassable (2 to 6 points less of the walk over known land, but no
//! less walking per tile discovered, and the 75 % mark 2 to 12 % later); walking to a
//! standing point a few tiles short of a sight radius from the target on its open side
//! instead of the look-ahead below, or a look-ahead of 8 tiles or 0.7 sight radii (1
//! to 2 points more over known land); for more varied first minutes, drawing among
//! options within half of the best for the first picks of an order (little gain), or
//! a random heading for the first pick (more varied on the tuning seeds, not on the
//! holdout seeds, and 2 points more of the walk over known land on the island maps);
//! counting only the unit's own domain (land for land units) in the information gain
//! (no difference).
//!
//! The target: a pocket tile is the target itself; any other is moved up to
//! `LOOK_AHEAD` tiles further along the line from the unit through it, to the end of
//! the unbroken run of tiles there that the search reached outside every danger zone
//! and that are unexplored and neither left to another explorer nor failed before
//! (the unit picks again once the target is seen; aiming a few tiles beyond the
//! nearest unexplored tile keeps the picks as rare as before at the same coverage).
//! The run is unbroken, so the way to the moved target is the way to the tile and a
//! few steps on, never a detour around a river or lake beyond it.
//!
//! The route is the search's own path to the chosen tile (it goes around known
//! danger zones), string-pulled into waypoints along clear, passable corridors that
//! do not cut into a danger zone the path avoided; a target inside a building's zone
//! is approached only to the last tile outside it. Movement follows the waypoints
//! (`movement::set_route`), so far targets never depend on an A* search budget.
//!
//! Home (when done): the reachable tile nearest to the center of the owner's
//! constructed city with the shortest path; a land unit whose owner can embark
//! and whose cities are all across water heads for the nearest city by straight
//! distance (movement ferries it; no route); otherwise the nearest reachable tile of
//! the owner's territory; otherwise nowhere (stay put).
//!
//! Determinism: the search is a pure function of the world, the unit and the request;
//! scratch buffers are thread-local and generation-stamped. Searches run sequentially
//! in slot order inside `behavior::update`, so picks of explorers in the same tick see
//! each other's targets; the per-tick caches are built from state the behavior pass
//! does not change (fog, enemy positions) or read live (other explorers' targets).

use crate::defs::{Defs, Domain, UnitStat};
use crate::entity::{Entity, Order};
use crate::ids::*;
use crate::map::Map;
use crate::systems::{combat, fog, movement, pathfind};
use crate::world::World;
use glam::{IVec2, Vec2};
use std::cell::RefCell;

/// A search starts only while this tick's explorer searches have done less work than
/// this (tiles settled plus scoring work), and settles at most what is left of it (at
/// least `MIN_SEARCH` tiles; a search cut short before it found anything is deferred).
/// The first search of a tick, and a forced one, run whole, so a map-wide search still
/// completes.
pub const TICK_NODES: usize = 20_000;
/// A search that is not the tick's first settles at least this many tiles (a usual
/// pick needs a few thousand).
pub const MIN_SEARCH: usize = 6_000;
/// The search stops this many sight radii of path beyond the first candidate (going
/// on to twice as far chose no better: the next lane starts next to the unit).
pub const EXTRA_SIGHTS: f32 = 1.0;
/// ... and never less than this many tiles beyond it.
pub const MIN_EXTRA: f32 = 12.0;
/// Candidates are the nearest unexplored tile of each cell of this size (tiles), so
/// a pocket of a few tiles is never missed.
pub const LATTICE: i32 = 3;
/// The search stops after this many candidates.
pub const MAX_CANDIDATES: usize = 900;
/// Kept candidates for the weighted draw.
pub const TOP: usize = 4;
/// Kept candidates score at least this fraction of the best: the draw is among
/// near-equal options only (drawing among all within half of the best walked 32 %
/// of the way over known land instead of 24 %: it left strips behind).
pub const KEEP_FRACTION: f32 = 0.85;
/// Heading factor of a candidate straight behind the unit (one straight ahead: 1).
pub const HEADING_MIN: f32 = 0.4;
/// Wall following (see the module docs), in sight radii from the candidate along the
/// unit's hand side: explored land (or the map's edge) nearer than `WALL_NEAR` costs up
/// to `OVERLAP_WEIGHT` of the score (the sight discs of the lanes would overlap), and
/// none within `WALL_FAR` costs up to `WALL_WEIGHT`, all of it beyond
/// `WALL_FAR + WALL_SPAN` (the lane would drift away from the land explored before
/// and leave a strip behind).
pub const WALL_NEAR: f32 = 0.6;
pub const WALL_FAR: f32 = 1.0;
pub const WALL_SPAN: f32 = 0.7;
pub const WALL_WEIGHT: f32 = 0.6;
pub const OVERLAP_WEIGHT: f32 = 0.3;
/// A pocket is a connected unexplored area of the unit's domain of at most this many
/// sight radii squared (tiles): finished before the unit moves on (pockets up to three
/// times as large were no better: the unit turned back for areas it would have swept
/// on its next lane anyway).
pub const POCKET_AREA: f32 = 1.0;
/// Score factor of a candidate outside every pocket (pockets score three times as
/// much; at twice as much one scout walked 1.9 points more of its way over known land
/// and 2 % more in all, and 5 points more on the Islands map).
pub const OPEN_FACTOR: f32 = 0.33;
/// A target that is not in a pocket is moved up to this many tiles further along the
/// way from the unit (an unexplored tile the search reached): the unit then picks again
/// every few tiles instead of every tile, at the same coverage.
pub const LOOK_AHEAD: f32 = 4.0;
/// The draw among kept candidates is weighted by score^DRAW_POWER.
pub const DRAW_POWER: i32 = 3;
/// Path distance halves a candidate's score at this many sight radii.
pub const DIST_SIGHTS: f32 = 4.0;
/// Path over explored land (beyond the unit's own sight) halves its score at this
/// many sight radii: crossing known land again is what exploring should avoid.
pub const KNOWN_SIGHTS: f32 = 0.5;
/// Extra tiles of safety around a threat's attack range.
pub const DANGER_MARGIN: f32 = 4.0;
/// Tiles of its way ahead an explorer checks for enemy armies in sight
/// (`route_meets_army`; about its sight radius: armies farther on are re-checked
/// as it gets nearer).
pub const ARMY_AHEAD: f32 = 12.0;
/// Score factor of a candidate inside the zone of an enemy army in sight.
pub const DANGER_FACTOR: f32 = 0.02;
/// Step-cost multiplier inside a danger zone (crossing one is worth a long detour).
pub const DANGER_COST: u32 = 32;
/// Tiles within this many of another explorer's sight radii from its target are its
/// own when it is nearer to them.
pub const CLAIM_SIGHTS: f32 = 1.5;
/// A tile inside a building's danger zone is a candidate only within this fraction of
/// a sight radius from the last tile of the path outside the zone (seen from there).
pub const SEE_FRACTION: f32 = 0.85;
/// An explorer leaves its target to another one heading near it only when that one is
/// nearer than this fraction of its own distance (`yields`).
pub const YIELD_RATIO: f32 = 0.7;
/// Failed targets remembered per explore order (`Request::avoid`).
pub const MAX_AVOID: usize = 6;
/// Weight of the information gain in a candidate's score (`1 − w + w × gain`): a mild
/// preference only. Weighting it strongly (the gain squared) sent explorers to the
/// deepest unknown first and left small pockets behind that later cost long walks back
/// over explored land: measured on 8 land map kinds × 4 seeds, one scout finished 11 %
/// later and walked 9 points more of its way over land explored before.
pub const GAIN_WEIGHT: f32 = 0.1;
/// Spacing (tiles) of the fog samples that estimate a candidate's information gain.
const GAIN_STEP: i32 = 2;
/// How far around a city its home tile may be (ships stop at the nearest water).
const HOME_RADIUS: i32 = 12;
/// Step costs (straight, diagonal ≈ 5√2) per unit of terrain cost.
const ORTHO: u32 = 5;
const DIAG: u32 = 7;
/// Bucket count of the circular bucket queue (> the largest step cost).
const BUCKETS: usize = 1024;
/// Cell size (tiles) of the grids that look up danger zones and claims.
const CELL: i32 = 16;
/// Route smoothing looks at most this many path tiles ahead of the current anchor.
const SMOOTH_LOOKAHEAD: usize = 64;
const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
/// The two straight neighbors (indices into `DIRS`) a diagonal step (`DIRS[4..]`) passes.
const CORNERS: [(usize, usize); 4] = [(0, 2), (0, 3), (1, 2), (1, 3)];
/// Zone flags of a tile: inside the zone of an enemy army in sight / of a building.
const ARMY: u8 = 1;
const FIXED: u8 = 2;
const NONE: u32 = u32::MAX;

/// What `pick` should look for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Request<'a> {
    /// The direction the unit was going (unit vector), if any.
    pub heading: Option<Vec2>,
    /// Targets the unit failed to reach: candidates within a sight radius are skipped.
    pub avoid: &'a [IVec2],
    /// Only plan the way home (`Pick::Done`).
    pub home_only: bool,
    /// Run the search whole even when the tick's budget is spent (a unit whose
    /// searches were deferred or cut short a few ticks in a row).
    pub force: bool,
}

/// Result of `pick`.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// Head for this unexplored tile along `route` (waypoints; empty when the unit
    /// already stands where it sees the tile from).
    Target { tile: IVec2, route: Vec<Vec2> },
    /// Nothing left to explore for this unit; return to `home` (None: stay put) along
    /// `route` (None: no route found by the search, let movement find a way).
    /// `complete`: nothing the unit could reach is left unexplored except tiles
    /// other explorers are heading to.
    Done { home: Option<IVec2>, route: Option<Vec<Vec2>>, complete: bool },
    /// The tick's search budget is spent: ask again next tick.
    Deferred,
}

/// Per-tick search budget (see `TICK_NODES`) and per-player caches.
#[derive(Default)]
pub struct Budget {
    /// Work done by this tick's searches (tiles settled plus scoring work).
    pub spent: usize,
    /// Searches run this tick.
    pub searches: usize,
    /// A search settled more than `TICK_NODES` tiles this tick (only one may).
    pub big: bool,
    /// Per player: the known danger zones and the units exploring (built on first use).
    zones: Vec<Option<Zones>>,
    explorers: Vec<Option<Vec<EntityId>>>,
}

impl Budget {
    pub fn new() -> Budget {
        Budget::default()
    }
    /// May another search run this tick?
    pub fn allows(&self) -> bool {
        self.searches == 0 || self.spent < TICK_NODES
    }
    /// Tiles the next search may settle (see `TICK_NODES`): the first search of a tick
    /// and a forced one run whole unless a big search already ran this tick.
    fn cap(&self, force: bool) -> usize {
        if (self.searches == 0 || force) && !self.big {
            usize::MAX
        } else {
            TICK_NODES.saturating_sub(self.spent).max(MIN_SEARCH)
        }
    }
    /// The player's known danger zones this tick (built on first use).
    fn ensure_zones(&mut self, defs: &Defs, world: &World, player: PlayerId) {
        let p = player as usize;
        if self.zones.len() <= p {
            self.zones.resize_with(p + 1, || None);
        }
        if self.zones[p].is_none() {
            let zones = Zones::new(world.map.w as i32, world.map.h as i32, &threats(defs, world, player));
            self.spent += zones.grid.items.len() * 4;
            self.zones[p] = Some(zones);
        }
    }
    /// The player's units with an explore order this tick (listed on first use; their
    /// targets are read live).
    fn ensure_explorers(&mut self, world: &World, player: PlayerId) {
        let p = player as usize;
        if self.explorers.len() <= p {
            self.explorers.resize_with(p + 1, || None);
        }
        if self.explorers[p].is_none() {
            let v = world
                .entities
                .iter()
                .filter(|e| e.owner == player && e.on_map() && matches!(e.unit.as_ref().map(|u| &u.order), Some(Order::Explore { .. })))
                .map(|e| e.id)
                .collect();
            self.explorers[p] = Some(v);
        }
    }
}

/// A known danger: keep out of the disc (`pos`, `radius`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threat {
    pub pos: Vec2,
    pub radius: f32,
    /// A building (tower, fort, city; it stays where it is), else an army in sight.
    pub fixed: bool,
}

/// splitmix64 finalizer.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Mixed into the match seed for a unit's hand (`roll(seed ^ HAND_SALT, unit, 0)`).
pub const HAND_SALT: u64 = 0x4841_4E44;

/// The random number in [0, 1) of a unit's `picks`-th explore choice.
pub fn roll(seed: u64, unit: EntityId, picks: u16) -> f32 {
    let h = mix(mix(seed ^ 0x6578_706C_6F72_6521) ^ ((unit.index as u64) << 32 | unit.generation as u64) ^ ((picks as u64) << 17));
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Remembered enemy buildings of `player` as (center, zone radius).
fn fixed_zones(defs: &Defs, world: &World, player: PlayerId) -> Vec<(Vec2, f32)> {
    let mut out = Vec::new();
    if world.fog.reveal_all {
        for e in world.entities.iter() {
            if !e.dead && e.owner != NEUTRAL && world.is_enemy(player, e.owner) && fog::is_threat_building(defs, e) {
                if let Some(t) = fog::threat_of(defs, world, e) {
                    out.push((t.pos, t.range + t.half + DANGER_MARGIN));
                }
            }
        }
    } else {
        for t in world.fog.threats(player) {
            if (t.owner as usize) < world.players.len() && world.is_enemy(player, t.owner) {
                out.push((t.pos, t.range + t.half + DANGER_MARGIN));
            }
        }
    }
    out
}

/// Dangers `player` knows of (see the module docs).
pub fn threats(defs: &Defs, world: &World, player: PlayerId) -> Vec<Threat> {
    if (player as usize) >= world.players.len() {
        return Vec::new();
    }
    let mut out: Vec<Threat> = fixed_zones(defs, world, player).into_iter().map(|(pos, radius)| Threat { pos, radius, fixed: true }).collect();
    for e in world.entities.iter() {
        let Some(ut) = e.unit_type() else { continue };
        if e.owner == NEUTRAL || !e.on_map() || !world.is_enemy(player, e.owner) {
            continue;
        }
        let ud = defs.unit(ut);
        if !ud.class.is_military() || ud.attack.is_none() || !fog::is_entity_visible(defs, world, player, e) {
            continue;
        }
        out.push(Threat { pos: e.pos, radius: combat::attack_range(defs, world, e) + ud.radius + DANGER_MARGIN, fixed: false });
    }
    out
}

/// Number of enemy buildings `player` remembers (grows when a new one is seen).
pub fn known_threat_count(world: &World, player: PlayerId) -> usize {
    world.fog.threats(player).len()
}

/// Does the rest of the unit's path cross the zone of an enemy building its owner
/// remembers (one it does not already stand in)? Sampled like the routes are built.
pub fn route_endangered(defs: &Defs, world: &World, unit: EntityId) -> bool {
    let Some(e) = world.entities.get(unit) else { return false };
    let Some(u) = e.unit.as_ref() else { return false };
    let zones: Vec<(Vec2, f32)> = fixed_zones(defs, world, e.owner).into_iter().filter(|(p, r)| e.pos.distance(*p) > *r).collect();
    if zones.is_empty() {
        return false;
    }
    let inside = |q: Vec2| {
        let c = Map::center(Map::tile_of(q));
        zones.iter().any(|(p, r)| c.distance_squared(*p) <= r * r)
    };
    let mut a = e.pos;
    for &b in u.path.iter().skip(u.path_idx) {
        if segment_any(a, b, inside) {
            return true;
        }
        a = b;
    }
    false
}

/// Do the next `ARMY_AHEAD` tiles of the unit's path run into the zone of an enemy army
/// its owner sees (one the unit does not stand in already: being hit re-plans that)?
/// Uses the tick's cached danger zones.
pub fn route_meets_army(defs: &Defs, world: &World, unit: EntityId, budget: &mut Budget) -> bool {
    let Some(e) = world.entities.get(unit) else { return false };
    let Some(u) = e.unit.as_ref() else { return false };
    budget.ensure_zones(defs, world, e.owner);
    let Some(zones) = budget.zones[e.owner as usize].as_ref() else { return false };
    if zones.is_empty() {
        return false;
    }
    let army = |q: Vec2| zones.at(Map::center(Map::tile_of(q))) & ARMY != 0;
    if army(e.pos) {
        return false;
    }
    let mut a = e.pos;
    let mut left = ARMY_AHEAD;
    for &b in u.path.iter().skip(u.path_idx) {
        let len = a.distance(b);
        let end = if len > left { a + (b - a) * (left / len) } else { b };
        budget.spent += (len.min(left) * 2.0) as usize;
        if segment_any(a, end, army) {
            return true;
        }
        left -= len;
        if left <= 0.0 {
            break;
        }
        a = b;
    }
    false
}

/// Does `f` hold at any sample (every half tile) of the segment a→b?
fn segment_any(a: Vec2, b: Vec2, mut f: impl FnMut(Vec2) -> bool) -> bool {
    let n = ((b - a).length() * 2.0).ceil().max(1.0) as i32;
    (0..=n).any(|k| f(a + (b - a) * (k as f32 / n as f32)))
}

/// Discs bucketed by the `CELL`-tile cells they overlap (each cell lists the discs
/// that may contain a point of it), in a compact row layout.
#[derive(Default)]
struct DiscGrid {
    cw: i32,
    ch: i32,
    /// Cell `c` lists `items[heads[c]..heads[c + 1]]`.
    heads: Vec<u32>,
    items: Vec<u32>,
}

impl DiscGrid {
    fn new(w: i32, h: i32, discs: impl Iterator<Item = (Vec2, f32)> + Clone) -> DiscGrid {
        let cw = ((w + CELL - 1) / CELL).max(1);
        let ch = ((h + CELL - 1) / CELL).max(1);
        let range = |p: Vec2, r: f32| {
            let lo = ((p - Vec2::splat(r + 1.0)) / CELL as f32).floor();
            let hi = ((p + Vec2::splat(r + 1.0)) / CELL as f32).floor();
            ((lo.x as i32).clamp(0, cw - 1), (hi.x as i32).clamp(0, cw - 1), (lo.y as i32).clamp(0, ch - 1), (hi.y as i32).clamp(0, ch - 1))
        };
        let mut heads = vec![0u32; (cw * ch) as usize + 1];
        for (p, r) in discs.clone() {
            let (x0, x1, y0, y1) = range(p, r);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    heads[(y * cw + x) as usize + 1] += 1;
                }
            }
        }
        for c in 0..(cw * ch) as usize {
            heads[c + 1] += heads[c];
        }
        let mut fill = heads.clone();
        let mut items = vec![0u32; *heads.last().unwrap() as usize];
        for (k, (p, r)) in discs.enumerate() {
            let (x0, x1, y0, y1) = range(p, r);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let c = (y * cw + x) as usize;
                    items[fill[c] as usize] = k as u32;
                    fill[c] += 1;
                }
            }
        }
        DiscGrid { cw, ch, heads, items }
    }
    /// Indices of the discs that may contain `p` (a point within the map).
    #[inline]
    fn near(&self, p: Vec2) -> &[u32] {
        if self.items.is_empty() {
            return &[];
        }
        // `as` truncates toward zero, which is floor for the map's non-negative coordinates
        let cx = ((p.x.max(0.0) as i32) / CELL).min(self.cw - 1);
        let cy = ((p.y.max(0.0) as i32) / CELL).min(self.ch - 1);
        let c = (cy * self.cw + cx) as usize;
        &self.items[self.heads[c] as usize..self.heads[c + 1] as usize]
    }
}

/// Known danger zones, looked up per tile.
#[derive(Default)]
struct Zones {
    /// (center, radius², flag)
    discs: Vec<(Vec2, f32, u8)>,
    grid: DiscGrid,
}

impl Zones {
    fn new(w: i32, h: i32, threats: &[Threat]) -> Zones {
        let discs: Vec<(Vec2, f32, u8)> = threats.iter().map(|t| (t.pos, t.radius.max(0.0).powi(2), if t.fixed { FIXED } else { ARMY })).collect();
        let grid = DiscGrid::new(w, h, threats.iter().map(|t| (t.pos, t.radius.max(0.0))));
        Zones { discs, grid }
    }
    fn is_empty(&self) -> bool {
        self.discs.is_empty()
    }
    /// Zone flags at a point (a tile's center: the tile is inside when it is).
    #[inline]
    fn at(&self, p: Vec2) -> u8 {
        let mut f = 0;
        for &k in self.grid.near(p) {
            let (q, r2, flag) = self.discs[k as usize];
            if p.distance_squared(q) <= r2 {
                f |= flag;
                if f == ARMY | FIXED {
                    break;
                }
            }
        }
        f
    }
}

/// Per-tile search state (one record per tile keeps a search's memory traffic local).
#[derive(Clone, Copy)]
struct Node {
    /// `== gen`: the tile was touched by this search (every other field is current;
    /// `dist` is `u32::MAX` until a path reaches it).
    stamp: u32,
    dist: u32,
    /// Previous tile on the best path (`NONE` at the start).
    parent: u32,
    /// Last explored tile on the best path (`NONE`: none yet).
    entry: u32,
    /// Path cost (without the danger surcharge) spent on explored tiles.
    known: u32,
    /// Last tile of the best path outside every building's zone (`NONE`: none yet).
    safe: u32,
    /// Terrain cost of standing on the tile in eighths (0: the unit cannot stand there).
    cost: u16,
    /// Zone flags (`ARMY`, `FIXED`) of the tile.
    zone: u8,
    /// `CLOSED` (settled), `CROSSED` (the best path went into a building's zone from
    /// outside and out again).
    flags: u8,
}

const CLOSED: u8 = 1;
const CROSSED: u8 = 2;

impl Node {
    #[inline]
    fn closed(&self, gen: u32) -> bool {
        self.stamp == gen && self.flags & CLOSED != 0
    }
}

impl Default for Node {
    fn default() -> Node {
        Node { stamp: 0, dist: u32::MAX, parent: NONE, entry: NONE, known: 0, safe: NONE, cost: 0, zone: 0, flags: 0 }
    }
}

/// Bring a tile into this search (once): its terrain cost in eighths (returned; 0:
/// impassable) and zone flags, no path yet.
#[inline]
fn touch(s: &mut Scratch, map: &Map, domain: Domain, zones: &Zones, i: usize) -> u16 {
    let gen = s.gen;
    let nd = &mut s.n[i];
    if nd.stamp != gen {
        let w = map.w as i32;
        let t = IVec2::new(i as i32 % w, i as i32 / w);
        let cost = cost_of(map, domain, t.x, t.y).map_or(0, |c| ((c * 8.0 + 0.5) as u16).max(1));
        let zone = if cost > 0 && !zones.is_empty() { zones.at(Map::center(t)) } else { 0 };
        *nd = Node { stamp: gen, cost, zone, ..Node::default() };
    }
    nd.cost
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
    static MARKS: RefCell<Marks> = RefCell::new(Marks::default());
}

/// Per-search marks beside `Scratch` (generation-stamped, so no clearing): the cells
/// that have a candidate, and the unexplored components met (`Marks::pocket`).
#[derive(Default)]
struct Marks {
    gen: u32,
    /// Per `LATTICE` cell: `gen` once it has a candidate.
    cells: Vec<u32>,
    /// Per tile: `gen` once a component search reached it, and that component.
    stamp: Vec<u32>,
    label: Vec<u32>,
    /// Per component: whether it is a pocket (it ended within the size cap).
    small: Vec<bool>,
    queue: Vec<u32>,
}

impl Marks {
    fn begin(&mut self, w: i32, h: i32) {
        let n = (w * h) as usize;
        let cells = (((w + LATTICE - 1) / LATTICE) * ((h + LATTICE - 1) / LATTICE)) as usize;
        if self.stamp.len() != n || self.cells.len() != cells {
            self.stamp = vec![0; n];
            self.label = vec![0; n];
            self.cells = vec![0; cells];
            self.gen = 0;
        }
        self.gen = self.gen.wrapping_add(1);
        if self.gen == 0 {
            self.stamp.fill(0);
            self.cells.fill(0);
            self.gen = 1;
        }
        self.small.clear();
    }
    /// Is (x, y) the first tile of its `LATTICE` cell asked about in this search?
    fn first_in_cell(&mut self, w: i32, x: i32, y: i32) -> bool {
        let c = ((y / LATTICE) * ((w + LATTICE - 1) / LATTICE) + x / LATTICE) as usize;
        let fresh = self.cells[c] != self.gen;
        self.cells[c] = self.gen;
        fresh
    }
    /// Is the 4-connected component of `open` tiles holding `start` (an open tile) a
    /// pocket of at most `cap` tiles? Components met before in this search are reused;
    /// `work` counts the tiles visited.
    fn pocket(&mut self, w: i32, h: i32, start: usize, cap: usize, open: &impl Fn(i32, i32) -> bool, work: &mut usize) -> bool {
        if self.stamp[start] == self.gen {
            return self.small[self.label[start] as usize];
        }
        let id = self.small.len() as u32;
        self.small.push(false);
        self.queue.clear();
        self.queue.push(start as u32);
        self.stamp[start] = self.gen;
        self.label[start] = id;
        let (mut head, mut big) = (0, false);
        while head < self.queue.len() {
            if head >= cap {
                big = true;
                break;
            }
            let i = self.queue[head] as i32;
            head += 1;
            let (x, y) = (i % w, i / w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h || !open(nx, ny) {
                    continue;
                }
                let ni = (ny * w + nx) as usize;
                if self.stamp[ni] == self.gen {
                    // a component searched before that touches this one did not end: it
                    // was cut off at the cap, and this is the same big area
                    big |= self.label[ni] != id;
                    continue;
                }
                self.stamp[ni] = self.gen;
                self.label[ni] = id;
                self.queue.push(ni as u32);
            }
            if big {
                break;
            }
        }
        *work += head;
        self.small[id as usize] = !big;
        !big
    }
}

#[derive(Clone, Copy)]
struct Cand {
    idx: u32,
    dist: u32,
    entry: u32,
}

/// Terrain cost of entering/standing on a tile for the search (`pathfind::tile_cost`
/// without auto-embarking), or None when the unit cannot stand there.
#[inline]
fn cost_of(map: &Map, domain: Domain, x: i32, y: i32) -> Option<f32> {
    pathfind::tile_cost(map, domain, false, x, y)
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

#[inline]
fn sight_of(defs: &Defs, world: &World, e: &Entity) -> f32 {
    world.unit_stat(defs, e, UnitStat::Sight).clamp(4.0, 24.0)
}

/// One explore decision for `unit` (see the module docs).
pub fn pick(defs: &Defs, world: &World, unit: EntityId, req: &Request, budget: &mut Budget) -> Pick {
    let Some(e) = world.entities.get(unit).filter(|e| e.on_map()) else { return Pick::Done { home: None, route: None, complete: true } };
    if !budget.allows() {
        return Pick::Deferred;
    }
    let cap = budget.cap(req.force);
    budget.ensure_zones(defs, world, e.owner);
    budget.ensure_explorers(world, e.owner);
    let zones = budget.zones[e.owner as usize].as_ref().expect("ensured");
    let explorers = budget.explorers[e.owner as usize].as_deref().expect("ensured");
    let (pick, work) = search(defs, world, e, req, zones, explorers, cap);
    budget.spent += work;
    budget.searches += 1;
    budget.big |= work > TICK_NODES;
    pick
}

/// Should `unit` leave its target `target` to another explorer of its owner heading
/// near it (within that one's claim radius, see the module docs) that is clearly
/// nearer to it (`YIELD_RATIO` of the unit's distance: no back and forth between two
/// explorers about as near)?
pub fn yields(defs: &Defs, world: &World, unit: EntityId, target: IVec2, budget: &mut Budget) -> bool {
    let Some(e) = world.entities.get(unit) else { return false };
    budget.ensure_explorers(world, e.owner);
    let explorers = budget.explorers[e.owner as usize].as_deref().unwrap_or(&[]);
    budget.spent += explorers.len() / 16;
    let p = Map::center(target);
    let mine = p.distance_squared(e.pos) * YIELD_RATIO * YIELD_RATIO;
    explorers.iter().filter(|&&id| id != unit).any(|&id| {
        let Some(o) = world.entities.get(id).filter(|o| o.on_map()) else { return false };
        match o.unit.as_ref().map(|u| &u.order) {
            Some(Order::Explore { target: Some(t), returning: false, .. }) => {
                let claim = CLAIM_SIGHTS * sight_of(defs, world, o);
                p.distance_squared(Map::center(*t)) <= claim * claim && p.distance_squared(o.pos) < mine
            }
            _ => false,
        }
    })
}

/// Another explorer of the same player and its target.
struct Other {
    target: Vec2,
    pos: Vec2,
    claim: f32,
}

fn search(defs: &Defs, world: &World, e: &Entity, req: &Request, zones: &Zones, explorers: &[EntityId], cap: usize) -> (Pick, usize) {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    if w == 0 || h == 0 {
        return (Pick::Done { home: None, route: None, complete: true }, 0);
    }
    let owner = e.owner;
    let domain = domain_of(defs, e);
    let here = Map::tile_of(e.pos);
    let start = if cost_of(map, domain, here.x, here.y).is_some() {
        here
    } else {
        // e.g. a land unit afloat on a transport: start from the nearest land
        match pathfind::nearest_passable(map, domain, false, e.pos, 32, None) {
            Some(t) => t,
            None => return (Pick::Done { home: None, route: None, complete: true }, 0),
        }
    };
    let vis: Option<&[u8]> = if world.fog.reveal_all { None } else { world.fog.vis.get(owner as usize).map(|v| v.as_slice()) };
    let (Some(vis), false) = (vis, req.home_only) else {
        // the whole map is in view (or no fog for this owner), or only the way home
        // is asked for: settle what the unit can reach (up to the tiles next to its
        // nearest city) and pick its home
        let near_city: Vec<(Vec2, f32)> = world.cities(defs, owner).filter(|c| c.is_constructed()).map(|c| (c.pos, city_reach(defs, c))).collect();
        return SCRATCH.with(|cell| {
            let mut s = cell.borrow_mut();
            let s = &mut *s;
            let (mut n, mut capped) = (0usize, false);
            let work = flood(map, domain, s, start, |_| true, zones, &mut |_, idx| {
                let p = Map::center(IVec2::new(idx as i32 % w, idx as i32 / w));
                if near_city.iter().any(|(c, r)| p.distance_squared(*c) <= r * r) {
                    return Flow::Stop; // next to the nearest city by path: home is found
                }
                n += 1;
                if n > cap {
                    capped = true;
                    return Flow::Stop;
                }
                Flow::Go
            });
            if capped {
                return (Pick::Deferred, work);
            }
            let (home, route) = home_route(defs, world, e, s, start, zones);
            (Pick::Done { home, route, complete: true }, work)
        });
    };
    let unexplored = |i: usize| vis[i] == fog::UNEXPLORED;
    let sight = sight_of(defs, world, e);
    let extra = ((EXTRA_SIGHTS * sight).max(MIN_EXTRA) * ORTHO as f32) as u32;
    // the targets of the owner's other explorers (live: picks earlier in this tick count)
    let others: Vec<Other> = explorers
        .iter()
        .filter(|&&id| id != e.id)
        .filter_map(|&id| {
            let o = world.entities.get(id).filter(|o| o.on_map())?;
            match o.unit.as_ref().map(|u| &u.order) {
                Some(Order::Explore { target: Some(t), returning: false, .. }) => {
                    Some(Other { target: Map::center(*t), pos: o.pos, claim: CLAIM_SIGHTS * sight_of(defs, world, o) })
                }
                _ => None,
            }
        })
        .collect();
    let claims = DiscGrid::new(w, h, others.iter().map(|o| (o.target, o.claim)));
    let claimed = |p: Vec2| {
        let mine = p.distance_squared(e.pos);
        claims.near(p).iter().any(|&k| {
            let o = &others[k as usize];
            p.distance_squared(o.target) <= o.claim * o.claim && p.distance_squared(o.pos) < mine
        })
    };
    let avoided = |p: Vec2| req.avoid.iter().any(|a| Map::center(*a).distance_squared(p) <= sight * sight);
    let see2 = (SEE_FRACTION * sight).powi(2);

    let mut marks = MARKS.with(|m| std::mem::take(&mut *m.borrow_mut()));
    marks.begin(w, h);
    let out = SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        let s = &mut *s;
        let mut cands: Vec<Cand> = Vec::new();
        let mut nearest: Option<Cand> = None;
        let mut limit = u32::MAX;
        let (mut guarded_left, mut failed_left) = (false, false);
        let (mut n, mut capped) = (0usize, false);
        let mut settled = flood(map, domain, s, start, |i| !unexplored(i), zones, &mut |s, idx| {
            let nd = &s.n[idx as usize];
            if nd.dist > limit {
                return Flow::Stop;
            }
            n += 1;
            if n > cap {
                // out of this tick's budget: use what was found, or try again next tick
                capped = nearest.is_none();
                return Flow::Stop;
            }
            if !unexplored(idx as usize) {
                return Flow::Go;
            }
            let p = Map::center(IVec2::new(idx as i32 % w, idx as i32 / w));
            if avoided(p) {
                failed_left = true;
                return Flow::Go;
            }
            let guarded = nd.flags & CROSSED != 0
                || (nd.zone & FIXED != 0
                    && (nd.safe == NONE || Map::center(IVec2::new(nd.safe as i32 % w, nd.safe as i32 / w)).distance_squared(p) > see2));
            if guarded {
                guarded_left = true;
                return Flow::Go;
            }
            if claimed(p) {
                return Flow::Go; // another explorer is nearer and heading there
            }
            let c = Cand { idx, dist: nd.dist, entry: nd.entry };
            if nearest.is_none() {
                nearest = Some(c);
                limit = nd.dist.saturating_add(extra);
            }
            // the nearest unexplored tile of each cell (the first settled there)
            if marks.first_in_cell(w, idx as i32 % w, idx as i32 / w) {
                cands.push(c);
                if cands.len() >= MAX_CANDIDATES {
                    return Flow::Stop;
                }
            }
            Flow::Go
        });
        if capped {
            return (Pick::Deferred, settled);
        }
        if nearest.is_none() {
            // every tile the unit can reach is explored, left to others, guarded or failed
            let (home, route) = home_route(defs, world, e, s, start, zones);
            let work = settled + route.as_ref().map_or(0, |r| r.len() * 8);
            return (Pick::Done { home, route, complete: !guarded_left && !failed_left }, work);
        }
        settled += cands.len() * others.len() / 16;
        let (mut target, pocket, work) = choose(defs, world, e, s, &mut marks, &cands, &others, vis, sight, req.heading);
        settled += work;
        if !pocket {
            target = look_ahead(s, w, h, e.pos, target, |i| {
                let p = Map::center(IVec2::new(i as i32 % w, i as i32 / w));
                unexplored(i) && !avoided(p) && !claimed(p)
            });
        }
        // a tile inside a building's zone is only approached to the last tile outside it
        let nd = &s.n[target as usize];
        let goal = if nd.zone & FIXED != 0 && nd.safe != NONE { nd.safe } else { target };
        let route = route_to(map, domain, s, zones, e.pos, start, goal);
        settled += route.len() * 8;
        (Pick::Target { tile: IVec2::new(target as i32 % w, target as i32 / w), route }, settled)
    });
    MARKS.with(|m| *m.borrow_mut() = marks);
    out
}

/// The target moved up to `LOOK_AHEAD` tiles further along the line from the unit (at
/// `from`) through it: to the end of the unbroken run of tiles on that line, starting
/// next to the target, that the search reached by a path outside every danger zone and
/// that `fit` (unexplored, not left to others, not failed before); `target` itself when
/// the next tile does not. The run is unbroken, so the path to the moved target is the
/// path to the target and a few steps on: never a detour around a river or a lake
/// that a tile beyond it would have been reached by.
fn look_ahead(s: &Scratch, w: i32, h: i32, from: Vec2, target: u32, fits: impl Fn(usize) -> bool) -> u32 {
    let c = Map::center(IVec2::new(target as i32 % w, target as i32 / w));
    let dir = (c - from).normalize_or_zero();
    let mut out = target;
    let mut k = 1.0;
    while k <= LOOK_AHEAD {
        let q = Map::tile_of(c + dir * k);
        if q.x < 0 || q.y < 0 || q.x >= w || q.y >= h {
            break;
        }
        let i = (q.y * w + q.x) as usize;
        let nd = &s.n[i];
        if !(nd.closed(s.gen) && nd.zone == 0 && nd.flags & CROSSED == 0 && fits(i)) {
            break;
        }
        out = i as u32;
        k += 1.0;
    }
    out
}

enum Flow {
    Go,
    Stop,
}

/// Dijkstra over passable tiles from `start` (see the module docs). `explored(i)`
/// tells whether tile `i` counts as explored (for `entry`/`known`); `visit(scratch, idx)`
/// is called once per settled tile in distance order and may stop the search.
/// Returns the number of settled tiles.
fn flood(
    map: &Map,
    domain: Domain,
    s: &mut Scratch,
    start: IVec2,
    explored: impl Fn(usize) -> bool,
    zones: &Zones,
    visit: &mut dyn FnMut(&Scratch, u32) -> Flow,
) -> usize {
    let (w, h) = (map.w as i32, map.h as i32);
    let n = (w * h) as usize;
    s.begin(n);
    let wi = w as isize;
    let offs: [isize; 8] = [1, -1, wi, -wi, wi + 1, -wi + 1, wi - 1, -wi - 1]; // as DIRS
    let si = (start.y * w + start.x) as usize;
    touch(s, map, domain, zones, si);
    {
        let nd = &mut s.n[si];
        nd.dist = 0;
        nd.entry = if explored(si) { si as u32 } else { NONE };
        nd.safe = if nd.zone & FIXED == 0 { si as u32 } else { NONE };
    }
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
        if s.n[ci].flags & CLOSED != 0 || s.n[ci].dist != cur {
            continue; // settled already, or a stale entry
        }
        s.n[ci].flags |= CLOSED;
        settled += 1;
        if let Flow::Stop = visit(s, ci as u32) {
            break;
        }
        let c = s.n[ci];
        let (cx, cy) = (ci as i32 % w, ci as i32 / w);
        let mut costs = [0u16; 8];
        if cx > 0 && cy > 0 && cx < w - 1 && cy < h - 1 {
            for k in 0..8 {
                costs[k] = touch(s, map, domain, zones, (ci as isize + offs[k]) as usize);
            }
        } else {
            for (k, &(dx, dy)) in DIRS.iter().enumerate() {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                    costs[k] = touch(s, map, domain, zones, (ny * w + nx) as usize);
                }
            }
        }
        let ccost = c.cost.max(8) as u32;
        let here_explored = explored(ci);
        for k in 0..8 {
            let ncost = costs[k] as u32;
            if ncost == 0 {
                continue;
            }
            let diag = k >= 4;
            if diag {
                let (ox, oy) = CORNERS[k - 4];
                if costs[ox] == 0 || costs[oy] == 0 {
                    continue; // no corner cutting (as pathfind)
                }
            }
            let ni = (ci as isize + offs[k]) as usize;
            if s.n[ni].flags & CLOSED != 0 {
                continue;
            }
            let nz = s.n[ni].zone;
            // straight/diagonal unit cost times the mean terrain cost (eighths), rounded
            let base = (((if diag { DIAG } else { ORTHO }) * (ccost + ncost) + 8) / 16).max(1);
            let step = if nz != 0 { base * DANGER_COST } else { base }.min(BUCKETS as u32 - 1);
            let nd_ = cur + step;
            let nd = &mut s.n[ni];
            if nd_ < nd.dist {
                nd.dist = nd_;
                nd.parent = ci as u32;
                nd.entry = if here_explored { ci as u32 } else { c.entry };
                nd.known = c.known + if explored(ni) { base } else { 0 };
                let crossed = if nz & FIXED == 0 {
                    nd.safe = ni as u32;
                    // left a building's zone it had entered from outside
                    c.flags & CROSSED != 0 || (c.zone & FIXED != 0 && c.safe != NONE)
                } else {
                    nd.safe = c.safe;
                    c.flags & CROSSED != 0
                };
                nd.flags = if crossed { CROSSED } else { 0 };
                s.buckets[nd_ as usize % BUCKETS].push(ni as u32);
                pending += 1;
            }
        }
    }
    settled
}

/// The search's path from `start` to `goal` as waypoints for movement (see the module
/// docs): string-pulled along clear corridors no costlier than the path tiles they
/// replace, never cutting into a danger zone the path itself kept out of. `from` is
/// the unit's position (on `start`, or afloat next to it).
fn route_to(map: &Map, domain: Domain, s: &Scratch, zones: &Zones, from: Vec2, start: IVec2, goal: u32) -> Vec<Vec2> {
    let w = map.w as i32;
    let si = (start.y * w + start.x) as u32;
    let tile = |i: u32| IVec2::new(i as i32 % w, i as i32 / w);
    let mut tiles: Vec<u32> = Vec::new();
    let mut c = goal;
    while tiles.len() <= s.n.len() {
        tiles.push(c);
        if c == si || s.n[c as usize].parent == NONE {
            break;
        }
        c = s.n[c as usize].parent;
    }
    tiles.reverse();
    let mut out = Vec::new();
    let mut anchor_pos = from;
    if Map::tile_of(from) != start {
        anchor_pos = Map::center(start);
        out.push(anchor_pos);
    }
    let n = tiles.len();
    if n <= 1 {
        return out;
    }
    let costs: Vec<f32> = tiles.iter().map(|&i| cost_of(map, domain, tile(i).x, tile(i).y).unwrap_or(1.0)).collect();
    let danger: Vec<bool> = tiles.iter().map(|&i| s.n[i as usize].zone != 0).collect();
    let safe_seg = |a: Vec2, b: Vec2| zones.is_empty() || !segment_any(a, b, |q| zones.at(Map::center(Map::tile_of(q))) != 0);
    let mut anchor = 0usize;
    while anchor < n - 1 {
        let last = (anchor + SMOOTH_LOOKAHEAD).min(n - 1);
        // running max of the path costs and running "the path is in danger here"
        let mut pmax = Vec::with_capacity(last - anchor + 1);
        let mut pdan = Vec::with_capacity(last - anchor + 1);
        let (mut m, mut d) = (costs[anchor], danger[anchor]);
        for k in anchor..=last {
            m = m.max(costs[k]);
            d |= danger[k];
            pmax.push(m);
            pdan.push(d);
        }
        let clear = |k: usize| {
            let b = Map::center(tile(tiles[k]));
            pathfind::line_clear(map, domain, false, anchor_pos, b, pmax[k - anchor]) && (pdan[k - anchor] || safe_seg(anchor_pos, b))
        };
        let mut lo = anchor + 1; // the next path tile is always reachable
        let mut hi = last + 1;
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
        anchor_pos = Map::center(tile(tiles[lo]));
        out.push(anchor_pos);
    }
    out
}

/// Score the candidates and draw one (see the module docs). Returns the tile index,
/// whether it lies in a pocket, and the scoring work (for the tick budget).
#[allow(clippy::too_many_arguments)]
fn choose(
    defs: &Defs,
    world: &World,
    e: &Entity,
    s: &Scratch,
    marks: &mut Marks,
    cands: &[Cand],
    others: &[Other],
    vis: &[u8],
    sight: f32,
    heading: Option<Vec2>,
) -> (u32, bool, usize) {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    let domain = domain_of(defs, e);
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
    let attrition = suffers_attrition(defs, e);
    // the side the unit keeps explored land on: its own for the whole order
    let hand = if roll(world.setup.seed ^ HAND_SALT, e.id, 0) < 0.5 { 1.0 } else { -1.0 };
    let wall_reach = (WALL_FAR + WALL_SPAN) * sight;
    let pocket_cap = (POCKET_AREA * sight * sight) as usize;
    let open = |x: i32, y: i32| vis[(y * w + x) as usize] == fog::UNEXPLORED && cost_of(map, domain, x, y).is_some();
    let mut work = 0usize;
    // every factor but the information gain, the pocket and the wall (cheap), whose
    // factors are at most 1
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
            u *= HEADING_MIN + (1.0 - HEADING_MIN) * k * k.sqrt();
        }
        for o in others {
            let q = p.distance(o.target) / (2.0 * sight);
            if q < 4.0 {
                u *= 1.0 - 0.9 * (-q * q).exp();
            }
        }
        if s.n[c.idx as usize].zone & ARMY != 0 {
            u *= DANGER_FACTOR;
        }
        if c.entry != NONE {
            let t = IVec2::new(c.entry as i32 % w, c.entry as i32 / w);
            let o = world.territory.get(t);
            if o != NEUTRAL && (o as usize) < world.players.len() && world.is_enemy(e.owner, o) {
                u *= if attrition { 0.5 } else { 0.8 };
            }
        }
        bound.push((u, c.idx));
    }
    // exact scores in decreasing order of the bound, until no remaining candidate could
    // reach `KEEP_FRACTION` of the best: the kept set is exactly the one scoring every
    // candidate would give
    bound.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut scored: Vec<(f32, u32, bool)> = Vec::new();
    let mut top = 0.0f32;
    for &(ub, idx) in &bound {
        if ub < top * KEEP_FRACTION {
            break;
        }
        let (cx, cy) = (idx as i32 % w, idx as i32 / w);
        let p = Map::center(IVec2::new(cx, cy));
        // a pocket: finished now, wherever the explored land lies
        let pocket = marks.pocket(w, h, idx as usize, pocket_cap, &open, &mut work);
        let mut u = ub;
        if !pocket {
            u *= OPEN_FACTOR;
            // wall following: explored land (or the map's edge) about a sight radius
            // away on the unit's hand side of the way to the candidate
            let dir = (p - e.pos).normalize_or_zero();
            if dir != Vec2::ZERO {
                let side = Vec2::new(-dir.y, dir.x) * hand;
                let mut x = f32::INFINITY;
                let mut k = 1.0;
                while k <= wall_reach {
                    let q = Map::tile_of(p + side * k);
                    work += 1;
                    if q.x < 0 || q.y < 0 || q.x >= w || q.y >= h || vis[(q.y * w + q.x) as usize] != fog::UNEXPLORED {
                        x = k;
                        break;
                    }
                    k += 1.0;
                }
                let x = x / sight;
                if x < WALL_NEAR {
                    u *= 1.0 - OVERLAP_WEIGHT * (WALL_NEAR - x) / WALL_NEAR;
                } else if x > WALL_FAR {
                    u *= 1.0 - WALL_WEIGHT * ((x - WALL_FAR) / WALL_SPAN).min(1.0);
                }
            }
        }
        if u < top * KEEP_FRACTION {
            continue; // the gain factor (at most 1) cannot bring it back
        }
        let (mut unknown, mut inside) = (0u32, 0u32);
        for &(dx, dy) in &offs {
            let (x, y) = (cx + dx, cy + dy);
            if x >= 0 && y >= 0 && x < w && y < h {
                inside += 1;
                unknown += (vis[(y * w + x) as usize] == fog::UNEXPLORED) as u32;
            }
        }
        work += offs.len() / 8;
        // the share of the disc's tiles within the map: the edge of the map is not
        // "known land", so strips along it are worth as much as open country (left
        // for later they cost a long walk back)
        let gain = unknown as f32 / inside.max(1) as f32;
        let u = u * (1.0 - GAIN_WEIGHT + GAIN_WEIGHT * gain);
        top = top.max(u);
        scored.push((u, idx, pocket));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let best = scored.first().map_or(0.0, |x| x.0);
    let mut keep: Vec<(f32, u32, bool)> = Vec::with_capacity(TOP);
    for &(u, idx, pocket) in &scored {
        if keep.len() >= TOP || u < best * KEEP_FRACTION {
            break;
        }
        let p = Map::center(IVec2::new(idx as i32 % w, idx as i32 / w));
        if keep.iter().all(|&(_, k, _)| Map::center(IVec2::new(k as i32 % w, k as i32 / w)).distance(p) >= sight) {
            keep.push((u, idx, pocket));
        }
    }
    let Some(&first) = keep.first() else { return (cands[0].idx, false, work) };
    let picks = match e.unit.as_ref().map(|u| &u.order) {
        Some(Order::Explore { picks, .. }) => *picks,
        _ => 0,
    };
    let sum: f32 = keep.iter().map(|k| k.0.powi(DRAW_POWER)).sum();
    if sum.is_nan() || sum <= 0.0 {
        return (first.1, first.2, work);
    }
    let mut x = roll(world.setup.seed, e.id, picks) * sum;
    for &(u, idx, pocket) in &keep {
        x -= u.powi(DRAW_POWER);
        if x < 0.0 {
            return (idx, pocket, work);
        }
    }
    let last = keep.last().copied().unwrap_or(first);
    (last.1, last.2, work)
}

/// How close to a city's center a tile counts as next to it (its footprint's half
/// diagonal plus a tile).
fn city_reach(defs: &Defs, c: &Entity) -> f32 {
    let fp = c.building_type().map_or((4, 4), |bt| defs.building(bt).footprint);
    (fp.0.max(fp.1) as f32 * 0.5) * std::f32::consts::SQRT_2 + 1.0
}

/// Home and the way there for a unit that finished exploring (see the module docs),
/// using the completed search in `s` (every reachable tile settled).
fn home_route(defs: &Defs, world: &World, e: &Entity, s: &Scratch, start: IVec2, zones: &Zones) -> (Option<IVec2>, Option<Vec<Vec2>>) {
    let Some(t) = home(defs, world, e, s) else { return (None, None) };
    let w = world.map.w as i32;
    let i = (t.y * w + t.x) as usize;
    if s.n.get(i).is_some_and(|n| n.closed(s.gen)) {
        let route = route_to(&world.map, domain_of(defs, e), s, zones, e.pos, start, i as u32);
        (Some(t), Some(route))
    } else {
        (Some(t), None)
    }
}

/// Where a unit that finished exploring returns to (see the module docs), using
/// the completed search in `s` (every reachable tile settled).
fn home(defs: &Defs, world: &World, e: &Entity, s: &Scratch) -> Option<IVec2> {
    let map = &world.map;
    let (w, h) = (map.w as i32, map.h as i32);
    let gen = s.gen;
    let reached = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && s.n[(y * w + x) as usize].closed(gen);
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
        if s.n[i].closed(gen) && world.territory.owner.get(i) == Some(&e.owner) {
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

    /// Review finding: the look-ahead took the farthest tile on the line that the search
    /// had reached, also one across a river reached around its end, so the unit walked
    /// the detour for a target a few tiles past the bank.
    #[test]
    fn look_ahead_never_jumps_across_water() {
        let mut map = Map::new(40, 40);
        // a river two tiles wide across the map below the start, with a ford at its east end
        for x in 0..35 {
            for y in 22..24 {
                map.tile_mut(x, y).terrain = crate::map::Terrain::ShallowWater;
            }
        }
        let zones = Zones::default();
        let mut s = Scratch::default();
        let start = IVec2::new(10, 10);
        // the whole map: the far bank is reached by the ford
        flood(&map, Domain::Land, &mut s, start, |_| false, &zones, &mut |_, _| Flow::Go);
        let at = |x: i32, y: i32| (y * 40 + x) as u32;
        let from = Map::center(start);
        assert!(s.n[at(10, 25) as usize].closed(s.gen), "the far bank was reached");
        // a target on the near bank stays there
        assert_eq!(look_ahead(&s, 40, 40, from, at(10, 21), |_| true), at(10, 21));
        // one with open land ahead moves up to `LOOK_AHEAD` tiles on, stopping at the bank
        assert_eq!(look_ahead(&s, 40, 40, from, at(10, 15), |_| true), at(10, 15 + LOOK_AHEAD as i32));
        assert_eq!(look_ahead(&s, 40, 40, from, at(10, 19), |_| true), at(10, 21));
        // and at the first tile that does not fit
        assert_eq!(look_ahead(&s, 40, 40, from, at(10, 15), |i| i != at(10, 17) as usize), at(10, 16));
    }

    #[test]
    fn disc_grid_finds_every_disc_containing_a_point() {
        let discs = [(Vec2::new(10.0, 10.0), 5.0), (Vec2::new(40.0, 12.0), 20.0), (Vec2::new(100.0, 90.0), 3.0)];
        let g = DiscGrid::new(128, 128, discs.iter().copied());
        for y in 0..128 {
            for x in 0..128 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                for (k, (c, r)) in discs.iter().enumerate() {
                    if p.distance(*c) <= *r {
                        assert!(g.near(p).contains(&(k as u32)), "disc {k} missing at {p:?}");
                    }
                }
            }
        }
    }
}
