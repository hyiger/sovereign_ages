//! Simulation systems, run in a fixed order by `Game::step`.
//!
//! Ownership: each file is owned by one subsystem. Systems communicate through
//! `World` state (orders, entity fields) and the small public functions listed
//! in each module's header comment. Mutate-while-iterating pattern: snapshot ids
//! (`world.entities.ids()`), or compute intents in parallel (rayon, read-only)
//! and then apply them sequentially in slot order to stay deterministic.

pub mod behavior;
pub mod combat;
pub mod commands;
pub mod economy;
pub mod explore;
pub mod fog;
pub mod movement;
pub mod pathfind;
pub mod production;
pub mod territory;
pub mod victory;
