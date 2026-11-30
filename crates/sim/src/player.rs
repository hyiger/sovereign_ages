//! Per-player state and derived modifiers.

use crate::defs::*;
use crate::ids::*;
use crate::res::{Res, Resource, RESOURCE_COUNT};
use crate::setup::Controller;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayerStats {
    pub gathered: Res,
    pub spent: Res,
    pub units_trained: u32,
    pub units_killed: u32,
    pub units_lost: u32,
    pub buildings_built: u32,
    pub buildings_razed: u32,
    pub buildings_lost: u32,
    pub cities_captured: u32,
    pub techs_researched: u32,
    /// (game seconds, score) samples every 30 s for the end-of-game graph.
    pub score_history: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub name: String,
    pub nation: NationId,
    pub team: u8,
    pub color: (u8, u8, u8),
    pub controller: Controller,
    /// Still in the match.
    pub alive: bool,
    pub res: Res,
    pub era: u8,
    /// Researched flag per TechId.
    pub techs: Vec<bool>,
    /// Currently queued somewhere (prevents duplicate research), per TechId.
    pub researching: Vec<bool>,
    pub era_researching: bool,
    pub government: Option<GovernmentId>,
    /// Nation-resolved standard tiers per line (unique units substituted).
    pub line_tiers: Vec<Vec<UnitTypeId>>,
    /// Index into `line_tiers[line]` of the tier currently produced.
    pub line_level: Vec<u8>,
    /// Current population (sum of unit pop costs, including queued-in-training units).
    pub pop: u32,
    pub mods: Mods,
    /// Set when techs/government/wonders change; `mods` is recomputed at end of tick.
    pub mods_dirty: bool,
    pub capital: Option<EntityId>,
    pub city_count: u32,
    /// Per-minute gather rate actually achieved last second (for the HUD).
    pub income_rate: Res,
    /// Fractional gather accumulator awaiting cap clamping (economy system internal).
    pub gather_accum: Res,
    pub wonder_points: u32,
    /// Seconds territory victory condition has been held.
    pub territory_hold: f32,
    /// Fraction of land tiles owned (updated by territory system).
    pub territory_frac: f32,
    pub score: f32,
    pub stats: PlayerStats,
    /// Index into the nation's city name list for the next founded city.
    pub next_city_name: usize,
    /// The part of `pop` reserved by units queued for training but not yet spawned
    /// (production system; `pop` already includes it). The cap check is
    /// `pop + unit.pop <= mods.pop_cap`; live units are `pop - reserved_pop`.
    #[serde(default)]
    pub reserved_pop: u32,
    /// The current government's leader unit (production system).
    #[serde(default)]
    pub leader: Option<EntityId>,
    /// Seconds until a dead leader respawns at the government seat (production system).
    #[serde(default)]
    pub leader_respawn: Option<f32>,
    /// Game time of the last `GameEvent::UnderAttack` sent to this player (combat throttle).
    #[serde(default)]
    pub last_under_attack: Option<f32>,
    /// Own cities in the order they were founded/acquired (front = oldest);
    /// maintained by the victory system for capital reassignment.
    #[serde(default)]
    pub city_order: Vec<EntityId>,
    /// Seconds without a constructed city (victory system; eliminated at 60 s).
    #[serde(default)]
    pub no_city_time: f32,
    /// Capital as last confirmed by the victory system. Lets capital loss be
    /// detected even if the capture code clears `capital` itself.
    #[serde(default)]
    pub last_capital: Option<EntityId>,
}

