//! Territory (national borders) and attrition (DESIGN.md §3).
//!
//! Public API:
//! * `Territory` — per-tile owner map, stored in `World::territory`.
//! * `update(defs, world)` — rebuild ownership when the influence sources
//!   changed (checked every `rules.territory_interval` s; `dirty` is cleared on
//!   each check), update `PlayerState::territory_frac`, and apply attrition to
//!   enemy military units inside a player's territory (every tick).
//! * `rebuild(defs, world)` — force an immediate ownership rebuild.
//! * `owner_at(world, tile)`, `owner_at_pos(world, pos)`.
//! * `is_hostile_tile(world, player, tile)` — tile owned by an enemy of `player`.
//! * `influence_radius(defs, world, building) -> f32` — effective projection
//!   radius of a building entity (0 if it projects nothing).
//!
//! Ownership rules: every constructed, non-neutral building with influence
//! projects strength `(1 − d/r) × (1.5 for cities)` onto tiles whose centre is
//! within `r` of the building centre (`r` = `World::building_type_stat(Influence)`,
//! ×1.5 for Defense buildings when the owner has Special `border_forts`).
//! A player's strength on a tile is the maximum over its buildings; the
//! strongest player owns the tile; exact ties keep the previous owner (or the
//! lowest player id when the previous owner is not among the tied players).
//!
//! Attrition: military land units (not garrisoned, not embarked) standing on a
//! tile owned by an enemy accumulate `UnitState::hostile_time`; once it exceeds
//! `rules.attrition_grace` they lose
//! `attrition_frac_per_sec × max_hp × owner.attrition × (1 − victim.attrition_resist)`
//! hp per second (only while that owner is still alive), unless a friendly
//! (own or allied) `Ability::Supply` unit is within its radius,
//! the victim's owner has Special `no_attrition_taken`, or `setup.attrition` is
//! off. Attrition never takes a unit below 10 % of max hp unless the territory
//! owner has Special `lethal_attrition` (then it can kill; killer = that owner).

use crate::defs::{Ability, BuildingCategory, BuildingStat, Defs, Domain};
use crate::entity::{Entity, EntityKind};
use crate::ids::*;
use crate::map::Map;
use crate::world::World;
use glam::{IVec2, Vec2};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Bucket edge (tiles) of the coarse grid used to find influence sources per tile.
const BUCKET: i32 = 16;
/// Multiplier on a city's influence strength.
const CITY_STRENGTH: f32 = 1.5;
/// `border_forts` radius multiplier for Defense buildings.
const BORDER_FORTS_MULT: f32 = 1.5;
/// Attrition can not bring a unit below this fraction of max hp (unless lethal).
const ATTRITION_FLOOR: f32 = 0.1;
/// Strength values closer than this are treated as a tie.
const TIE_EPS: f32 = 1e-5;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Territory {
    pub w: u32,
    pub h: u32,
    /// Owner per tile (`NEUTRAL` when unclaimed).
    pub owner: Vec<PlayerId>,
    /// Needs rebuild (set whenever an influence-projecting building appears/disappears/changes owner).
    pub dirty: bool,
    /// Seconds since last rebuild check.
    pub timer: f32,
    /// Bumped on every rebuild (renderer re-uploads the border texture).
    pub version: u64,
    /// Hash of the influence sources used for the last rebuild.
    #[serde(default)]
    pub sources_sig: u64,
    /// True once ownership has been computed at least once.
    #[serde(default)]
    pub built: bool,
    /// Owned land tiles per player slot (index = PlayerId), from the last rebuild.
    #[serde(default)]
    pub owned_land: Vec<u32>,
    /// Total land (non-water) tiles on the map, from the last rebuild.
    #[serde(default)]
    pub land_tiles: u32,
}

impl Territory {
    pub fn new(w: u32, h: u32) -> Self {
        Territory {
            w,
            h,
            owner: vec![NEUTRAL; (w * h) as usize],
            dirty: true,
            timer: 0.0,
            version: 0,
            sources_sig: 0,
            built: false,
            owned_land: Vec::new(),
            land_tiles: 0,
        }
    }

