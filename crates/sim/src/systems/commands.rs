//! Validation and application of player commands (shared by UI and AI).

use crate::command::{Command, CommandError, PlayerCommand};
use crate::defs::{Ability, Defs, Domain};
use crate::entity::{EntityKind, Order};
use crate::events::GameEvent;
use crate::ids::*;
use crate::map::Map;
use crate::systems::{behavior, combat, economy, pathfind, production};
use crate::world::World;

/// Filter `units` to live, on-map units owned by `player`.
fn own_units(world: &World, player: PlayerId, units: &[EntityId]) -> Vec<EntityId> {
    let mut v: Vec<EntityId> = units
        .iter()
        .copied()
        .filter(|id| world.entities.get(*id).map_or(false, |e| e.owner == player && e.is_unit() && e.on_map()))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn own_building(world: &World, player: PlayerId, b: EntityId) -> Result<(), CommandError> {
    match world.entities.get(b) {
        Some(e) if e.owner == player && e.is_building() && !e.dead => Ok(()),
        Some(_) => Err(CommandError::NotOwner),
        None => Err(CommandError::InvalidTarget),
    }
}

/// Tiles a group member may be moved off its formation slot to find standing room.
const SLOT_SEARCH_R: i32 = 3;

/// Destination of one member of a group move: its formation `slot`, unless the
/// unit could not stand there (water for land units, land for ships, a building)
/// while it could stand at the clicked `target` — then the nearest tile it can
/// stand on near the slot (else the target itself). Without this a click next to
/// a shore sent the members whose slots fell on the water out to sea, where
/// auto-embarked land units stayed afloat for good.
fn formation_slot(defs: &Defs, world: &World, unit: EntityId, target: glam::Vec2, slot: glam::Vec2) -> glam::Vec2 {
    let Some(domain) = world.entities.get(unit).and_then(|e| e.unit_type()).map(|ut| defs.unit(ut).domain) else { return slot };
    if domain == Domain::Air || !slot.is_finite() || !target.is_finite() {
        return slot;
    }
    let stand = |p: glam::Vec2| pathfind::passable(&world.map, domain, false, Map::tile_of(p));
    if stand(slot) || !stand(target) {
        return slot;
    }
    match pathfind::nearest_passable(&world.map, domain, false, slot, SLOT_SEARCH_R, Some(target)) {
        Some(t) => Map::center(t),
        None => target,
    }
}

fn reject(world: &mut World, player: PlayerId, error: CommandError) {
    world.push_event(GameEvent::CommandRejected { player, error });
}

pub fn apply_all(defs: &Defs, world: &mut World, cmds: &[PlayerCommand]) {
    for c in cmds {
        if (c.player as usize) >= world.players.len() || !world.players[c.player as usize].alive {
            continue;
        }
        if let Err(e) = apply(defs, world, c.player, &c.cmd) {
            reject(world, c.player, e);
        }
    }
}

pub fn apply(defs: &Defs, world: &mut World, player: PlayerId, cmd: &Command) -> Result<(), CommandError> {
    match cmd {
        Command::Move { units, target, queue, attack_move } => {
            let units = own_units(world, player, units);
            // spread destinations in a loose grid so groups do not pile onto one point
            let n = units.len().max(1);
            let side = (n as f32).sqrt().ceil() as i32;
            let spacing = 1.1;
            for (i, u) in units.iter().enumerate() {
                let gx = (i as i32 % side) as f32 - (side - 1) as f32 * 0.5;
                let gy = (i as i32 / side) as f32 - (side - 1) as f32 * 0.5;
                let slot = world.map.clamp_pos(*target + glam::Vec2::new(gx, gy) * spacing);
                let t = formation_slot(defs, world, *u, *target, slot);
                behavior::issue(world, *u, Order::Move { target: t, attack_move: *attack_move }, *queue);
            }
            Ok(())
        }
        Command::Attack { units, target, queue } => {
            if !world.entities.alive(*target) {
                return Err(CommandError::InvalidTarget);
            }
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Attack { target: *target }, *queue);
            }
            Ok(())
        }
        Command::Gather { units, building, queue } => {
            if !world.entities.alive(*building) {
                return Err(CommandError::InvalidTarget);
            }
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Gather { building: *building }, *queue);
            }
            Ok(())
        }
        Command::Build { units, building, origin, queue } => {
            let id = production::place_foundation(defs, world, player, *building, *origin)?;
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Build { target: id }, *queue);
            }
            Ok(())
        }
        Command::Repair { units, target, queue } => {
            own_building(world, player, *target)?;
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Build { target: *target }, *queue);
            }
            Ok(())
        }
        Command::Garrison { units, target } => {
            match world.entities.get(*target) {
                Some(e) if e.is_building() && world.is_friendly(player, e.owner) => {}
                _ => return Err(CommandError::InvalidTarget),
            }
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Garrison { target: *target }, false);
            }
            Ok(())
        }
        Command::Ungarrison { building } => {
            own_building(world, player, *building)?;
            let (garrison, pos, half) = {
                let e = world.entities.get(*building).unwrap();
                let bt = e.building_type().unwrap();
                let f = defs.building(bt).footprint;
                (e.b().garrison.clone(), e.pos, f.0.max(f.1) as f32 * 0.5 + 0.7)
            };
            for (i, g) in garrison.iter().enumerate() {
                if let Some(ge) = world.entities.get_mut(*g) {
                    let a = i as f32 * 0.9;
                    ge.pos = pos + glam::Vec2::new(a.cos(), a.sin()) * half;
                    ge.prev_pos = ge.pos;
                    let u = ge.u_mut();
                    u.garrisoned_in = None;
                    u.order = Order::Idle;
                }
            }
            world.entities.get_mut(*building).unwrap().b_mut().garrison.clear();
            Ok(())
        }
        Command::Patrol { units, target } => {
            for u in own_units(world, player, units) {
                let a = world.entities.get(u).unwrap().pos;
                behavior::issue(world, u, Order::Patrol { a, b: *target, to_b: true }, false);
            }
            Ok(())
        }
        Command::Explore { units, queue } => {
            for u in own_units(world, player, units) {
                let Some(e) = world.entities.get(u) else { continue };
                // only units that can move (a speed of 0 would "explore" forever in place)
                if world.unit_stat(defs, e, crate::defs::UnitStat::Speed) <= 0.0 {
                    continue;
                }
                let exploring = matches!(e.unit.as_ref().map(|u| &u.order), Some(Order::Explore { returning: false, .. }));
                if exploring && !*queue {
                    // already exploring: keep its target and heading (pressing X again, or
                    // a selection mixing explorers with new units), only drop its queue
                    if let Some(us) = world.entities.get_mut(u).and_then(|e| e.unit.as_mut()) {
                        us.queue.clear();
                    }
                    continue;
                }
                behavior::issue(world, u, Order::EXPLORE, *queue);
            }
            Ok(())
        }
        Command::Follow { units, target } => {
            if !world.entities.alive(*target) {
                return Err(CommandError::InvalidTarget);
            }
            for u in own_units(world, player, units) {
                if u != *target {
                    behavior::issue(world, u, Order::Follow { target: *target }, false);
                }
            }
            Ok(())
        }
        Command::Capture { units, target } => {
            if !world.entities.alive(*target) {
                return Err(CommandError::InvalidTarget);
            }
            for u in own_units(world, player, units) {
                let can = world
                    .entities
                    .get(u)
                    .and_then(|e| e.unit_type())
                    .map_or(false, |ut| defs.unit(ut).abilities.iter().any(|a| matches!(a, Ability::Capture)));
                let order = if can { Order::Capture { target: *target } } else { Order::Attack { target: *target } };
                behavior::issue(world, u, order, false);
            }
            Ok(())
        }
        Command::Trade { units, from, to } => {
            own_building(world, player, *from)?;
            own_building(world, player, *to)?;
            let ok = |id: &EntityId| world.entities.get(*id).map_or(false, |e| economy::is_trade_post(defs, e));
            if from == to || !ok(from) || !ok(to) {
                return Err(CommandError::NotAvailable("Trade routes need two different cities or markets".into()));
            }
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::Trade { from: *from, to: *to, to_dest: true }, false);
            }
            Ok(())
        }
        Command::WorkRare { units, tile } => {
            for u in own_units(world, player, units) {
                behavior::issue(world, u, Order::WorkRare { tile: *tile }, false);
            }
            world.players[player as usize].mods_dirty = true;
            Ok(())
        }
        Command::Stop { units } => {
            for u in own_units(world, player, units) {
                economy::leave_workers(world, u);
                behavior::issue(world, u, Order::Idle, false);
            }
            Ok(())
        }
        Command::SetStance { units, stance } => {
            for u in own_units(world, player, units) {
                if let Some(e) = world.entities.get_mut(u) {
                    let pos = e.pos;
                    let us = e.u_mut();
                    us.stance = *stance;
                    us.home = Some(pos);
                }
            }
            Ok(())
        }
        Command::Train { building, line, count } => {
            own_building(world, player, *building)?;
            production::queue_train(defs, world, player, *building, *line, *count)
        }
        Command::Research { building, tech } => {
            own_building(world, player, *building)?;
            production::queue_research(defs, world, player, *building, *tech)
        }
        Command::AdvanceEra { building } => {
            own_building(world, player, *building)?;
            production::queue_era(defs, world, player, *building)
        }
        Command::CancelQueue { building, index } => {
            own_building(world, player, *building)?;
            production::cancel_queue(defs, world, player, *building, *index)
        }
        Command::SetRally { building, pos } => {
            own_building(world, player, *building)?;
            world.entities.get_mut(*building).unwrap().b_mut().rally = Some(*pos);
            Ok(())
        }
        Command::ChooseGovernment { government } => production::choose_government(defs, world, player, *government),
        Command::UseAbility { units, ability, target } => {
            for u in own_units(world, player, units) {
                combat::use_ability(defs, world, u, *ability, *target);
            }
            Ok(())
        }
        Command::MarketSell { res, amount } => {
            if economy::market_sell(defs, world, player, *res, *amount) {
                Ok(())
            } else {
                Err(CommandError::CannotAfford)
            }
        }
        Command::MarketBuy { res, amount } => {
            if economy::market_buy(defs, world, player, *res, *amount) {
                Ok(())
            } else {
                Err(CommandError::CannotAfford)
            }
        }
        Command::Delete { entities } => {
            for id in entities {
                if world.entities.get(*id).map_or(false, |e| e.owner == player) {
                    let is_unit = matches!(world.entities.get(*id).map(|e| e.kind), Some(EntityKind::Unit(_)));
                    if is_unit {
                        economy::leave_workers(world, *id);
                    }
                    world.kill(*id, None);
                }
            }
            Ok(())
        }
        Command::Resign => {
            let ids: Vec<EntityId> = world.owned(player).map(|e| e.id).collect();
            for id in ids {
                world.kill(id, None);
            }
            world.players[player as usize].alive = false;
            world.push_event(GameEvent::PlayerEliminated { player });
            Ok(())
        }
    }
}
