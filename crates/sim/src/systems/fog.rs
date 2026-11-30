//! Fog of war / line of sight.
//!
//! Public API:
//! * `Fog` — per-player visibility, stored in `World::fog`.
//! * `update(defs, world)` — throttled by `rules.fog_interval`; computes current
//!   vision per team (in parallel with rayon) and merges it into every player's
//!   map: `VISIBLE` where seen now, `EXPLORED` where seen before. `version` is
//!   bumped only when some player's map changed. `reveal_all` short-circuits.
//! * `recompute(defs, world)` — force an immediate recompute (ignores throttling).
//! * `Fog::visible(player, tile)`, `Fog::explored(player, tile)`, `Fog::visible_pos`.
//! * `is_entity_visible(defs, world, viewer, entity)` — accounts for stealth.
//! * `visible_tile_count / explored_tile_count / explored_frac(world, player)`.
//! * `nearest_unexplored(world, player, from) -> Option<IVec2>` (AI scouting).
//! * `entity_sight(defs, world, entity) -> f32` — effective sight radius used here.
//! * `Fog::threats(player)` — memory of armed enemy buildings and cities the player
//!   has seen (`SeenThreat`, as last seen; refreshed on every recompute, an entry is
//!   forgotten once its spot is seen again without it). Explorers keep away from them.
//!
//! Vision rules: every on-map entity of the player or an ally (same team) sees
//! tiles whose centre offset from its tile is within its sight radius
//! (`World::sight`; +2 on Hills; foundations see 3; garrisoned units see
//! nothing; caravans of a player with Special `caravan_vision` get +50 % sight
//! and also reveal a narrow strip along their trade route).
//!
//! Stealth: an enemy unit with `Ability::Stealth` is visible only on a tile the
//! viewer currently sees AND while inside the radius of a viewer-owned or
//! allied `Ability::Detector` unit or within 2 s of combat
//! (`UnitState::since_combat < 2`). Detection uses `world.spatial`, so it needs
//! the index rebuilt this tick (tests: `world.rebuild_spatial(defs)`).
//!
//! Viewers that are not a player slot (spectators, `NEUTRAL`) see every entity
//! when the map is revealed and nothing otherwise.

use crate::defs::{Ability, BuildingStat, Defs, UnitClass};
use crate::entity::{Entity, EntityKind, Order};
use crate::ids::*;
use crate::map::{Map, Terrain};
use crate::world::World;
use glam::{IVec2, Vec2};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

pub const UNEXPLORED: u8 = 0;
pub const EXPLORED: u8 = 1;
pub const VISIBLE: u8 = 2;

/// Sight bonus for entities standing on Hills.
pub const HILLS_SIGHT_BONUS: f32 = 2.0;
/// Sight of buildings under construction.
pub const FOUNDATION_SIGHT: f32 = 3.0;
/// `caravan_vision` sight multiplier.
pub const CARAVAN_VISION_MULT: f32 = 1.5;
/// Stealth units are revealed this long after dealing/taking damage.
pub const STEALTH_REVEAL_SECS: f32 = 2.0;
/// Radius of the strip revealed along a `caravan_vision` trade route.
const ROUTE_REVEAL_RADIUS: f32 = 2.0;
/// Spacing of the reveal stamps along a trade route.
const ROUTE_REVEAL_STEP: f32 = 3.0;
/// Sight radii are quantized to 1/QUANT tiles for the disc tables.
const QUANT: f32 = 4.0;
/// Hard cap on any sight radius (keeps the disc tables small).
const MAX_SIGHT: f32 = 64.0;
/// Extra radius for detector lookups in the (once-per-tick) spatial index.
const DETECT_QUERY_PAD: f32 = 1.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fog {
    pub w: u32,
    pub h: u32,
    /// Per player: one byte per tile (UNEXPLORED / EXPLORED / VISIBLE).
    pub vis: Vec<Vec<u8>>,
    pub timer: f32,
    /// Bumped whenever any player's visibility changed.
    pub version: u64,
    /// When true every tile is visible for everyone (reveal-map setting).
    pub reveal_all: bool,
    /// Per player: number of VISIBLE tiles after the last recompute.
    #[serde(default)]
    pub visible_count: Vec<u32>,
    /// Per player: number of EXPLORED-or-VISIBLE tiles after the last recompute.
    #[serde(default)]
    pub explored_count: Vec<u32>,
    /// True once vision has been computed at least once.
    #[serde(default)]
    pub computed: bool,
    /// Per player: armed enemy buildings and cities seen so far, as last seen.
    #[serde(default)]
    pub threats: Vec<Vec<SeenThreat>>,
    /// Per-team "seen now" scratch buffers (reused between recomputes).
    #[serde(skip)]
    scratch: Vec<Vec<u8>>,
}

