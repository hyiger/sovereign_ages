//! Difficulty and personality tuning knobs.
//!
//! Every number that makes one AI stronger or weaker than another lives here so
//! the behaviour modules stay free of magic difficulty switches.

use crate::setup::{Difficulty, Personality};

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub difficulty: Difficulty,
    pub personality: Personality,
    /// Ticks between thinks (2.0 s at Easiest .. 0.4 s at Toughest).
    pub think_ticks: u32,
    /// Probability that an optional module runs on a given think (multitasking).
    pub attention: f32,
    /// Multiplier on the per-era worker target table.
    pub worker_mult: f32,
    /// Fraction of each gather cap the AI aims to fill (economic efficiency).
    pub cap_use: f32,
    /// Multiplier on the standing army (military floor and the army's budget share).
    pub army_mult: f32,
    /// How strongly army composition follows the counter analysis (0 = default mix).
    pub counter_accuracy: f32,
    /// Earliest first attack wave (game seconds).
    pub first_attack: f32,
    /// Minimum military population of an attack wave (plus 2 per era).
    pub attack_pop: u32,
    /// Required ratio of own army power to the estimated defence.
    pub attack_ratio: f32,
    /// Seconds between the end of one wave and the next.
    pub wave_cooldown: f32,
    /// Simultaneous construction projects (foundations being built).
    pub max_projects: usize,
    /// Queue depth kept at military buildings.
    pub mil_queue: usize,
    /// Concurrent research items across all buildings.
    pub research_slots: usize,
    /// Earliest second city (game seconds).
    pub expand_time: f32,
    /// Unit micro: retreat badly damaged units, leader abilities, worker garrisons.
    pub micro: bool,
    /// Rebalance workers between resources (moves at most this many per think).
    pub rebalance: usize,
    /// Fraction of the army kept home while a wave is out.
    pub home_guard: f32,
    /// Builders sent to found a city.
    pub city_builders: usize,
    /// Seconds after which the location of enemy capitals is assumed known.
    pub intel_time: f32,
    /// Economy share of the population (cap on workers + scholars + caravans).
    pub econ_share: f32,
    /// Wonders: Builder personality builds them as soon as affordable.
    pub wonders: bool,
    /// Rusher: early raids with cheap infantry.
    pub raids: bool,
    /// Admiral: navy share of the military on water maps.
    pub navy_share: f32,
}

impl Params {
    pub fn new(difficulty: Difficulty, personality: Personality) -> Params {
        use Difficulty::*;
        let d = difficulty;
        let pick = |v: [f32; 6]| v[d as usize];
        let mut p = Params {
            difficulty,
            personality,
            think_ticks: [40, 32, 24, 16, 12, 8][d as usize],
            attention: pick([0.5, 0.65, 0.85, 1.0, 1.0, 1.0]),
            worker_mult: pick([0.45, 0.6, 0.8, 0.95, 1.0, 1.05]),
            cap_use: pick([0.45, 0.6, 0.85, 0.97, 1.0, 1.0]),
            army_mult: pick([0.35, 0.55, 0.8, 1.1, 1.2, 1.3]),
            counter_accuracy: pick([0.1, 0.3, 0.6, 0.85, 0.95, 1.0]),
            first_attack: pick([1500.0, 1080.0, 720.0, 540.0, 480.0, 420.0]),
            attack_pop: [30, 24, 18, 18, 18, 18][d as usize],
            attack_ratio: pick([2.0, 1.6, 1.3, 1.15, 1.05, 1.0]),
            wave_cooldown: pick([300.0, 220.0, 150.0, 100.0, 80.0, 60.0]),
            max_projects: [1, 2, 2, 3, 3, 4][d as usize],
            mil_queue: [1, 1, 2, 2, 3, 3][d as usize],
            research_slots: [1, 1, 2, 2, 3, 3][d as usize],
            expand_time: pick([900.0, 600.0, 330.0, 240.0, 210.0, 180.0]),
            micro: d >= Moderate,
            rebalance: [0, 1, 1, 2, 3, 3][d as usize],
            home_guard: pick([0.0, 0.0, 0.15, 0.2, 0.2, 0.2]),
            city_builders: [2, 2, 3, 3, 4, 4][d as usize],
            intel_time: pick([1200.0, 900.0, 600.0, 420.0, 360.0, 300.0]),
            econ_share: 0.62,
            wonders: false,
            raids: false,
            navy_share: 0.25,
        };
        match personality {
            Personality::Balanced => {}
            Personality::Rusher => {
                p.first_attack *= 0.55;
                p.attack_pop = (p.attack_pop * 2 / 3).max(6);
                p.attack_ratio *= 0.9;
                p.wave_cooldown *= 0.7;
                p.worker_mult *= 0.9;
                p.econ_share = 0.52;
                p.raids = true;
                p.expand_time *= 1.3;
            }
            Personality::Builder => {
                p.first_attack *= 1.4;
                p.attack_pop += 6;
                p.worker_mult *= 1.08;
                p.econ_share = 0.7;
                p.wonders = true;
            }
            Personality::Expansionist => {
                p.expand_time *= 0.45;
                p.worker_mult *= 1.03;
                p.first_attack *= 1.15;
                p.econ_share = 0.66;
            }
            Personality::Admiral => {
                p.navy_share = 0.5;
            }
        }
        p
    }

    /// Worker target (gatherers) by era before the cap-driven limit.
    pub fn worker_table(&self, era: u8) -> f32 {
        const T: [f32; 8] = [18.0, 26.0, 34.0, 42.0, 50.0, 56.0, 60.0, 64.0];
        T[(era as usize).min(7)] * self.worker_mult
    }

    /// Caravans wanted by era (gold is the scarcest resource from the Iron Era on).
    pub fn caravan_table(&self, era: u8) -> usize {
        const T: [usize; 8] = [0, 2, 4, 5, 6, 7, 8, 8];
        let base = T[(era as usize).min(7)];
        let k = match self.personality {
            Personality::Builder | Personality::Expansionist => base + base / 3,
            Personality::Rusher => base.saturating_sub(1),
            _ => base,
        };
        if self.difficulty <= Difficulty::Easy {
            k.div_ceil(2)
        } else {
            k
        }
    }
}
