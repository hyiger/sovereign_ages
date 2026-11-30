//! Computer opponents.
//!
//! Public API:
//! * `AiBrain` — persistent per-AI-player state (stored in `Game::ai`).
//! * `AiBrain::new(player, difficulty, personality, seed)`
//! * `think(defs, world, brain) -> Vec<Command>` — called every tick for each AI
//!   player (in parallel, read-only world); internally throttled. Must only act
//!   through `Command`s, never mutate the world.
//! * `Params::new(difficulty, personality)` — the tuning knobs (think interval,
//!   worker/army targets, counter accuracy, attack timing, multitasking).
//! * `AiStats` (`AiBrain::stats`) — counters for tools and tests (idle workers,
//!   waves launched, milestone times).
//!
//! A think (every `Params::think_ticks`, 2.0 s at Easiest down to 0.4 s at
//! Toughest, staggered per player) builds a `View` of everything the player
//! owns and the enemies it can see, then runs the modules in a fixed order,
//! sharing an envelope budget (`budget`: economy / tech / growth / army banks
//! fed by shares of income, with `Ctx::hold` saving for the next era or city):
//!
//! 1. `memory` — enemy cities seen, enemy unit types seen (for counters).
//! 2. `economy` — gatherer targets from the gather caps, idle workers,
//!    rebalancing, workers / scholars / boats / caravans, trade and rares.
//! 3. `research` — era advances, track and building techs, line upgrades,
//!    governments.
//! 4. `build` — construction wish list, placement (`place`), builders, repairs.
//! 5. `expand` — new cities at good sites.
//! 6. `military` — composition, training, defence, attack waves, raids, navy,
//!    scouting, leader abilities.
//! 7. market rebalancing.
//!
//! Lower difficulties skip optional modules on some thinks (`Params::attention`),
//! which models slower multitasking. Static map analysis (`maps::MapCache`) is
//! computed once per brain and not serialized. Determinism: the brain's own
//! `rng` is the only randomness; nothing iterates a hash map.
//!
//! Difficulty also changes the rules for the AI in one place: Tough and
//! Toughest AIs gather 15 % / 30 % faster (`Mods::compute` in player.rs).

mod budget;
mod build;
mod economy;
mod expand;
mod maps;
mod memory;
mod military;
mod params;
mod place;
mod research;
mod view;

pub use memory::{KnownCity, Memory};
pub use military::{ArmyState, Stage, Wave};
pub use params::Params;

use crate::command::Command;
use crate::defs::Defs;
use crate::ids::PlayerId;
use crate::rng::Rng;
use crate::setup::{Difficulty, Personality};
use crate::world::World;
use serde::{Deserialize, Serialize};
use view::{Ctx, Ids, Job, View};

/// Counters kept for tools and tests (not used for decisions).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AiStats {
    pub thinks: u64,
    /// Sum over thinks of idle workers (Order::Idle, not moving).
    pub idle_worker_sum: u64,
    /// Sum over thinks of all workers.
    pub worker_sum: u64,
    /// Most idle workers seen in one think after the first two minutes.
    pub max_idle: u32,
    /// Commands issued.
    pub commands: u64,
    /// Game time each era was first reached (index = era).
    pub era_reached: Vec<f32>,
    /// Game time each city count was first reached (index = count − 1).
    pub cities_reached: Vec<f32>,
    /// Most military units owned at once.
    pub max_military: u32,
    /// City foundations placed.
    pub cities_placed: u32,
    /// Expansion searches that found no site.
    pub site_failures: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiBrain {
    pub player: PlayerId,
    pub difficulty: Difficulty,
    pub personality: Personality,
    pub rng: Rng,
    /// Ticks until next think.
    pub cooldown: u32,
    /// Game time of the last era advance order.
    #[serde(default)]
    pub era_time: f32,
    #[serde(default)]
    pub mem: Memory,
    #[serde(default)]
    pub army: ArmyState,
    #[serde(default)]
    pub build: build::BuildState,
    #[serde(default)]
    pub expand: expand::ExpandState,
    #[serde(default)]
    pub stats: AiStats,
    /// Envelope budget banks (see `budget`).
    #[serde(default)]
    pub banks: budget::Banks,
    /// Static map analysis (rebuilt lazily after load).
    #[serde(skip)]
    cache: maps::MapCache,
}

impl AiBrain {
    pub fn new(player: PlayerId, difficulty: Difficulty, personality: Personality, seed: u64) -> Self {
        let interval = Params::new(difficulty, personality).think_ticks.max(1);
        AiBrain {
            player,
            difficulty,
            personality,
            rng: Rng::with_stream(seed, player as u64 + 101),
            // stagger thinks of different AIs across the interval
            cooldown: (player as u32 * 5 + 1) % interval,
            era_time: 0.0,
            mem: Memory::default(),
            army: ArmyState::default(),
            build: build::BuildState::default(),
            expand: expand::ExpandState::default(),
            stats: AiStats::default(),
            banks: budget::Banks::default(),
            cache: maps::MapCache::default(),
        }
    }

    pub fn params(&self) -> Params {
        Params::new(self.difficulty, self.personality)
    }
}

