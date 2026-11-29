//! Data schema for all game content. Content lives in `crates/sim/data/*.ron`
//! and is embedded into the binary at compile time (see `data.rs`).
//!
//! Conventions
//! * Distances are in tiles (1 tile = 1 world unit). Speeds are tiles/second.
//! * Times are in seconds of game time.
//! * Eras are indices `0..eras.len()` (0 = Founding Era).
//! * `pct` fields are fractional deltas: `0.25` = +25 %, `-0.1` = -10 %.
//! * String ids are lower_snake_case and unique within their file.

use crate::ids::*;
use crate::res::{Res, Resource};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Classification enums
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Domain {
    #[default]
    Land,
    Water,
    Air,
}

/// Broad role of a unit. Drives AI decisions, default models and filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UnitClass {
    // civilians & support
    #[default]
    Worker,
    Scholar,
    Caravan,
    FishingBoat,
    Scout,
    Spy,
    Supply,
    Leader,
    // land military
    LightInfantry,
    HeavyInfantry,
    RangedInfantry,
    LightCavalry,
    HeavyCavalry,
    RangedCavalry,
    Siege,
    Artillery,
    AntiAir,
    Armor,
    // naval
    LightShip,
    HeavyShip,
    Submarine,
    // air
    Fighter,
    Bomber,
    Helicopter,
}

impl UnitClass {
    pub fn is_civilian(self) -> bool {
        matches!(self, UnitClass::Worker | UnitClass::Scholar | UnitClass::Caravan | UnitClass::FishingBoat)
    }
    pub fn is_support(self) -> bool {
        matches!(self, UnitClass::Scout | UnitClass::Spy | UnitClass::Supply | UnitClass::Leader)
    }
    pub fn is_military(self) -> bool {
        !self.is_civilian() && !self.is_support()
    }
}

