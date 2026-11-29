//! Capturing weakened enemy buildings and transferring ownership.
//!
//! Capturers are units with `Order::Capture` and `Ability::Capture`. While the
//! target is above `rules.capture_hp_frac` (or cannot be captured at all, e.g.
//! wonders) they attack it instead. Adjacent capturers (edge distance ≤
//! `CAPTURE_REACH`) accumulate `BuildingState::capture` at 1 s/s (×2 with the
//! `fast_capture` special; several capturers: ×1.25 for two, ×1.5 max), unless an
//! enemy fighter is within `CAPTURE_BLOCK_RADIUS` (progress holds) or capturers of
//! mutually hostile players contest it (progress holds). Allied capturers pool
//! their rate for the player already holding progress (else the lowest player id).
//! Progress decays at 1 s/s while no one is capturing. At `rules.capture_time`
//! the building — and, for a City Center, every building of the same owner
//! linked to it via `BuildingState::city` — changes owner.

use super::*;
use crate::defs::BuildingCategory;
use crate::entity::{Order, ProdItem};
use crate::events::GameEvent;

/// Can units of `capturer` capture `b` right now (enemy, constructed, not a wonder, below the hp threshold)?
/// Any building that grants wonder points counts as a wonder, whatever its category.
pub fn can_capture(defs: &Defs, world: &World, capturer: PlayerId, b: &Entity) -> bool {
    let Some(bt) = b.building_type() else { return false };
    if b.dead || !b.is_constructed() || !world.is_enemy(capturer, b.owner) {
        return false;
    }
    let bd = defs.building(bt);
    if bd.category == BuildingCategory::Wonder || bd.wonder_points > 0 {
        return false;
    }
    b.hp < defs.rules.capture_hp_frac * world.max_hp(defs, b)
}

fn has_capture_ability(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|ut| defs.unit(ut).abilities.iter().any(|a| matches!(a, Ability::Capture)))
}

pub(super) fn update(defs: &Defs, world: &mut World, ctx: &Ctx) {
    let dt = world.dt(defs);
    // (building, player, capturer) for adjacent capturers this tick
    let mut attempts: Vec<(EntityId, PlayerId, EntityId)> = Vec::new();
    let mut retarget: Vec<(usize, Option<EntityId>)> = Vec::new();
    let mut finished: Vec<usize> = Vec::new();
    {
        let w: &World = world;
        for (i, slot) in w.entities.slots().iter().enumerate() {
            let Some(e) = slot else { continue };
            let Some(Order::Capture { target }) = e.unit.as_ref().map(|u| &u.order) else { continue };
            if e.dead || !e.on_map() {
                continue;
            }
            let target = *target;
            let b = w.entities.get(target).filter(|b| !b.dead);
            let Some(b) = b else {
                if e.target.is_some() {
                    retarget.push((i, None));
                }
                continue;
            };
            if b.is_building() && w.is_friendly(e.owner, b.owner) {
                // captured (by us or an ally): the order is complete
                finished.push(i);
                continue;
            }
            if has_capture_ability(defs, e) && can_capture(defs, w, e.owner, b) {
                if e.target.is_some() {
                    retarget.push((i, None));
                }
                if w.edge_distance(defs, e.pos, b) <= CAPTURE_REACH {
                    attempts.push((target, e.owner, e.id));
                }
            } else {
                let want = can_attack(defs, w, e, b).then_some(target);
                if want != e.target {
                    retarget.push((i, want));
                }
            }
        }
    }
    for (i, t) in retarget {
        if let Some(e) = world.entities.by_index_mut(i) {
            e.target = t;
        }
    }
    for i in finished {
        if let Some(e) = world.entities.by_index_mut(i) {
            complete_order(e);
        }
    }

    attempts.sort();
    let mut touched: Vec<EntityId> = Vec::new();
    let mut k = 0;
    while k < attempts.len() {
        let b = attempts[k].0;
        let mut end = k;
        while end < attempts.len() && attempts[end].0 == b {
            end += 1;
        }
        let group = &attempts[k..end];
        k = end;
        touched.push(b);
        // hostile capturers contest each other: hold
        if group.iter().any(|x| group.iter().any(|y| ctx.enemy(x.1, y.1))) {
            continue;
        }
        // allied capturers cooperate; the building goes to whoever already holds
        // progress, else to the lowest player id (group is sorted by player)
        let Some(be) = world.entities.get(b) else { continue };
        let holder = be.b().capture.map(|c| c.0).filter(|p| group.iter().any(|a| a.1 == *p));
        let player = holder.unwrap_or(group[0].1);
        // an earlier group this tick may have captured the city this building belongs
        // to, which already transferred it: never accumulate progress on own buildings
        if !can_capture(defs, world, player, be) {
            continue;
        }
        if defenders_near(defs, world, ctx, player, b) {
            continue; // blocked: hold
        }
        let n = group.len() as f32;
        let mut rate = (1.0 + 0.25 * (n - 1.0)).min(1.5);
        if Ctx::flag(&ctx.fast_capture, player) {
            rate *= 2.0;
        }
        let Some(be) = world.entities.get_mut(b) else { continue };
        let (victim, pos) = (be.owner, be.pos);
        let bs = be.b_mut();
        let prev = match bs.capture {
            Some((p, s)) if p == player => s,
            _ => 0.0,
        };
        let progress = prev + rate * dt;
        if progress + 1e-4 >= defs.rules.capture_time {
            bs.capture = None;
            transfer_building(defs, world, b, player);
        } else {
            bs.capture = Some((player, progress));
            // a capture takes no hp, so warn the owner explicitly (shares the damage throttle)
            super::damage::notify_under_attack(world, victim, pos);
        }
    }

    // decay progress on buildings nobody is working on
    touched.sort();
    for e in world.entities.iter_mut() {
        let Some(bs) = e.building.as_mut() else { continue };
        let Some((p, s)) = bs.capture else { continue };
        if touched.binary_search(&e.id).is_ok() {
            continue;
        }
        let s = s - dt;
        bs.capture = if s > 0.0 { Some((p, s)) } else { None };
    }
}

