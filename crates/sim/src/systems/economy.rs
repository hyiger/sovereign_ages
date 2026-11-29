//! Economy: gathering income (with per-minute caps), trickle income, caravans,
//! rare resources, market trading, scholars.
//!
//! Public API:
//! * `Market` — global buy/sell prices, stored in `World::market`.
//! * `update(defs, world)` — per tick income accounting.
//! * `can_work_at(defs, world, unit, building) -> bool`
//! * `join_workers(defs, world, unit, building) -> bool` / `leave_workers(world, unit)`
//! * `trade_arrived(defs, world, caravan, from, to) -> f32` (called by behavior at each trip end)
//! * `market_sell / market_buy` (called by command application)
//! * `find_gather_building(defs, world, unit, near) -> Option<EntityId>` (auto-assign idle workers)

use crate::defs::Defs;
use crate::ids::*;
use crate::res::{Res, Resource};
use crate::world::World;
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Market {
    /// Gold price to buy 100 units, per resource (Gold/Knowledge unused).
    pub buy: Res,
    /// Gold received for selling 100 units.
    pub sell: Res,
}

pub fn can_work_at(_defs: &Defs, _world: &World, _unit: EntityId, _building: EntityId) -> bool {
    false
}

pub fn join_workers(_defs: &Defs, _world: &mut World, _unit: EntityId, _building: EntityId) -> bool {
    false
}

pub fn leave_workers(_world: &mut World, _unit: EntityId) {}

pub fn find_gather_building(_defs: &Defs, _world: &World, _unit: EntityId, _near: Vec2) -> Option<EntityId> {
    None
}

/// A caravan on `Order::Trade` reached `to` after leaving `from`: credit the trip's gold.
/// Called by behavior; returns the gold credited.
pub fn trade_arrived(_defs: &Defs, _world: &mut World, _unit: EntityId, _from: EntityId, _to: EntityId) -> f32 {
    0.0
}

pub fn market_sell(_defs: &Defs, _world: &mut World, _player: PlayerId, _res: Resource, _amount: f32) -> bool {
    false
}

pub fn market_buy(_defs: &Defs, _world: &mut World, _player: PlayerId, _res: Resource, _amount: f32) -> bool {
    false
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(economy)
}