impl PlayerState {
    pub fn new(id: PlayerId, name: String, nation: NationId, team: u8, color: (u8, u8, u8), controller: Controller, defs: &Defs) -> Self {
        let mut line_tiers = defs.line_tiers.clone();
        // substitute nation uniques for same-era standard tiers; uniques with a new era are inserted
        for &u in &defs.nation_uniques[nation.idx()] {
            let ud = defs.unit(u);
            let line = defs.unit_line[u.idx()];
            let tiers = &mut line_tiers[line.idx()];
            if let Some(slot) = tiers.iter_mut().find(|t| defs.unit(**t).era == ud.era) {
                *slot = u;
            } else {
                tiers.push(u);
                tiers.sort_by_key(|t| defs.unit(*t).era);
            }
        }
        let nlines = line_tiers.len();
        PlayerState {
            id,
            name,
            nation,
            team,
            color,
            controller,
            alive: true,
            res: Res::ZERO,
            era: 0,
            techs: vec![false; defs.techs.len()],
            researching: vec![false; defs.techs.len()],
            era_researching: false,
            government: None,
            line_tiers,
            line_level: vec![0; nlines],
            pop: 0,
            mods: Mods::default(),
            mods_dirty: true,
            capital: None,
            city_count: 0,
            income_rate: Res::ZERO,
            gather_accum: Res::ZERO,
            wonder_points: 0,
            territory_hold: 0.0,
            territory_frac: 0.0,
            score: 0.0,
            stats: PlayerStats::default(),
            next_city_name: 0,
            reserved_pop: 0,
            leader: None,
            leader_respawn: None,
            last_under_attack: None,
            city_order: Vec::new(),
            no_city_time: 0.0,
            last_capital: None,
        }
    }

    pub fn is_ai(&self) -> bool {
        matches!(self.controller, Controller::Ai { .. })
    }

    pub fn has_tech(&self, t: TechId) -> bool {
        self.techs.get(t.idx()).copied().unwrap_or(false)
    }

    /// Unit type currently produced for a line, or None if the line is not yet available.
    pub fn line_unit(&self, defs: &Defs, line: UnitLineId) -> Option<UnitTypeId> {
        let tiers = &self.line_tiers[line.idx()];
        let first = *tiers.first()?;
        if defs.unit(first).era > self.era {
            return None;
        }
        let lvl = (self.line_level[line.idx()] as usize).min(tiers.len() - 1);
        Some(tiers[lvl])
    }

    /// Highest track level researched for a track (0 = none).
    pub fn track_level(&self, defs: &Defs, track: Track) -> u8 {
        defs.techs
            .iter()
            .enumerate()
            .filter(|(i, t)| t.track == Some(track) && self.techs[*i])
            .map(|(_, t)| t.level)
            .max()
            .unwrap_or(0)
    }

    /// Number of researched techs excluding generated line upgrades.
    pub fn non_upgrade_techs(&self, defs: &Defs) -> u32 {
        defs.techs.iter().enumerate().filter(|(i, t)| self.techs[*i] && t.upgrade_to.is_none()).count() as u32
    }
}

/// Gather-rate bonus of computer players by difficulty (Easiest .. Toughest).
pub const AI_GATHER_BONUS: [f32; 6] = [0.0, 0.0, 0.0, 0.0, 0.15, 0.30];

/// Derived, cached modifiers for a player. Rebuilt by `Mods::compute` whenever
/// the sources change. All multipliers are 1.0 = unchanged.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mods {
    pub gather_rate: [f32; RESOURCE_COUNT],
    /// Absolute per-minute gather cap.
    pub gather_cap: [f32; RESOURCE_COUNT],
    /// Per-minute trickle income.
    pub income: [f32; RESOURCE_COUNT],
    pub pop_cap: u32,
    pub city_limit: u32,
    pub influence: f32,
    pub attrition: f32,
    /// Fraction of incoming attrition ignored (0..1).
    pub attrition_resist: f32,
    /// Per UnitTypeId multipliers by UnitStat (Armor is additive, see `unit_armor_add`).
    pub unit: Vec<[f32; UNIT_STAT_COUNT]>,
    /// Per UnitTypeId additive armor.
    pub unit_armor_add: Vec<f32>,
    pub building: Vec<[f32; BUILDING_STAT_COUNT]>,
    pub building_armor_add: Vec<f32>,
    pub unit_cost: Vec<f32>,
    pub unit_time: Vec<f32>,
    pub building_cost: Vec<f32>,
    pub building_time: Vec<f32>,
    pub research_cost: f32,
    pub research_time: f32,
    pub era_cost: f32,
    pub era_time: f32,
    pub upgrade_cost: f32,
    pub upgrade_time: f32,
    pub caravan_income: f32,
    pub market_bonus: f32,
    pub heal_rate: f32,
    pub loot: f32,
    pub gov_tier: u8,
    pub specials: Vec<String>,
}

