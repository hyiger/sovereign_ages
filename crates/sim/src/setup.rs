//! Match configuration chosen in the setup screen (or by the campaign).

use crate::map::{MapKind, MapSize};
use crate::res::Res;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default, PartialOrd, Ord)]
pub enum Difficulty {
    Easiest,
    Easy,
    #[default]
    Moderate,
    Hard,
    Tough,
    Toughest,
}

impl Difficulty {
    pub const ALL: [Difficulty; 6] =
        [Difficulty::Easiest, Difficulty::Easy, Difficulty::Moderate, Difficulty::Hard, Difficulty::Tough, Difficulty::Toughest];
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easiest => "Easiest",
            Difficulty::Easy => "Easy",
            Difficulty::Moderate => "Moderate",
            Difficulty::Hard => "Hard",
            Difficulty::Tough => "Tough",
            Difficulty::Toughest => "Toughest",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Personality {
    #[default]
    Balanced,
    /// Early aggression with cheap units.
    Rusher,
    /// Economy, research and wonders first.
    Builder,
    /// Fast expansion and territory.
    Expansionist,
    /// Heavy navy on water maps, otherwise balanced.
    Admiral,
}

impl Personality {
    pub const ALL: [Personality; 5] =
        [Personality::Balanced, Personality::Rusher, Personality::Builder, Personality::Expansionist, Personality::Admiral];
    pub fn name(self) -> &'static str {
        match self {
            Personality::Balanced => "Balanced",
            Personality::Rusher => "Rusher",
            Personality::Builder => "Builder",
            Personality::Expansionist => "Expansionist",
            Personality::Admiral => "Admiral",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Controller {
    #[default]
    Human,
    Ai { difficulty: Difficulty, personality: Personality },
    /// Empty slot / eliminated observer.
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlayerSetup {
    pub name: String,
    /// Nation id string; `None` = random.
    pub nation: Option<String>,
    pub team: u8,
    pub color: (u8, u8, u8),
    pub controller: Controller,
    /// Extra starting resources (campaign bonuses).
    pub bonus_res: Res,
    /// Extra starting units by line id (campaign armies).
    pub bonus_units: Vec<(String, u8)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartResources {
    Low,
    #[default]
    Standard,
    High,
    Deathmatch,
}

impl StartResources {
    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VictorySettings {
    /// Destroy or capture every enemy city.
    pub conquest: bool,
    /// Lose when your capital is captured (in addition to conquest).
    pub capital_loss: bool,
    /// Win by holding this fraction of land territory for `territory_hold` seconds.
    pub territory_frac: Option<f32>,
    pub territory_hold: f32,
    /// Win by accumulating this many wonder points.
    pub wonder_points: Option<u32>,
    /// Match ends at this game time (seconds); highest score wins.
    pub time_limit: Option<f32>,
}

impl Default for VictorySettings {
    fn default() -> Self {
        VictorySettings {
            conquest: true,
            capital_loss: false,
            territory_frac: Some(0.7),
            territory_hold: 240.0,
            wonder_points: Some(80),
            time_limit: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatchSetup {
    pub seed: u64,
    pub map_kind: crate::map::MapKind,
    pub map_size: crate::map::MapSize,
    pub players: Vec<PlayerSetup>,
    pub start_res: StartResources,
    pub start_era: u8,
    /// Highest era reachable (inclusive).
    pub end_era: u8,
    pub victory: VictorySettings,
    pub reveal_map: bool,
    pub attrition: bool,
    /// Campaign battles may pre-place extra cities etc.; free-form tag.
    pub scenario: Option<String>,
}

impl Default for MatchSetup {
    fn default() -> Self {
        MatchSetup {
            seed: 1,
            map_kind: MapKind::Continental,
            map_size: MapSize::Small,
            players: vec![
                PlayerSetup { name: "You".into(), nation: None, team: 0, color: (40, 110, 220), controller: Controller::Human, ..Default::default() },
                PlayerSetup {
                    name: "Rival".into(),
                    nation: None,
                    team: 1,
                    color: (210, 50, 40),
                    controller: Controller::Ai { difficulty: Difficulty::Moderate, personality: Personality::Balanced },
                    ..Default::default()
                },
            ],
            start_res: StartResources::Standard,
            start_era: 0,
            end_era: 7,
            victory: VictorySettings::default(),
            reveal_map: false,
            attrition: true,
            scenario: None,
        }
    }
}

/// Default player colours by slot.
pub const PLAYER_COLORS: [(u8, u8, u8); 8] = [
    (40, 110, 220),
    (210, 50, 40),
    (60, 170, 70),
    (230, 190, 40),
    (150, 70, 190),
    (240, 130, 40),
    (40, 190, 190),
    (230, 230, 230),
];
