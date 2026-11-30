//! The complete mutable state of a match, plus shared helpers used by systems.

use crate::defs::*;
use crate::entity::*;
use crate::events::GameEvent;
use crate::ids::*;
use crate::map::Map;
use crate::player::{Mods, PlayerState};
use crate::res::Res;
use crate::rng::Rng;
use crate::setup::MatchSetup;
use crate::spatial::SpatialGrid;
use crate::systems::{combat::Projectile, economy::Market, fog::Fog, territory::Territory};
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Own,
    Ally,
    Enemy,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub winning_team: Option<u8>,
    pub reason: String,
    pub time: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub tick: u64,
    /// Seconds of game time elapsed.
    pub time: f32,
    pub setup: MatchSetup,
    pub map: Map,
    pub players: Vec<PlayerState>,
    pub entities: Entities,
    pub projectiles: Vec<Projectile>,
    pub territory: Territory,
    pub fog: Fog,
    pub market: Market,
    #[serde(skip)]
    pub spatial: SpatialGrid,
    pub rng: Rng,
    #[serde(skip)]
    pub events: Vec<GameEvent>,
    pub outcome: Option<Outcome>,
}

impl World {
    /// A bare world for unit tests: flat grass map, `n` players on alternating
    /// teams, no entities, fog revealed, mods computed. Use `spawn_unit` /
    /// `spawn_building` to populate it.
    pub fn new_flat(defs: &Defs, w: u32, h: u32, n: usize) -> World {
        use crate::setup::{Controller, PlayerSetup, PLAYER_COLORS};
        let mut setup = MatchSetup::default();
        setup.players = (0..n)
            .map(|i| PlayerSetup {
                name: format!("P{i}"),
                nation: defs.nations.first().map(|n| n.id.clone()),
                team: i as u8,
                color: PLAYER_COLORS[i % 8],
                controller: Controller::Human,
                ..Default::default()
            })
            .collect();
        setup.reveal_map = true;
        let mut map = Map::new(w, h);
        for t in &mut map.tiles {
            t.terrain = crate::map::Terrain::Grass;
            t.height = 0.3;
        }
        let players = (0..n)
            .map(|i| PlayerState::new(i as PlayerId, format!("P{i}"), NationId(0), i as u8, PLAYER_COLORS[i % 8], Controller::Human, defs))
            .collect();
        let mut world = World {
            tick: 0,
            time: 0.0,
            setup,
            map,
            players,
            entities: Entities::default(),
            projectiles: Vec::new(),
            territory: Territory::new(w, h),
            fog: Fog::new(w, h, n, true),
            market: Market::default(),
            spatial: SpatialGrid::new(w, h),
            rng: Rng::new(1),
            events: Vec::new(),
            outcome: None,
        };
        world.refresh_mods(defs);
        world
    }

    /// Rebuild the spatial index (normally done by `Game::step`; tests call it directly).
    pub fn rebuild_spatial(&mut self, defs: &Defs) {
        let radii: Vec<f32> = self.entities.slots().iter().map(|s| s.as_ref().map_or(0.0, |e| self.radius(defs, e))).collect();
        let mut grid = std::mem::take(&mut self.spatial);
        if grid.cw == 0 {
            grid = SpatialGrid::new(self.map.w, self.map.h);
        }
        grid.rebuild(&self.entities, |i| radii[i]);
        self.spatial = grid;
    }

    pub fn dt(&self, defs: &Defs) -> f32 {
        1.0 / defs.rules.ticks_per_second as f32
    }

    pub fn push_event(&mut self, e: GameEvent) {
        self.events.push(e);
    }

    pub fn drain_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn notice(&mut self, player: PlayerId, text: impl Into<String>) {
        self.events.push(GameEvent::Notice { player, text: text.into() });
    }

    // ----- relations -------------------------------------------------------

    pub fn relation(&self, a: PlayerId, b: PlayerId) -> Relation {
        if a == NEUTRAL || b == NEUTRAL {
            return Relation::Neutral;
        }
        if a == b {
            return Relation::Own;
        }
        let (pa, pb) = (&self.players[a as usize], &self.players[b as usize]);
        if pa.team == pb.team {
            Relation::Ally
        } else {
            Relation::Enemy
        }
    }