impl Default for Mods {
    fn default() -> Self {
        Mods {
            gather_rate: [1.0; RESOURCE_COUNT],
            gather_cap: [100.0; RESOURCE_COUNT],
            income: [0.0; RESOURCE_COUNT],
            pop_cap: 30,
            city_limit: 2,
            influence: 1.0,
            attrition: 1.0,
            attrition_resist: 0.0,
            unit: vec![],
            unit_armor_add: vec![],
            building: vec![],
            building_armor_add: vec![],
            unit_cost: vec![],
            unit_time: vec![],
            building_cost: vec![],
            building_time: vec![],
            research_cost: 1.0,
            research_time: 1.0,
            era_cost: 1.0,
            era_time: 1.0,
            upgrade_cost: 1.0,
            upgrade_time: 1.0,
            caravan_income: 1.0,
            market_bonus: 1.0,
            heal_rate: 1.0,
            loot: 0.0,
            gov_tier: 0,
            specials: vec![],
        }
    }
}

impl Mods {
    /// Rebuild from all effect sources. `extra` holds effects from standing
    /// buildings (wonders) and worked rares; techs, nation powers and the current
    /// government are read from `p` directly.
    ///
    /// Difficulty bonus (DESIGN.md §10): computer players at Tough / Toughest
    /// gather every resource 15 % / 30 % faster (`AI_GATHER_BONUS`, added to the
    /// gather-rate percentage before clamping; caps are unchanged).
    pub fn compute(defs: &Defs, p: &PlayerState, extra: &[&Effect]) -> Mods {
        let nu = defs.units.len();
        let nb = defs.buildings.len();
        let mut m = Mods {
            unit: vec![[1.0; UNIT_STAT_COUNT]; nu],
            unit_armor_add: vec![0.0; nu],
            building: vec![[1.0; BUILDING_STAT_COUNT]; nb],
            building_armor_add: vec![0.0; nb],
            unit_cost: vec![1.0; nu],
            unit_time: vec![1.0; nu],
            building_cost: vec![1.0; nb],
            building_time: vec![1.0; nb],
            ..Default::default()
        };
        let mut effects: Vec<&Effect> = Vec::new();
        for (i, t) in defs.techs.iter().enumerate() {
            if p.techs[i] {
                effects.extend(t.effects.iter());
            }
        }
        for pw in &defs.nation(p.nation).powers {
            effects.extend(pw.effects.iter());
        }
        if let Some(g) = p.government {
            effects.extend(defs.government(g).effects.iter());
        }
        effects.extend(extra.iter().copied());

        let rules = &defs.rules;
        let mut cap_add = [0.0f32; RESOURCE_COUNT];
        let mut cap_pct = [0.0f32; RESOURCE_COUNT];
        let mut rate_pct = [0.0f32; RESOURCE_COUNT];
        let mut pop_add: i32 = 0;
        let mut city_add: i32 = 0;
        let (mut infl, mut attr, mut resist) = (0.0f32, 0.0f32, 0.0f32);
        let (mut rc, mut rt, mut ec, mut et, mut uc, mut ut) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut car, mut mkt, mut heal, mut loot) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut unit_pct = vec![[0.0f32; UNIT_STAT_COUNT]; nu];
        let mut bld_pct = vec![[0.0f32; BUILDING_STAT_COUNT]; nb];
        let mut ucost = vec![0.0f32; nu];
        let mut utime = vec![0.0f32; nu];
        let mut bcost = vec![0.0f32; nb];
        let mut btime = vec![0.0f32; nb];

