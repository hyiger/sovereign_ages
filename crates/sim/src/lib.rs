//! Sovereign Ages — deterministic simulation core.
//!
//! Everything about the rules of the game lives here; the `sovereign-app` crate
//! only renders `World` and turns input into `Command`s. See docs/ARCHITECTURE.md.

pub mod ai;
pub mod campaign;
pub mod command;
pub mod data;
pub mod defs;
pub mod entity;
pub mod events;
pub mod game;
pub mod ids;
pub mod map;
pub mod mapgen;
pub mod player;
pub mod res;
pub mod rng;
pub mod setup;
pub mod spatial;
pub mod systems;
pub mod world;

pub use glam;

pub mod prelude {
    pub use crate::command::{Command, CommandError, PlayerCommand};
    pub use crate::defs::*;
    pub use crate::entity::*;
    pub use crate::events::*;
    pub use crate::game::Game;
    pub use crate::ids::*;
    pub use crate::map::*;
    pub use crate::player::*;
    pub use crate::res::*;
    pub use crate::setup::*;
    pub use crate::world::*;
    pub use glam::{IVec2, Vec2};
}