/// An enemy building that shoots (tower, fort, armed city) or a city, as a player
/// last saw it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeenThreat {
    pub id: EntityId,
    pub owner: PlayerId,
    /// Footprint center.
    pub pos: Vec2,
    /// Attack range when last seen (0 for an unarmed city).
    pub range: f32,
    /// Half the larger footprint side (ranges are measured from the footprint edge).
    pub half: f32,
}

impl Fog {
    pub fn new(w: u32, h: u32, players: usize, reveal_all: bool) -> Self {
        let v = if reveal_all { VISIBLE } else { UNEXPLORED };
        let n = w * h;
        let c = if reveal_all { n } else { 0 };
        Fog {
            w,
            h,
            vis: vec![vec![v; n as usize]; players],
            timer: 0.0,
            version: 0,
            reveal_all,
            visible_count: vec![c; players],
            explored_count: vec![c; players],
            computed: false,
            threats: vec![Vec::new(); players],
            scratch: Vec::new(),
        }
    }
    #[inline]
    pub fn get(&self, p: PlayerId, t: IVec2) -> u8 {
        if p as usize >= self.vis.len() || t.x < 0 || t.y < 0 || t.x as u32 >= self.w || t.y as u32 >= self.h {
            return UNEXPLORED;
        }
        self.vis[p as usize][(t.y as u32 * self.w + t.x as u32) as usize]
    }
    pub fn visible(&self, p: PlayerId, t: IVec2) -> bool {
        self.reveal_all || self.get(p, t) == VISIBLE
    }
    pub fn explored(&self, p: PlayerId, t: IVec2) -> bool {
        self.reveal_all || self.get(p, t) != UNEXPLORED
    }
    /// Is the tile containing world position `pos` visible to `p`?
    pub fn visible_pos(&self, p: PlayerId, pos: Vec2) -> bool {
        self.visible(p, Map::tile_of(pos))
    }
    pub fn explored_pos(&self, p: PlayerId, pos: Vec2) -> bool {
        self.explored(p, Map::tile_of(pos))
    }
    /// Armed enemy buildings and cities `p` has seen (as last seen). Empty on
    /// revealed maps, where everything is in plain view anyway.
    pub fn threats(&self, p: PlayerId) -> &[SeenThreat] {
        self.threats.get(p as usize).map_or(&[], |v| v.as_slice())
    }
}

/// Number of tiles `player` currently sees.
pub fn visible_tile_count(world: &World, player: PlayerId) -> u32 {
    let f = &world.fog;
    if f.reveal_all {
        return f.w * f.h;
    }
    f.visible_count.get(player as usize).copied().unwrap_or(0)
}

/// Number of tiles `player` has ever seen (including currently visible ones).
pub fn explored_tile_count(world: &World, player: PlayerId) -> u32 {
    let f = &world.fog;
    if f.reveal_all {
        return f.w * f.h;
    }
    f.explored_count.get(player as usize).copied().unwrap_or(0)
}

/// Fraction of the map `player` has explored (0..1).
pub fn explored_frac(world: &World, player: PlayerId) -> f32 {
    let n = world.fog.w * world.fog.h;
    if n == 0 {
        return 0.0;
    }
    explored_tile_count(world, player) as f32 / n as f32
}

/// Nearest unexplored tile to `from` (searched on a 4-tile lattice), for scouting.
pub fn nearest_unexplored(world: &World, player: PlayerId, from: Vec2) -> Option<IVec2> {
    let f = &world.fog;
    if f.reveal_all || player as usize >= f.vis.len() {
        return None;
    }
    let v = &f.vis[player as usize];
    let mut best: Option<(f32, IVec2)> = None;
    let mut y = 2;
    while y < f.h as i32 {
        let mut x = 2;
        while x < f.w as i32 {
            if v[(y as u32 * f.w + x as u32) as usize] == UNEXPLORED {
                let d = Map::center(IVec2::new(x, y)).distance_squared(from);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, IVec2::new(x, y)));
                }
            }
            x += 4;
        }
        y += 4;
    }
    best.map(|(_, t)| t)
}

