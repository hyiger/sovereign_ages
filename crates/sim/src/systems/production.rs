//! Production: construction, placement validation, training queues, research,
//! era advancement, governments, unit-line upgrades, population.
//!
//! Public API:
//! * `update(defs, world)` — advance construction (by builders, see behavior)
//!   and production queues; spawn trained units at rally points.
//! * `can_place(defs, world, player, building_type, origin) -> Result<(), String>`
//! * `place_foundation(defs, world, player, building_type, origin) -> Result<EntityId, CommandError>` (pays cost)
//! * `queue_train / queue_research / queue_era / cancel_queue` -> Result<(), CommandError>
//! * `choose_government(defs, world, player, gov) -> Result<(), CommandError>`
//! * `add_build_progress(defs, world, building, builder_rate_per_sec * dt)` — called by behavior for builders.
//! * `available_techs(defs, world, player, building) -> Vec<TechId>`
//! * `trainable_lines(defs, world, player, building) -> Vec<UnitLineId>`
//!
//! Extra helpers (UI / AI):
//! * `placement_cost(defs, world, player, bt, origin)` — what `place_foundation` would charge.
//! * `train_cost(defs, world, player, unit_type)` — unit cost incl. specials.
//! * `tech_status(defs, world, player, tech) -> Result<(), String>` — why a tech is unavailable.
//! * `item_time(defs, world, player, item)` / `queue_progress(defs, world, building)` — progress bars.
//! * `government_seat(defs, world, player)`, `pop_used(world, player)`, `spawn_pos_near(..)`.
//!
//! Rules (DESIGN.md §2–4, §6–7):
//! * Everything is paid at enqueue and refunded in full on cancel (`BuildingState::queue_paid`).
//! * Population: `PlayerState::pop` is the sum of the pop of every unit the player has
//!   **plus** units queued for training (as documented on `PlayerState::pop`, and as the
//!   HUD and the capture code read it); `PlayerState::reserved_pop` is the queued part.
//!   The cap check is `pop + unit.pop <= mods.pop_cap`. `pop`, `reserved_pop`,
//!   `researching` and `era_researching` are re-derived from the entity list and all
//!   live queues at the start of `update`, so destroyed/captured buildings (or another
//!   system adjusting `pop`) never leak or double-count reservations.
//! * Unit-line upgrades (`TechDef::upgrade_to`) raise `line_level` and convert every
//!   existing unit of the line to the new tier, keeping its hp fraction.
//! * Leaders: adopting a government replaces the leader; a dead leader respawns at
//!   the government seat `LEADER_RESPAWN_SECS` later.

use crate::command::CommandError;
use crate::defs::{BuildingCategory, Defs, Domain, UnitStat};
use crate::entity::{EntityKind, Order, ProdItem};
use crate::events::GameEvent;
use crate::ids::*;
use crate::map::Map;
use crate::res::Res;
use crate::systems::{behavior, economy, territory};
use crate::world::World;
use glam::{IVec2, Vec2};

/// Seconds after its death before a government leader returns at the seat.
pub const LEADER_RESPAWN_SECS: f32 = 60.0;
/// Repair speed relative to construction speed.
pub const REPAIR_SPEED: f32 = 0.5;
/// `fast_build`: builders work this much faster.
pub const FAST_BUILD_MULT: f32 = 1.25;
/// `free_workers_on_city`: workers granted when a new city completes.
pub const FREE_CITY_WORKERS: u32 = 2;
/// `ship_cost_half_timber`: timber cost multiplier for water units.
pub const SHIP_TIMBER_MULT: f32 = 0.5;

// ---------------------------------------------------------------------------
// Placement
// ---------------------------------------------------------------------------

fn era_name(defs: &Defs, era: u8) -> String {
    defs.eras.get(era as usize).map_or_else(|| format!("era {era}"), |e| e.name.clone())
}

fn bad(msg: impl Into<String>) -> CommandError {
    CommandError::BadPlacement(msg.into())
}

fn unavailable(msg: impl Into<String>) -> CommandError {
    CommandError::NotAvailable(msg.into())
}

fn owns_any_territory(world: &World, player: PlayerId) -> bool {
    world.territory.owner.contains(&player)
}