    /// Owner of a tile (`NEUTRAL` out of bounds).
    #[inline]
    pub fn get(&self, t: IVec2) -> PlayerId {
        if t.x < 0 || t.y < 0 || t.x as u32 >= self.w || t.y as u32 >= self.h {
            return NEUTRAL;
        }
        self.owner.get((t.y as u32 * self.w + t.x as u32) as usize).copied().unwrap_or(NEUTRAL)
    }
}

pub fn owner_at(world: &World, t: IVec2) -> PlayerId {
    if !world.map.in_bounds(t.x, t.y) {
        return NEUTRAL;
    }
    world.territory.owner.get(world.map.idx(t.x, t.y)).copied().unwrap_or(NEUTRAL)
}

/// Owner of the tile containing a world position.
pub fn owner_at_pos(world: &World, p: Vec2) -> PlayerId {
    owner_at(world, Map::tile_of(p))
}

/// Is `t` owned by an enemy of `player`?
pub fn is_hostile_tile(world: &World, player: PlayerId, t: IVec2) -> bool {
    let o = owner_at(world, t);
    o != NEUTRAL && player != NEUTRAL && world.is_enemy(player, o)
}

/// Effective influence radius of a building entity (0 if it projects nothing:
/// units, foundations, neutral buildings, buildings without influence).
pub fn influence_radius(defs: &Defs, world: &World, e: &Entity) -> f32 {
    let EntityKind::Building(bt) = e.kind else { return 0.0 };
    if e.dead || e.owner == NEUTRAL || (e.owner as usize) >= world.players.len() || !e.is_constructed() {
        return 0.0;
    }
    let mut r = world.building_type_stat(defs, e.owner, bt, BuildingStat::Influence);
    if r <= 0.0 {
        return 0.0;
    }
    if defs.building(bt).category == BuildingCategory::Defense && world.players[e.owner as usize].mods.has_special("border_forts") {
        r *= BORDER_FORTS_MULT;
    }
    r
}

/// One influence-projecting building, flattened for the parallel rebuild.
#[derive(Clone, Copy, Debug)]
struct Source {
    pos: Vec2,
    r: f32,
    r2: f32,
    mult: f32,
    owner: PlayerId,
}

fn gather_sources(defs: &Defs, world: &World) -> Vec<Source> {
    let mut out = Vec::new();
    for e in world.entities.iter() {
        if (e.owner as usize) >= MAX_PLAYERS {
            continue;
        }
        let r = influence_radius(defs, world, e);
        if r <= 0.0 {
            continue;
        }
        let bt = e.building_type().expect("influence source is a building");
        let mult = if defs.building(bt).is_city { CITY_STRENGTH } else { 1.0 };
        out.push(Source { pos: e.pos, r, r2: r * r, mult, owner: e.owner });
    }
    out
}