    #[inline]
    pub fn is_enemy(&self, a: PlayerId, b: PlayerId) -> bool {
        self.relation(a, b) == Relation::Enemy
    }

    #[inline]
    pub fn is_friendly(&self, a: PlayerId, b: PlayerId) -> bool {
        matches!(self.relation(a, b), Relation::Own | Relation::Ally)
    }

    pub fn player(&self, p: PlayerId) -> &PlayerState {
        &self.players[p as usize]
    }

    pub fn player_mut(&mut self, p: PlayerId) -> &mut PlayerState {
        &mut self.players[p as usize]
    }

    // ----- stats -----------------------------------------------------------

    fn mods_of(&self, owner: PlayerId) -> Option<&Mods> {
        if owner == NEUTRAL {
            None
        } else {
            Some(&self.players[owner as usize].mods)
        }
    }

    /// Effective stat for a unit type owned by `owner` (base × modifiers, no buffs).
    pub fn unit_type_stat(&self, defs: &Defs, owner: PlayerId, ut: UnitTypeId, stat: UnitStat) -> f32 {
        let u = defs.unit(ut);
        let base = match stat {
            UnitStat::Hp => u.hp,
            UnitStat::Damage => u.attack.as_ref().map_or(0.0, |a| a.damage),
            UnitStat::Range => u.attack.as_ref().map_or(0.0, |a| a.range),
            UnitStat::Speed => u.speed,
            UnitStat::Sight => u.sight,
            UnitStat::Armor => u.armor,
            // AttackSpeed multiplies attack rate; returned as the effective cooldown.
            UnitStat::AttackSpeed => u.attack.as_ref().map_or(1.0, |a| a.cooldown),
            UnitStat::GatherRate => u.gather_rate,
            UnitStat::BuildRate => u.build_rate,
        };
        let Some(m) = self.mods_of(owner) else { return base };
        if m.unit.is_empty() {
            return base;
        }
        match stat {
            UnitStat::Armor => (base + m.unit_armor_add[ut.idx()]).clamp(0.0, 0.9),
            UnitStat::AttackSpeed => base / m.unit[ut.idx()][stat.idx()],
            _ => base * m.unit[ut.idx()][stat.idx()],
        }
    }

    /// Effective stat for a unit entity, including temporary buffs.
    pub fn unit_stat(&self, defs: &Defs, e: &Entity, stat: UnitStat) -> f32 {
        let Some(ut) = e.unit_type() else { return 0.0 };
        let mut v = self.unit_type_stat(defs, e.owner, ut, stat);
        if let Some(us) = &e.unit {
            for b in &us.buffs {
                match stat {
                    UnitStat::Damage => v *= 1.0 + b.damage_pct,
                    UnitStat::Speed => v *= 1.0 + b.speed_pct,
                    UnitStat::Armor => v = (v + b.armor_add).clamp(0.0, 0.9),
                    _ => {}
                }
            }
        }
        v
    }

    pub fn building_type_stat(&self, defs: &Defs, owner: PlayerId, bt: BuildingTypeId, stat: BuildingStat) -> f32 {
        let b = defs.building(bt);
        let base = match stat {
            BuildingStat::Hp => b.hp,
            BuildingStat::Damage => b.attack.as_ref().map_or(0.0, |a| a.damage),
            BuildingStat::Range => b.attack.as_ref().map_or(0.0, |a| a.range),
            BuildingStat::Armor => b.armor,
            BuildingStat::Influence => b.influence,
            BuildingStat::Sight => b.sight,
            BuildingStat::Garrison => b.garrison as f32,
        };
        let Some(m) = self.mods_of(owner) else { return base };
        if m.building.is_empty() {
            return base;
        }
        match stat {
            BuildingStat::Armor => (base + m.building_armor_add[bt.idx()]).clamp(0.0, 0.9),
            BuildingStat::Influence => base * m.building[bt.idx()][stat.idx()] * m.influence,
            _ => base * m.building[bt.idx()][stat.idx()],
        }
    }