        for e in effects {
            match e {
                Effect::GatherRate { res, pct } => rate_pct[res.idx()] += pct,
                Effect::GatherCap { res, add } => cap_add[res.idx()] += add,
                Effect::GatherCapPct { res, pct } => cap_pct[res.idx()] += pct,
                Effect::Income { res, per_min } => m.income[res.idx()] += per_min,
                Effect::PopCap(n) => pop_add += n,
                Effect::CityLimit(n) => city_add += n,
                Effect::Influence { pct } => infl += pct,
                Effect::Attrition { pct } => attr += pct,
                Effect::AttritionResist { pct } => resist += pct,
                Effect::UnitStat { units, stat, pct } => {
                    for u in 0..nu {
                        if defs.unit_matches(units, UnitTypeId(u as u16)) {
                            if *stat == UnitStat::Armor {
                                m.unit_armor_add[u] += pct;
                            } else {
                                unit_pct[u][stat.idx()] += pct;
                            }
                        }
                    }
                }
                Effect::BuildingStat { buildings, stat, pct } => {
                    for b in 0..nb {
                        if defs.building_matches(buildings, BuildingTypeId(b as u16)) {
                            if *stat == BuildingStat::Armor {
                                m.building_armor_add[b] += pct;
                            } else {
                                bld_pct[b][stat.idx()] += pct;
                            }
                        }
                    }
                }
                Effect::CostPct { target, pct } | Effect::TimePct { target, pct } => {
                    let is_cost = matches!(e, Effect::CostPct { .. });
                    match target {
                        CostTarget::Units(f) => {
                            for u in 0..nu {
                                if defs.unit_matches(f, UnitTypeId(u as u16)) {
                                    if is_cost {
                                        ucost[u] += pct
                                    } else {
                                        utime[u] += pct
                                    }
                                }
                            }
                        }
                        CostTarget::Buildings(f) => {
                            for b in 0..nb {
                                if defs.building_matches(f, BuildingTypeId(b as u16)) {
                                    if is_cost {
                                        bcost[b] += pct
                                    } else {
                                        btime[b] += pct
                                    }
                                }
                            }
                        }
                        CostTarget::Research => {
                            if is_cost {
                                rc += pct
                            } else {
                                rt += pct
                            }
                        }
                        CostTarget::EraAdvance => {
                            if is_cost {
                                ec += pct
                            } else {
                                et += pct
                            }
                        }
                        CostTarget::LineUpgrades => {
                            if is_cost {
                                uc += pct
                            } else {
                                ut += pct
                            }
                        }
                    }
                }
                Effect::CaravanIncome { pct } => car += pct,
                Effect::MarketBonus { pct } => mkt += pct,
                Effect::HealRate { pct } => heal += pct,
                Effect::Loot { pct } => loot += pct,
                Effect::StartResources(_) | Effect::FreeUnits { .. } => {}
                Effect::UnlockGovernmentTier(t) => m.gov_tier = m.gov_tier.max(*t),
                Effect::Special(s) => {
                    if !m.specials.contains(s) {
                        m.specials.push(s.clone())
                    }
                }
            }
        }

        if let Controller::Ai { difficulty, .. } = p.controller {
            let bonus = AI_GATHER_BONUS[difficulty as usize];
            for r in rate_pct.iter_mut() {
                *r += bonus;
            }
        }

        let era_scale = rules.cap_per_era_mult.powi(p.era as i32);
        for r in Resource::ALL {
            let i = r.idx();
            m.gather_rate[i] = (1.0 + rate_pct[i]).max(0.05);
            m.gather_cap[i] = ((rules.base_gather_cap[r] * era_scale + cap_add[i]) * (1.0 + cap_pct[i])).max(0.0);
        }
        m.pop_cap = ((rules.base_pop_cap as i32 + pop_add).max(5) as u32).min(rules.max_pop_cap);
        m.city_limit = (rules.base_city_limit as i32 + city_add).max(1) as u32;
        m.influence = (1.0 + infl).max(0.1);
        m.attrition = (1.0 + attr).max(0.0);
        m.attrition_resist = resist.clamp(0.0, 1.0);
        let f = |v: f32| (1.0 + v).max(0.1);
        m.research_cost = f(rc);
        m.research_time = f(rt);
        m.era_cost = f(ec);
        m.era_time = f(et);
        m.upgrade_cost = f(uc);
        m.upgrade_time = f(ut);
        m.caravan_income = f(car);
        m.market_bonus = f(mkt);
        m.heal_rate = f(heal);
        m.loot = loot.max(0.0);
        for u in 0..nu {
            for s in 0..UNIT_STAT_COUNT {
                m.unit[u][s] = (1.0 + unit_pct[u][s]).max(0.05);
            }
            m.unit_cost[u] = f(ucost[u]);
            m.unit_time[u] = f(utime[u]);
        }
        for b in 0..nb {
            for s in 0..BUILDING_STAT_COUNT {
                m.building[b][s] = (1.0 + bld_pct[b][s]).max(0.05);
            }
            m.building_cost[b] = f(bcost[b]);
            m.building_time[b] = f(btime[b]);
        }
        m
    }

    pub fn has_special(&self, key: &str) -> bool {
        self.specials.iter().any(|s| s == key)
    }
}