fn signature(sources: &[Source], w: u32, h: u32) -> u64 {
    // FNV-1a over the raw bits; deterministic and order-sensitive (slot order).
    let mut hsh: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u32| {
        for b in v.to_le_bytes() {
            hsh ^= b as u64;
            hsh = hsh.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(w);
    mix(h);
    mix(sources.len() as u32);
    for s in sources {
        mix(s.owner as u32);
        mix(s.pos.x.to_bits());
        mix(s.pos.y.to_bits());
        mix(s.r.to_bits());
        mix(s.mult.to_bits());
    }
    hsh
}

/// Per-tick system entry point (see module docs).
pub fn update(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    ensure_size(world);
    world.territory.timer += dt;
    let first = !world.territory.built;
    // Tick 0 (match construction, unit tests) bypasses the throttle.
    if first || world.tick == 0 || world.territory.timer >= defs.rules.territory_interval {
        let sources = gather_sources(defs, world);
        let sig = signature(&sources, world.map.w, world.map.h);
        // Ownership is a pure function of the sources and the previous owner map,
        // so an unchanged source set (e.g. a farm was placed) needs no rebuild.
        if first || sig != world.territory.sources_sig {
            rebuild_from(world, &sources, sig);
        }
        world.territory.timer = 0.0;
        world.territory.dirty = false;
    }
    attrition(defs, world);
}

/// Force an immediate ownership rebuild (ignores throttling).
pub fn rebuild(defs: &Defs, world: &mut World) {
    ensure_size(world);
    let sources = gather_sources(defs, world);
    let sig = signature(&sources, world.map.w, world.map.h);
    rebuild_from(world, &sources, sig);
    world.territory.timer = 0.0;
    world.territory.dirty = false;
}

fn ensure_size(world: &mut World) {
    let (w, h) = (world.map.w, world.map.h);
    let t = &mut world.territory;
    if t.w != w || t.h != h || t.owner.len() != (w * h) as usize {
        *t = Territory::new(w, h);
    }
}

fn rebuild_from(world: &mut World, sources: &[Source], sig: u64) {
    let (w, h) = (world.map.w as i32, world.map.h as i32);
    if w <= 0 || h <= 0 {
        return;
    }
    let bw = (w + BUCKET - 1) / BUCKET;
    let bh = (h + BUCKET - 1) / BUCKET;
    // Bucket sources by the cells their influence box overlaps.
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); (bw * bh) as usize];
    for (i, s) in sources.iter().enumerate() {
        let x0 = (((s.pos.x - s.r).floor() as i32) / BUCKET).clamp(0, bw - 1);
        let x1 = (((s.pos.x + s.r).ceil() as i32).max(0) / BUCKET).clamp(0, bw - 1);
        let y0 = (((s.pos.y - s.r).floor() as i32) / BUCKET).clamp(0, bh - 1);
        let y1 = (((s.pos.y + s.r).ceil() as i32).max(0) / BUCKET).clamp(0, bh - 1);
        for by in y0..=y1 {
            for bx in x0..=x1 {
                buckets[(by * bw + bx) as usize].push(i as u32);
            }
        }
    }

    let prev = &world.territory.owner;
    let tiles = &world.map.tiles;
    let mut next = vec![NEUTRAL; (w * h) as usize];
    // Each row returns per-player owned land counts plus the row's land count.
    let row_counts: Vec<[u32; MAX_PLAYERS + 1]> = next
        .par_chunks_mut(w as usize)
        .enumerate()
        .map(|(y, row)| {
            let y = y as i32;
            let mut counts = [0u32; MAX_PLAYERS + 1];
            let by = y / BUCKET;
            let cy = y as f32 + 0.5;
            let mut strength = [0.0f32; MAX_PLAYERS];
            for x in 0..w {
                let i = (y * w + x) as usize;
                let land = !tiles[i].terrain.is_water();
                if land {
                    counts[MAX_PLAYERS] += 1;
                }
                let bucket = &buckets[(by * bw + x / BUCKET) as usize];
                if bucket.is_empty() {
                    continue;
                }
                let c = Vec2::new(x as f32 + 0.5, cy);
                strength.fill(0.0);
                let mut any = false;
                for &si in bucket {
                    let s = &sources[si as usize];
                    let d2 = s.pos.distance_squared(c);
                    if d2 >= s.r2 {
                        continue;
                    }
                    let st = (1.0 - d2.sqrt() / s.r) * s.mult;
                    let slot = &mut strength[s.owner as usize];
                    if st > *slot {
                        *slot = st;
                        any = true;
                    }
                }
                if !any {
                    continue;
                }
                let best = strength.iter().copied().fold(0.0f32, f32::max);
                let p = prev[i];
                let keep_prev = (p as usize) < MAX_PLAYERS && strength[p as usize] > 0.0 && best - strength[p as usize] <= TIE_EPS;
                let owner = if keep_prev {
                    p
                } else {
                    // lowest player id among the (near-)tied strongest
                    strength.iter().position(|&v| v > 0.0 && best - v <= TIE_EPS).map_or(NEUTRAL, |o| o as PlayerId)
                };
                row[x as usize] = owner;
                if land && owner != NEUTRAL {
                    counts[owner as usize] += 1;
                }
            }
            counts
        })
        .collect();

    let mut owned = [0u32; MAX_PLAYERS];
    let mut land_total = 0u32;
    for c in &row_counts {
        for p in 0..MAX_PLAYERS {
            owned[p] += c[p];
        }
        land_total += c[MAX_PLAYERS];
    }

    let t = &mut world.territory;
    t.owner = next;
    t.version += 1;
    t.sources_sig = sig;
    t.built = true;
    t.owned_land = owned.to_vec();
    t.land_tiles = land_total;
    for (pi, p) in world.players.iter_mut().enumerate() {
        let n = owned.get(pi).copied().unwrap_or(0);
        p.territory_frac = if land_total > 0 { n as f32 / land_total as f32 } else { 0.0 };
    }
}

