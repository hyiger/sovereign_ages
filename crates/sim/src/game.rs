//! Match construction and the fixed-step simulation loop.

use crate::ai::{self, AiBrain};
use crate::command::{Command, PlayerCommand};
use crate::defs::*;
use crate::ids::*;
use crate::mapgen;
use crate::player::PlayerState;
use crate::res::Res;
use crate::rng::Rng;
use crate::setup::{Controller, MatchSetup};
use crate::spatial::SpatialGrid;
use crate::systems::{self, combat::Projectile, economy::Market, fog::Fog, territory::Territory};
use crate::world::World;
use glam::{IVec2, Vec2};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Serialize, Deserialize)]
pub struct Game {
    #[serde(skip)]
    pub defs: Arc<Defs>,
    pub world: World,
    /// One brain per player slot (None for humans).
    pub ai: Vec<Option<AiBrain>>,
    /// Commands queued by the UI, applied at the start of the next tick.
    pending: Vec<PlayerCommand>,
}

impl Game {
    pub fn new(defs: Arc<Defs>, setup: MatchSetup) -> Game {
        let d = &*defs;
        let mut rng = Rng::new(setup.seed);
        let nplayers = setup.players.len().min(MAX_PLAYERS);
        let gen = mapgen::generate(d, setup.map_kind, setup.map_size, nplayers, rng.next_u64());
        let (w, h) = (gen.map.w, gen.map.h);

        // resolve nations (random picks are deterministic from the seed)
        let mut players = Vec::with_capacity(nplayers);
        for (i, ps) in setup.players.iter().take(nplayers).enumerate() {
            let nation = ps
                .nation
                .as_deref()
                .and_then(|n| d.nation_id(n))
                .unwrap_or_else(|| NationId(rng.below(d.nations.len() as u32) as u16));
            let mut p = PlayerState::new(i as PlayerId, ps.name.clone(), nation, ps.team, ps.color, ps.controller, d);
            p.era = setup.start_era.min(d.era_count().saturating_sub(1));
            // A later start era begins with every unit line already upgraded to that era.
            if p.era > 0 {
                for (li, tiers) in p.line_tiers.iter().enumerate() {
                    let lvl = tiers.iter().rposition(|t| d.unit(*t).era <= p.era).unwrap_or(0);
                    p.line_level[li] = lvl as u8;
                }
                for (ti, t) in d.techs.iter().enumerate() {
                    if let Some(u) = t.upgrade_to {
                        if d.unit(u).era <= p.era {
                            p.techs[ti] = true;
                        }
                    }
                }
            }
            players.push(p);
        }

        let mut world = World {
            tick: 0,
            time: 0.0,
            setup: setup.clone(),
            map: gen.map,
            players,
            entities: Default::default(),
            projectiles: Vec::<Projectile>::new(),
            territory: Territory::new(w, h),
            fog: Fog::new(w, h, nplayers, setup.reveal_map),
            market: Market::default(),
            spatial: SpatialGrid::new(w, h),
            rng: rng.fork(7),
            events: Vec::new(),
            outcome: None,
        };
        world.market.buy = Res { food: 100.0, timber: 100.0, ore: 100.0, fuel: 120.0, ..Res::ZERO } * (d.rules.market_base_price / 100.0);
        world.market.sell = world.market.buy * 0.7;
        world.refresh_mods(d);

        // starting cities, resources and units
        let city_bt = d.city_building().expect("data has a city building");
        for (i, ps) in setup.players.iter().take(nplayers).enumerate() {
            let pid = i as PlayerId;
            if matches!(ps.controller, Controller::None) {
                world.players[i].alive = false;
                continue;
            }
            let start = gen.starts.get(i).copied().unwrap_or(Vec2::new(w as f32 * 0.5, h as f32 * 0.5));
            let fp = d.building(city_bt).footprint;
            let origin = crate::map::Map::footprint_origin(start, fp);
            let city = world.spawn_building(d, pid, city_bt, origin, true);
            let _ = city;
            let mut res = d.rules.start_res.get(setup.start_res.idx()).copied().unwrap_or_default() + ps.bonus_res;
            for pw in &d.nation(world.players[i].nation).powers {
                for e in &pw.effects {
                    if let Effect::StartResources(r) = e {
                        res += *r;
                    }
                }
            }
            world.players[i].res = res;
            let mut spawn_list: Vec<(String, u8)> = d.rules.start_units.clone();
            spawn_list.extend(ps.bonus_units.iter().cloned());
            for pw in &d.nation(world.players[i].nation).powers {
                for e in &pw.effects {
                    if let Effect::FreeUnits { line, count } = e {
                        spawn_list.push((line.clone(), *count));
                    }
                }
            }
            let mut k = 0usize;
            for (line, count) in spawn_list {
                let Some(lid) = d.line_id(&line) else { continue };
                let Some(ut) = world.players[i].line_unit(d, lid).or_else(|| world.players[i].line_tiers[lid.idx()].first().copied()) else {
                    continue;
                };
                for _ in 0..count {
                    let a = k as f32 * 0.7;
                    let r = fp.0.max(fp.1) as f32 * 0.5 + 1.5 + (k / 9) as f32;
                    let pos = start + Vec2::new(a.cos(), a.sin()) * r;
                    world.spawn_unit(d, pid, ut, pos);
                    k += 1;
                }
            }
        }
        world.refresh_mods(d);
        world.territory.dirty = true;
        systems::territory::update(d, &mut world);
        systems::fog::update(d, &mut world);
        world.rebuild_spatial(d);

        let ai = setup
            .players
            .iter()
            .take(nplayers)
            .enumerate()
            .map(|(i, ps)| match ps.controller {
                Controller::Ai { difficulty, personality } => Some(AiBrain::new(i as PlayerId, difficulty, personality, setup.seed)),
                _ => None,
            })
            .collect();

        Game { defs, world, ai, pending: Vec::new() }
    }

