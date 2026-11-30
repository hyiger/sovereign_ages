//! Grand Campaign: a turn-based strategic layer over a province map of
//! "the Varn Expanse". Battles are auto-resolved or fought as real-time
//! matches built from `MatchSetup`s generated here. Everything is
//! deterministic (all randomness from `Campaign::rng`) and serializable.
//!
//! Public API (see DESIGN.md §11):
//! * `Campaign::new(defs, CampaignSetup) -> Campaign` — empires (one human,
//!   slot 0), capitals, starting provinces and armies.
//! * Human turn: `buy_troops`, `buy_card`, `buy_fort`, `legal_moves`,
//!   `move_army` (moving into an enemy province creates `pending` battle),
//!   `end_turn` (AI empires then act; stops early when a battle needs the human).
//! * Pending battle (`Campaign::pending`): `set_battle_cards`, `odds`,
//!   `cancel_attack` (human attacker only), then either `auto_resolve` or
//!   `battle_setup` + real-time match + `resolve_battle(winner)`.
//!   After resolving, call `advance(defs)` to let the AI continue its turn.
//! * `apply_battle_scenario(defs, world)` — call after `Game::new` on a campaign
//!   battle setup: raises the forts/towers and era head starts encoded in
//!   `MatchSetup::scenario` (no-op for other matches).
//! * `status`, `income`, `log`, `reports`, `save`/`load` (RON string).
//!
//! Module layout: `map` (static provinces + geometry), `cards`, `battle`
//! (strength model, auto-resolve, MatchSetup, scenario), `ai` (AI empires).

pub mod battle;
pub mod cards;
pub mod map;

mod ai;
mod provinces;
#[cfg(test)]
mod tests;

pub use battle::{apply_battle_scenario, BattleScenario};
pub use cards::{Card, CardUnits, MAX_CARDS_HELD, MAX_CARDS_PER_BATTLE};
pub use map::{ProvinceBonus, ProvinceDef, ProvinceId, ProvinceTerrain};

use crate::defs::{Defs, UnitClass};
use crate::ids::UnitLineId;
use crate::rng::Rng;
use crate::setup::{Difficulty, Personality, PLAYER_COLORS};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Index into `Campaign::empires`. The human empire is always 0.
pub type EmpireId = u8;
pub const HUMAN: EmpireId = 0;

/// Maximum troops in one army stack.
pub const MAX_STACK: u32 = 60;
/// Extra tribute for holding your own capital.
pub const CAPITAL_TRIBUTE: u32 = 5;
/// Fort price by current level (max level = len).
pub const FORT_COST: [u32; 2] = [10, 16];
pub const MAX_FORT: u8 = FORT_COST.len() as u8;
/// Fraction of provinces that wins the campaign.
pub const WIN_FRACTION: f32 = 0.75;
const LOG_LIMIT: usize = 400;
const REPORT_LIMIT: usize = 40;

// ---------------------------------------------------------------------------
// Troops
// ---------------------------------------------------------------------------

/// Army role. Each role maps to a unit line in `Defs` (by unit class).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    Infantry,
    Ranged,
    Cavalry,
    Siege,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Infantry, Role::Ranged, Role::Cavalry, Role::Siege];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Infantry => "Infantry",
            Role::Ranged => "Ranged",
            Role::Cavalry => "Cavalry",
            Role::Siege => "Siege",
        }
    }

    /// Price in tribute per unit.
    pub fn cost(self) -> u32 {
        match self {
            Role::Infantry => 3,
            Role::Ranged => 3,
            Role::Cavalry => 5,
            Role::Siege => 8,
        }
    }

    /// Unit classes that can fill this role, in order of preference.
    pub fn classes(self) -> &'static [UnitClass] {
        match self {
            Role::Infantry => &[UnitClass::HeavyInfantry, UnitClass::LightInfantry],
            Role::Ranged => &[UnitClass::RangedInfantry, UnitClass::RangedCavalry],
            Role::Cavalry => &[UnitClass::LightCavalry, UnitClass::HeavyCavalry, UnitClass::RangedCavalry],
            Role::Siege => &[UnitClass::Siege, UnitClass::Artillery],
        }
    }
}

/// First unit line (by data order) of one of `classes` that has standard tiers.
pub fn class_line(defs: &Defs, classes: &[UnitClass]) -> Option<UnitLineId> {
    for &c in classes {
        if let Some(i) = defs.unit_lines.iter().enumerate().position(|(i, l)| l.class == c && defs.line_tiers.get(i).is_some_and(|t| !t.is_empty())) {
            return Some(UnitLineId(i as u16));
        }
    }
    None
}

pub fn role_line(defs: &Defs, role: Role) -> Option<UnitLineId> {
    class_line(defs, role.classes())
}

/// Era in which a role's first unit becomes available (None if the data has no such line).
pub fn role_era(defs: &Defs, role: Role) -> Option<u8> {
    let l = role_line(defs, role)?;
    let first = *defs.line_tiers[l.idx()].first()?;
    Some(defs.unit(first).era)
}

pub fn role_available(defs: &Defs, role: Role, era: u8) -> bool {
    role_era(defs, role).is_some_and(|e| e <= era)
}

/// Troop counts by `Role`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Troops(pub [u16; 4]);

impl Troops {
    pub const ZERO: Troops = Troops([0; 4]);