    pub fn max_hp(&self, defs: &Defs, e: &Entity) -> f32 {
        match e.kind {
            EntityKind::Unit(u) => self.unit_type_stat(defs, e.owner, u, UnitStat::Hp),
            EntityKind::Building(b) => self.building_type_stat(defs, e.owner, b, BuildingStat::Hp),
        }
    }

    pub fn armor(&self, defs: &Defs, e: &Entity) -> f32 {
        match e.kind {
            EntityKind::Unit(_) => self.unit_stat(defs, e, UnitStat::Armor),
            EntityKind::Building(b) => self.building_type_stat(defs, e.owner, b, BuildingStat::Armor),
        }
    }

    pub fn sight(&self, defs: &Defs, e: &Entity) -> f32 {
        match e.kind {
            EntityKind::Unit(_) => self.unit_stat(defs, e, UnitStat::Sight),
            EntityKind::Building(b) => self.building_type_stat(defs, e.owner, b, BuildingStat::Sight),
        }
    }

    pub fn armor_class(&self, defs: &Defs, e: &Entity) -> ArmorClass {
        match e.kind {
            EntityKind::Unit(u) => defs.unit(u).armor_class,
            EntityKind::Building(_) => ArmorClass::Building,
        }
    }

    /// Collision/footprint radius: units use their def radius; buildings use half the larger footprint side.
    pub fn radius(&self, defs: &Defs, e: &Entity) -> f32 {
        match e.kind {
            EntityKind::Unit(u) => defs.unit(u).radius,
            EntityKind::Building(b) => {
                let f = defs.building(b).footprint;
                f.0.max(f.1) as f32 * 0.5
            }
        }
    }

    /// Distance from a point to an entity's edge (0 if inside a building footprint).
    pub fn edge_distance(&self, defs: &Defs, p: Vec2, e: &Entity) -> f32 {
        match e.kind {
            EntityKind::Unit(u) => (p.distance(e.pos) - defs.unit(u).radius).max(0.0),
            EntityKind::Building(b) => {
                let f = defs.building(b).footprint;
                let half = Vec2::new(f.0 as f32, f.1 as f32) * 0.5;
                let d = ((p - e.pos).abs() - half).max(Vec2::ZERO);
                d.length()
            }
        }
    }

    // ----- costs -----------------------------------------------------------

    pub fn unit_cost(&self, defs: &Defs, owner: PlayerId, ut: UnitTypeId) -> Res {
        let m = &self.players[owner as usize].mods;
        let k = m.unit_cost.get(ut.idx()).copied().unwrap_or(1.0);
        (defs.unit(ut).cost * k).round()
    }

    pub fn train_time(&self, defs: &Defs, owner: PlayerId, ut: UnitTypeId) -> f32 {
        let m = &self.players[owner as usize].mods;
        defs.unit(ut).train_time * m.unit_time.get(ut.idx()).copied().unwrap_or(1.0)
    }

    pub fn building_cost(&self, defs: &Defs, owner: PlayerId, bt: BuildingTypeId) -> Res {
        let m = &self.players[owner as usize].mods;
        let k = m.building_cost.get(bt.idx()).copied().unwrap_or(1.0);
        let mut c = defs.building(bt).cost * k;
        // Each additional city costs more (keeps expansion a real decision).
        if defs.building(bt).is_city {
            let n = self.players[owner as usize].city_count as f32;
            c = c * (1.0 + 0.25 * (n - 1.0).max(0.0));
        }
        c.round()
    }

    pub fn build_time(&self, defs: &Defs, owner: PlayerId, bt: BuildingTypeId) -> f32 {
        let m = &self.players[owner as usize].mods;
        defs.building(bt).build_time * m.building_time.get(bt.idx()).copied().unwrap_or(1.0)
    }