pub fn think(defs: &Defs, world: &World, brain: &mut AiBrain) -> Vec<Command> {
    if brain.cooldown > 0 {
        brain.cooldown -= 1;
        return Vec::new();
    }
    let prm = brain.params();
    brain.cooldown = prm.think_ticks.saturating_sub(1);
    let me = brain.player;
    let Some(p) = world.players.get(me as usize) else { return Vec::new() };
    if !p.alive || world.outcome.is_some() {
        return Vec::new();
    }
    let mut cache = std::mem::take(&mut brain.cache);
    cache.ensure(&world.map);
    let cmds = {
        let v = View::build(defs, world, me);
        let n = v.units.len();
        let threatened = v.foes.iter().any(|f| f.fighter && f.intruder);
        let mut ctx = Ctx {
            defs,
            world,
            map: &cache,
            me,
            p,
            prm,
            ids: Ids::new(defs),
            v,
            now: world.time,
            cmds: Vec::new(),
            avail: p.res,
            bank: Default::default(),
            free: crate::res::Res::ZERO,
            hold: Default::default(),
            goal: Default::default(),
            pop_room: p.mods.pop_cap as i32 - p.pop as i32,
            planned: Vec::new(),
            busy: vec![false; n],
            threatened,
            new_projects: 0,
            tg: Default::default(),
        };
        run(&mut ctx, brain);
        ctx.cmds
    };
    brain.cache = cache;
    brain.stats.commands += cmds.len() as u64;
    cmds
}

fn run(ctx: &mut Ctx, brain: &mut AiBrain) {
    let attention = ctx.prm.attention;
    let mut attn = || attention >= 1.0 || brain.rng.chance(attention);
    let (a_econ, a_build, a_mil, a_market) = (attn(), attn(), attn(), attn());
    brain.stats.thinks += 1;
    record_stats(ctx, brain);

    brain.mem.update(ctx);
    economy::compute_targets(ctx);
    if a_econ || ctx.prm.difficulty >= Difficulty::Moderate {
        economy::assign_idle_workers(ctx);
    }
    economy::assign_specialists(ctx);
    if a_econ {
        economy::rebalance(ctx);
    }
    military::plan_composition(ctx, brain);
    let below = military::below_floor(ctx);
    let full = military::army_full(ctx, brain);
    budget::refill(ctx, brain, below, full);
    research::era(ctx, brain);
    if a_econ {
        research::research(ctx, brain);
    }
    economy::train_civilians(ctx);
    if a_build {
        expand::run(ctx, brain);
    }
    research::government(ctx);
    if a_build {
        build::run(ctx, brain);
    }
    economy::caravans(ctx);
    if a_mil || ctx.threatened {
        military::train(ctx, brain);
    }
    military::run(ctx, brain, a_mil);
    if a_market {
        economy::market(ctx, brain.stats.thinks as u32);
    }
    budget::store(ctx, brain);
    if std::env::var("AI_WAVES").is_ok() && ctx.me == 0 {
        if let Some(w) = &brain.army.wave {
            let idx: Vec<usize> = w.units.iter().filter_map(|id| ctx.v.unit_index(*id)).collect();
            let c = idx.iter().map(|i| ctx.v.units[*i].pos).sum::<glam::Vec2>() / idx.len().max(1) as f32;
            let pw: f32 = idx.iter().map(|i| ctx.v.units[*i].power).sum();
            let foes: f32 = ctx.v.foes.iter().filter(|f| f.fighter && f.pos.distance(c) < 16.0).map(|f| f.power).sum();
            let tgt = ctx.world.entities.get(w.target).map(|e| (e.hp, e.owner));
            let hostile = idx.iter().filter(|i| crate::systems::territory::is_hostile_tile(ctx.world, ctx.me, crate::map::Map::tile_of(ctx.v.units[**i].pos))).count();
            let hp = idx.iter().map(|i| ctx.v.units[*i].hp).sum::<f32>() / idx.len().max(1) as f32;
            let sup = idx.iter().filter(|i| ctx.v.units[**i].class == crate::defs::UnitClass::Supply).count();
            let sg = idx.iter().filter(|i| ctx.v.units[**i].class == crate::defs::UnitClass::Siege).count();
            let fighting = idx.iter().filter(|i| ctx.v.units[**i].has_target).count();
            eprintln!("[t={:.0}] wave {:?} n={} power={:.0}/{:.0} dist={:.0} foes_near={:.0} target={:?} hostile={} hp={:.2} supply={} siege={} fighting={}", ctx.now, w.stage, idx.len(), pw, w.start_power, c.distance(w.target_pos), foes, tgt.map(|t| t.0 as i32), hostile, hp, sup, sg, fighting);
        }
    }
    if std::env::var("AI_DEBUG").is_ok() && ctx.me == 0 && (ctx.now as u32) % 30 == 0 {
        eprintln!(
            "[t={:.0}] tg={:?} wrk={} res={:?}\n   bank={:?}\n   free={:?} hold={:?}\n   cmds={:?}",
            ctx.now, ctx.tg, ctx.v.workers.len(), ctx.p.res, ctx.bank, ctx.free, ctx.hold, ctx.cmds
        );
    }
}

fn record_stats(ctx: &Ctx, brain: &mut AiBrain) {
    let s = &mut brain.stats;
    let idle = ctx.v.workers.iter().filter(|&&i| ctx.v.units[i].job == Job::Idle).count() as u32;
    s.idle_worker_sum += idle as u64;
    s.worker_sum += ctx.v.workers.len() as u64;
    if ctx.now > 120.0 {
        s.max_idle = s.max_idle.max(idle);
    }
    let era = ctx.p.era as usize;
    while s.era_reached.len() <= era {
        s.era_reached.push(ctx.now);
    }
    let cities = ctx.v.cities.len();
    while s.cities_reached.len() < cities {
        s.cities_reached.push(ctx.now);
    }
    s.max_military = s.max_military.max(ctx.v.military.len() as u32);
}
