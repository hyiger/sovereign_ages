//! Player commands. The UI and the AI both drive the simulation exclusively
//! through these; `Game::step` validates and applies them at the start of a tick.

use crate::entity::Stance;
use crate::ids::*;
use crate::res::Resource;
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Move units. `queue` appends instead of replacing current orders.
    Move { units: Vec<EntityId>, target: Vec2, queue: bool, attack_move: bool },
    Attack { units: Vec<EntityId>, target: EntityId, queue: bool },
    /// Workers/scholars/boats: work at a gather building.
    Gather { units: Vec<EntityId>, building: EntityId, queue: bool },
    /// Place a foundation (origin = top-left tile) and assign builders.
    Build { units: Vec<EntityId>, building: BuildingTypeId, origin: IVec2, queue: bool },
    /// Help construct or repair an existing building.
    Repair { units: Vec<EntityId>, target: EntityId, queue: bool },
    Garrison { units: Vec<EntityId>, target: EntityId },
    /// Eject all units garrisoned in a building.
    Ungarrison { building: EntityId },
    Patrol { units: Vec<EntityId>, target: Vec2 },
    /// Units scout unexplored land on their own and return home when nothing
    /// reachable is left (`Order::Explore`). `queue` appends instead of replacing.
    Explore { units: Vec<EntityId>, queue: bool },
    Follow { units: Vec<EntityId>, target: EntityId },
    Capture { units: Vec<EntityId>, target: EntityId },
    /// Caravans: trade route between two own markets/cities.
    Trade { units: Vec<EntityId>, from: EntityId, to: EntityId },
    WorkRare { units: Vec<EntityId>, tile: IVec2 },
    Stop { units: Vec<EntityId> },
    SetStance { units: Vec<EntityId>, stance: Stance },
    /// Queue `count` units of a line at a building.
    Train { building: EntityId, line: UnitLineId, count: u8 },
    Research { building: EntityId, tech: TechId },
    AdvanceEra { building: EntityId },
    /// Remove queue item `index` and refund it.
    CancelQueue { building: EntityId, index: usize },
    SetRally { building: EntityId, pos: Vec2 },
    ChooseGovernment { government: GovernmentId },
    /// Activate a unit's active ability (index into its def's `abilities`).
    UseAbility { units: Vec<EntityId>, ability: usize, target: Option<Vec2> },
    /// Market: sell `amount` of a resource for gold, or buy with gold.
    MarketSell { res: Resource, amount: f32 },
    MarketBuy { res: Resource, amount: f32 },
    /// Delete own entities.
    Delete { entities: Vec<EntityId> },
    /// Concede the match.
    Resign,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerCommand {
    pub player: PlayerId,
    pub cmd: Command,
}

/// Why a command was rejected (surfaced to the UI as a notification).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CommandError {
    NotOwner,
    InvalidTarget,
    CannotAfford,
    PopCapReached,
    QueueFull,
    NotAvailable(String),
    BadPlacement(String),
    CityLimit,
}