fn check_place(defs: &Defs, world: &World, player: PlayerId, bt: BuildingTypeId, origin: IVec2) -> Result<(), CommandError> {
    let Some(p) = world.players.get(player as usize) else { return Err(CommandError::InvalidTarget) };
    if bt.idx() >= defs.buildings.len() {
        return Err(CommandError::InvalidTarget);
    }
    let bd = defs.building(bt);
    if p.era < bd.era {
        return Err(unavailable(format!("{} requires the {}", bd.name, era_name(defs, bd.era))));
    }
    if let Some(t) = defs.building_requires.get(bt.idx()).copied().flatten() {
        if !p.has_tech(t) {
            return Err(unavailable(format!("{} requires {}", bd.name, defs.tech(t).name)));
        }
    }
    if bd.is_city && p.city_count >= p.mods.city_limit {
        return Err(CommandError::CityLimit);
    }
    if bd.category == BuildingCategory::Wonder && world.entities.iter().any(|e| !e.dead && e.building_type() == Some(bt)) {
        return Err(unavailable(format!("{} already stands or is being built", bd.name)));
    }
    if let Some(n) = bd.placement.max_per_player {
        let have = world.entities.iter().filter(|e| e.owner == player && !e.dead && e.building_type() == Some(bt)).count();
        if have >= n as usize {
            return Err(bad(format!("You may only have {n} {}", bd.name)));
        }
    }

    // footprint: bounds, terrain, buildings, forest
    let fp = bd.footprint;
    for t in Map::footprint_tiles(origin, fp) {
        if !world.map.in_bounds(t.x, t.y) {
            return Err(bad("Out of bounds"));
        }
        let tile = world.map.tile(t.x, t.y);
        if !tile.terrain.buildable() {
            let what = if tile.terrain.is_water() { "water".to_string() } else { format!("{:?}", tile.terrain).to_lowercase() };
            return Err(bad(format!("Cannot build on {what}")));
        }
        if world.map.is_occupied(t.x, t.y) {
            return Err(bad("Blocked by another building"));
        }
        if tile.forest > 0 {
            return Err(bad("Cannot build on forest"));
        }
    }
    let center = Map::footprint_center(origin, fp);

    // territory
    if bd.placement.own_territory && Map::footprint_tiles(origin, fp).any(|t| territory::owner_at(world, t) != player) {
        // a first city may be founded anywhere unclaimed (the full-map scan only runs here)
        let exempt = bd.is_city && (p.city_count == 0 || !owns_any_territory(world, player));
        if !exempt {
            return Err(bad("Must be built inside your territory"));
        }
    }
    if bd.is_city {
        let foreign = Map::footprint_tiles(origin, fp).any(|t| {
            let o = territory::owner_at(world, t);
            o != NEUTRAL && o != player
        });
        if foreign {
            return Err(bad("Cities must be founded in your own or unclaimed territory"));
        }
    }
    if let Some(r) = bd.placement.near_city {
        let ok = world.cities(defs, player).any(|c| c.is_constructed() && c.pos.distance(center) <= r);
        if !ok {
            return Err(bad(format!("Must be within {r} tiles of one of your cities")));
        }
    }
    if let Some(kind) = bd.placement.on_deposit {
        let ok = Map::footprint_tiles(origin, fp).any(|t| world.map.tile(t.x, t.y).deposit == Some(kind));
        if !ok {
            return Err(bad(format!("Must be placed on a {kind:?} deposit")));
        }
    }
    if bd.placement.coastal {
        let (w, h) = (fp.0 as i32, fp.1 as i32);
        let water = |x: i32, y: i32| world.map.in_bounds(x, y) && world.map.tile(x, y).terrain.is_water();
        let ok = (0..w).any(|dx| water(origin.x + dx, origin.y - 1) || water(origin.x + dx, origin.y + h))
            || (0..h).any(|dy| water(origin.x - 1, origin.y + dy) || water(origin.x + w, origin.y + dy));
        if !ok {
            return Err(bad("Must be built on the coast"));
        }
    }
    if let Some(n) = bd.placement.max_per_city {
        let Some(city) = world.nearest_city(defs, player, center) else { return Err(bad("Requires one of your cities")) };
        let have = world
            .entities
            .iter()
            .filter(|e| e.owner == player && !e.dead && e.building_type() == Some(bt) && e.b().city == Some(city))
            .count();
        if have >= n as usize {
            return Err(bad(format!("Each city supports at most {n} {}", bd.name)));
        }
    }
    if let Some(d) = bd.placement.min_city_distance {
        let city_types: Vec<bool> = defs.buildings.iter().map(|b| b.is_city).collect();
        let close = world
            .entities
            .iter()
            .any(|e| !e.dead && matches!(e.kind, EntityKind::Building(b) if city_types[b.idx()]) && e.pos.distance(center) < d);
        if close {
            return Err(bad(format!("Too close to another city (minimum {d} tiles)")));
        }
    }
    Ok(())
}

/// Can `player` place building type `bt` with footprint origin `origin`?
/// Returns a human-readable reason when not.
pub fn can_place(defs: &Defs, world: &World, player: PlayerId, bt: BuildingTypeId, origin: IVec2) -> Result<(), String> {
    check_place(defs, world, player, bt, origin).map_err(|e| match e {
        CommandError::BadPlacement(m) | CommandError::NotAvailable(m) => m,
        CommandError::CityLimit => "City limit reached".to_string(),
        CommandError::InvalidTarget => "Invalid building".to_string(),
        other => format!("{other:?}"),
    })
}

/// What `place_foundation` would charge (includes `free_first_farm`).
pub fn placement_cost(defs: &Defs, world: &World, player: PlayerId, bt: BuildingTypeId, origin: IVec2) -> Res {
    if player as usize >= world.players.len() || bt.idx() >= defs.buildings.len() {
        return Res::ZERO;
    }
    let p = &world.players[player as usize];
    if p.mods.has_special("free_first_farm") && defs.building_id("farm") == Some(bt) {
        let center = Map::footprint_center(origin, defs.building(bt).footprint);
        if let Some(city) = world.nearest_city(defs, player, center) {
            let has = world.entities.iter().any(|e| e.owner == player && !e.dead && e.building_type() == Some(bt) && e.b().city == Some(city));
            if !has {
                return Res::ZERO;
            }
        }
    }
    world.building_cost(defs, player, bt)
}