/// Effective sight radius of an entity for fog purposes (0 = sees nothing).
pub fn entity_sight(defs: &Defs, world: &World, e: &Entity) -> f32 {
    if !e.on_map() {
        return 0.0;
    }
    let mut r = match e.kind {
        EntityKind::Building(_) if !e.is_constructed() => FOUNDATION_SIGHT,
        _ => world.sight(defs, e),
    };
    if let EntityKind::Unit(ut) = e.kind {
        if defs.unit(ut).class == UnitClass::Caravan
            && (e.owner as usize) < world.players.len()
            && world.players[e.owner as usize].mods.has_special("caravan_vision")
        {
            r *= CARAVAN_VISION_MULT;
        }
    }
    let t = Map::tile_of(e.pos);
    if world.map.in_bounds(t.x, t.y) && world.map.tile(t.x, t.y).terrain == Terrain::Hills {
        r += HILLS_SIGHT_BONUS;
    }
    if r > 0.0 {
        r.min(MAX_SIGHT)
    } else {
        0.0
    }
}

fn has_ability(defs: &Defs, ut: UnitTypeId, f: impl Fn(&Ability) -> bool) -> bool {
    defs.unit(ut).abilities.iter().any(f)
}

fn detector_radius(defs: &Defs, ut: UnitTypeId) -> Option<f32> {
    defs.unit(ut).abilities.iter().find_map(|a| match a {
        Ability::Detector { radius } => Some(*radius),
        _ => None,
    })
}

/// Is enemy unit `e` inside a detector radius of a unit friendly to `viewer`?
fn detected(defs: &Defs, world: &World, viewer: PlayerId, e: &Entity) -> bool {
    let max_r = defs
        .units
        .iter()
        .flat_map(|u| u.abilities.iter())
        .filter_map(|a| match a {
            Ability::Detector { radius } => Some(*radius),
            _ => None,
        })
        .fold(0.0f32, f32::max);
    if max_r <= 0.0 {
        return false;
    }
    let check = |c: &Entity| -> bool {
        if !c.on_map() || !world.is_friendly(viewer, c.owner) {
            return false;
        }
        let Some(ut) = c.unit_type() else { return false };
        detector_radius(defs, ut).is_some_and(|r| c.pos.distance_squared(e.pos) <= r * r)
    };
    if world.spatial.cw > 0 && world.spatial.ch > 0 {
        let mut found = false;
        // Pad the query: the index is rebuilt once per tick, before movement, so a
        // detector can sit up to one tick of travel away from its indexed cell.
        world.spatial.query(e.pos, max_r + DETECT_QUERY_PAD, |i| {
            if !found {
                if let Some(c) = world.entities.by_index(i) {
                    found = check(c);
                }
            }
        });
        found
    } else {
        world.entities.iter().any(check)
    }
}

/// Can `viewer` currently see entity `e`?
pub fn is_entity_visible(defs: &Defs, world: &World, viewer: PlayerId, e: &Entity) -> bool {
    if (viewer as usize) >= world.players.len() {
        // spectator / neutral viewer (never index `players` with it)
        return world.fog.reveal_all && (e.is_building() || e.on_map());
    }
    if world.is_friendly(viewer, e.owner) {
        return true;
    }
    match e.kind {
        EntityKind::Unit(ut) => {
            if !e.on_map() || !world.fog.visible_pos(viewer, e.pos) {
                return false;
            }
            if has_ability(defs, ut, |a| matches!(a, Ability::Stealth)) {
                let recent = e.unit.as_ref().is_some_and(|u| u.since_combat < STEALTH_REVEAL_SECS);
                return recent || detected(defs, world, viewer, e);
            }
            true
        }
        EntityKind::Building(bt) => {
            if world.fog.reveal_all {
                return true;
            }
            let origin = e.building.as_ref().map(|b| b.origin);
            match origin {
                Some(o) => Map::footprint_tiles(o, defs.building(bt).footprint).any(|t| world.fog.visible(viewer, t)),
                None => world.fog.visible_pos(viewer, e.pos),
            }
        }
    }
}

/// One vision source: tile position and quantized radius.
#[derive(Clone, Copy)]
struct Eye {
    x: i32,
    y: i32,
    q: u16,
}

/// Half-width tables per quantized radius: `discs[q][dy] = floor(sqrt(r² − dy²))`.
fn disc_table(q: u16) -> Vec<i32> {
    let r = q as f32 / QUANT;
    let rr = r * r;
    let n = r.floor() as i32;
    (0..=n).map(|dy| ((rr - (dy * dy) as f32).max(0.0)).sqrt().floor() as i32).collect()
}