/// Defensive category; attack bonuses are expressed against these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArmorClass {
    #[default]
    Civilian,
    Infantry,
    Ranged,
    Cavalry,
    Siege,
    Armored,
    Ship,
    Aircraft,
    Building,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BuildingCategory {
    #[default]
    City,
    Economy,
    Military,
    Research,
    Defense,
    Government,
    Wonder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DepositKind {
    /// Forest tiles; worked from a lumber camp.
    Forest,
    /// Ore vein; a mine must be placed on it.
    Ore,
    /// Fuel seep; a well must be placed on it (Steam Era+ in standard data).
    Oil,
    /// Fish shoal on water tiles; worked by fishing boats.
    Fish,
    /// Rare resource (index into `Defs::rares`); worked by caravans/merchants.
    Rare(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Track {
    Martial,
    Civic,
    Commerce,
    Science,
}

impl Track {
    pub const ALL: [Track; 4] = [Track::Martial, Track::Civic, Track::Commerce, Track::Science];
    pub fn idx(self) -> usize {
        self as usize
    }
}

// ---------------------------------------------------------------------------
// Effects (data-driven modifiers)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UnitFilter {
    All,
    Military,
    Civilian,
    Class(UnitClass),
    Armor(ArmorClass),
    Domain(Domain),
    Line(String),
    Unit(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnitStat {
    Hp,
    Damage,
    Range,
    Speed,
    Sight,
    Armor,
    AttackSpeed,
    GatherRate,
    BuildRate,
}
pub const UNIT_STAT_COUNT: usize = 9;
impl UnitStat {
    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BuildingFilter {
    All,
    Category(BuildingCategory),
    Building(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildingStat {
    Hp,
    Damage,
    Range,
    Armor,
    Influence,
    Sight,
    Garrison,
}
pub const BUILDING_STAT_COUNT: usize = 7;
impl BuildingStat {
    pub fn idx(self) -> usize {
        self as usize
    }
}

/// What a cost/time modifier applies to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CostTarget {
    Units(UnitFilter),
    Buildings(BuildingFilter),
    Research,
    EraAdvance,
    LineUpgrades,
}

/// A modifier granted by a tech, nation power, government, wonder or rare resource.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    /// Multiply gather rate of a resource.
    GatherRate { res: Resource, pct: f32 },
    /// Raise the per-minute gather cap of a resource by a flat amount.
    GatherCap { res: Resource, add: f32 },
    /// Raise the per-minute gather cap of a resource by a percentage.
    GatherCapPct { res: Resource, pct: f32 },
    /// Flat trickle income per minute (not subject to caps).
    Income { res: Resource, per_min: f32 },
    /// Add to the population cap.
    PopCap(i32),
    /// Add to the number of cities allowed.
    CityLimit(i32),
    /// Multiply territory influence radius of all buildings.
    Influence { pct: f32 },
    /// Multiply attrition damage enemies take inside our territory.
    Attrition { pct: f32 },
    /// Reduce attrition damage our units take in enemy territory (0.5 = half).
    AttritionResist { pct: f32 },
    UnitStat { units: UnitFilter, stat: UnitStat, pct: f32 },
    BuildingStat { buildings: BuildingFilter, stat: BuildingStat, pct: f32 },
    CostPct { target: CostTarget, pct: f32 },
    TimePct { target: CostTarget, pct: f32 },
    /// Multiply caravan trade income.
    CaravanIncome { pct: f32 },
    /// Multiply income from market sales / reduce purchase cost.
    MarketBonus { pct: f32 },
    /// Multiply healing rate of units.
    HealRate { pct: f32 },
    /// Resources looted (as fraction of the victim's cost) on kills.
    Loot { pct: f32 },
    /// Extra starting resources (applied once at match start).
    StartResources(Res),
    /// Free units granted at match start, by unit line id.
    FreeUnits { line: String, count: u8 },
    /// Allows choosing governments up to this tier.
    UnlockGovernmentTier(u8),
    /// Hook for bespoke behaviour implemented in code; keys are documented in DESIGN.md.
    Special(String),
}

// ---------------------------------------------------------------------------
// Units
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Targets {
    pub land: bool,
    pub water: bool,
    pub air: bool,
    pub buildings: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AttackDef {
    pub damage: f32,
    /// Tiles. Melee attacks use ~0.6.
    pub range: f32,
    pub min_range: f32,
    /// Seconds between attacks.
    pub cooldown: f32,
    /// Splash radius in tiles (0 = single target).
    pub splash: f32,
    /// Projectile speed in tiles/s; 0 = instant hit (melee / hitscan).
    pub projectile_speed: f32,
    pub targets: Targets,
    /// Damage multipliers against armor classes, e.g. `[(Cavalry, 2.0)]`.
    pub bonus_vs: Vec<(ArmorClass, f32)>,
}

/// Special abilities. Passive abilities apply automatically; those with a
/// `cooldown` are activated with `Command::UseAbility`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ability {
    /// Can capture enemy cities and buildings that are below the capture threshold.
    Capture,
    /// Friendly units in radius ignore attrition and heal slowly.
    Supply { radius: f32, heal_per_sec: f32 },
    /// Heals friendly units in radius.
    Heal { radius: f32, heal_per_sec: f32 },
    /// Invisible to enemies unless within a detector's radius or attacking.
    Stealth,
    /// Reveals stealthed units in radius.
    Detector { radius: f32 },
    /// Units in radius gain +damage_pct for `duration` seconds.
    Rally { radius: f32, damage_pct: f32, duration: f32, cooldown: f32 },
    /// Units in radius gain +speed_pct for `duration` seconds.
    ForcedMarch { radius: f32, speed_pct: f32, duration: f32, cooldown: f32 },
    /// Units in radius gain +armor for `duration` seconds.
    Entrench { radius: f32, armor_add: f32, duration: f32, cooldown: f32 },
    /// Spy: disable an enemy building's production for `duration` seconds.
    Sabotage { duration: f32, cooldown: f32 },
    /// Building-killing demolition bonus applied when attacking buildings.
    Demolish { pct: f32 },
    /// Unit regenerates hp when not in combat.
    Regenerate { per_sec: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UnitLineDef {
    pub id: String,
    pub name: String,
    pub class: UnitClass,
    pub desc: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UnitDef {
    pub id: String,
    pub name: String,
    /// Unit line id (see `units.ron` `lines`).
    pub line: String,
    /// Era in which this tier becomes available.
    pub era: u8,
    pub class: UnitClass,
    pub armor_class: ArmorClass,
    pub domain: Domain,
    pub cost: Res,
    pub train_time: f32,
    pub pop: u8,
    pub hp: f32,
    /// Fractional damage reduction, 0.0..0.9.
    pub armor: f32,
    pub speed: f32,
    pub sight: f32,
    /// Collision radius in tiles.
    pub radius: f32,
    pub attack: Option<AttackDef>,
    /// Resource units per second contributed while working (workers, boats, scholars).
    pub gather_rate: f32,
    /// Construction points per second (workers).
    pub build_rate: f32,
    pub abilities: Vec<Ability>,
    /// If set, this is a nation-unique unit that replaces the standard tier of the
    /// same `line` and `era` for that nation.
    pub nation: Option<String>,
    /// Procedural model key for the renderer (see renderer docs); empty = by class.
    pub model: String,
    pub desc: String,
}

// ---------------------------------------------------------------------------
// Buildings
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GatherSpec {
    pub resource: Option<Resource>,
    pub max_workers: u8,
    /// Workers operate within this distance (tiles) of the building edge.
    pub work_radius: f32,
    /// Deposit kind the building must sit on or be adjacent to.
    pub needs: Option<DepositKind>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Placement {
    /// Must be fully inside the owner's territory.
    pub own_territory: bool,
    /// Must be within this many tiles of one of the owner's cities.
    pub near_city: Option<f32>,
    /// Footprint must cover at least one tile of this deposit.
    pub on_deposit: Option<DepositKind>,
    /// Must touch water (docks).
    pub coastal: bool,
    /// Limit per city (farms).
    pub max_per_city: Option<u8>,
    /// Limit per player (palace, wonders are 1 per player and unique per match).
    pub max_per_player: Option<u16>,
    /// Must be at least this far from any other city (city centers).
    pub min_city_distance: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BuildingDef {
    pub id: String,
    pub name: String,
    pub category: BuildingCategory,
    pub era: u8,
    pub cost: Res,
    pub build_time: f32,
    pub hp: f32,
    pub armor: f32,
    /// Footprint in tiles (w, h).
    pub footprint: (u8, u8),
    pub sight: f32,
    /// Territory influence radius in tiles (0 = projects no territory).
    pub influence: f32,
    pub attack: Option<AttackDef>,
    /// Units that can garrison inside (adds arrows/defense, protects civilians).
    pub garrison: u8,
    /// Unit line ids trainable here.
    pub trains: Vec<String>,
    /// Tech ids researchable here (line upgrades are generated automatically).
    pub researches: Vec<String>,
    /// Era advancement can be researched here.
    pub advances_era: bool,
    pub gather: Option<GatherSpec>,
    pub placement: Placement,
    /// Founds a city (City Center). Cities own farms and project the most territory.
    pub is_city: bool,
    /// Tech id required before this can be built.
    pub requires: Option<String>,
    /// Points toward a wonder victory while standing.
    pub wonder_points: u32,
    /// Effects applied to the owner while this building stands.
    pub effects: Vec<Effect>,
    /// Allows choosing a government here.
    pub government_seat: bool,
    pub model: String,
    pub desc: String,
}

// ---------------------------------------------------------------------------
// Research
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TechDef {
    pub id: String,
    pub name: String,
    /// Building id where it is researched.
    pub building: String,
    pub era: u8,
    pub cost: Res,
    pub time: f32,
    pub requires: Vec<String>,
    /// Track techs (the four research tracks at the Academy) set this with a level.
    pub track: Option<Track>,
    pub level: u8,
    pub effects: Vec<Effect>,
    pub desc: String,
    /// Filled by the loader for generated unit-line upgrade techs.
    #[serde(skip)]
    pub upgrade_to: Option<UnitTypeId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EraDef {
    pub name: String,
    /// Cost to advance INTO this era (unused for era 0).
    pub cost: Res,
    pub time: f32,
    /// Minimum number of non-upgrade techs researched before advancing into this era.
    pub min_techs: u8,
    pub desc: String,
}

// ---------------------------------------------------------------------------
// Nations, governments, rares
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PowerDef {
    pub name: String,
    pub desc: String,
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NationDef {
    pub id: String,
    pub name: String,
    pub adjective: String,
    pub desc: String,
    pub color: (u8, u8, u8),
    pub powers: Vec<PowerDef>,
    pub city_names: Vec<String>,
    pub leader_names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GovernmentDef {
    pub id: String,
    pub name: String,
    pub tier: u8,
    pub desc: String,
    pub effects: Vec<Effect>,
    /// Leader unit id granted when this government is adopted.
    pub leader: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RareDef {
    pub id: String,
    pub name: String,
    pub desc: String,
    /// Effects while at least one caravan/merchant works this rare.
    pub effects: Vec<Effect>,
    /// Gold per minute per working unit.
    pub gold_per_min: f32,
}

// ---------------------------------------------------------------------------
// Global rules
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Simulation ticks per game second.
    pub ticks_per_second: u32,
    /// Starting resources for the Low / Standard / High / Deathmatch settings.
    pub start_res: Vec<Res>,
    pub base_pop_cap: u32,
    pub max_pop_cap: u32,
    pub base_city_limit: u32,
    /// Base gather cap per minute for each resource (index by Resource).
    pub base_gather_cap: Res,
    /// Starting units by line id.
    pub start_units: Vec<(String, u8)>,
    /// Attrition damage per second at 100 % (fraction of max hp per second).
    pub attrition_frac_per_sec: f32,
    /// Seconds a unit must be inside enemy territory before attrition begins.
    pub attrition_grace: f32,
    /// City capture: hp fraction under which a city can be captured.
    pub capture_hp_frac: f32,
    /// Seconds of uncontested occupation to complete a capture.
    pub capture_time: f32,
    /// Unit-line upgrade cost = next tier unit cost * this.
    pub upgrade_cost_mult: f32,
    pub upgrade_time: f32,
    /// Caravan gold per tile of route distance per trip.
    pub caravan_gold_per_tile: f32,
    /// Base market price (gold per 100 units) and drift per trade.
    pub market_base_price: f32,
    pub market_drift: f32,
    /// Gather caps are multiplied by this per era reached (simple scaling knob).
    pub cap_per_era_mult: f32,
    /// Population cost multiplier for each additional 1 pop of the same line training.
    pub queue_limit: u8,
    /// Seconds to rebuild influence/territory map when dirty (throttle).
    pub territory_interval: f32,
    pub fog_interval: f32,
    /// Healing rate for units garrisoned or idle in own territory (hp/sec fraction).
    pub idle_heal_frac: f32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            ticks_per_second: 20,
            start_res: vec![Res::ZERO; 4],
            base_pop_cap: 30,
            max_pop_cap: 200,
            base_city_limit: 2,
            base_gather_cap: Res::splat(100.0),
            start_units: vec![],
            attrition_frac_per_sec: 0.012,
            attrition_grace: 3.0,
            capture_hp_frac: 0.25,
            capture_time: 6.0,
            upgrade_cost_mult: 3.0,
            upgrade_time: 35.0,
            caravan_gold_per_tile: 0.3,
            market_base_price: 100.0,
            market_drift: 2.0,
            cap_per_era_mult: 1.0,
            queue_limit: 5,
            territory_interval: 1.0,
            fog_interval: 0.25,
            idle_heal_frac: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Resolved definitions database
// ---------------------------------------------------------------------------

/// All content, with string references resolved to typed indices.
#[derive(Clone, Debug, Default)]
pub struct Defs {
    pub rules: Rules,
    pub eras: Vec<EraDef>,
    pub unit_lines: Vec<UnitLineDef>,
    pub units: Vec<UnitDef>,
    pub buildings: Vec<BuildingDef>,
    pub techs: Vec<TechDef>,
    pub nations: Vec<NationDef>,
    pub governments: Vec<GovernmentDef>,
    pub rares: Vec<RareDef>,

    pub unit_ids: HashMap<String, UnitTypeId>,
    pub line_ids: HashMap<String, UnitLineId>,
    pub building_ids: HashMap<String, BuildingTypeId>,
    pub tech_ids: HashMap<String, TechId>,
    pub nation_ids: HashMap<String, NationId>,
    pub government_ids: HashMap<String, GovernmentId>,

    /// Per unit type: its line.
    pub unit_line: Vec<UnitLineId>,
    /// Per line: standard (non-unique) tiers sorted by era.
    pub line_tiers: Vec<Vec<UnitTypeId>>,
    /// Per nation: unique units.
    pub nation_uniques: Vec<Vec<UnitTypeId>>,
    /// Per building: trainable lines.
    pub building_trains: Vec<Vec<UnitLineId>>,
    /// Per building: researchable techs (including generated line upgrades).
    pub building_techs: Vec<Vec<TechId>>,
    /// Per tech: resolved prerequisites.
    pub tech_requires: Vec<Vec<TechId>>,
    /// Per tech: building where researched.
    pub tech_building: Vec<BuildingTypeId>,
    /// Per building: required tech.
    pub building_requires: Vec<Option<TechId>>,
}

impl Defs {
    pub fn unit(&self, id: UnitTypeId) -> &UnitDef {
        &self.units[id.idx()]
    }
    pub fn building(&self, id: BuildingTypeId) -> &BuildingDef {
        &self.buildings[id.idx()]
    }
    pub fn tech(&self, id: TechId) -> &TechDef {
        &self.techs[id.idx()]
    }
    pub fn nation(&self, id: NationId) -> &NationDef {
        &self.nations[id.idx()]
    }
    pub fn government(&self, id: GovernmentId) -> &GovernmentDef {
        &self.governments[id.idx()]
    }
    pub fn line(&self, id: UnitLineId) -> &UnitLineDef {
        &self.unit_lines[id.idx()]
    }
    pub fn unit_id(&self, s: &str) -> Option<UnitTypeId> {
        self.unit_ids.get(s).copied()
    }
    pub fn line_id(&self, s: &str) -> Option<UnitLineId> {
        self.line_ids.get(s).copied()
    }
    pub fn building_id(&self, s: &str) -> Option<BuildingTypeId> {
        self.building_ids.get(s).copied()
    }
    pub fn tech_id(&self, s: &str) -> Option<TechId> {
        self.tech_ids.get(s).copied()
    }
    pub fn nation_id(&self, s: &str) -> Option<NationId> {
        self.nation_ids.get(s).copied()
    }
    pub fn government_id(&self, s: &str) -> Option<GovernmentId> {
        self.government_ids.get(s).copied()
    }
    pub fn era_count(&self) -> u8 {
        self.eras.len() as u8
    }
    /// The (first) city-center building type.
    pub fn city_building(&self) -> Option<BuildingTypeId> {
        self.buildings.iter().position(|b| b.is_city).map(|i| BuildingTypeId(i as u16))
    }
    /// Does `filter` match this unit type?
    pub fn unit_matches(&self, filter: &UnitFilter, id: UnitTypeId) -> bool {
        let u = self.unit(id);
        match filter {
            UnitFilter::All => true,
            UnitFilter::Military => u.class.is_military(),
            UnitFilter::Civilian => u.class.is_civilian(),
            UnitFilter::Class(c) => u.class == *c,
            UnitFilter::Armor(a) => u.armor_class == *a,
            UnitFilter::Domain(d) => u.domain == *d,
            UnitFilter::Line(l) => u.line == *l,
            UnitFilter::Unit(s) => u.id == *s,
        }
    }
    pub fn building_matches(&self, filter: &BuildingFilter, id: BuildingTypeId) -> bool {
        let b = self.building(id);
        match filter {
            BuildingFilter::All => true,
            BuildingFilter::Category(c) => b.category == *c,
            BuildingFilter::Building(s) => b.id == *s,
        }
    }
}
