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
//! owns and the enemies it can see, then runs the modules in a fixed order:
//!
//! 1. `memory` — enemy cities and fighters seen (army estimates, unit types
//!    for counters, defences met by earlier waves, what stood at a city when
//!    our own eyes last saw it), plus late "scouting reports" of enemy
//!    capitals so a lost scout never stalls the game.
//! 2. `economy` — gatherer targets from the per-minute gather caps (never
//!    more workers than a capped resource can use), idle workers, rebalancing.
//! 3. `military::plan_composition` — counter analysis of the enemy units seen.
//! 4. `budget` — envelope budgeting: income is split into economy / tech /
//!    growth / army banks by personality- and situation-dependent shares (the
//!    economy's share is absolute in peace; research gets more while only the
//!    next era's cost or techs stand in the way; the army more as the eras pass
//!    and when a stronger enemy army has been seen); a bank only fills up to
//!    what it wants this think (`Ctx::want`, component-wise maximum) and can
//!    hold funds for a big goal (`Ctx::hold`), so no category starves the
//!    others. The era advance and the first expansion may draw on every bank
//!    once the stockpile covers them; gather buildings for a resource with no
//!    income may too (so city savings can never lock up the last timber).
//! 5. `research` — era advances, track and building techs (Martial when the
//!    planned population outgrows the cap), line upgrades; then civilians
//!    (workers, scholars, boats, caravans — the class furthest below its
//!    target first) from the economy bank.
//! 6. `expand` — new cities at good sites (cached lattice search; nothing is
//!    saved for a city while no site exists).
//! 7. `research::government`, `build` — construction wish list, placement
//!    (`place`), builders, unstaffed foundations, repairs.
//! 8. caravans (trade routes, rares), army training, then `military::run`:
//!    defence (everything nearby concentrates on intruders, falling back under
//!    the city's arrows when outmatched), a leash on units that chased raiders
//!    into enemy land, attack waves (gather → march as one body → regroup →
//!    assault/capture → next city or retreat), Rusher raids, navy, scouting
//!    (the target city is looked at before an attack), the leader.
//! 9. market: surpluses are sold for gold and what the banks are short of is
//!    bought.
//!
//! Defence estimates use the square-law power of units (`view::type_power`)
//! and of armed buildings (`view::structure_power`): an unseen army is assumed
//! to be its era's usual size, a scouted empty city is attacked by a smaller wave.
//!
//! Lower difficulties skip optional modules on some thinks (`Params::attention`),
//! use less of each gather cap, field smaller armies, follow counters less and
//! attack later. Static map analysis (`maps::MapCache`) is computed once per
//! brain and not serialized. Determinism: the brain's own `rng` is the only
//! randomness; nothing iterates a hash map; the world is only read.
//!
//! Difficulty also changes the rules for the AI in one place: Tough and
//! Toughest AIs gather 15 % / 30 % faster (`Mods::compute` in player.rs).
//!
//! Headless AI-vs-AI matches: `crates/sim/examples/autoplay.rs` (options in its
//! header; prints a milestone table); tests in `crates/sim/tests/ai_*.rs`.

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
