//! Unit behaviour: executes each unit's current `Order` as a state machine,
//! delegating to movement (paths), combat (targets), economy (gathering) and
//! production (construction progress).
//!
//! Public API:
//! * `issue(world, unit, order, queue)` — replace or append an order.
//! * `update(defs, world)` — per tick order execution, idle auto-behaviour
//!   (idle workers auto-gather nearby, scouts explore when ordered), defensive
//!   leash, patrol, follow, garrison entry, capture, trade routes.

use crate::defs::Defs;
use crate::entity::Order;
use crate::ids::EntityId;
use crate::world::World;

pub fn issue(world: &mut World, unit: EntityId, order: Order, queue: bool) {
    let Some(e) = world.entities.get_mut(unit) else { return };
    let Some(u) = e.unit.as_mut() else { return };
    if queue && u.order != Order::Idle {
        u.queue.push_back(order);
    } else {
        u.queue.clear();
        u.order = order;
        u.path.clear();
        u.path_idx = 0;
        u.path_goal = None;
        e.target = None;
    }
}

pub fn update(_defs: &Defs, _world: &mut World) {
    // TODO(behavior)
}
