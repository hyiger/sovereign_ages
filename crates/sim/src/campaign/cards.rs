//! Bonus cards: bought with tribute, played (at most `MAX_CARDS_PER_BATTLE`)
//! when a battle starts, and consumed when it is resolved.

use super::{Role, Troops};
use crate::defs::UnitClass;
use crate::res::Res;
use serde::{Deserialize, Serialize};

pub const MAX_CARDS_PER_BATTLE: usize = 3;
/// Most cards an empire may hold at once.
pub const MAX_CARDS_HELD: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Card {
    /// Extra food, timber and ore.
    Stockpile,
    /// Seasoned infantry and archers join the battle.
    Veterans,
    /// A fort is raised beside your city before the battle starts.
    Fortify,
    /// Begin the battle one era more advanced.
    HeadStart,
    /// Scholars and knowledge for early research.
    Scholars,
    /// Extra workers for a fast economy.
    Levy,
    /// A large sum of gold.
    WarChest,
    /// A squadron of horsemen.
    Outriders,
    /// Siege engines for breaking walls.
    SiegeTrain,
    /// Supply wagons that shield troops from attrition.
    SupplyLines,
    /// Timber and ore for construction.
    Masons,
    /// A bumper harvest of food.
    Harvest,
}

/// Units granted by a card, either as an army role or a unit class (civilians/support).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardUnits {
    Role(Role, u16),
    Class(UnitClass, u8),
}

impl Card {
    pub const ALL: [Card; 12] = [
        Card::Stockpile,
        Card::Veterans,
        Card::Fortify,
        Card::HeadStart,
        Card::Scholars,
        Card::Levy,
        Card::WarChest,
        Card::Outriders,
        Card::SiegeTrain,
        Card::SupplyLines,
        Card::Masons,
        Card::Harvest,
    ];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Card::Stockpile => "Stockpile",
            Card::Veterans => "Veterans",
            Card::Fortify => "Fortify",
            Card::HeadStart => "Head Start",
            Card::Scholars => "Scholars",
            Card::Levy => "Peasant Levy",
            Card::WarChest => "War Chest",
            Card::Outriders => "Outriders",
            Card::SiegeTrain => "Siege Train",
            Card::SupplyLines => "Supply Lines",
            Card::Masons => "Masons' Guild",
            Card::Harvest => "Bountiful Harvest",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Card::Stockpile => "+250 Food, Timber and Ore at the start of the battle.",
            Card::Veterans => "+5 infantry and +4 ranged troops join the battle.",
            Card::Fortify => "A fort is raised beside your city before the battle begins.",
            Card::HeadStart => "Begin the battle one era more advanced than the campaign.",
            Card::Scholars => "+3 scholars and +300 Knowledge.",
            Card::Levy => "+6 workers for a faster economy.",
            Card::WarChest => "+450 Gold.",
            Card::Outriders => "+5 cavalry join the battle.",
            Card::SiegeTrain => "+3 siege engines join the battle.",
            Card::SupplyLines => "+2 supply wagons; +15% strength when attacking.",
            Card::Masons => "+400 Timber and +250 Ore for walls and towers.",
            Card::Harvest => "+600 Food.",
        }
    }

    /// Short glyph for compact UI chips.
    pub fn short(self) -> &'static str {
        match self {
            Card::Stockpile => "STK",
            Card::Veterans => "VET",
            Card::Fortify => "FRT",
            Card::HeadStart => "ERA",
            Card::Scholars => "SCH",
            Card::Levy => "LVY",
            Card::WarChest => "GLD",
            Card::Outriders => "CAV",
            Card::SiegeTrain => "SGE",
            Card::SupplyLines => "SUP",
            Card::Masons => "MSN",
            Card::Harvest => "HRV",
        }
    }

    /// Price in tribute.
    pub fn cost(self) -> u32 {
        match self {
            Card::Stockpile => 8,
            Card::Veterans => 14,
            Card::Fortify => 12,
            Card::HeadStart => 18,
            Card::Scholars => 7,
            Card::Levy => 6,
            Card::WarChest => 8,
            Card::Outriders => 12,
            Card::SiegeTrain => 12,
            Card::SupplyLines => 9,
            Card::Masons => 7,
            Card::Harvest => 6,
        }
    }

    /// Starting resources granted in a real-time battle.
    pub fn battle_res(self) -> Res {
        match self {
            Card::Stockpile => Res { food: 250.0, timber: 250.0, ore: 250.0, ..Res::ZERO },
            Card::Scholars => Res { knowledge: 300.0, ..Res::ZERO },
            Card::WarChest => Res { gold: 450.0, ..Res::ZERO },
            Card::Masons => Res { timber: 400.0, ore: 250.0, ..Res::ZERO },
            Card::Harvest => Res { food: 600.0, ..Res::ZERO },
            _ => Res::ZERO,
        }
    }

    /// Units granted in a real-time battle.
    pub fn battle_units(self) -> &'static [CardUnits] {
        match self {
            Card::Veterans => &[CardUnits::Role(Role::Infantry, 5), CardUnits::Role(Role::Ranged, 4)],
            Card::Outriders => &[CardUnits::Role(Role::Cavalry, 5)],
            Card::SiegeTrain => &[CardUnits::Role(Role::Siege, 3)],
            Card::Scholars => &[CardUnits::Class(UnitClass::Scholar, 3)],
            Card::Levy => &[CardUnits::Class(UnitClass::Worker, 6)],
            Card::SupplyLines => &[CardUnits::Class(UnitClass::Supply, 2)],
            _ => &[],
        }
    }

    /// Army troops the card adds (used by auto-resolve and odds).
    pub fn troops(self) -> Troops {
        let mut t = Troops::default();
        for u in self.battle_units() {
            if let CardUnits::Role(r, n) = *u {
                t.add(r, n);
            }
        }
        t
    }

    /// Strength multiplier in auto-resolved battles (on top of `troops`).
    pub fn strength_mult(self, attacking: bool) -> f32 {
        match self {
            Card::Fortify if !attacking => 1.25,
            Card::Fortify => 1.08,
            Card::HeadStart => 1.18,
            Card::SupplyLines if attacking => 1.15,
            Card::SupplyLines => 1.04,
            Card::Stockpile | Card::WarChest | Card::Masons => 1.07,
            Card::Scholars | Card::Levy | Card::Harvest => 1.05,
            _ => 1.0,
        }
    }

    /// Rough value used by the AI to rank cards.
    pub fn ai_value(self, attacking: bool) -> f32 {
        let t = self.troops();
        (self.strength_mult(attacking) - 1.0) * 40.0 + t.total() as f32 * 1.1
    }
}