    pub fn new(inf: u16, ranged: u16, cav: u16, siege: u16) -> Troops {
        Troops([inf, ranged, cav, siege])
    }
    pub fn get(&self, r: Role) -> u16 {
        self.0[r.idx()]
    }
    pub fn add(&mut self, r: Role, n: u16) {
        self.0[r.idx()] = self.0[r.idx()].saturating_add(n);
    }
    pub fn total(&self) -> u32 {
        self.0.iter().map(|&v| v as u32).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
    pub fn plus(self, o: Troops) -> Troops {
        let mut t = self;
        for i in 0..4 {
            t.0[i] = t.0[i].saturating_add(o.0[i]);
        }
        t
    }
    pub fn minus(self, o: Troops) -> Troops {
        let mut t = self;
        for i in 0..4 {
            t.0[i] = t.0[i].saturating_sub(o.0[i]);
        }
        t
    }
    /// Per-role minimum.
    pub fn min_with(self, o: Troops) -> Troops {
        Troops(std::array::from_fn(|i| self.0[i].min(o.0[i])))
    }
    /// Does `self` contain at least `o` of every role?
    pub fn contains(&self, o: &Troops) -> bool {
        (0..4).all(|i| self.0[i] >= o.0[i])
    }
    /// Roughly half of each role (rounded up), never empty when `self` isn't.
    pub fn half(self) -> Troops {
        let mut t = Troops(self.0.map(|v| v.div_ceil(2)));
        if t == self && self.total() > 1 {
            // all roles had 1 unit: give away the first one only
            let i = self.0.iter().position(|&v| v > 0).unwrap_or(0);
            t = Troops::ZERO;
            t.0[i] = 1;
        }
        t
    }
    /// Losses for a casualty fraction, distributed by largest remainder (deterministic).
    pub fn losses(self, frac: f32) -> Troops {
        let frac = frac.clamp(0.0, 1.0);
        let want = (self.total() as f32 * frac).round() as u32;
        let mut out = Troops::ZERO;
        let mut rem: [(f32, usize); 4] = [(0.0, 0); 4];
        let mut taken = 0u32;
        for (i, (slot, &have)) in rem.iter_mut().zip(self.0.iter()).enumerate() {
            let exact = have as f32 * frac;
            let f = (exact.floor() as u16).min(have);
            out.0[i] = f;
            taken += f as u32;
            *slot = (exact - f as f32, i);
        }
        rem.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
        for &(_, i) in &rem {
            if taken >= want {
                break;
            }
            if out.0[i] < self.0[i] {
                out.0[i] += 1;
                taken += 1;
            }
        }
        out
    }
    /// Auto-resolve style raw strength (no terrain/cards).
    pub fn raw_strength(&self) -> f32 {
        self.0[0] as f32 + self.0[1] as f32 + self.0[2] as f32 * 1.5 + self.0[3] as f32 * 1.1
    }
}

impl fmt::Display for Troops {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for r in Role::ALL {
            let n = self.get(r);
            if n > 0 {
                if !first {
                    write!(f, ", ")?;
                }
                write!(f, "{n} {}", r.name())?;
                first = false;
            }
        }
        if first {
            write!(f, "none")?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampaignSetup {
    pub seed: u64,
    /// Number of empires (4..=6), including the human.
    pub empires: u8,
    /// Nation id for the human empire; `None` = deterministic pick.
    pub human_nation: Option<String>,
    /// AI strength (strategic income bonus and battle AI difficulty).
    pub difficulty: Difficulty,
    pub start_era: u8,
    /// The campaign advances one era every this many turns.
    pub era_every: u32,
    pub start_treasury: u32,
}

impl Default for CampaignSetup {
    fn default() -> Self {
        CampaignSetup { seed: 1, empires: 5, human_nation: None, difficulty: Difficulty::Moderate, start_era: 0, era_every: 4, start_treasury: 25 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Empire {
    pub name: String,
    /// Nation id (string) in `Defs::nations`.
    pub nation: String,
    pub color: (u8, u8, u8),
    pub human: bool,
    pub personality: Personality,
    /// Original capital province.
    pub capital: ProvinceId,
    pub treasury: u32,
    /// Cards held, indexed by `Card::idx`.
    pub cards: Vec<u8>,
    pub alive: bool,
    pub battles_won: u32,
    pub battles_lost: u32,
}

impl Empire {
    pub fn card_count(&self, c: Card) -> u8 {
        self.cards.get(c.idx()).copied().unwrap_or(0)
    }
    pub fn cards_held(&self) -> u32 {
        self.cards.iter().map(|&c| c as u32).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvinceState {
    pub owner: EmpireId,
    /// Fortification level (0..=MAX_FORT).
    pub fort: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Army {
    pub id: u32,
    pub owner: EmpireId,
    pub province: ProvinceId,
    pub troops: Troops,
    /// Already moved (or ordered to hold) this turn.
    pub moved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattleSide {
    Attacker,
    Defender,
}

/// A battle awaiting resolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Battle {
    pub id: u32,
    pub province: ProvinceId,
    /// Province the attack comes from.
    pub from: ProvinceId,
    pub attacker: EmpireId,
    pub defender: EmpireId,
    /// Attacking army (still standing in `from` until it wins).
    pub army: u32,
    /// The attacking army was split off this army for the attack.
    pub split_from: Option<u32>,
    pub defender_army: Option<u32>,
    pub attacker_troops: Troops,
    /// Defending army troops (without militia).
    pub defender_troops: Troops,
    /// Free local defenders of the province.
    pub militia: Troops,
    pub fort: u8,
    pub attacker_cards: Vec<Card>,
    pub defender_cards: Vec<Card>,
    /// Seed for the real-time battle.
    pub seed: u64,
    pub era: u8,
}

impl Battle {
    pub fn involves(&self, e: EmpireId) -> bool {
        self.attacker == e || self.defender == e
    }
    /// All defending troops including militia.
    pub fn defender_total(&self) -> Troops {
        self.defender_troops.plus(self.militia)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BattleReport {
    pub battle: u32,
    pub turn: u32,
    pub province: ProvinceId,
    pub attacker: EmpireId,
    pub defender: EmpireId,
    pub winner: BattleSide,
    /// Auto-resolved (vs fought in real time).
    pub auto: bool,
    pub attacker_before: Troops,
    pub defender_before: Troops,
    pub attacker_losses: Troops,
    pub defender_losses: Troops,
    /// Province was an empire's original capital and changed hands.
    pub capital_taken: bool,
    pub eliminated: Option<EmpireId>,
}

impl BattleReport {
    pub fn attacker_won(&self) -> bool {
        self.winner == BattleSide::Attacker
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogKind {
    Turn,
    Info,
    Purchase,
    Move,
    Battle,
    Capture,
    Era,
    Elimination,
    Outcome,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub turn: u32,
    pub empire: Option<EmpireId>,
    pub kind: LogKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignStatus {
    Ongoing,
    Won,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampaignError {
    GameOver,
    NotYourTurn,
    BattlePending,
    NoBattle,
    NoSuchArmy,
    NotYourArmy,
    AlreadyMoved,
    NotAdjacent,
    NotYourProvince,
    InvalidTroops,
    StackFull,
    RoleUnavailable,
    NotEnoughTribute,
    TooManyCards,
    CardNotHeld,
    FortMaxed,
    NotAttacker,
}

impl fmt::Display for CampaignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            CampaignError::GameOver => "The campaign is over.",
            CampaignError::NotYourTurn => "It is not your turn.",
            CampaignError::BattlePending => "A battle must be resolved first.",
            CampaignError::NoBattle => "There is no battle to resolve.",
            CampaignError::NoSuchArmy => "That army no longer exists.",
            CampaignError::NotYourArmy => "That army is not yours.",
            CampaignError::AlreadyMoved => "That army has already moved this turn.",
            CampaignError::NotAdjacent => "Armies can only move to an adjacent province.",
            CampaignError::NotYourProvince => "You do not hold that province.",
            CampaignError::InvalidTroops => "Invalid troop selection.",
            CampaignError::StackFull => "That army is at full strength.",
            CampaignError::RoleUnavailable => "Those troops are not available in this era.",
            CampaignError::NotEnoughTribute => "Not enough tribute.",
            CampaignError::TooManyCards => "You cannot hold or play more cards.",
            CampaignError::CardNotHeld => "You do not hold that card.",
            CampaignError::FortMaxed => "The fortifications are already at their strongest.",
            CampaignError::NotAttacker => "Only the attacker can call off a battle.",
        };
        f.write_str(s)
    }
}

impl std::error::Error for CampaignError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveResult {
    Moved,
    /// Joined another of your armies.
    Merged,
    /// Started a battle (now in `Campaign::pending`, or already auto-resolved for AI-vs-AI).
    Battle,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Campaign {
    pub setup: CampaignSetup,
    /// 1-based turn number.
    pub turn: u32,
    pub era: u8,
    pub empires: Vec<Empire>,
    pub provinces: Vec<ProvinceState>,
    pub armies: Vec<Army>,
    /// Empire currently acting.
    pub active: EmpireId,
    /// Battle awaiting the human's decision.
    pub pending: Option<Battle>,
    pub status: CampaignStatus,
    pub log: Vec<LogEntry>,
    /// Recent battle results (newest last).
    pub reports: Vec<BattleReport>,
    pub rng: Rng,
    next_army: u32,
    next_battle: u32,
    /// The active AI empire already collected income and shopped this turn.
    ai_shopped: bool,
}

const REALM_TITLES: [&str; 6] = ["Crown", "Dominion", "League", "Throne", "Concord", "Covenant"];
const AI_PERSONALITIES: [Personality; 6] =
    [Personality::Balanced, Personality::Rusher, Personality::Builder, Personality::Expansionist, Personality::Balanced, Personality::Rusher];

impl Campaign {
    pub fn new(defs: &Defs, setup: CampaignSetup) -> Campaign {
        let n = (setup.empires as usize).clamp(2, 6);
        let mut rng = Rng::with_stream(setup.seed, 0xC4A1_9A16);
        let max_era = defs.era_count().saturating_sub(1);
        let era = setup.start_era.min(max_era);

        // nations: the human's choice first, then a deterministic shuffle of the rest
        let mut order: Vec<usize> = (0..defs.nations.len()).collect();
        rng.shuffle(&mut order);
        if let Some(h) = setup.human_nation.as_deref().and_then(|id| defs.nations.iter().position(|nd| nd.id == id)) {
            order.retain(|&i| i != h);
            order.insert(0, h);
        }
        let mut personalities = AI_PERSONALITIES;
        rng.shuffle(&mut personalities);

        let caps: Vec<ProvinceId> = map::capital_names(n).iter().take(n).filter_map(|c| map::province_by_name(c)).collect();
        let n = caps.len();
        let mut empires = Vec::with_capacity(n);
        for (i, &cap) in caps.iter().enumerate() {
            let nd = if order.is_empty() { None } else { defs.nations.get(order[i % order.len()]) };
            let (nation, base) = match nd {
                Some(nd) => (nd.id.clone(), if nd.adjective.is_empty() { nd.name.clone() } else { nd.adjective.clone() }),
                None => (String::new(), "Free".to_string()),
            };
            empires.push(Empire {
                name: format!("{base} {}", REALM_TITLES[i % REALM_TITLES.len()]),
                nation,
                color: PLAYER_COLORS[i % PLAYER_COLORS.len()],
                human: i == HUMAN as usize,
                personality: if i == 0 { Personality::Balanced } else { personalities[i % personalities.len()] },
                capital: cap,
                treasury: setup.start_treasury,
                cards: vec![0; Card::ALL.len()],
                alive: true,
                battles_won: 0,
                battles_lost: 0,
            });
        }

        // regions: every province goes to the nearest capital (graph distance, then map distance)
        let np = map::province_count();
        let dist: Vec<Vec<u32>> = caps.iter().map(|&c| graph_distances(c)).collect();
        let provinces = (0..np)
            .map(|p| {
                let pl = map::province(p as ProvinceId).label;
                let owner = (0..n)
                    .min_by(|&a, &b| {
                        let la = map::province(caps[a]).label;
                        let lb = map::province(caps[b]).label;
                        let da = (pl.0 - la.0).hypot(pl.1 - la.1);
                        let db = (pl.0 - lb.0).hypot(pl.1 - lb.1);
                        dist[a][p].cmp(&dist[b][p]).then(da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)).then(a.cmp(&b))
                    })
                    .unwrap_or(0);
                ProvinceState { owner: owner as EmpireId, fort: 0 }
            })
            .collect();

        let mut c = Campaign {
            setup: CampaignSetup { start_era: era, ..setup },
            turn: 1,
            era,
            empires,
            provinces,
            armies: Vec::new(),
            active: HUMAN,
            pending: None,
            status: CampaignStatus::Ongoing,
            log: Vec::new(),
            reports: Vec::new(),
            rng,
            next_army: 1,
            next_battle: 1,
            ai_shopped: false,
        };

        // starting armies: a main army at the capital and a guard at the richest other province
        let cav = if role_available(defs, Role::Cavalry, era) { 2 } else { 0 };
        for e in 0..n {
            let cap = c.empires[e].capital;
            c.provinces[cap as usize].fort = 1;
            c.spawn_army(e as EmpireId, cap, Troops::new(6, 4, cav, 0));
            let second = (0..np as ProvinceId)
                .filter(|&p| p != cap && c.owner(p) == e as EmpireId)
                .max_by_key(|&p| (map::province(p).tribute, std::cmp::Reverse(p)));
            if let Some(p) = second {
                c.spawn_army(e as EmpireId, p, Troops::new(3, 2, 0, 0));
            }
        }
        let names: Vec<String> = c.empires.iter().map(|e| e.name.clone()).collect();
        c.push_log(None, LogKind::Info, format!("The struggle for {} begins: {}.", map::CONTINENT_NAME, names.join(", ")));
        c.push_log(None, LogKind::Turn, format!("Turn 1 — {}", era_name(defs, era)));
        c.collect_income(HUMAN);
        c
    }

    // ----- queries ----------------------------------------------------------

    pub fn human(&self) -> &Empire {
        &self.empires[HUMAN as usize]
    }
    pub fn empire(&self, e: EmpireId) -> &Empire {
        &self.empires[e as usize]
    }
    pub fn owner(&self, p: ProvinceId) -> EmpireId {
        self.provinces[p as usize].owner
    }
    pub fn fort(&self, p: ProvinceId) -> u8 {
        self.provinces[p as usize].fort
    }
    pub fn army(&self, id: u32) -> Option<&Army> {
        self.armies.iter().find(|a| a.id == id)
    }
    /// The (first) army standing in a province.
    pub fn army_at(&self, p: ProvinceId) -> Option<&Army> {
        self.armies.iter().find(|a| a.province == p)
    }
    pub fn armies_of(&self, e: EmpireId) -> impl Iterator<Item = &Army> {
        self.armies.iter().filter(move |a| a.owner == e)
    }
    pub fn provinces_of(&self, e: EmpireId) -> impl Iterator<Item = ProvinceId> + '_ {
        (0..self.provinces.len() as ProvinceId).filter(move |&p| self.owner(p) == e)
    }
    pub fn province_count_of(&self, e: EmpireId) -> usize {
        self.provinces.iter().filter(|p| p.owner == e).count()
    }
    /// Is this province some empire's original capital? Returns that empire.
    pub fn capital_of(&self, p: ProvinceId) -> Option<EmpireId> {
        self.empires.iter().position(|e| e.capital == p).map(|i| i as EmpireId)
    }
    pub fn is_human_turn(&self) -> bool {
        self.active == HUMAN && self.status == CampaignStatus::Ongoing
    }
    pub fn max_era(defs: &Defs) -> u8 {
        defs.era_count().saturating_sub(1)
    }
    /// Turn at which the next era begins (None at the last era).
    pub fn next_era_turn(&self, defs: &Defs) -> Option<u32> {
        if self.era >= Self::max_era(defs) {
            return None;
        }
        let every = self.setup.era_every.max(1);
        Some(1 + (self.era as u32 - self.setup.start_era as u32 + 1) * every)
    }

    /// Tribute per turn (provinces, bonuses, capital, AI difficulty bonus).
    pub fn income(&self, e: EmpireId) -> u32 {
        let mut t = 0u32;
        for p in self.provinces_of(e) {
            let d = map::province(p);
            t += d.tribute + d.bonus.map_or(0, |b| b.tribute());
        }
        let emp = self.empire(e);
        if self.owner(emp.capital) == e {
            t += CAPITAL_TRIBUTE;
        }
        if !emp.human {
            let mult = match self.setup.difficulty {
                Difficulty::Easiest => 0.7,
                Difficulty::Easy => 0.85,
                Difficulty::Moderate => 1.0,
                Difficulty::Hard => 1.1,
                Difficulty::Tough => 1.2,
                Difficulty::Toughest => 1.35,
            };
            t = (t as f32 * mult).round() as u32;
        }
        t
    }

    /// Provinces an army may move to this turn (adjacent, and not overfilling a friendly stack).
    pub fn legal_moves(&self, army: u32) -> Vec<ProvinceId> {
        let Some(a) = self.army(army) else { return Vec::new() };
        if a.moved {
            return Vec::new();
        }
        map::province(a.province)
            .adj
            .iter()
            .copied()
            .filter(|&q| {
                if self.owner(q) != a.owner {
                    return true;
                }
                let there: u32 = self.armies.iter().filter(|b| b.province == q && b.owner == a.owner).map(|b| b.troops.total()).sum();
                there + a.troops.total() <= MAX_STACK
            })
            .collect()
    }

    /// Strategic threat on a province: troop strength of enemy armies next to it.
    pub fn threat(&self, p: ProvinceId, e: EmpireId) -> f32 {
        map::province(p)
            .adj
            .iter()
            .filter_map(|&q| self.army_at(q))
            .filter(|a| a.owner != e)
            .map(|a| a.troops.raw_strength())
            .sum()
    }

    // ----- human actions ----------------------------------------------------

    fn check_human_action(&self) -> Result<(), CampaignError> {
        if self.status != CampaignStatus::Ongoing {
            return Err(CampaignError::GameOver);
        }
        if self.pending.is_some() {
            return Err(CampaignError::BattlePending);
        }
        if self.active != HUMAN {
            return Err(CampaignError::NotYourTurn);
        }
        Ok(())
    }

    /// Recruit `count` troops of `role` into the army in `province` (created if absent).
    pub fn buy_troops(&mut self, defs: &Defs, province: ProvinceId, role: Role, count: u16) -> Result<(), CampaignError> {
        self.check_human_action()?;
        self.buy_troops_for(defs, HUMAN, province, role, count)
    }

    pub fn buy_card(&mut self, card: Card) -> Result<(), CampaignError> {
        self.check_human_action()?;
        self.buy_card_for(HUMAN, card)
    }

    pub fn buy_fort(&mut self, province: ProvinceId) -> Result<(), CampaignError> {
        self.check_human_action()?;
        self.buy_fort_for(HUMAN, province)
    }

    /// Move an army (or the part of it given by `troops`) to an adjacent province.
    /// Entering an enemy province starts a battle (`self.pending`).
    pub fn move_army(&mut self, defs: &Defs, army: u32, to: ProvinceId, troops: Option<Troops>) -> Result<MoveResult, CampaignError> {
        self.check_human_action()?;
        self.move_army_for(defs, HUMAN, army, to, troops)
    }

    /// End the human turn: AI empires act until the human is needed again.
    pub fn end_turn(&mut self, defs: &Defs) -> Result<(), CampaignError> {
        self.check_human_action()?;
        self.active = HUMAN + 1;
        self.ai_shopped = false;
        if self.active as usize >= self.empires.len() {
            self.start_round(defs);
        }
        self.advance(defs);
        Ok(())
    }

    /// Choose the cards the human plays in the pending battle (replaces earlier choice).
    pub fn set_battle_cards(&mut self, cards: Vec<Card>) -> Result<(), CampaignError> {
        let Some(b) = &self.pending else { return Err(CampaignError::NoBattle) };
        if cards.len() > MAX_CARDS_PER_BATTLE {
            return Err(CampaignError::TooManyCards);
        }
        let human = self.human();
        for c in Card::ALL {
            let n = cards.iter().filter(|&&x| x == c).count();
            if n > human.card_count(c) as usize {
                return Err(CampaignError::CardNotHeld);
            }
        }
        let attacker = b.attacker == HUMAN;
        let b = self.pending.as_mut().unwrap();
        if attacker {
            b.attacker_cards = cards;
        } else if b.defender == HUMAN {
            b.defender_cards = cards;
        }
        Ok(())
    }

    /// Call off the human's pending attack: the army stays home and may move again.
    pub fn cancel_attack(&mut self) -> Result<(), CampaignError> {
        let Some(b) = &self.pending else { return Err(CampaignError::NoBattle) };
        if b.attacker != HUMAN {
            return Err(CampaignError::NotAttacker);
        }
        let b = self.pending.take().unwrap();
        if let Some(a) = self.armies.iter_mut().find(|a| a.id == b.army) {
            a.moved = false;
        }
        if b.split_from.is_some() {
            self.merge_at(b.from, HUMAN);
        }
        Ok(())
    }

    // ----- shared action implementations (human and AI) ---------------------

    pub(crate) fn buy_troops_for(&mut self, defs: &Defs, e: EmpireId, province: ProvinceId, role: Role, count: u16) -> Result<(), CampaignError> {
        if count == 0 {
            return Err(CampaignError::InvalidTroops);
        }
        if self.owner(province) != e {
            return Err(CampaignError::NotYourProvince);
        }
        if !role_available(defs, role, self.era) {
            return Err(CampaignError::RoleUnavailable);
        }
        let cost = role.cost() * count as u32;
        if self.empires[e as usize].treasury < cost {
            return Err(CampaignError::NotEnoughTribute);
        }
        let here: u32 = self.armies.iter().filter(|a| a.province == province && a.owner == e).map(|a| a.troops.total()).sum();
        if here + count as u32 > MAX_STACK {
            return Err(CampaignError::StackFull);
        }
        self.empires[e as usize].treasury -= cost;
        let mut t = Troops::ZERO;
        t.add(role, count);
        if let Some(a) = self.armies.iter_mut().find(|a| a.province == province && a.owner == e) {
            a.troops = a.troops.plus(t);
        } else {
            self.spawn_army(e, province, t);
        }
        if self.empire(e).human {
            self.push_log(Some(e), LogKind::Purchase, format!("Raised {count} {} in {}.", role.name(), map::province(province).name));
        }
        Ok(())
    }

    pub(crate) fn buy_card_for(&mut self, e: EmpireId, card: Card) -> Result<(), CampaignError> {
        let emp = &mut self.empires[e as usize];
        if emp.cards_held() >= MAX_CARDS_HELD {
            return Err(CampaignError::TooManyCards);
        }
        if emp.treasury < card.cost() {
            return Err(CampaignError::NotEnoughTribute);
        }
        emp.treasury -= card.cost();
        if emp.cards.len() < Card::ALL.len() {
            emp.cards.resize(Card::ALL.len(), 0);
        }
        emp.cards[card.idx()] += 1;
        if emp.human {
            self.push_log(Some(e), LogKind::Purchase, format!("Acquired the {} card.", card.name()));
        }
        Ok(())
    }

    pub(crate) fn buy_fort_for(&mut self, e: EmpireId, province: ProvinceId) -> Result<(), CampaignError> {
        if self.owner(province) != e {
            return Err(CampaignError::NotYourProvince);
        }
        let lvl = self.fort(province);
        if lvl >= MAX_FORT {
            return Err(CampaignError::FortMaxed);
        }
        let cost = FORT_COST[lvl as usize];
        if self.empires[e as usize].treasury < cost {
            return Err(CampaignError::NotEnoughTribute);
        }
        self.empires[e as usize].treasury -= cost;
        self.provinces[province as usize].fort = lvl + 1;
        self.push_log(Some(e), LogKind::Purchase, format!("{} fortifies {}.", self.empire(e).name, map::province(province).name));
        Ok(())
    }

    pub(crate) fn move_army_for(&mut self, defs: &Defs, e: EmpireId, army: u32, to: ProvinceId, troops: Option<Troops>) -> Result<MoveResult, CampaignError> {
        let a = *self.army(army).ok_or(CampaignError::NoSuchArmy)?;
        if a.owner != e {
            return Err(CampaignError::NotYourArmy);
        }
        if a.moved {
            return Err(CampaignError::AlreadyMoved);
        }
        if !map::are_adjacent(a.province, to) {
            return Err(CampaignError::NotAdjacent);
        }
        let send = troops.unwrap_or(a.troops);
        if send.is_empty() || !a.troops.contains(&send) {
            return Err(CampaignError::InvalidTroops);
        }
        let friendly = self.owner(to) == e;
        if friendly {
            let there: u32 = self.armies.iter().filter(|b| b.province == to && b.owner == e).map(|b| b.troops.total()).sum();
            if there + send.total() > MAX_STACK {
                return Err(CampaignError::StackFull);
            }
        }
        // detach the moving part
        let (mover, split_from) = if send == a.troops {
            if let Some(m) = self.armies.iter_mut().find(|m| m.id == army) {
                m.moved = true;
            }
            (army, None)
        } else {
            if let Some(m) = self.armies.iter_mut().find(|m| m.id == army) {
                m.troops = m.troops.minus(send);
            }
            let id = self.spawn_army(e, a.province, send);
            if let Some(m) = self.armies.iter_mut().find(|m| m.id == id) {
                m.moved = true;
            }
            (id, Some(army))
        };

        if friendly {
            let merging = self.armies.iter().any(|b| b.province == to && b.owner == e);
            if let Some(m) = self.armies.iter_mut().find(|m| m.id == mover) {
                m.province = to;
            }
            self.merge_at(to, e);
            if self.empire(e).human {
                self.push_log(Some(e), LogKind::Move, format!("Marched from {} to {}.", map::province(a.province).name, map::province(to).name));
            }
            return Ok(if merging { MoveResult::Merged } else { MoveResult::Moved });
        }

        // attack
        let defender = self.owner(to);
        let def_army = self.armies.iter().find(|b| b.province == to && b.owner == defender).copied();
        let militia = militia(to, self.fort(to));
        let seed = self.rng.next_u64();
        let id = self.next_battle;
        self.next_battle += 1;
        let mut battle = Battle {
            id,
            province: to,
            from: a.province,
            attacker: e,
            defender,
            army: mover,
            split_from,
            defender_army: def_army.map(|d| d.id),
            attacker_troops: send,
            defender_troops: def_army.map_or(Troops::ZERO, |d| d.troops),
            militia,
            fort: self.fort(to),
            attacker_cards: Vec::new(),
            defender_cards: Vec::new(),
            seed,
            era: self.era,
        };
        for side in [BattleSide::Attacker, BattleSide::Defender] {
            let who = if side == BattleSide::Attacker { e } else { defender };
            if !self.empire(who).human {
                let cards = ai::choose_cards(self, defs, &battle, side);
                match side {
                    BattleSide::Attacker => battle.attacker_cards = cards,
                    BattleSide::Defender => battle.defender_cards = cards,
                }
            }
        }
        self.push_log(
            Some(e),
            LogKind::Battle,
            format!("{} attacks {} ({}) with {}.", self.empire(e).name, map::province(to).name, self.empire(defender).name, send),
        );
        let human_involved = battle.involves(HUMAN);
        self.pending = Some(battle);
        if !human_involved {
            let _ = self.auto_resolve(defs);
        }
        Ok(MoveResult::Battle)
    }

    // ----- battle resolution --------------------------------------------------

    /// Attacker's chance to win the pending battle if auto-resolved.
    pub fn pending_odds(&self, defs: &Defs) -> Option<f32> {
        self.pending.as_ref().map(|b| battle::odds(defs, self, b))
    }

    /// Resolve the pending battle with the strategic strength model.
    pub fn auto_resolve(&mut self, defs: &Defs) -> Result<BattleReport, CampaignError> {
        let b = self.pending.clone().ok_or(CampaignError::NoBattle)?;
        let p = battle::odds(defs, self, &b);
        let roll = self.rng.f32();
        let winner = if roll < p { BattleSide::Attacker } else { BattleSide::Defender };
        Ok(self.finish_battle(winner, true))
    }

    /// Apply the outcome of a real-time battle fought for the pending battle.
    pub fn resolve_battle(&mut self, winner: BattleSide) -> Result<BattleReport, CampaignError> {
        if self.pending.is_none() {
            return Err(CampaignError::NoBattle);
        }
        Ok(self.finish_battle(winner, false))
    }

    /// Match setup for the pending battle and the human's player slot in it.
    pub fn pending_setup(&self, defs: &Defs) -> Option<(crate::setup::MatchSetup, crate::ids::PlayerId)> {
        let b = self.pending.as_ref()?;
        Some((self.battle_setup(defs, b), battle::human_slot(b)))
    }

    /// Build the real-time `MatchSetup` for a battle (attacker = slot 0 / team 0).
    pub fn battle_setup(&self, defs: &Defs, b: &Battle) -> crate::setup::MatchSetup {
        battle::match_setup(defs, self, b)
    }

    fn finish_battle(&mut self, winner: BattleSide, auto: bool) -> BattleReport {
        let b = self.pending.take().expect("pending battle");
        let att_before = self.army(b.army).map_or(b.attacker_troops, |a| a.troops);
        let def_army_troops = b.defender_army.and_then(|id| self.army(id)).map_or(Troops::ZERO, |a| a.troops);
        let def_before = def_army_troops.plus(b.militia);
        let (sa, sd) = battle::strengths(self, &b);
        let jitter = self.rng.range_f32(0.85, 1.15);
        let (att_loss, def_loss) = match winner {
            BattleSide::Attacker => {
                let r = (sd / sa.max(0.01)).min(1.5);
                let frac = (0.55 * r.powf(1.3) * jitter).clamp(0.05, 0.85);
                (att_before.losses(frac), def_before)
            }
            BattleSide::Defender => {
                let r = (sa / sd.max(0.01)).min(1.5);
                let frac = (0.5 * r.powf(1.3) * jitter).clamp(0.05, 0.85);
                let att_frac = (0.6 + 0.3 * self.rng.f32()).min(1.0);
                (att_before.losses(att_frac), def_army_troops.losses(frac))
            }
        };
        // consume played cards
        for (who, cards) in [(b.attacker, &b.attacker_cards), (b.defender, &b.defender_cards)] {
            let emp = &mut self.empires[who as usize];
            for c in cards {
                if let Some(n) = emp.cards.get_mut(c.idx()) {
                    *n = n.saturating_sub(1);
                }
            }
        }
        // apply casualties
        if let Some(a) = self.armies.iter_mut().find(|a| a.id == b.army) {
            a.troops = a.troops.minus(att_loss);
        }
        if let Some(id) = b.defender_army {
            if let Some(a) = self.armies.iter_mut().find(|a| a.id == id) {
                a.troops = a.troops.minus(def_army_troops.min_with(def_loss));
            }
        }
        let mut capital_taken = false;
        let mut eliminated = None;
        let (pname, aname, dname) = (map::province(b.province).name, self.empire(b.attacker).name.clone(), self.empire(b.defender).name.clone());
        match winner {
            BattleSide::Attacker => {
                self.empires[b.attacker as usize].battles_won += 1;
                self.empires[b.defender as usize].battles_lost += 1;
                // the defenders are routed; the province changes hands
                if let Some(id) = b.defender_army {
                    self.armies.retain(|a| a.id != id);
                }
                self.armies.retain(|a| !(a.province == b.province && a.owner == b.defender));
                self.provinces[b.province as usize].owner = b.attacker;
                self.provinces[b.province as usize].fort = self.fort(b.province).saturating_sub(1);
                if let Some(a) = self.armies.iter_mut().find(|a| a.id == b.army) {
                    a.province = b.province;
                    a.moved = true;
                }
                self.armies.retain(|a| !a.troops.is_empty());
                if b.split_from.is_some() {
                    self.merge_at(b.from, b.attacker);
                }
                self.push_log(Some(b.attacker), LogKind::Capture, format!("{aname} conquers {pname} from {dname}."));
                if let Some(ce) = self.capital_of(b.province) {
                    capital_taken = true;
                    let text = if ce == b.attacker {
                        format!("The {aname} retakes its capital!")
                    } else {
                        format!("The capital of the {} has fallen!", self.empire(ce).name)
                    };
                    self.push_log(Some(b.attacker), LogKind::Capture, text);
                }
                if self.province_count_of(b.defender) == 0 {
                    eliminated = Some(b.defender);
                    self.eliminate(b.defender);
                }
            }
            BattleSide::Defender => {
                self.empires[b.defender as usize].battles_won += 1;
                self.empires[b.attacker as usize].battles_lost += 1;
                self.armies.retain(|a| !a.troops.is_empty());
                if b.split_from.is_some() {
                    self.merge_at(b.from, b.attacker);
                }
                self.push_log(Some(b.defender), LogKind::Battle, format!("{dname} holds {pname} against the {aname}."));
            }
        }
        let report = BattleReport {
            battle: b.id,
            turn: self.turn,
            province: b.province,
            attacker: b.attacker,
            defender: b.defender,
            winner,
            auto,
            attacker_before: att_before,
            defender_before: def_before,
            attacker_losses: att_loss,
            defender_losses: def_loss,
            capital_taken,
            eliminated,
        };
        self.reports.push(report.clone());
        if self.reports.len() > REPORT_LIMIT {
            let extra = self.reports.len() - REPORT_LIMIT;
            self.reports.drain(..extra);
        }
        self.check_status();
        report
    }

    // ----- turn engine ---------------------------------------------------------

    /// Let AI empires act until the human must decide something (their turn,
    /// or a battle involving them) or the campaign ends.
    pub fn advance(&mut self, defs: &Defs) {
        let mut guard = 0u32;
        loop {
            guard += 1;
            if guard > 10_000 || self.status != CampaignStatus::Ongoing || self.pending.is_some() || self.active == HUMAN {
                return;
            }
            let e = self.active;
            if !self.empire(e).alive {
                self.next_empire(defs);
                continue;
            }
            if !self.ai_shopped {
                self.ai_shopped = true;
                self.collect_income(e);
                ai::purchase(self, defs, e);
            }
            match ai::next_move(self, defs, e) {
                Some(ai::Decision::Move { army, to, troops }) => {
                    if self.move_army_for(defs, e, army, to, troops).is_err() {
                        if let Some(a) = self.armies.iter_mut().find(|a| a.id == army) {
                            a.moved = true;
                        }
                    }
                }
                Some(ai::Decision::Hold(army)) => {
                    if let Some(a) = self.armies.iter_mut().find(|a| a.id == army) {
                        a.moved = true;
                    }
                }
                None => self.next_empire(defs),
            }
        }
    }

    fn next_empire(&mut self, defs: &Defs) {
        self.ai_shopped = false;
        let next = self.active as usize + 1;
        if next >= self.empires.len() {
            self.start_round(defs);
        } else {
            self.active = next as EmpireId;
        }
    }

    fn start_round(&mut self, defs: &Defs) {
        self.turn += 1;
        self.active = HUMAN;
        let every = self.setup.era_every.max(1);
        let era = (self.setup.start_era as u32 + (self.turn - 1) / every).min(Self::max_era(defs) as u32) as u8;
        self.push_log(None, LogKind::Turn, format!("Turn {} — {}", self.turn, era_name(defs, era)));
        if era > self.era {
            self.era = era;
            self.push_log(None, LogKind::Era, format!("A new age dawns: the {}.", era_name(defs, era)));
        }
        for a in &mut self.armies {
            a.moved = false;
        }
        self.collect_income(HUMAN);
        self.check_status();
    }

    fn collect_income(&mut self, e: EmpireId) {
        let inc = self.income(e);
        self.empires[e as usize].treasury += inc;
    }

    fn eliminate(&mut self, e: EmpireId) {
        self.empires[e as usize].alive = false;
        self.armies.retain(|a| a.owner != e);
        let name = self.empire(e).name.clone();
        self.push_log(Some(e), LogKind::Elimination, format!("The {name} has been destroyed."));
    }

    fn check_status(&mut self) {
        if self.status != CampaignStatus::Ongoing {
            return;
        }
        let owned = self.province_count_of(HUMAN);
        let total = self.provinces.len();
        let all_capitals = self.empires.iter().all(|e| self.owner(e.capital) == HUMAN);
        let human_armies = self.armies_of(HUMAN).count();
        if owned as f32 >= total as f32 * WIN_FRACTION || all_capitals {
            self.status = CampaignStatus::Won;
            self.push_log(Some(HUMAN), LogKind::Outcome, format!("Victory! The {} rules {}.", self.human().name, map::CONTINENT_NAME));
        } else if owned == 0 || (self.owner(self.human().capital) != HUMAN && human_armies == 0) {
            self.status = CampaignStatus::Lost;
            self.empires[HUMAN as usize].alive = owned > 0;
            self.push_log(Some(HUMAN), LogKind::Outcome, format!("Defeat. The {} has fallen.", self.human().name));
        }
    }

    // ----- helpers -------------------------------------------------------------

    fn spawn_army(&mut self, owner: EmpireId, province: ProvinceId, troops: Troops) -> u32 {
        let id = self.next_army;
        self.next_army += 1;
        self.armies.push(Army { id, owner, province, troops, moved: false });
        id
    }

    /// Merge all armies of `owner` standing in `p` into the oldest one.
    fn merge_at(&mut self, p: ProvinceId, owner: EmpireId) {
        let ids: Vec<usize> = self.armies.iter().enumerate().filter(|(_, a)| a.province == p && a.owner == owner).map(|(i, _)| i).collect();
        if ids.len() < 2 {
            return;
        }
        let keep = ids[0];
        let mut troops = self.armies[keep].troops;
        let mut moved = self.armies[keep].moved;
        for &i in &ids[1..] {
            troops = troops.plus(self.armies[i].troops);
            moved |= self.armies[i].moved;
        }
        self.armies[keep].troops = troops;
        self.armies[keep].moved = moved;
        let drop: Vec<u32> = ids[1..].iter().map(|&i| self.armies[i].id).collect();
        self.armies.retain(|a| !drop.contains(&a.id));
    }

    fn push_log(&mut self, empire: Option<EmpireId>, kind: LogKind, text: String) {
        self.log.push(LogEntry { turn: self.turn, empire, kind, text });
        if self.log.len() > LOG_LIMIT {
            let extra = self.log.len() - LOG_LIMIT;
            self.log.drain(..extra);
        }
    }

    // ----- persistence ---------------------------------------------------------

    pub fn save(&self) -> Result<String, String> {
        ron::ser::to_string(self).map_err(|e| e.to_string())
    }

    pub fn load(s: &str) -> Result<Campaign, String> {
        let mut c: Campaign = ron::from_str(s).map_err(|e| e.to_string())?;
        if c.provinces.len() != map::province_count() {
            return Err("campaign save does not match this map".into());
        }
        let (ne, np) = (c.empires.len(), map::province_count());
        let bad_battle = c.pending.as_ref().is_some_and(|b| {
            b.province as usize >= np || b.from as usize >= np || b.attacker as usize >= ne || b.defender as usize >= ne
        });
        if ne == 0
            || c.active as usize >= ne
            || bad_battle
            || c.provinces.iter().any(|p| p.owner as usize >= ne)
            || c.empires.iter().any(|e| e.capital as usize >= np)
            || c.armies.iter().any(|a| a.owner as usize >= ne || a.province as usize >= np)
            || c.reports.iter().any(|r| r.province as usize >= np || r.attacker as usize >= ne || r.defender as usize >= ne)
            || c.log.iter().any(|l| l.empire.is_some_and(|e| e as usize >= ne))
        {
            return Err("campaign save is corrupt".into());
        }
        for e in &mut c.empires {
            e.cards.resize(Card::ALL.len(), 0);
        }
        Ok(c)
    }
}

/// Free local defenders of a province (in addition to any army).
pub fn militia(p: ProvinceId, fort: u8) -> Troops {
    let d = map::province(p);
    Troops::new(2 + (d.tribute / 2) as u16, 1 + fort as u16, 0, 0)
}

pub fn era_name(defs: &Defs, era: u8) -> String {
    defs.eras.get(era as usize).map_or_else(|| format!("Era {}", era + 1), |e| e.name.clone())
}

/// Breadth-first graph distances from `from` over province adjacency.
pub fn graph_distances(from: ProvinceId) -> Vec<u32> {
    let n = map::province_count();
    let mut d = vec![u32::MAX; n];
    let mut q = std::collections::VecDeque::new();
    d[from as usize] = 0;
    q.push_back(from);
    while let Some(p) = q.pop_front() {
        for &nb in map::province(p).adj {
            if d[nb as usize] == u32::MAX {
                d[nb as usize] = d[p as usize] + 1;
                q.push_back(nb);
            }
        }
    }
    d
}
