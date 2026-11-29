//! Computer opponents.
//!
//! Public API:
//! * `AiBrain` — persistent per-AI-player state (stored in `Game::ai`).
//! * `AiBrain::new(player, difficulty, personality, seed)`
//! * `think(defs, world, brain) -> Vec<Command>` — called every tick for each AI
//!   player (in parallel, read-only world); internally throttled. Must only act
//!   through `Command`s, never mutate the world.

use crate::command::Command;
use crate::defs::Defs;
use crate::ids::PlayerId;
use crate::rng::Rng;
use crate::setup::{Difficulty, Personality};
use crate::world::World;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiBrain {
    pub player: PlayerId,
    pub difficulty: Difficulty,
    pub personality: Personality,
    pub rng: Rng,
    /// Ticks until next think.
    pub cooldown: u32,
}

impl AiBrain {
    pub fn new(player: PlayerId, difficulty: Difficulty, personality: Personality, seed: u64) -> Self {
        AiBrain { player, difficulty, personality, rng: Rng::with_stream(seed, player as u64 + 101), cooldown: player as u32 * 3 }
    }
}

pub fn think(_defs: &Defs, _world: &World, _brain: &mut AiBrain) -> Vec<Command> {
    Vec::new()
}
