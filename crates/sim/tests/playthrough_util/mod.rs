//! Shared harness for the scripted playthrough tests (`playthrough_*.rs`).
//!
//! A `Pilot` plays one slot of a real generated match exactly like the client
//! does: it reads the `World` to decide what to click and drives the simulation
//! only through `Game::command` + `Game::step`. The opponent slot is a human
//! controller that never issues commands (an idle opponent), unless a test
//! scripts it explicitly through `Pilot::cmd_as`.
#![allow(dead_code)]

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production, territory};
use std::sync::{Arc, OnceLock};

pub fn defs() -> Arc<Defs> {
    static D: OnceLock<Arc<Defs>> = OnceLock::new();
    D.get_or_init(|| Arc::new(sovereign_sim::data::load_embedded())).clone()
}

/// Two-slot match: slot 0 is the scripted player, slot 1 an idle opponent.
/// Both use the inert test nation (Valdren) so nation powers do not skew numbers.
pub fn setup(kind: MapKind, size: MapSize, seed: u64, start_res: StartResources) -> MatchSetup {
    let d = defs();
    let nation = d.nations.first().map(|n| n.id.clone());
    MatchSetup {
        seed,
        map_kind: kind,
        map_size: size,
        start_res,
        players: (0..2)
            .map(|i| PlayerSetup {
                name: format!("P{i}"),
                nation: nation.clone(),
                team: i as u8,
                color: PLAYER_COLORS[i],
                controller: Controller::Human,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

/// Deterministic 64-bit FNV-1a hash of the complete serialized match state.
pub fn state_hash(g: &Game) -> u64 {
    let s = g.save().expect("save");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub struct Pilot {
    pub g: Game,
    pub me: PlayerId,
    /// Events since the last `clear_events` (combat Attack/Hit spam excluded).
    pub events: Vec<GameEvent>,
    /// Events of the most recent tick only.
    pub last_tick: Vec<GameEvent>,
}

impl Pilot {
    pub fn new(setup: MatchSetup) -> Pilot {
        Pilot { g: Game::new(defs(), setup), me: 0, events: Vec::new(), last_tick: Vec::new() }
    }

    pub fn from_game(g: Game) -> Pilot {
        Pilot { g, me: 0, events: Vec::new(), last_tick: Vec::new() }
    }

    pub fn d(&self) -> Arc<Defs> {
        self.g.defs.clone()
    }
    pub fn w(&self) -> &World {
        &self.g.world
    }
    pub fn p(&self) -> &PlayerState {
        &self.g.world.players[self.me as usize]
    }
    pub fn pl(&self, id: PlayerId) -> &PlayerState {
        &self.g.world.players[id as usize]
    }
    pub fn e(&self, id: EntityId) -> &Entity {
        self.g.world.entities.get(id).unwrap_or_else(|| panic!("entity {id:?} gone"))
    }
    pub fn alive(&self, id: EntityId) -> bool {
        self.g.world.entities.alive(id)
    }
    pub fn time(&self) -> f32 {
        self.g.world.time
    }

    // ----- stepping ----------------------------------------------------------

    pub fn step(&mut self) {
        self.g.step();
        self.last_tick = self
            .g
            .world
            .drain_events()
            .into_iter()
            .filter(|e| !matches!(e, GameEvent::Attack { .. } | GameEvent::Hit { .. }))
            .collect();
        self.events.extend(self.last_tick.iter().cloned());
    }

    pub fn run(&mut self, secs: f32) {
        let ticks = (secs * self.g.defs.rules.ticks_per_second as f32).round() as u64;
        for _ in 0..ticks {
            if self.g.is_over() {
                return;
            }
            self.step();
        }
    }

    /// Step until `f` holds (checked every tick) or `max_secs` pass. Returns whether it held.
    pub fn run_until(&mut self, max_secs: f32, mut f: impl FnMut(&Pilot) -> bool) -> bool {
        let ticks = (max_secs * self.g.defs.rules.ticks_per_second as f32).round() as u64;
        for _ in 0..ticks {
            if f(self) {
                return true;
            }
            if self.g.is_over() {
                return f(self);
            }
            self.step();
        }
        f(self)
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    // ----- commands ------------------------------------------------------------

    /// Issue a command as `player`, step one tick, return the rejection if any.
    pub fn try_cmd_as(&mut self, player: PlayerId, c: Command) -> Result<(), CommandError> {
        self.g.command(player, c);
        self.step();
        for e in &self.last_tick {
            if let GameEvent::CommandRejected { player: p, error } = e {
                if *p == player {
                    return Err(error.clone());
                }
            }
        }
        Ok(())
    }

    pub fn try_cmd(&mut self, c: Command) -> Result<(), CommandError> {
        self.try_cmd_as(self.me, c)
    }

    /// Issue a command that must be accepted.
    pub fn cmd(&mut self, c: Command) {
        let dbg = format!("{c:?}");
        if let Err(e) = self.try_cmd(c) {
            panic!("command rejected at t={:.1}: {e:?}\n  {dbg}", self.time());
        }
    }

    pub fn cmd_as(&mut self, player: PlayerId, c: Command) {
        let dbg = format!("{c:?}");
        if let Err(e) = self.try_cmd_as(player, c) {
            panic!("command for P{player} rejected at t={:.1}: {e:?}\n  {dbg}", self.time());
        }
    }

    // ----- lookups -------------------------------------------------------------

    pub fn bt(&self, id: &str) -> BuildingTypeId {
        self.g.defs.building_id(id).unwrap_or_else(|| panic!("building {id}"))
    }
    pub fn line(&self, id: &str) -> UnitLineId {
        self.g.defs.line_id(id).unwrap_or_else(|| panic!("line {id}"))
    }
    pub fn tech(&self, id: &str) -> TechId {
        self.g.defs.tech_id(id).unwrap_or_else(|| panic!("tech {id}"))
    }
    pub fn unit_type(&self, id: &str) -> UnitTypeId {
        self.g.defs.unit_id(id).unwrap_or_else(|| panic!("unit {id}"))
    }

    /// Live on-map-or-garrisoned units of `player` in a line, slot order.
    pub fn units_of(&self, player: PlayerId, line: &str) -> Vec<EntityId> {
        let d = self.d();
        let l = self.line(line);
        self.w()
            .entities
            .iter()
            .filter(|e| e.owner == player && !e.dead && e.unit_type().is_some_and(|u| d.unit_line[u.idx()] == l))
            .map(|e| e.id)
            .collect()
    }

    pub fn my_units(&self, line: &str) -> Vec<EntityId> {
        self.units_of(self.me, line)
    }

    pub fn buildings_of(&self, player: PlayerId, id: &str) -> Vec<EntityId> {
        let bt = self.bt(id);
        self.w().entities.iter().filter(|e| e.owner == player && !e.dead && e.building_type() == Some(bt)).map(|e| e.id).collect()
    }

    pub fn my_buildings(&self, id: &str) -> Vec<EntityId> {
        self.buildings_of(self.me, id)
    }

    pub fn capital_of(&self, player: PlayerId) -> EntityId {
        self.pl(player).capital.expect("player has a capital")
    }

    pub fn capital(&self) -> EntityId {
        self.capital_of(self.me)
    }

    pub fn pos(&self, id: EntityId) -> Vec2 {
        self.e(id).pos
    }

    /// Idle workers of the pilot (order Idle).
    pub fn idle(&self, line: &str) -> Vec<EntityId> {
        self.my_units(line).into_iter().filter(|u| self.e(*u).u().order == Order::Idle).collect()
    }

    // ----- placement (what the UI's placement ghost does) ----------------------

    /// First valid origin for `building` (by distance from `near`, then row-major),
    /// within `max_r` tiles, for which `extra(origin)` also holds.
    pub fn find_site_for(&self, player: PlayerId, building: &str, near: Vec2, max_r: i32, mut extra: impl FnMut(&Pilot, IVec2) -> bool) -> Option<IVec2> {
        let d = self.d();
        let bt = self.bt(building);
        let fp = d.building(bt).footprint;
        let c = Map::footprint_origin(near, fp);
        let mut cands: Vec<(i32, IVec2)> = Vec::new();
        for dy in -max_r..=max_r {
            for dx in -max_r..=max_r {
                cands.push((dx * dx + dy * dy, IVec2::new(c.x + dx, c.y + dy)));
            }
        }
        cands.sort_by_key(|(k, o)| (*k, o.y, o.x));
        cands.into_iter().map(|(_, o)| o).find(|o| production::can_place(&d, self.w(), player, bt, *o).is_ok() && extra(self, *o))
    }

    pub fn find_site(&self, building: &str, near: Vec2, max_r: i32) -> Option<IVec2> {
        self.find_site_for(self.me, building, near, max_r, |_, _| true)
    }

    /// Site for a lumber camp with at least `min_forest` forest tiles in its work radius.
    pub fn lumber_site(&self, near: Vec2, min_forest: u32) -> Option<IVec2> {
        let d = self.d();
        let bt = self.bt("lumber_camp");
        let bd = d.building(bt);
        let fp = bd.footprint;
        let r = bd.gather.as_ref().unwrap().work_radius;
        let half = Vec2::new(fp.0 as f32, fp.1 as f32) * 0.5;
        self.find_site_for(self.me, "lumber_camp", near, 24, |p, o| {
            economy::forest_tiles_near(p.w(), Map::footprint_center(o, fp), half, r) >= min_forest
        })
    }

    /// Site for a mine covering an ore tile (nearest ore first).
    pub fn mine_site(&self, near: Vec2) -> Option<IVec2> {
        self.find_site_for(self.me, "mine", near, 26, |_, _| true)
    }

    /// Site for a dock with a fish shoal within its work radius.
    pub fn dock_site(&self, near: Vec2) -> Option<IVec2> {
        let d = self.d();
        let bt = self.bt("dock");
        let bd = d.building(bt);
        let fp = bd.footprint;
        let r = bd.gather.as_ref().unwrap().work_radius;
        self.find_site_for(self.me, "dock", near, 30, |p, o| {
            let c = Map::footprint_center(o, fp);
            let half = Vec2::new(fp.0 as f32, fp.1 as f32) * 0.5;
            let m = &p.w().map;
            let lo = Map::tile_of(c - half - Vec2::splat(r));
            let hi = Map::tile_of(c + half + Vec2::splat(r));
            for y in lo.y.max(0)..=hi.y.min(m.h as i32 - 1) {
                for x in lo.x.max(0)..=hi.x.min(m.w as i32 - 1) {
                    let t = IVec2::new(x, y);
                    let tc = Map::center(t);
                    let dd = ((tc - c).abs() - half).max(Vec2::ZERO).length();
                    if m.tile(x, y).deposit == Some(DepositKind::Fish) && dd <= r - 0.5 {
                        return true;
                    }
                }
            }
            false
        })
    }

    /// Place `building` at `origin` with `builders`; returns the foundation.
    pub fn build_at(&mut self, building: &str, origin: IVec2, builders: Vec<EntityId>) -> EntityId {
        let bt = self.bt(building);
        self.cmd(Command::Build { units: builders, building: bt, origin, queue: false });
        self.last_tick
            .iter()
            .rev()
            .find_map(|e| match e {
                GameEvent::BuildingPlaced { player, id } if *player == self.me => Some(*id),
                _ => None,
            })
            .expect("BuildingPlaced event")
    }

    /// Find a site near `near` and place `building` there.
    pub fn build(&mut self, building: &str, near: Vec2, builders: Vec<EntityId>) -> EntityId {
        let o = self.find_site(building, near, 22).unwrap_or_else(|| panic!("no site for {building} near {near}"));
        self.build_at(building, o, builders)
    }

    pub fn wait_built(&mut self, id: EntityId, max_secs: f32) {
        let ok = self.run_until(max_secs, |p| p.w().entities.get(id).is_some_and(|e| e.is_constructed()));
        assert!(ok, "building {id:?} ({:?}) not finished within {max_secs}s", self.w().entities.get(id).map(|e| e.b().build_progress));
    }

    /// Units of `line` trained so far (by `UnitTrained` events in `events`).
    pub fn trained_ids(&self) -> Vec<EntityId> {
        self.events
            .iter()
            .filter_map(|e| match e {
                GameEvent::UnitTrained { player, id } if *player == self.me => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// Queue `count` units of a line and wait until that many more exist.
    pub fn train_wait(&mut self, building: EntityId, line: &str, count: u8, max_secs: f32) -> Vec<EntityId> {
        let before = self.my_units(line);
        let l = self.line(line);
        self.cmd(Command::Train { building, line: l, count });
        let want = before.len() + count as usize;
        let ok = self.run_until(max_secs, |p| p.my_units(line).len() >= want);
        assert!(ok, "trained only {} of {count} {line}", self.my_units(line).len() - before.len());
        self.my_units(line).into_iter().filter(|u| !before.contains(u)).collect()
    }

    pub fn research_wait(&mut self, building: EntityId, tech: &str, max_secs: f32) {
        let t = self.tech(tech);
        self.cmd(Command::Research { building, tech: t });
        let ok = self.run_until(max_secs, |p| p.p().has_tech(t));
        assert!(ok, "research {tech} did not complete within {max_secs}s");
    }

    pub fn advance_wait(&mut self, city: EntityId, max_secs: f32) {
        let era = self.p().era;
        self.cmd(Command::AdvanceEra { building: city });
        let ok = self.run_until(max_secs, |p| p.p().era > era);
        assert!(ok, "era advance from {era} did not complete within {max_secs}s");
    }

    /// Advance to `era` the way a player would: build an Academy (if none), research
    /// the cheapest available track techs one at a time until the next era's
    /// `min_techs` is met, then advance at the capital. Needs ample resources.
    pub fn advance_to(&mut self, era: u8) {
        let d = self.d();
        let academy = match self.my_buildings("academy").into_iter().find(|b| self.e(*b).is_constructed()) {
            Some(a) => a,
            None => {
                let c = self.pos(self.capital());
                let ws: Vec<EntityId> = self.my_units("worker").into_iter().take(4).collect();
                let a = self.build("academy", c, ws);
                self.wait_built(a, 240.0);
                a
            }
        };
        while self.p().era < era {
            let next = &d.eras[self.p().era as usize + 1];
            while self.p().non_upgrade_techs(&d) < next.min_techs as u32 {
                let mut avail = production::available_techs(&d, self.w(), self.me, academy);
                avail.sort_by(|a, b| self.w().tech_cost(&d, self.me, *a).total().total_cmp(&self.w().tech_cost(&d, self.me, *b).total()));
                let t = *avail.first().expect("an academy tech to research");
                let id = d.tech(t).id.clone();
                self.research_wait(academy, &id, 200.0);
            }
            let city = self.capital();
            self.advance_wait(city, 200.0);
        }
    }

    pub fn owner_at(&self, pos: Vec2) -> PlayerId {
        territory::owner_at_pos(self.w(), pos)
    }

    /// Walk units to a point and wait until all are within `tol` (or `max_secs`).
    pub fn move_wait(&mut self, units: Vec<EntityId>, target: Vec2, tol: f32, max_secs: f32) -> bool {
        self.cmd(Command::Move { units: units.clone(), target, queue: false, attack_move: false });
        self.run_until(max_secs, |p| units.iter().all(|u| !p.alive(*u) || p.pos(*u).distance(target) <= tol))
    }
}

/// A land tile near `from` (towards `to`) that the pilot's land units can stand on.
pub fn walkable_near(w: &World, p: Vec2) -> Vec2 {
    for r in 0i32..12 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let t = Map::tile_of(p) + IVec2::new(dx, dy);
                if w.map.land_walkable(t.x, t.y) && w.map.tile(t.x, t.y).forest == 0 {
                    return Map::center(t);
                }
            }
        }
    }
    p
}