    pub fn tech_cost(&self, defs: &Defs, owner: PlayerId, t: TechId) -> Res {
        let m = &self.players[owner as usize].mods;
        let td = defs.tech(t);
        let k = if td.upgrade_to.is_some() { m.upgrade_cost } else { m.research_cost };
        (td.cost * k).round()
    }

    pub fn tech_time(&self, defs: &Defs, owner: PlayerId, t: TechId) -> f32 {
        let m = &self.players[owner as usize].mods;
        let td = defs.tech(t);
        let k = if td.upgrade_to.is_some() { m.upgrade_time } else { m.research_time };
        td.time * k
    }

    /// Cost to advance from the player's current era to the next (None at the last era).
    pub fn era_cost(&self, defs: &Defs, owner: PlayerId) -> Option<Res> {
        let p = &self.players[owner as usize];
        let next = p.era as usize + 1;
        if next >= defs.eras.len() || next as u8 > self.setup.end_era {
            return None;
        }
        Some((defs.eras[next].cost * p.mods.era_cost).round())
    }

    pub fn era_time(&self, defs: &Defs, owner: PlayerId) -> f32 {
        let p = &self.players[owner as usize];
        let next = (p.era as usize + 1).min(defs.eras.len() - 1);
        defs.eras[next].time * p.mods.era_time
    }

    // ----- spawning / removal ---------------------------------------------

    pub fn spawn_unit(&mut self, defs: &Defs, owner: PlayerId, ut: UnitTypeId, pos: Vec2) -> EntityId {
        let hp = self.unit_type_stat(defs, owner, ut, UnitStat::Hp);
        let ud = defs.unit(ut);
        let stance = if ud.class.is_military() {
            Stance::Aggressive
        } else if ud.class == UnitClass::Leader && ud.attack.is_some() {
            Stance::Defensive
        } else {
            Stance::Passive
        };
        let pos = self.map.clamp_pos(pos);
        let e = Entity {
            id: EntityId::INVALID,
            owner,
            kind: EntityKind::Unit(ut),
            pos,
            prev_pos: pos,
            facing: 0.0,
            hp,
            target: None,
            attack_cooldown: 0.0,
            // spawn "long out of combat" so stealth units start hidden and regeneration works
            unit: Some(UnitState { stance, since_combat: 1.0e3, ..Default::default() }),
            building: None,
            dead: false,
        };
        if owner != NEUTRAL {
            self.players[owner as usize].pop += ud.pop as u32;
        }
        self.entities.insert(e)
    }

    /// Spawn a building with footprint origin `origin`. Tiles are marked occupied.
    /// `constructed = false` creates a foundation at 1 hp.
    pub fn spawn_building(&mut self, defs: &Defs, owner: PlayerId, bt: BuildingTypeId, origin: IVec2, constructed: bool) -> EntityId {
        let bd = defs.building(bt);
        let pos = Map::footprint_center(origin, bd.footprint);
        let max = self.building_type_stat(defs, owner, bt, BuildingStat::Hp);
        let e = Entity {
            id: EntityId::INVALID,
            owner,
            kind: EntityKind::Building(bt),
            pos,
            prev_pos: pos,
            facing: 0.0,
            hp: if constructed { max } else { 1.0 },
            target: None,
            attack_cooldown: 0.0,
            unit: None,
            building: Some(BuildingState { origin, constructed, build_progress: if constructed { 1.0 } else { 0.0 }, ..Default::default() }),
            dead: false,
        };
        let id = self.entities.insert(e);
        self.occupy(origin, bd.footprint, id);
        if bd.is_city && owner != NEUTRAL {
            let p = &mut self.players[owner as usize];
            p.city_count += 1;
            let nation = &defs.nation(p.nation);
            let name = if nation.city_names.is_empty() {
                format!("City {}", p.next_city_name + 1)
            } else {
                let n = nation.city_names[p.next_city_name % nation.city_names.len()].clone();
                if p.next_city_name >= nation.city_names.len() {
                    format!("New {n}")
                } else {
                    n
                }
            };
            p.next_city_name += 1;
            let first = p.capital.is_none();
            if first {
                p.capital = Some(id);
            }
            let ent = self.entities.get_mut(id).unwrap();
            let b = ent.b_mut();
            b.city = Some(id);
            b.name = name;
            b.is_capital = first;
        }
        self.territory.dirty = true;
        if owner != NEUTRAL && !bd.effects.is_empty() {
            self.players[owner as usize].mods_dirty = true;
        }
        id
    }