fn stamp(buf: &mut [u8], w: i32, h: i32, eye: &Eye, disc: &[i32]) {
    let n = disc.len() as i32 - 1;
    for dy in -n..=n {
        let y = eye.y + dy;
        if y < 0 || y >= h {
            continue;
        }
        let hw = disc[dy.unsigned_abs() as usize];
        let x0 = (eye.x - hw).max(0);
        let x1 = (eye.x + hw).min(w - 1);
        if x0 > x1 {
            continue;
        }
        let row = (y * w) as usize;
        buf[row + x0 as usize..=row + x1 as usize].fill(1);
    }
}

/// Throttled per-tick entry point.
pub fn update(defs: &Defs, world: &mut World) {
    if world.fog.reveal_all {
        return;
    }
    world.fog.timer += world.dt(defs);
    if world.fog.computed && world.tick != 0 && world.fog.timer < defs.rules.fog_interval {
        return;
    }
    recompute(defs, world);
}

/// Recompute vision for every player now.
pub fn recompute(defs: &Defs, world: &mut World) {
    world.fog.timer = 0.0;
    if world.fog.reveal_all {
        return;
    }
    let (w, h) = (world.map.w, world.map.h);
    let np = world.players.len();
    let n = (w * h) as usize;
    {
        let f = &mut world.fog;
        if f.w != w || f.h != h {
            *f = Fog::new(w, h, np, false);
        }
        while f.vis.len() < np {
            f.vis.push(vec![UNEXPLORED; n]);
        }
        f.visible_count.resize(f.vis.len(), 0);
        f.explored_count.resize(f.vis.len(), 0);
    }

    // Distinct teams in ascending order; player -> team index.
    let mut teams: Vec<u8> = world.players.iter().map(|p| p.team).collect();
    teams.sort_unstable();
    teams.dedup();
    let team_of: Vec<usize> = world.players.iter().map(|p| teams.binary_search(&p.team).unwrap_or(0)).collect();

    // Gather eyes per team (sequential, slot order).
    let mut eyes: Vec<Vec<Eye>> = vec![Vec::new(); teams.len()];
    let mut max_q: u16 = 0;
    let route_q = (ROUTE_REVEAL_RADIUS * QUANT).round() as u16;
    for e in world.entities.iter() {
        if (e.owner as usize) >= np {
            continue;
        }
        let r = entity_sight(defs, world, e);
        if r <= 0.0 {
            continue;
        }
        let ti = team_of[e.owner as usize];
        let t = Map::tile_of(e.pos);
        let q = (r * QUANT).round() as u16;
        max_q = max_q.max(q);
        eyes[ti].push(Eye { x: t.x, y: t.y, q });
        // caravan_vision: reveal the trade route.
        if let (EntityKind::Unit(ut), Some(us)) = (e.kind, e.unit.as_ref()) {
            if let Order::Trade { from, to, .. } = us.order {
                if defs.unit(ut).class == UnitClass::Caravan && world.players[e.owner as usize].mods.has_special("caravan_vision") {
                    if let (Some(a), Some(b)) = (world.entities.get(from), world.entities.get(to)) {
                        let (pa, pb) = (a.pos, b.pos);
                        let len = pa.distance(pb);
                        let steps = (len / ROUTE_REVEAL_STEP).ceil().max(1.0) as i32;
                        for k in 0..=steps {
                            let p = pa.lerp(pb, k as f32 / steps as f32);
                            let tt = Map::tile_of(p);
                            eyes[ti].push(Eye { x: tt.x, y: tt.y, q: route_q });
                        }
                        max_q = max_q.max(route_q);
                    }
                }
            }
        }
    }

    // Disc tables for every radius in use (built before the parallel section).
    let mut discs: Vec<Vec<i32>> = vec![Vec::new(); max_q as usize + 1];
    for list in &eyes {
        for eye in list {
            if discs[eye.q as usize].is_empty() {
                discs[eye.q as usize] = disc_table(eye.q);
            }
        }
    }

    let Fog { vis, scratch, visible_count, explored_count, .. } = &mut world.fog;
    scratch.resize_with(teams.len(), Vec::new);
    scratch.truncate(teams.len());
    // 1. Stamp current vision per team, in parallel.
    scratch.par_iter_mut().zip(eyes.par_iter()).for_each(|(buf, list)| {
        if buf.len() != n {
            *buf = vec![0u8; n];
        } else {
            buf.fill(0);
        }
        for eye in list {
            stamp(buf, w as i32, h as i32, eye, &discs[eye.q as usize]);
        }
    });

    // 2. Merge into each player's map, in parallel.
    let seen: &Vec<Vec<u8>> = scratch;
    let results: Vec<(bool, u32, u32)> = vis
        .par_iter_mut()
        .enumerate()
        .map(|(p, v)| {
            let Some(&ti) = team_of.get(p) else {
                // slot without a player: keep only memory
                let mut changed = false;
                let mut explored = 0;
                for x in v.iter_mut() {
                    if *x == VISIBLE {
                        *x = EXPLORED;
                        changed = true;
                    }
                    if *x != UNEXPLORED {
                        explored += 1;
                    }
                }
                return (changed, 0, explored);
            };
            let s = &seen[ti];
            let mut changed = false;
            let (mut visible, mut explored) = (0u32, 0u32);
            for (x, &now) in v.iter_mut().zip(s.iter()) {
                let old = *x;
                let new = if now != 0 {
                    VISIBLE
                } else if old != UNEXPLORED {
                    EXPLORED
                } else {
                    UNEXPLORED
                };
                if new != old {
                    *x = new;
                    changed = true;
                }
                visible += (new == VISIBLE) as u32;
                explored += (new != UNEXPLORED) as u32;
            }
            (changed, visible, explored)
        })
        .collect();

    let mut any = false;
    for (p, (changed, visible, explored)) in results.into_iter().enumerate() {
        any |= changed;
        visible_count[p] = visible;
        explored_count[p] = explored;
    }
    if any {
        world.fog.version += 1;
    }
    world.fog.computed = true;
    remember_threats(defs, world);
}