    pub fn dt(&self) -> f32 {
        1.0 / self.defs.rules.ticks_per_second as f32
    }

    /// Queue a command from the local player (or a scripted source).
    pub fn command(&mut self, player: PlayerId, cmd: Command) {
        self.pending.push(PlayerCommand { player, cmd });
    }

    pub fn is_over(&self) -> bool {
        self.world.outcome.is_some()
    }

    /// Advance the simulation by one fixed tick.
    pub fn step(&mut self) {
        if self.world.outcome.is_some() {
            return;
        }
        let defs = self.defs.clone();
        let d = &*defs;
        let dt = self.dt();
        let world = &mut self.world;
        world.tick += 1;
        world.time += dt;
        for e in world.entities.iter_mut() {
            e.prev_pos = e.pos;
        }

        // 1. AI players think in parallel against a read-only world.
        let w_ref: &World = world;
        let ai_cmds: Vec<Vec<PlayerCommand>> = self
            .ai
            .par_iter_mut()
            .map(|slot| match slot {
                Some(brain) if w_ref.players[brain.player as usize].alive => {
                    let p = brain.player;
                    ai::think(d, w_ref, brain).into_iter().map(|cmd| PlayerCommand { player: p, cmd }).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        let mut cmds = std::mem::take(&mut self.pending);
        for v in ai_cmds {
            cmds.extend(v);
        }

        // 2. Commands.
        systems::commands::apply_all(d, world, &cmds);

        // 3. Spatial index.
        world.rebuild_spatial(d);

        // 4. Systems in fixed order.
        systems::production::update(d, world);
        systems::behavior::update(d, world);
        systems::movement::update(d, world);
        systems::combat::update(d, world);
        systems::economy::update(d, world);
        systems::territory::update(d, world);
        systems::fog::update(d, world);
        world.refresh_mods(d);
        systems::victory::update(d, world);
        world.cleanup_dead(d);

        // 5. Leave the (unsaved) spatial index describing the state as it now is, so
        //    everything that reads it between ticks — the UI, and the AI and command
        //    application at the start of the next tick — gets the same answers in a
        //    game loaded from a save (`Game::load` rebuilds it the same way).
        world.rebuild_spatial(d);
    }

    /// Run `n` ticks (headless tests / fast-forward).
    pub fn run_ticks(&mut self, n: u64) {
        for _ in 0..n {
            if self.is_over() {
                break;
            }
            self.step();
        }
    }

    /// Serialize the full match state (defs are reloaded on load).
    pub fn save(&self) -> Result<String, String> {
        ron::ser::to_string(self).map_err(|e| e.to_string())
    }

    pub fn load(defs: Arc<Defs>, s: &str) -> Result<Game, String> {
        let mut g: Game = ron::from_str(s).map_err(|e| e.to_string())?;
        g.defs = defs;
        let (w, h) = (g.world.map.w, g.world.map.h);
        g.world.spatial = SpatialGrid::new(w, h);
        // the index is not saved: rebuild it exactly as `step` left it
        let d = g.defs.clone();
        g.world.rebuild_spatial(&d);
        Ok(g)
    }
}

/// Convenience used by tests and tools: a default 1v1 on a small map.
pub fn quick_game(defs: Arc<Defs>, seed: u64) -> Game {
    let setup = MatchSetup { seed, ..Default::default() };
    Game::new(defs, setup)
}

#[allow(dead_code)]
fn _tile(p: Vec2) -> IVec2 {
    crate::map::Map::tile_of(p)
}