/// Is an enemy (to `player`) fighter within `CAPTURE_BLOCK_RADIUS` of building `b`?
fn defenders_near(defs: &Defs, world: &World, ctx: &Ctx, player: PlayerId, b: EntityId) -> bool {
    let Some(be) = world.entities.get(b) else { return false };
    let reach = CAPTURE_BLOCK_RADIUS + world.radius(defs, be) + 1.5;
    let mut found = false;
    world.spatial.query(be.pos, reach, |j| {
        if found {
            return;
        }
        let Some(t) = world.entities.by_index(j) else { return };
        let Some(ut) = t.unit_type() else { return };
        if t.dead || !t.on_map() || !ctx.enemy(player, t.owner) || !is_fighter(defs.unit(ut).class) {
            return;
        }
        if world.edge_distance(defs, t.pos, be) <= CAPTURE_BLOCK_RADIUS {
            found = true;
        }
    });
    found
}

/// Advance a unit to its next queued order (or Idle) after finishing a capture.
fn complete_order(e: &mut Entity) {
    e.target = None;
    if let Some(u) = e.unit.as_mut() {
        u.order = u.queue.pop_front().unwrap_or(Order::Idle);
        u.path.clear();
        u.path_idx = 0;
        u.path_goal = None;
    }
}

/// Transfer a building to `new_owner` as a capture: the building is set to 50 % hp,
/// its garrison is ejected, its production queue cleared (nothing refunded) and its
/// workers released. Capturing a City Center also transfers every building of the
/// old owner linked to it (`BuildingState::city`), updates city counts and capitals
/// and emits `CityCaptured`.
pub fn transfer_building(defs: &Defs, world: &mut World, building: EntityId, new_owner: PlayerId) {
    let Some(e) = world.entities.get(building) else { return };
    let Some(bt) = e.building_type() else { return };
    let old = e.owner;
    if e.dead || old == new_owner || new_owner == NEUTRAL || new_owner as usize >= world.players.len() {
        return;
    }
    let is_city = defs.building(bt).is_city;
    let mut flips = vec![building];
    if is_city {
        for o in world.entities.iter() {
            if o.id != building && !o.dead && o.owner == old && o.building.as_ref().is_some_and(|b| b.city == Some(building)) {
                flips.push(o.id);
            }
        }
    }
    for &id in &flips {
        flip_one(defs, world, id, old, new_owner, id == building);
    }

    if is_city {
        let was_capital = world.entities.get(building).is_some_and(|e| e.b().is_capital);
        if old != NEUTRAL {
            let p = &mut world.players[old as usize];
            p.city_count = p.city_count.saturating_sub(1);
            if p.capital == Some(building) || was_capital {
                p.capital = None;
                reassign_capital(defs, world, old, building);
            }
        }
        let np = &mut world.players[new_owner as usize];
        np.city_count += 1;
        np.stats.cities_captured += 1;
        let becomes_capital = np.capital.is_none();
        if becomes_capital {
            np.capital = Some(building);
        }
        if let Some(b) = world.entities.get_mut(building).and_then(|e| e.building.as_mut()) {
            b.is_capital = becomes_capital;
        }
        world.push_event(GameEvent::CityCaptured { city: building, from: old, to: new_owner });
    } else {
        let name = defs.building(bt).name.clone();
        if old != NEUTRAL {
            world.notice(old, format!("{name} was captured by the enemy"));
        }
        world.notice(new_owner, format!("{name} captured"));
    }

    // capturers of the transferred buildings are done
    let done: Vec<usize> = world
        .entities
        .slots()
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let e = s.as_ref()?;
            match e.unit.as_ref()?.order {
                Order::Capture { target } if flips.contains(&target) && world.is_friendly(e.owner, new_owner) => Some(i),
                _ => None,
            }
        })
        .collect();
    for i in done {
        if let Some(e) = world.entities.by_index_mut(i) {
            complete_order(e);
        }
    }

    world.territory.dirty = true;
    if old != NEUTRAL {
        world.players[old as usize].mods_dirty = true;
    }
    world.players[new_owner as usize].mods_dirty = true;
}