// ---------------------------------------------------------------------------
// Attrition
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct SupplyAura {
    pos: Vec2,
    r2: f32,
    team: u8,
}

/// Change to apply to one unit (computed read-only, applied in slot order).
struct AttritionAction {
    slot: usize,
    hostile_time: f32,
    /// (damage, hp floor, territory owner, lethal)
    hit: Option<(f32, f32, PlayerId, bool)>,
}

fn supply_radius(defs: &Defs, ut: UnitTypeId) -> Option<f32> {
    defs.unit(ut).abilities.iter().find_map(|a| match a {
        Ability::Supply { radius, .. } => Some(*radius),
        _ => None,
    })
}

fn attrition(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    let rules = &defs.rules;
    let enabled = world.setup.attrition;
    let np = world.players.len();

    let mut auras: Vec<SupplyAura> = Vec::new();
    if enabled {
        for e in world.entities.iter() {
            let EntityKind::Unit(ut) = e.kind else { continue };
            if !e.on_map() || (e.owner as usize) >= np {
                continue;
            }
            if let Some(r) = supply_radius(defs, ut) {
                auras.push(SupplyAura { pos: e.pos, r2: r * r, team: world.players[e.owner as usize].team });
            }
        }
    }

    let mut actions: Vec<AttritionAction> = Vec::new();
    for (slot, s) in world.entities.slots().iter().enumerate() {
        let Some(e) = s else { continue };
        let EntityKind::Unit(ut) = e.kind else { continue };
        let Some(us) = e.unit.as_ref() else { continue };
        if e.dead {
            continue;
        }
        let ud = defs.unit(ut);
        let eligible = (e.owner as usize) < np
            && ud.class.is_military()
            && ud.domain == Domain::Land
            && us.garrisoned_in.is_none()
            && !us.embarked;
        let towner = if eligible { owner_at_pos(world, e.pos) } else { NEUTRAL };
        // An eliminated owner's borders linger until the next rebuild check; they
        // no longer exact attrition.
        let hostile =
            towner != NEUTRAL && (towner as usize) < np && world.players[towner as usize].alive && world.is_enemy(e.owner, towner);
        if !hostile {
            if us.hostile_time != 0.0 {
                actions.push(AttritionAction { slot, hostile_time: 0.0, hit: None });
            }
            continue;
        }
        let ht = us.hostile_time + dt;
        let mut hit = None;
        if enabled && ht > rules.attrition_grace {
            let vm = &world.players[e.owner as usize].mods;
            let vteam = world.players[e.owner as usize].team;
            let supplied = auras.iter().any(|a| a.team == vteam && a.pos.distance_squared(e.pos) <= a.r2);
            if !supplied && !vm.has_special("no_attrition_taken") {
                let om = &world.players[towner as usize].mods;
                let max = world.max_hp(defs, e);
                let dmg = rules.attrition_frac_per_sec * max * om.attrition * (1.0 - vm.attrition_resist) * dt;
                if dmg > 0.0 {
                    let lethal = om.has_special("lethal_attrition");
                    let floor = if lethal { 0.0 } else { ATTRITION_FLOOR * max };
                    hit = Some((dmg, floor, towner, lethal));
                }
            }
        }
        actions.push(AttritionAction { slot, hostile_time: ht, hit });
    }

    let mut kills: Vec<(EntityId, PlayerId)> = Vec::new();
    for a in actions {
        let Some(e) = world.entities.by_index_mut(a.slot) else { continue };
        if let Some(us) = e.unit.as_mut() {
            us.hostile_time = a.hostile_time;
        }
        if let Some((dmg, floor, towner, lethal)) = a.hit {
            if lethal {
                e.hp -= dmg;
                if e.hp <= 0.0 {
                    e.hp = 0.0;
                    kills.push((e.id, towner));
                }
            } else if e.hp > floor {
                e.hp = (e.hp - dmg).max(floor);
            }
        }
    }
    for (id, killer) in kills {
        world.kill(id, Some(killer));
    }
}
