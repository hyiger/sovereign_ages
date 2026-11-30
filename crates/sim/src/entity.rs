//! Entities (units and buildings) and their per-kind state.

use crate::ids::*;
use crate::res::Res;
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityKind {
    Unit(UnitTypeId),
    Building(BuildingTypeId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Stance {
    /// Chase and engage anything in sight.
    #[default]
    Aggressive,
    /// Engage enemies that come in range, return to post afterwards.
    Defensive,
    /// Never move on own initiative; attack only what is in range.
    StandGround,
    /// Never auto-attack (scouts, civilians default).
    Passive,
}

/// What a unit is currently trying to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Order {
    #[default]
    Idle,
    /// Walk to a point. With `attack_move`, engage enemies encountered on the way.
    Move { target: Vec2, attack_move: bool },
    /// Attack a specific entity until it dies or becomes invalid.
    Attack { target: EntityId },
    /// Work at a gather building (farm, lumber camp, mine, well, academy for scholars, dock/fish for boats).
    Gather { building: EntityId },
    /// Construct or repair a building.
    Build { target: EntityId },
    /// Enter a building's garrison.
    Garrison { target: EntityId },
    /// Walk back and forth between two points with attack-move.
    Patrol { a: Vec2, b: Vec2, to_b: bool },
    /// Stay near another unit (escorts, supply wagons).
    Follow { target: EntityId },
    /// Capture a weakened enemy building (requires `Ability::Capture`).
    Capture { target: EntityId },
    /// Caravan trade route between two of the owner's markets/cities.
    Trade { from: EntityId, to: EntityId, to_dest: bool },
    /// Work a rare resource deposit at a tile (caravans/merchants).
    WorkRare { tile: IVec2 },
    /// Scout on its own (see `systems::explore`): head for unexplored land the unit
    /// can reach, picking a new target whenever the current one is seen; when
    /// nothing reachable is left, walk home (`returning`) and go idle.
    /// `target` is the tile currently headed for (the home tile while returning);
    /// `picks` counts the targets chosen so far (it seeds the next random choice).
    Explore { target: Option<IVec2>, picks: u16, returning: bool },
}

impl Order {
    /// A fresh explore order (no target picked yet).
    pub const EXPLORE: Order = Order::Explore { target: None, picks: 0, returning: false };
}

/// Short-lived stat buff from an ability.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buff {
    pub damage_pct: f32,
    pub speed_pct: f32,
    pub armor_add: f32,
    pub remaining: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UnitState {
    pub order: Order,
    /// Orders queued with shift-click.
    pub queue: VecDeque<Order>,
    pub stance: Stance,
    /// Waypoints (tile centres) from pathfinding; `path_idx` is the next one.
    pub path: Vec<Vec2>,
    pub path_idx: usize,
    /// Goal the current `path` was computed for (to detect re-path need).
    pub path_goal: Option<Vec2>,
    /// Ticks to wait before re-requesting a path after failure.
    pub repath_cooldown: u16,
    /// Movement-system bookkeeping (pending path request, group speed, partial paths).
    #[serde(default)]
    pub mv: crate::systems::movement::MoveState,
    /// Behaviour-system bookkeeping (order phase, idle timer, approach attempts).
    #[serde(default)]
    pub bh: crate::systems::behavior::BehaviorState,
    pub vel: Vec2,
    /// Position where the unit was ordered to hold (defensive stance leash).
    pub home: Option<Vec2>,
    /// Building this unit is inside (garrisoned units are not on the map).
    pub garrisoned_in: Option<EntityId>,
    /// True while a land unit is crossing water as a transport boat.
    pub embarked: bool,
    /// Seconds spent continuously inside hostile territory (attrition grace timer).
    pub hostile_time: f32,
    /// Remaining cooldown of the unit's active ability.
    pub ability_cooldown: f32,
    pub buffs: Vec<Buff>,
    /// Seconds since this unit last dealt or took damage.
    pub since_combat: f32,
    /// Stuck detection: ticks without progress toward the next waypoint.
    pub stuck_ticks: u16,
    pub kills: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProdItem {
    Train(UnitLineId),
    Research(TechId),
    AdvanceEra,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BuildingState {
    /// Top-left tile of the footprint.
    pub origin: IVec2,
    /// False while a foundation is under construction.
    pub constructed: bool,
    /// Construction progress 0..1.
    pub build_progress: f32,
    pub queue: VecDeque<ProdItem>,
    /// Resources paid for each queued item, parallel to `queue` (refunded in full on cancel).
    #[serde(default)]
    pub queue_paid: VecDeque<Res>,
    /// Progress of the front queue item, in seconds of work done.
    pub prod_progress: f32,
    /// Resources already paid for the front item (refunded on cancel).
    pub rally: Option<Vec2>,
    /// Units currently working here (gatherers, scholars).
    pub workers: Vec<EntityId>,
    pub garrison: Vec<EntityId>,
    /// City this building belongs to (farms, etc.). Cities point to themselves.
    pub city: Option<EntityId>,
    pub is_capital: bool,
    /// Capture in progress: capturing player and seconds accumulated.
    pub capture: Option<(PlayerId, f32)>,
    /// Production disabled (sabotage) for this many seconds.
    pub disabled: f32,
    /// City name (cities only).
    pub name: String,
}

/// One unit or building.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entity {
    pub id: EntityId,
    pub owner: PlayerId,
    pub kind: EntityKind,
    /// World position (centre). For buildings, centre of the footprint.
    pub pos: Vec2,
    /// Previous-tick position, for render interpolation.
    pub prev_pos: Vec2,
    /// Facing angle in radians (0 = +x, counter-clockwise toward +y).
    pub facing: f32,
    pub hp: f32,
    /// Combat: current target and seconds until next attack is ready.
    pub target: Option<EntityId>,
    pub attack_cooldown: f32,
    pub unit: Option<UnitState>,
    pub building: Option<BuildingState>,
    /// Set when hp reaches 0; the entity is removed at the end of the tick.
    pub dead: bool,
}

impl Entity {
    pub fn is_unit(&self) -> bool {
        matches!(self.kind, EntityKind::Unit(_))
    }
    pub fn is_building(&self) -> bool {
        matches!(self.kind, EntityKind::Building(_))
    }
    pub fn unit_type(&self) -> Option<UnitTypeId> {
        match self.kind {
            EntityKind::Unit(u) => Some(u),
            _ => None,
        }
    }
    pub fn building_type(&self) -> Option<BuildingTypeId> {
        match self.kind {
            EntityKind::Building(b) => Some(b),
            _ => None,
        }
    }
    pub fn u(&self) -> &UnitState {
        self.unit.as_ref().expect("not a unit")
    }
    pub fn u_mut(&mut self) -> &mut UnitState {
        self.unit.as_mut().expect("not a unit")
    }
    pub fn b(&self) -> &BuildingState {
        self.building.as_ref().expect("not a building")
    }
    pub fn b_mut(&mut self) -> &mut BuildingState {
        self.building.as_mut().expect("not a building")
    }
    /// Garrisoned units are off-map: not rendered, not targetable, no collision.
    pub fn on_map(&self) -> bool {
        !self.dead && self.unit.as_ref().map_or(true, |u| u.garrisoned_in.is_none())
    }
    pub fn is_constructed(&self) -> bool {
        self.building.as_ref().map_or(true, |b| b.constructed)
    }
}

/// Generational slot storage for entities. Iteration order is slot order, which
/// is deterministic.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Entities {
    slots: Vec<Option<Entity>>,
    generations: Vec<u32>,
    free: Vec<u32>,
    count: usize,
}

impl Entities {
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// Number of slots (max index + 1).
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Insert an entity; its `id` field is overwritten with the allocated id.
    pub fn insert(&mut self, mut e: Entity) -> EntityId {
        // Reuse the lowest free slot deterministically (free list is LIFO which is deterministic too).
        let index = if let Some(i) = self.free.pop() {
            i
        } else {
            self.slots.push(None);
            self.generations.push(0);
            (self.slots.len() - 1) as u32
        };
        let id = EntityId { index, generation: self.generations[index as usize] };
        e.id = id;
        self.slots[index as usize] = Some(e);
        self.count += 1;
        id
    }

    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        let i = id.index as usize;
        if i >= self.slots.len() || self.generations[i] != id.generation {
            return None;
        }
        let e = self.slots[i].take()?;
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.free.push(id.index);
        self.count -= 1;
        Some(e)
    }

    #[inline]
    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        let i = id.index as usize;
        if i < self.slots.len() && self.generations[i] == id.generation {
            self.slots[i].as_ref()
        } else {
            None
        }
    }

    #[inline]
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        let i = id.index as usize;
        if i < self.slots.len() && self.generations[i] == id.generation {
            self.slots[i].as_mut()
        } else {
            None
        }
    }

    /// Live (not yet removed) entity by slot index.
    #[inline]
    pub fn by_index(&self, index: usize) -> Option<&Entity> {
        self.slots.get(index).and_then(|s| s.as_ref())
    }

    #[inline]
    pub fn by_index_mut(&mut self, index: usize) -> Option<&mut Entity> {
        self.slots.get_mut(index).and_then(|s| s.as_mut())
    }

    pub fn contains(&self, id: EntityId) -> bool {
        self.get(id).is_some()
    }

    /// Is this id alive (present and not flagged dead)?
    pub fn alive(&self, id: EntityId) -> bool {
        self.get(id).map_or(false, |e| !e.dead)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.slots.iter().filter_map(|s| s.as_ref())
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Entity> {
        self.slots.iter_mut().filter_map(|s| s.as_mut())
    }

    /// Raw slots for rayon parallel iteration (`slots().par_iter()`).
    pub fn slots(&self) -> &[Option<Entity>] {
        &self.slots
    }

    pub fn slots_mut(&mut self) -> &mut [Option<Entity>] {
        &mut self.slots
    }

    /// Ids of all entities, in slot order (cheap snapshot for mutate-while-iterating loops).
    pub fn ids(&self) -> Vec<EntityId> {
        self.iter().map(|e| e.id).collect()
    }

    /// Mutable access to two distinct entities at once.
    pub fn get2_mut(&mut self, a: EntityId, b: EntityId) -> Option<(&mut Entity, &mut Entity)> {
        if a.index == b.index || !self.contains(a) || !self.contains(b) {
            return None;
        }
        let (ia, ib) = (a.index as usize, b.index as usize);
        if ia < ib {
            let (lo, hi) = self.slots.split_at_mut(ib);
            Some((lo[ia].as_mut()?, hi[0].as_mut()?))
        } else {
            let (lo, hi) = self.slots.split_at_mut(ia);
            let eb = lo[ib].as_mut()?;
            let ea = hi[0].as_mut()?;
            Some((ea, eb))
        }
    }
}