/// Is a building `p` might fear (it shoots, or it is a city)?
pub fn is_threat_building(defs: &Defs, e: &Entity) -> bool {
    e.building_type().is_some_and(|bt| {
        let bd = defs.building(bt);
        bd.attack.is_some() || bd.is_city
    })
}

/// `SeenThreat` record of a building as it stands now.
pub fn threat_of(defs: &Defs, world: &World, e: &Entity) -> Option<SeenThreat> {
    let bt = e.building_type()?;
    let bd = defs.building(bt);
    let range = if bd.attack.is_some() { world.building_type_stat(defs, e.owner, bt, BuildingStat::Range) } else { 0.0 };
    Some(SeenThreat { id: e.id, owner: e.owner, pos: e.pos, range, half: bd.footprint.0.max(bd.footprint.1) as f32 * 0.5 })
}

/// Refresh every player's memory of armed enemy buildings: add or update the ones
/// visible now, forget the ones whose spot is visible without them (destroyed,
/// captured). Runs after each recompute; cheap (armed buildings × players).
fn remember_threats(defs: &Defs, world: &mut World) {
    let np = world.players.len();
    // (record, footprint origin and size) of every armed building, in slot order
    let mut armed: Vec<(SeenThreat, IVec2, (u8, u8))> = Vec::new();
    for e in world.entities.iter() {
        if e.dead || e.owner == NEUTRAL || !is_threat_building(defs, e) {
            continue;
        }
        let (Some(bt), Some(b)) = (e.building_type(), e.building.as_ref()) else { continue };
        if let Some(t) = threat_of(defs, world, e) {
            armed.push((t, b.origin, defs.building(bt).footprint));
        }
    }
    let fog = &world.fog;
    let mut all: Vec<Vec<SeenThreat>> = Vec::with_capacity(np);
    for p in 0..np {
        let pid = p as PlayerId;
        let mut mem = fog.threats.get(p).cloned().unwrap_or_default();
        let now: Vec<SeenThreat> = armed
            .iter()
            .filter(|(t, o, fp)| world.is_enemy(pid, t.owner) && Map::footprint_tiles(*o, *fp).any(|x| fog.visible(pid, x)))
            .map(|(t, _, _)| *t)
            .collect();
        mem.retain(|m| now.iter().any(|t| t.id == m.id) || !fog.visible(pid, Map::tile_of(m.pos)));
        for t in now {
            match mem.iter_mut().find(|m| m.id == t.id) {
                Some(m) => *m = t,
                None => mem.push(t),
            }
        }
        all.push(mem);
    }
    world.fog.threats = all;
}