    pub fn occupy(&mut self, origin: IVec2, size: (u8, u8), id: EntityId) {
        for t in Map::footprint_tiles(origin, size) {
            if self.map.in_bounds(t.x, t.y) {
                let i = self.map.idx(t.x, t.y);
                self.map.occupied[i] = id.index + 1;
            }
        }
        self.map.passability_version += 1;
    }

    pub fn vacate(&mut self, origin: IVec2, size: (u8, u8), id: EntityId) {
        for t in Map::footprint_tiles(origin, size) {
            if self.map.in_bounds(t.x, t.y) {
                let i = self.map.idx(t.x, t.y);
                if self.map.occupied[i] == id.index + 1 {
                    self.map.occupied[i] = 0;
                }
            }
        }
        self.map.passability_version += 1;
    }

    /// Building whose footprint covers a tile, if any.
    pub fn building_at(&self, t: IVec2) -> Option<EntityId> {
        if !self.map.in_bounds(t.x, t.y) {
            return None;
        }
        let v = self.map.occupied[self.map.idx(t.x, t.y)];
        if v == 0 {
            return None;
        }
        self.entities.by_index((v - 1) as usize).map(|e| e.id)
    }

    /// Flag an entity as dead (removal happens in `cleanup_dead`).
    pub fn kill(&mut self, id: EntityId, killer: Option<PlayerId>) {
        let Some(e) = self.entities.get_mut(id) else { return };
        if e.dead {
            return;
        }
        e.dead = true;
        e.hp = 0.0;
        let (owner, pos, was_building) = (e.owner, e.pos, e.is_building());
        self.events.push(GameEvent::Died { id, owner, pos, was_building, killer });
        if owner != NEUTRAL {
            let st = &mut self.players[owner as usize].stats;
            if was_building {
                st.buildings_lost += 1
            } else {
                st.units_lost += 1
            }
        }
        if let Some(k) = killer {
            if k != NEUTRAL && k != owner {
                let st = &mut self.players[k as usize].stats;
                if was_building {
                    st.buildings_razed += 1
                } else {
                    st.units_killed += 1
                }
            }
        }
    }

    /// Remove dead entities, releasing footprints, pop, garrisons and worker slots.
    pub fn cleanup_dead(&mut self, defs: &Defs) {
        let dead: Vec<EntityId> = self.entities.iter().filter(|e| e.dead).map(|e| e.id).collect();
        for id in dead {
            let Some(e) = self.entities.remove(id) else { continue };
            match e.kind {
                EntityKind::Unit(ut) => {
                    if e.owner != NEUTRAL {
                        let p = &mut self.players[e.owner as usize];
                        p.pop = p.pop.saturating_sub(defs.unit(ut).pop as u32);
                    }
                    if let Some(us) = &e.unit {
                        if let Some(b) = us.garrisoned_in {
                            if let Some(be) = self.entities.get_mut(b) {
                                be.b_mut().garrison.retain(|g| *g != id);
                            }
                        }
                        if matches!(us.order, Order::WorkRare { .. }) && e.owner != NEUTRAL {
                            self.players[e.owner as usize].mods_dirty = true;
                        }
                        if let Order::Gather { building } = us.order {
                            if let Some(be) = self.entities.get_mut(building) {
                                if let Some(bs) = be.building.as_mut() {
                                    bs.workers.retain(|w| *w != id);
                                }
                            }
                        }
                    }
                }
                EntityKind::Building(bt) => {
                    let bd = defs.building(bt);
                    let bs = e.b();
                    self.vacate(bs.origin, bd.footprint, id);
                    // eject garrison at the building's position
                    for g in bs.garrison.clone() {
                        if let Some(ge) = self.entities.get_mut(g) {
                            let u = ge.u_mut();
                            u.garrisoned_in = None;
                            u.order = Order::Idle;
                            ge.pos = e.pos + Vec2::new(bd.footprint.0 as f32 * 0.5 + 0.6, 0.0);
                            ge.prev_pos = ge.pos;
                        }
                    }
                    for w in bs.workers.clone() {
                        if let Some(we) = self.entities.get_mut(w) {
                            if let Some(u) = we.unit.as_mut() {
                                if matches!(u.order, Order::Gather { building } if building == id) {
                                    u.order = Order::Idle;
                                }
                            }
                        }
                    }
                    // refund in-training pop
                    if e.owner != NEUTRAL {
                        let owner = e.owner;
                        for item in &bs.queue {
                            if let ProdItem::Train(line) = item {
                                let _ = line;
                            }
                            if let ProdItem::Research(t) = item {
                                self.players[owner as usize].researching[t.idx()] = false;
                            }
                            if let ProdItem::AdvanceEra = item {
                                self.players[owner as usize].era_researching = false;
                            }
                        }
                        if bd.is_city {
                            let p = &mut self.players[owner as usize];
                            p.city_count = p.city_count.saturating_sub(1);
                            if p.capital == Some(id) {
                                p.capital = None;
                            }
                        }
                        if !bd.effects.is_empty() {
                            self.players[owner as usize].mods_dirty = true;
                        }
                    }
                    self.territory.dirty = true;
                }
            }
        }
    }

