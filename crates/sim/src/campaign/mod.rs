//! Grand Campaign: a turn-based strategic layer over a province map. Battles
//! are fought as real-time matches built from `MatchSetup`s generated here.
//!
//! Public API (see DESIGN.md §Campaign):
//! * `Campaign::new(defs, CampaignSetup) -> Campaign`
//! * `Campaign` turn flow: `legal_moves`, `move_army`, `end_turn`, AI empires act in `end_turn`.
//! * `battle_setup(&self, defs, battle) -> MatchSetup` and `resolve_battle(result)`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Campaign {}