pub fn place_foundation(defs: &Defs, world: &mut World, player: PlayerId, bt: BuildingTypeId, origin: IVec2) -> Result<EntityId, CommandError> {
    check_place(defs, world, player, bt, origin)?;
    let bd = defs.building(bt);
    let cost = placement_cost(defs, world, player, bt, origin);
    if !world.players[player as usize].res.covers(&cost) {
        return Err(CommandError::CannotAfford);
    }
    let center = Map::footprint_center(origin, bd.footprint);
    let city = if bd.is_city { None } else { world.nearest_city(defs, player, center) };
    pay(world, player, cost);
    let id = world.spawn_building(defs, player, bt, origin, false);
    if !bd.is_city {
        if let Some(e) = world.entities.get_mut(id) {
            e.b_mut().city = city;
        }
    }
    world.push_event(GameEvent::BuildingPlaced { player, id });
    Ok(id)
}

fn pay(world: &mut World, player: PlayerId, cost: Res) {
    let p = &mut world.players[player as usize];
    p.res = (p.res - cost).max0();
    p.stats.spent += cost;
}

fn refund(world: &mut World, player: PlayerId, amount: Res) {
    let p = &mut world.players[player as usize];
    p.res += amount;
    p.stats.spent = (p.stats.spent - amount).max0();
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

/// Add construction/repair work to a building. `amount` is build points
/// (builder build_rate × dt). Returns true when the building is complete/fully repaired.
pub fn add_build_progress(defs: &Defs, world: &mut World, building: EntityId, amount: f32) -> bool {
    let Some(e) = world.entities.get(building) else { return true };
    if e.dead {
        return true;
    }
    let Some(bt) = e.building_type() else { return true };
    let owner = e.owner;
    let max = world.max_hp(defs, e);
    let constructed = e.is_constructed();
    let (mut amount, time) = if owner == NEUTRAL || owner as usize >= world.players.len() {
        (amount, defs.building(bt).build_time)
    } else {
        let k = if world.players[owner as usize].mods.has_special("fast_build") { FAST_BUILD_MULT } else { 1.0 };
        (amount * k, world.build_time(defs, owner, bt))
    };
    amount = amount.max(0.0);
    let time = time.max(0.01);
    let e = world.entities.get_mut(building).unwrap();
    if !constructed {
        let b = e.b_mut();
        let p0 = b.build_progress;
        let p1 = (p0 + amount / time).min(1.0);
        b.build_progress = p1;
        e.hp = (e.hp + (p1 - p0) * max).min(max);
        if p1 >= 1.0 {
            complete_construction(defs, world, building);
            return true;
        }
        false
    } else {
        if e.hp >= max {
            return true;
        }
        e.hp = (e.hp + amount * REPAIR_SPEED / time * max).min(max);
        e.hp >= max
    }
}

fn complete_construction(defs: &Defs, world: &mut World, id: EntityId) {
    let Some(e) = world.entities.get(id) else { return };
    let (owner, bt) = (e.owner, e.building_type().unwrap());
    let bd = defs.building(bt);
    let needs_city = !bd.is_city && e.b().city.is_none_or(|c| !world.entities.alive(c));
    let city = if needs_city && owner != NEUTRAL { world.nearest_city(defs, owner, e.pos) } else { None };
    let max = world.max_hp(defs, e);
    let e = world.entities.get_mut(id).unwrap();
    e.hp = e.hp.min(max).max(1.0);
    let b = e.b_mut();
    b.constructed = true;
    b.build_progress = 1.0;
    if needs_city && city.is_some() {
        b.city = city;
    }
    world.territory.dirty = true;
    if owner == NEUTRAL || owner as usize >= world.players.len() {
        return;
    }
    world.push_event(GameEvent::BuildingComplete { player: owner, id });
    if bd.is_city {
        world.push_event(GameEvent::CityFounded { player: owner, city: id });
    }
    let p = &mut world.players[owner as usize];
    p.stats.buildings_built += 1;
    if !bd.effects.is_empty() {
        p.mods_dirty = true;
    }
    if bd.is_city && p.mods.has_special("free_workers_on_city") {
        if let Some(line) = defs.line_id("worker") {
            let p = &world.players[owner as usize];
            if let Some(ut) = p.line_unit(defs, line).or_else(|| p.line_tiers[line.idx()].first().copied()) {
                for _ in 0..FREE_CITY_WORKERS {
                    let pos = spawn_pos_for(defs, world, id, ut, None);
                    world.spawn_unit(defs, owner, ut, pos);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Availability
// ---------------------------------------------------------------------------

fn building_ok(world: &World, player: PlayerId, building: EntityId) -> Option<BuildingTypeId> {
    let e = world.entities.get(building)?;
    if e.dead || e.owner != player || !e.is_constructed() || player as usize >= world.players.len() {
        return None;
    }
    e.building_type()
}

pub fn trainable_lines(defs: &Defs, world: &World, player: PlayerId, building: EntityId) -> Vec<UnitLineId> {
    let Some(bt) = building_ok(world, player, building) else { return vec![] };
    let p = &world.players[player as usize];
    defs.building_trains[bt.idx()].iter().copied().filter(|l| p.line_unit(defs, *l).is_some()).collect()
}

/// Index into the player's tiers of `line` that an upgrade to `target` reaches.
fn upgrade_level(defs: &Defs, world: &World, player: PlayerId, target: UnitTypeId) -> (UnitLineId, usize) {
    let line = defs.unit_line[target.idx()];
    let era = defs.unit(target).era;
    let tiers = &world.players[player as usize].line_tiers[line.idx()];
    let idx = tiers.iter().rposition(|t| defs.unit(*t).era <= era).unwrap_or(0);
    (line, idx)
}

/// Can `player` start researching `tech` (ignoring where, queue space and cost)?
pub fn tech_status(defs: &Defs, world: &World, player: PlayerId, tech: TechId) -> Result<(), String> {
    let Some(p) = world.players.get(player as usize) else { return Err("No such player".into()) };
    if tech.idx() >= defs.techs.len() {
        return Err("Unknown technology".into());
    }
    if p.has_tech(tech) {
        return Err("Already researched".into());
    }
    if p.researching.get(tech.idx()).copied().unwrap_or(false) {
        return Err("Already being researched".into());
    }
    let td = defs.tech(tech);
    if td.era > p.era {
        return Err(format!("Requires the {}", era_name(defs, td.era)));
    }
    for r in &defs.tech_requires[tech.idx()] {
        if !p.has_tech(*r) {
            return Err(format!("Requires {}", defs.tech(*r).name));
        }
    }
    if let Some(target) = td.upgrade_to {
        let (line, idx) = upgrade_level(defs, world, player, target);
        if p.line_unit(defs, line).is_none() {
            return Err("Unit line not yet available".into());
        }
        if idx <= p.line_level[line.idx()] as usize {
            return Err("Already upgraded".into());
        }
    }
    Ok(())
}

pub fn available_techs(defs: &Defs, world: &World, player: PlayerId, building: EntityId) -> Vec<TechId> {
    let Some(bt) = building_ok(world, player, building) else { return vec![] };
    defs.building_techs[bt.idx()].iter().copied().filter(|t| tech_status(defs, world, player, *t).is_ok()).collect()
}

// ---------------------------------------------------------------------------
// Queues
// ---------------------------------------------------------------------------

/// Unit cost for `player`, including `ship_cost_half_timber`.
pub fn train_cost(defs: &Defs, world: &World, player: PlayerId, ut: UnitTypeId) -> Res {
    let mut c = world.unit_cost(defs, player, ut);
    if defs.unit(ut).domain == Domain::Water && world.players[player as usize].mods.has_special("ship_cost_half_timber") {
        c.timber = (c.timber * SHIP_TIMBER_MULT).round();
    }
    c
}

/// Current cost of a queue item (used when no paid amount was recorded).
fn item_cost(defs: &Defs, world: &World, player: PlayerId, item: ProdItem) -> Res {
    let p = &world.players[player as usize];
    match item {
        ProdItem::Train(line) => p.line_unit(defs, line).map_or(Res::ZERO, |ut| train_cost(defs, world, player, ut)),
        ProdItem::Research(t) => world.tech_cost(defs, player, t),
        ProdItem::AdvanceEra => world.era_cost(defs, player).unwrap_or(Res::ZERO),
    }
}

/// Seconds a queue item takes for `player`; None if the item can no longer complete.
pub fn item_time(defs: &Defs, world: &World, player: PlayerId, item: ProdItem) -> Option<f32> {
    let p = world.players.get(player as usize)?;
    match item {
        ProdItem::Train(line) => p.line_unit(defs, line).map(|ut| world.train_time(defs, player, ut)),
        ProdItem::Research(t) => (!p.has_tech(t)).then(|| world.tech_time(defs, player, t)),
        ProdItem::AdvanceEra => world.era_cost(defs, player).map(|_| world.era_time(defs, player)),
    }
}

/// Fraction (0..1) of the front item of a building's queue that is done.
pub fn queue_progress(defs: &Defs, world: &World, building: EntityId) -> f32 {
    let Some(e) = world.entities.get(building) else { return 0.0 };
    let Some(b) = e.building.as_ref() else { return 0.0 };
    let Some(item) = b.queue.front() else { return 0.0 };
    match item_time(defs, world, e.owner, *item) {
        Some(t) if t > 0.0 => (b.prod_progress / t).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// Population in use including queued units (`PlayerState::pop`, which already
/// contains `reserved_pop`).
pub fn pop_used(world: &World, player: PlayerId) -> u32 {
    world.players.get(player as usize).map_or(0, |p| p.pop)
}

/// Move `pop` of a player's queue reservation out of `pop`/`reserved_pop`
/// (cancelled, dropped or finished item). Never releases more than is reserved,
/// so `pop - reserved_pop` (the live units) is preserved.
fn release_reservation(world: &mut World, player: PlayerId, pop: u32) {
    let p = &mut world.players[player as usize];
    let r = pop.min(p.reserved_pop);
    p.reserved_pop -= r;
    p.pop = p.pop.saturating_sub(r);
}

/// Make `queue_paid` parallel to `queue` (re-pricing items if another system edited the queue).
fn sync_paid(defs: &Defs, world: &mut World, building: EntityId) {
    let Some(e) = world.entities.get(building) else { return };
    let Some(b) = e.building.as_ref() else { return };
    if b.queue_paid.len() == b.queue.len() || e.owner == NEUTRAL || e.owner as usize >= world.players.len() {
        return;
    }
    let owner = e.owner;
    let paid = b.queue.iter().map(|it| item_cost(defs, world, owner, *it)).collect();
    world.entities.get_mut(building).unwrap().b_mut().queue_paid = paid;
}

fn push_item(defs: &Defs, world: &mut World, building: EntityId, item: ProdItem, paid: Res) {
    sync_paid(defs, world, building);
    let b = world.entities.get_mut(building).unwrap().b_mut();
    b.queue.push_back(item);
    b.queue_paid.push_back(paid);
}

fn own_constructed(world: &World, player: PlayerId, building: EntityId) -> Result<BuildingTypeId, CommandError> {
    match world.entities.get(building) {
        Some(e) if !e.dead && e.is_building() => {
            if e.owner != player || player as usize >= world.players.len() {
                Err(CommandError::NotOwner)
            } else if !e.is_constructed() {
                Err(unavailable("Still under construction"))
            } else {
                Ok(e.building_type().unwrap())
            }
        }
        _ => Err(CommandError::InvalidTarget),
    }
}

fn queue_len(world: &World, building: EntityId) -> usize {
    world.entities.get(building).map_or(0, |e| e.b().queue.len())
}

fn queue_limit(defs: &Defs) -> usize {
    (defs.rules.queue_limit as usize).max(1)
}

fn enqueue_one_unit(defs: &Defs, world: &mut World, player: PlayerId, building: EntityId, line: UnitLineId) -> Result<(), CommandError> {
    if queue_len(world, building) >= queue_limit(defs) {
        return Err(CommandError::QueueFull);
    }
    let p = &world.players[player as usize];
    let Some(ut) = p.line_unit(defs, line) else { return Err(unavailable("Unit not available yet")) };
    let pop = defs.unit(ut).pop as u32;
    // `pop` already includes units queued elsewhere
    if pop > 0 && p.pop + pop > p.mods.pop_cap {
        return Err(CommandError::PopCapReached);
    }
    let cost = train_cost(defs, world, player, ut);
    if !p.res.covers(&cost) {
        return Err(CommandError::CannotAfford);
    }
    pay(world, player, cost);
    let p = &mut world.players[player as usize];
    p.pop += pop;
    p.reserved_pop += pop;
    push_item(defs, world, building, ProdItem::Train(line), cost);
    Ok(())
}

pub fn queue_train(defs: &Defs, world: &mut World, player: PlayerId, building: EntityId, line: UnitLineId, count: u8) -> Result<(), CommandError> {
    own_constructed(world, player, building)?;
    if !trainable_lines(defs, world, player, building).contains(&line) {
        return Err(unavailable("That unit cannot be trained here"));
    }
    let mut queued = 0;
    for _ in 0..count.max(1) {
        match enqueue_one_unit(defs, world, player, building, line) {
            Ok(()) => queued += 1,
            Err(e) if queued == 0 => return Err(e),
            Err(_) => break,
        }
    }
    Ok(())
}

pub fn queue_research(defs: &Defs, world: &mut World, player: PlayerId, building: EntityId, tech: TechId) -> Result<(), CommandError> {
    let bt = own_constructed(world, player, building)?;
    if tech.idx() >= defs.techs.len() {
        return Err(CommandError::InvalidTarget);
    }
    if !defs.building_techs[bt.idx()].contains(&tech) {
        return Err(unavailable("That technology is not researched here"));
    }
    tech_status(defs, world, player, tech).map_err(CommandError::NotAvailable)?;
    let td = defs.tech(tech);
    let instant = td.upgrade_to.is_some() && world.players[player as usize].mods.has_special("instant_upgrade");
    if !instant && queue_len(world, building) >= queue_limit(defs) {
        return Err(CommandError::QueueFull);
    }
    let cost = world.tech_cost(defs, player, tech);
    if !world.players[player as usize].res.covers(&cost) {
        return Err(CommandError::CannotAfford);
    }
    pay(world, player, cost);
    if instant {
        complete_research(defs, world, player, tech);
        return Ok(());
    }
    world.players[player as usize].researching[tech.idx()] = true;
    push_item(defs, world, building, ProdItem::Research(tech), cost);
    Ok(())
}

pub fn queue_era(defs: &Defs, world: &mut World, player: PlayerId, building: EntityId) -> Result<(), CommandError> {
    let bt = own_constructed(world, player, building)?;
    if !defs.building(bt).advances_era {
        return Err(unavailable("Eras cannot be advanced here"));
    }
    let p = &world.players[player as usize];
    if p.era_researching {
        return Err(unavailable("Already advancing to the next era"));
    }
    let Some(cost) = world.era_cost(defs, player) else { return Err(unavailable("No further eras")) };
    let next = &defs.eras[p.era as usize + 1];
    let have = p.non_upgrade_techs(defs);
    if have < next.min_techs as u32 {
        return Err(unavailable(format!("{} requires {} researched technologies ({have} so far)", next.name, next.min_techs)));
    }
    if queue_len(world, building) >= queue_limit(defs) {
        return Err(CommandError::QueueFull);
    }
    if !p.res.covers(&cost) {
        return Err(CommandError::CannotAfford);
    }
    pay(world, player, cost);
    world.players[player as usize].era_researching = true;
    push_item(defs, world, building, ProdItem::AdvanceEra, cost);
    Ok(())
}

fn item_pop(defs: &Defs, world: &World, player: PlayerId, line: UnitLineId) -> u32 {
    let p = &world.players[player as usize];
    p.line_unit(defs, line).or_else(|| p.line_tiers[line.idx()].first().copied()).map_or(0, |ut| defs.unit(ut).pop as u32)
}

pub fn cancel_queue(defs: &Defs, world: &mut World, player: PlayerId, building: EntityId, index: usize) -> Result<(), CommandError> {
    match world.entities.get(building) {
        Some(e) if !e.dead && e.is_building() => {
            if e.owner != player || player as usize >= world.players.len() {
                return Err(CommandError::NotOwner);
            }
            if index >= e.b().queue.len() {
                return Err(CommandError::InvalidTarget);
            }
        }
        _ => return Err(CommandError::InvalidTarget),
    }
    sync_paid(defs, world, building);
    let b = world.entities.get_mut(building).unwrap().b_mut();
    let item = b.queue.remove(index).unwrap();
    let paid = b.queue_paid.remove(index).unwrap_or(Res::ZERO);
    if index == 0 {
        b.prod_progress = 0.0;
    }
    refund(world, player, paid);
    match item {
        ProdItem::Train(line) => {
            let pop = item_pop(defs, world, player, line);
            release_reservation(world, player, pop);
        }
        ProdItem::Research(t) => world.players[player as usize].researching[t.idx()] = false,
        ProdItem::AdvanceEra => world.players[player as usize].era_researching = false,
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Completion
// ---------------------------------------------------------------------------

fn complete_research(defs: &Defs, world: &mut World, player: PlayerId, tech: TechId) {
    let p = &mut world.players[player as usize];
    p.techs[tech.idx()] = true;
    p.researching[tech.idx()] = false;
    p.mods_dirty = true;
    p.stats.techs_researched += 1;
    world.push_event(GameEvent::ResearchComplete { player, tech });
    if let Some(target) = defs.tech(tech).upgrade_to {
        apply_line_upgrade(defs, world, player, target);
    }
}

/// Raise the line level of `target`'s line and convert existing units (hp fraction kept).
fn apply_line_upgrade(defs: &Defs, world: &mut World, player: PlayerId, target: UnitTypeId) {
    let (line, idx) = upgrade_level(defs, world, player, target);
    let p = &mut world.players[player as usize];
    let level = (p.line_level[line.idx()] as usize).max(idx);
    p.line_level[line.idx()] = level as u8;
    let Some(&new_ut) = p.line_tiers[line.idx()].get(level) else { return };
    let new_era = defs.unit(new_ut).era;
    let new_max = world.unit_type_stat(defs, player, new_ut, UnitStat::Hp);
    let mut convert: Vec<(EntityId, f32, UnitTypeId)> = Vec::new();
    for e in world.entities.iter() {
        if e.owner != player || e.dead {
            continue;
        }
        let EntityKind::Unit(ut) = e.kind else { continue };
        if ut == new_ut || defs.unit_line[ut.idx()] != line || defs.unit(ut).era > new_era {
            continue;
        }
        let old_max = world.unit_type_stat(defs, player, ut, UnitStat::Hp).max(1e-3);
        convert.push((e.id, (e.hp / old_max).clamp(0.0, 1.0), ut));
    }
    let mut pop = world.players[player as usize].pop as i64;
    for (id, frac, old) in convert {
        if let Some(e) = world.entities.get_mut(id) {
            e.kind = EntityKind::Unit(new_ut);
            e.hp = (frac * new_max).max(if frac > 0.0 { 1e-3 } else { 0.0 });
            pop += defs.unit(new_ut).pop as i64 - defs.unit(old).pop as i64;
        }
    }
    world.players[player as usize].pop = pop.max(0) as u32;
}

/// World position for a unit of type `ut` produced at `building`: the walkable
/// (or, for ships, navigable) tile around the footprint nearest `toward`
/// (default: the building's south side).
pub fn spawn_pos_near(defs: &Defs, world: &World, building: EntityId, domain: Domain, toward: Option<Vec2>) -> Option<Vec2> {
    let e = world.entities.get(building)?;
    let bt = e.building_type()?;
    let fp = defs.building(bt).footprint;
    let origin = e.b().origin;
    let toward = toward.unwrap_or(e.pos + Vec2::new(0.0, fp.1 as f32 * 0.5 + 2.0));
    let ok = |x: i32, y: i32| match domain {
        Domain::Land => world.map.land_walkable(x, y),
        Domain::Water => world.map.water_navigable(x, y),
        Domain::Air => world.map.in_bounds(x, y),
    };
    let (w, h) = (fp.0 as i32, fp.1 as i32);
    for ring in 1..=6 {
        let mut best: Option<(f32, IVec2)> = None;
        let (x0, y0, x1, y1) = (origin.x - ring, origin.y - ring, origin.x + w - 1 + ring, origin.y + h - 1 + ring);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if x != x0 && x != x1 && y != y0 && y != y1 {
                    continue;
                }
                if !ok(x, y) {
                    continue;
                }
                let t = IVec2::new(x, y);
                let d = Map::center(t).distance_squared(toward);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, t));
                }
            }
        }
        if let Some((_, t)) = best {
            return Some(Map::center(t));
        }
    }
    None
}

fn spawn_pos_for(defs: &Defs, world: &World, building: EntityId, ut: UnitTypeId, toward: Option<Vec2>) -> Vec2 {
    spawn_pos_near(defs, world, building, defs.unit(ut).domain, toward).unwrap_or_else(|| {
        let e = world.entities.get(building).unwrap();
        let fp = defs.building(e.building_type().unwrap()).footprint;
        e.pos + Vec2::new(0.0, fp.1 as f32 * 0.5 + 0.5)
    })
}

fn finish_train(defs: &Defs, world: &mut World, building: EntityId, owner: PlayerId, line: UnitLineId) {
    // the reservation becomes a live unit: release it, `spawn_unit` adds the pop back
    let pop = item_pop(defs, world, owner, line);
    release_reservation(world, owner, pop);
    let Some(ut) = world.players[owner as usize].line_unit(defs, line) else { return };
    let rally = world.entities.get(building).and_then(|e| e.b().rally);
    let pos = spawn_pos_for(defs, world, building, ut, rally);
    let id = world.spawn_unit(defs, owner, ut, pos);
    if let Some(r) = rally {
        let class = defs.unit(ut).class;
        let gather_target = world.building_at(Map::tile_of(r)).filter(|b| {
            world.entities.get(*b).is_some_and(|be| {
                be.owner == owner
                    && !be.dead
                    && be.is_constructed()
                    && be.building_type().and_then(|bt| defs.building(bt).gather.as_ref()).is_some_and(|g| economy::class_can_gather(class, g))
            })
        });
        let order = match gather_target {
            Some(b) if class.is_civilian() => Order::Gather { building: b },
            _ => Order::Move { target: r, attack_move: false },
        };
        behavior::issue(world, id, order, false);
    }
    let p = &mut world.players[owner as usize];
    p.stats.units_trained += 1;
    world.push_event(GameEvent::UnitTrained { player: owner, id });
}

fn finish_era(defs: &Defs, world: &mut World, player: PlayerId) {
    let last = defs.era_count().saturating_sub(1);
    let p = &mut world.players[player as usize];
    p.era_researching = false;
    if p.era >= last {
        return;
    }
    p.era += 1;
    p.mods_dirty = true;
    let era = p.era;
    world.push_event(GameEvent::EraAdvanced { player, era });
}

/// Re-derive population (units + queued) and queue reservations (pop, research and
/// era flags) from the entity list and live queues.
///
/// Units flagged dead but not yet removed still count: `World::cleanup_dead`
/// subtracts their pop at the end of the tick. Queues of dead buildings do not
/// count (`cleanup_dead` releases nothing for them).
fn recompute_reservations(defs: &Defs, world: &mut World) {
    let np = world.players.len();
    let mut units = vec![0u32; np];
    let mut pop = vec![0u32; np];
    let mut era = vec![false; np];
    let mut research: Vec<(usize, TechId)> = Vec::new();
    for e in world.entities.iter() {
        if e.owner == NEUTRAL || e.owner as usize >= np {
            continue;
        }
        let pi = e.owner as usize;
        let b = match e.kind {
            EntityKind::Unit(ut) => {
                units[pi] += defs.unit(ut).pop as u32;
                continue;
            }
            EntityKind::Building(_) if e.dead => continue,
            EntityKind::Building(_) => match e.building.as_ref() {
                Some(b) => b,
                None => continue,
            },
        };
        for item in &b.queue {
            match *item {
                ProdItem::Train(line) => pop[pi] += item_pop(defs, world, e.owner, line),
                ProdItem::Research(t) => research.push((pi, t)),
                ProdItem::AdvanceEra => era[pi] = true,
            }
        }
    }
    for (pi, p) in world.players.iter_mut().enumerate() {
        p.reserved_pop = pop[pi];
        p.pop = units[pi] + pop[pi];
        p.era_researching = era[pi];
        p.researching.iter_mut().for_each(|r| *r = false);
    }
    for (pi, t) in research {
        if let Some(r) = world.players[pi].researching.get_mut(t.idx()) {
            *r = true;
        }
    }
}

pub fn update(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    recompute_reservations(defs, world);
    let np = world.players.len();
    for i in 0..world.entities.capacity() {
        let Some(e) = world.entities.by_index(i) else { continue };
        if e.dead || !e.is_building() || !e.is_constructed() {
            continue;
        }
        let (id, owner) = (e.id, e.owner);
        let b = world.entities.by_index_mut(i).unwrap().b_mut();
        if b.disabled > 0.0 {
            b.disabled = (b.disabled - dt).max(0.0);
            if b.disabled > 0.0 {
                continue;
            }
        }
        if b.queue.is_empty() {
            b.prod_progress = 0.0;
            // another system (e.g. capture) may have emptied the queue directly
            b.queue_paid.clear();
            continue;
        }
        if owner == NEUTRAL || owner as usize >= np || !world.players[owner as usize].alive {
            continue;
        }
        let b = world.entities.by_index(i).unwrap().b();
        let item = *b.queue.front().unwrap();
        let progress = b.prod_progress + dt;
        let Some(total) = item_time(defs, world, owner, item) else {
            // the item can no longer complete (e.g. captured building): drop it with a refund
            sync_paid(defs, world, id);
            let b = world.entities.by_index_mut(i).unwrap().b_mut();
            b.queue.pop_front();
            let paid = b.queue_paid.pop_front().unwrap_or(Res::ZERO);
            b.prod_progress = 0.0;
            refund(world, owner, paid);
            if let ProdItem::Train(line) = item {
                let pop = item_pop(defs, world, owner, line);
                release_reservation(world, owner, pop);
            }
            continue;
        };
        if progress + 1e-4 < total {
            world.entities.by_index_mut(i).unwrap().b_mut().prod_progress = progress;
            continue;
        }
        sync_paid(defs, world, id);
        let b = world.entities.by_index_mut(i).unwrap().b_mut();
        b.queue.pop_front();
        b.queue_paid.pop_front();
        b.prod_progress = 0.0;
        match item {
            ProdItem::Train(line) => finish_train(defs, world, id, owner, line),
            ProdItem::Research(t) => complete_research(defs, world, owner, t),
            ProdItem::AdvanceEra => finish_era(defs, world, owner),
        }
    }
    update_leaders(defs, world, dt);
}

// ---------------------------------------------------------------------------
// Governments and leaders
// ---------------------------------------------------------------------------

/// The player's first constructed government seat (Capitol), in slot order.
pub fn government_seat(defs: &Defs, world: &World, player: PlayerId) -> Option<EntityId> {
    world
        .entities
        .iter()
        .find(|e| {
            e.owner == player && !e.dead && e.is_constructed() && e.building_type().is_some_and(|bt| defs.building(bt).government_seat)
        })
        .map(|e| e.id)
}

fn spawn_leader(defs: &Defs, world: &mut World, player: PlayerId, seat: EntityId) -> Option<EntityId> {
    let gov = world.players[player as usize].government?;
    let ut = defs.unit_id(&defs.government(gov).leader)?;
    let pos = spawn_pos_for(defs, world, seat, ut, None);
    let id = world.spawn_unit(defs, player, ut, pos);
    let p = &mut world.players[player as usize];
    p.leader = Some(id);
    p.leader_respawn = None;
    Some(id)
}

pub fn choose_government(defs: &Defs, world: &mut World, player: PlayerId, gov: GovernmentId) -> Result<(), CommandError> {
    if gov.idx() >= defs.governments.len() || player as usize >= world.players.len() {
        return Err(CommandError::InvalidTarget);
    }
    let Some(seat) = government_seat(defs, world, player) else {
        let name = defs.buildings.iter().find(|b| b.government_seat).map_or("government seat", |b| b.name.as_str());
        return Err(unavailable(format!("Requires a completed {name}")));
    };
    let gd = defs.government(gov);
    let p = &world.players[player as usize];
    if gd.tier > p.mods.gov_tier {
        return Err(unavailable(format!("{} requires government tier {}", gd.name, gd.tier)));
    }
    if p.government == Some(gov) {
        return Err(unavailable(format!("{} is already your government", gd.name)));
    }
    let old_leader = p.leader;
    let p = &mut world.players[player as usize];
    p.government = Some(gov);
    p.mods_dirty = true;
    p.leader = None;
    p.leader_respawn = None;
    if let Some(l) = old_leader {
        if world.entities.alive(l) {
            world.kill(l, None);
            // retiring a leader is not a combat loss
            let st = &mut world.players[player as usize].stats;
            st.units_lost = st.units_lost.saturating_sub(1);
        }
    }
    world.push_event(GameEvent::GovernmentAdopted { player, government: gov });
    // apply the new government's effects before the leader appears
    world.refresh_mods(defs);
    spawn_leader(defs, world, player, seat);
    Ok(())
}

fn update_leaders(defs: &Defs, world: &mut World, dt: f32) {
    for pi in 0..world.players.len() {
        let p = &world.players[pi];
        if !p.alive || p.government.is_none() {
            continue;
        }
        if p.leader.is_some_and(|l| world.entities.alive(l)) {
            continue;
        }
        let player = pi as PlayerId;
        let respawn = p.leader_respawn;
        let remaining = match respawn {
            None => {
                world.players[pi].leader = None;
                world.players[pi].leader_respawn = Some(LEADER_RESPAWN_SECS);
                continue;
            }
            Some(t) => t - dt,
        };
        if remaining > 1e-4 {
            world.players[pi].leader_respawn = Some(remaining);
            continue;
        }
        world.players[pi].leader_respawn = Some(0.0);
        if let Some(seat) = government_seat(defs, world, player) {
            spawn_leader(defs, world, player, seat);
        }
    }
}