    /// Recompute `mods` for any player flagged dirty.
    pub fn refresh_mods(&mut self, defs: &Defs) {
        for pi in 0..self.players.len() {
            if !self.players[pi].mods_dirty {
                continue;
            }
            let mut extra: Vec<&Effect> = Vec::new();
            for e in self.entities.iter() {
                if e.owner as usize == pi && !e.dead && e.is_constructed() {
                    if let EntityKind::Building(bt) = e.kind {
                        extra.extend(defs.building(bt).effects.iter());
                    }
                }
            }
            // rare resources currently worked (by WorkRare order)
            let mut rares_worked: Vec<u8> = Vec::new();
            for e in self.entities.iter() {
                if e.owner as usize == pi && !e.dead {
                    let is_caravan = e.unit_type().map_or(false, |u| defs.unit(u).class == UnitClass::Caravan);
                    if let Some(Order::WorkRare { tile }) = e.unit.as_ref().map(|u| &u.order) {
                        if is_caravan && self.map.in_bounds(tile.x, tile.y) && e.pos.distance(Map::center(*tile)) <= 1.5 {
                            if let Some(DepositKind::Rare(r)) = self.map.tile(tile.x, tile.y).deposit {
                                if !rares_worked.contains(&r) {
                                    rares_worked.push(r);
                                }
                            }
                        }
                    }
                }
            }
            for r in &rares_worked {
                if let Some(rd) = defs.rares.get(*r as usize) {
                    extra.extend(rd.effects.iter());
                }
            }
            let mods = Mods::compute(defs, &self.players[pi], &extra);
            let p = &mut self.players[pi];
            p.mods = mods;
            p.mods_dirty = false;
        }
    }

    /// Iterate a player's live, on-map entities.
    pub fn owned(&self, p: PlayerId) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.owner == p && !e.dead)
    }

    /// Cities (city-center buildings) of a player.
    pub fn cities(&self, defs: &Defs, p: PlayerId) -> impl Iterator<Item = &Entity> + '_ {
        let defs_city: Vec<bool> = defs.buildings.iter().map(|b| b.is_city).collect();
        self.entities
            .iter()
            .filter(move |e| e.owner == p && !e.dead && matches!(e.kind, EntityKind::Building(b) if defs_city[b.idx()]))
    }

    /// Nearest own constructed city to a point.
    pub fn nearest_city(&self, defs: &Defs, p: PlayerId, pos: Vec2) -> Option<EntityId> {
        self.cities(defs, p)
            .filter(|e| e.is_constructed())
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
            .map(|e| e.id)
    }
}
