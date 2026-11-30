//! Events emitted by the simulation for the UI (notifications, sounds, effects).
//! The world accumulates them each tick; the app drains them with `World::drain_events`.

use crate::command::CommandError;
use crate::ids::*;
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackFx {
    Melee,
    Arrow,
    Bullet,
    Shell,
    Rocket,
    Bomb,
    Torpedo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    UnitTrained { player: PlayerId, id: EntityId },
    BuildingPlaced { player: PlayerId, id: EntityId },
    BuildingComplete { player: PlayerId, id: EntityId },
    ResearchComplete { player: PlayerId, tech: TechId },
    EraAdvanced { player: PlayerId, era: u8 },
    GovernmentAdopted { player: PlayerId, government: GovernmentId },
    Attack { attacker: EntityId, target: EntityId, from: Vec2, to: Vec2, fx: AttackFx },
    Hit { target: EntityId, pos: Vec2, damage: f32, fx: AttackFx },
    Died { id: EntityId, owner: PlayerId, pos: Vec2, was_building: bool, killer: Option<PlayerId> },
    /// A player's entity is being attacked (throttled per player by the combat system).
    UnderAttack { player: PlayerId, pos: Vec2 },
    CityCaptured { city: EntityId, from: PlayerId, to: PlayerId },
    CityFounded { player: PlayerId, city: EntityId },
    PlayerEliminated { player: PlayerId },
    CommandRejected { player: PlayerId, error: CommandError },
    Notice { player: PlayerId, text: String },
    /// An exploring unit has nothing left to explore (sent once per explore order).
    /// `returning`: it now walks home (else it stops where it is or continues with its
    /// queued orders). `complete`: nothing it could reach is left unexplored (other
    /// explorers may still be finishing their part); false when land it could reach
    /// is left because it is guarded by known enemy towers, forts or cities, or the
    /// unit could not get there.
    ExploreFinished { player: PlayerId, unit: EntityId, returning: bool, complete: bool },
    MatchOver { winning_team: Option<u8> },
}
