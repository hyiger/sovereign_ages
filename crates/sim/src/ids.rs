//! Strongly typed identifiers used throughout the simulation.

use serde::{Deserialize, Serialize};

/// Index of a player slot (0..MAX_PLAYERS). Player 0 is the local human in solo play.
pub type PlayerId = u8;

/// Maximum number of player slots in a match.
pub const MAX_PLAYERS: usize = 8;

/// Special owner value for neutral/world-owned entities (e.g. resource deposits).
pub const NEUTRAL: PlayerId = u8::MAX;

/// Generational entity handle. `index` addresses a slot in `Entities`; `generation`
/// guards against stale handles after a slot is reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntityId {
    pub index: u32,
    pub generation: u32,
}

impl EntityId {
    pub const INVALID: EntityId = EntityId { index: u32::MAX, generation: 0 };
    pub fn is_valid(self) -> bool {
        self.index != u32::MAX
    }
}

macro_rules! def_id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
        pub struct $name(pub u16);
        impl $name {
            #[inline]
            pub fn idx(self) -> usize { self.0 as usize }
        }
    };
}

def_id!(
    /// Index into `Defs::units`.
    UnitTypeId
);
def_id!(
    /// Index into `Defs::buildings`.
    BuildingTypeId
);
def_id!(
    /// Index into `Defs::techs`.
    TechId
);
def_id!(
    /// Index into `Defs::nations`.
    NationId
);
def_id!(
    /// Index into `Defs::governments`.
    GovernmentId
);
def_id!(
    /// Index into `Defs::unit_lines`.
    UnitLineId
);