/// Change the owner of one building, ejecting its garrison and clearing its queue.
fn flip_one(defs: &Defs, world: &mut World, id: EntityId, old: PlayerId, new: PlayerId, primary: bool) {
    let Some(e) = world.entities.get(id) else { return };
    let Some(bt) = e.building_type() else { return };
    let frac = (e.hp / world.max_hp(defs, e).max(1.0)).clamp(0.0, 1.0);
    let fp = defs.building(bt).footprint;
    let half = fp.0.max(fp.1) as f32 * 0.5 + 0.7;
    let center = e.pos;

    let e = world.entities.get_mut(id).unwrap();
    e.owner = new;
    e.target = None;
    e.attack_cooldown = 0.0;
    let bs = e.b_mut();
    let garrison = std::mem::take(&mut bs.garrison);
    let workers = std::mem::take(&mut bs.workers);
    let queue = std::mem::take(&mut bs.queue);
    bs.prod_progress = 0.0;
    bs.rally = None;
    bs.capture = None;

    let max_new = world.building_type_stat(defs, new, bt, BuildingStat::Hp);
    let e = world.entities.get_mut(id).unwrap();
    e.hp = if primary { 0.5 * max_new } else { (frac * max_new).max(1.0) };

    // eject the garrison (it keeps its owner)
    for (k, g) in garrison.iter().enumerate() {
        let a = k as f32 * 0.9;
        let pos = world.map.clamp_pos(center + Vec2::new(a.cos(), a.sin()) * half);
        if let Some(ge) = world.entities.get_mut(*g) {
            ge.pos = pos;
            ge.prev_pos = pos;
            ge.target = None;
            if let Some(u) = ge.unit.as_mut() {
                u.garrisoned_in = None;
                u.order = Order::Idle;
                u.queue.clear();
                u.path.clear();
                u.path_idx = 0;
                u.path_goal = None;
            }
        }
    }
    // release workers
    for w in workers {
        if let Some(u) = world.entities.get_mut(w).and_then(|we| we.unit.as_mut()) {
            if matches!(u.order, Order::Gather { building } if building == id) {
                u.order = Order::Idle;
            }
        }
    }
    // clear the production queue: nothing refunded, reservations released
    if old != NEUTRAL {
        for item in queue {
            match item {
                ProdItem::Research(t) => {
                    if let Some(r) = world.players[old as usize].researching.get_mut(t.idx()) {
                        *r = false;
                    }
                }
                ProdItem::AdvanceEra => world.players[old as usize].era_researching = false,
                ProdItem::Train(line) => {
                    // queued units reserve population (PlayerState::pop includes them)
                    let p = &mut world.players[old as usize];
                    let pop = p.line_unit(defs, line).map_or(0, |ut| defs.unit(ut).pop as u32);
                    p.pop = p.pop.saturating_sub(pop);
                }
            }
        }
    }
    if !defs.building(bt).effects.is_empty() {
        if old != NEUTRAL {
            world.players[old as usize].mods_dirty = true;
        }
        world.players[new as usize].mods_dirty = true;
    }
}

/// Make the old owner's oldest remaining city its capital (lowest slot index as the
/// deterministic stand-in for "oldest", preferring constructed cities).
fn reassign_capital(defs: &Defs, world: &mut World, player: PlayerId, lost: EntityId) {
    let pick = world
        .cities(defs, player)
        .filter(|c| c.id != lost)
        .min_by_key(|c| (!c.is_constructed(), c.id.index))
        .map(|c| c.id);
    world.players[player as usize].capital = pick;
    if let Some(c) = pick {
        if let Some(b) = world.entities.get_mut(c).and_then(|e| e.building.as_mut()) {
            b.is_capital = true;
        }
    }
}
