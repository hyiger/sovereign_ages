//! Per-think snapshot of what the AI owns and sees, plus the think context
//! (`Ctx`) that the behaviour modules share: command buffer, spending budget,
//! population room and the footprints planned during this think.

use super::maps::MapCache;
use super::params::Params;
use crate::command::Command;
use crate::defs::*;
use crate::entity::{Entity, EntityKind, Order};
use crate::ids::*;
use crate::map::Map;
use crate::player::PlayerState;
use crate::res::{Res, Resource};
use crate::systems::{fog, territory};
use crate::world::World;
use glam::{IVec2, Vec2};

/// Building type and line ids the AI cares about (resolved from canonical data ids).
#[derive(Clone, Debug, Default)]
pub struct Ids {
    pub city: Option<BuildingTypeId>,
    pub farm: Option<BuildingTypeId>,
    pub camp: Option<BuildingTypeId>,
    pub mine: Option<BuildingTypeId>,
    pub well: Option<BuildingTypeId>,
    pub academy: Option<BuildingTypeId>,
    pub market: Option<BuildingTypeId>,
    pub temple: Option<BuildingTypeId>,
    pub granary: Option<BuildingTypeId>,
    pub mill: Option<BuildingTypeId>,
    pub foundry: Option<BuildingTypeId>,
    pub barracks: Option<BuildingTypeId>,
    pub range: Option<BuildingTypeId>,
    pub stable: Option<BuildingTypeId>,
    pub workshop: Option<BuildingTypeId>,
    pub dock: Option<BuildingTypeId>,
    pub tower: Option<BuildingTypeId>,
    pub fort: Option<BuildingTypeId>,
    pub capitol: Option<BuildingTypeId>,
    pub factory: Option<BuildingTypeId>,
    pub airfield: Option<BuildingTypeId>,
    pub wonders: Vec<BuildingTypeId>,
    pub worker: Option<UnitLineId>,
    pub scholar: Option<UnitLineId>,
    pub caravan: Option<UnitLineId>,
    pub boat: Option<UnitLineId>,
    pub scout: Option<UnitLineId>,
    pub supply: Option<UnitLineId>,
}

impl Ids {
    pub fn new(d: &Defs) -> Ids {
        let b = |s: &str| d.building_id(s);
        Ids {
            city: d.city_building(),
            farm: b("farm"),
            camp: b("lumber_camp"),
            mine: b("mine"),
            well: b("oil_well"),
            academy: b("academy"),
            market: b("market"),
            temple: b("temple"),
            granary: b("granary"),
            mill: b("lumber_mill"),
            foundry: b("foundry"),
            barracks: b("barracks"),
            range: b("range"),
            stable: b("stable"),
            workshop: b("workshop"),
            dock: b("dock"),
            tower: b("tower"),
            fort: b("fort"),
            capitol: b("capitol"),
            factory: b("factory"),
            airfield: b("airfield"),
            wonders: d
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, bd)| bd.category == BuildingCategory::Wonder)
                .map(|(i, _)| BuildingTypeId(i as u16))
                .collect(),
            worker: d.line_id("worker"),
            scholar: d.line_id("scholar"),
            caravan: d.line_id("caravan"),
            boat: d.line_id("fishing_boat"),
            scout: d.line_id("scout"),
            supply: d.line_id("supply"),
        }
    }
}

/// What an own unit is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Idle,
    Moving,
    Gather(EntityId),
    Build(EntityId),
    Fight,
    Garrisoned(EntityId),
    Trade(EntityId, EntityId),
    Rare(IVec2),
    /// Scouting on its own (`Order::Explore`).
    Explore,
    Other,
}

#[derive(Clone, Debug)]
pub struct U {
    pub id: EntityId,
    pub ut: UnitTypeId,
    pub class: UnitClass,
    pub domain: Domain,
    pub pos: Vec2,
    /// hp fraction.
    pub hp: f32,
    pub job: Job,
    pub pop: u8,
    pub power: f32,
    /// Seconds since this unit last dealt or took damage.
    pub since_combat: f32,
    pub can_capture: bool,
    pub has_target: bool,
    /// Destination of a Move order.
    pub goal: Option<Vec2>,
    /// Target of an Attack / Capture order.
    pub victim: Option<EntityId>,
    pub ability_ready: bool,
}

#[derive(Clone, Debug)]
pub struct B {
    pub id: EntityId,
    pub bt: BuildingTypeId,
    pub pos: Vec2,
    pub origin: IVec2,
    pub constructed: bool,
    pub hp: f32,
    pub queue: usize,
    pub city: Option<EntityId>,
    pub garrison: usize,
    pub garrison_cap: usize,
    /// Own units whose order is Gather at this building (walking or working).
    pub assigned: usize,
    /// Own workers whose order is Build/Repair at this building.
    pub builders: usize,
    pub queue_has_era: bool,
    pub has_research: bool,
    pub gather: Option<Resource>,
    pub capacity: usize,
    /// Unit lines queued for training here.
    pub train: Vec<UnitLineId>,
}

/// A visible enemy entity.
#[derive(Clone, Debug)]
pub struct Foe {
    pub id: EntityId,
    pub owner: PlayerId,
    pub kind: EntityKind,
    pub pos: Vec2,
    pub power: f32,
    /// Fighter (military unit or leader).
    pub fighter: bool,
    pub class: Option<UnitClass>,
    pub domain: Domain,
    /// Inside our borders or close to one of our buildings.
    pub intruder: bool,
}

#[derive(Default)]
pub struct View {
    pub units: Vec<U>,
    pub workers: Vec<usize>,
    pub scholars: Vec<usize>,
    pub caravans: Vec<usize>,
    pub boats: Vec<usize>,
    pub scouts: Vec<usize>,
    pub supply: Vec<usize>,
    pub spies: Vec<usize>,
    pub military: Vec<usize>,
    pub leader: Option<usize>,
    pub blds: Vec<B>,
    /// Indices into `blds` per building type.
    pub by_type: Vec<Vec<usize>>,
    /// Constructed cities (indices into `blds`).
    pub cities: Vec<usize>,
    /// City foundations under construction.
    pub city_sites: Vec<usize>,
    /// Entity slot index -> index into `blds` / `units` (u32::MAX = none).
    slot_bld: Vec<u32>,
    slot_unit: Vec<u32>,
    /// Gatherers assigned per resource (workers + scholars + boats).
    pub res_workers: [usize; 6],
    /// Worker capacity per resource of own gather buildings (constructed and foundations).
    pub res_slots: [usize; 6],
    pub foes: Vec<Foe>,
    pub mil_pop: u32,
    pub mil_power: f32,
    /// Population and power of the land army (no ships or aircraft).
    pub land_pop: u32,
    pub land_power: f32,
}

/// Combat power of a unit type: sqrt(hp × dps), so N units add up linearly.
pub fn type_power(defs: &Defs, world: &World, owner: PlayerId, ut: UnitTypeId) -> f32 {
    let ud = defs.unit(ut);
    let Some(a) = ud.attack.as_ref() else { return 0.0 };
    let hp = world.unit_type_stat(defs, owner, ut, UnitStat::Hp);
    let dmg = world.unit_type_stat(defs, owner, ut, UnitStat::Damage);
    let cd = world.unit_type_stat(defs, owner, ut, UnitStat::AttackSpeed).max(0.1);
    let mut dps = dmg / cd;
    if !a.targets.land && !a.targets.water && !a.targets.air {
        dps *= 0.25; // siege that only hits buildings
    }
    (hp * dps).max(0.0).sqrt()
}

fn building_power(defs: &Defs, world: &World, e: &Entity, bt: BuildingTypeId) -> f32 {
    let garrison = e.building.as_ref().map_or(0, |b| b.garrison.len());
    structure_power(defs, world, e.owner, bt, e.hp, garrison)
}

/// Combat power of an armed building on the unit scale (`type_power`). A
/// building fights to the end while it kills attackers one by one, so its
/// square-law strength is about sqrt(2 × effective hp × dps); a city only has to
/// be brought down to the capture threshold (75 % of its hp), hence 1.5. Armor
/// counts in full: attackers' blows are reduced by it.
pub fn structure_power(defs: &Defs, world: &World, owner: PlayerId, bt: BuildingTypeId, hp: f32, garrison: usize) -> f32 {
    let bd = defs.building(bt);
    let Some(a) = bd.attack.as_ref() else { return 0.0 };
    let volley = (1 + garrison).min(5) as f32;
    let dps = world.building_type_stat(defs, owner, bt, BuildingStat::Damage) / a.cooldown.max(0.1) * volley;
    let armor = world.building_type_stat(defs, owner, bt, BuildingStat::Armor).clamp(0.0, 0.9);
    (1.5 * hp.max(1.0) / (1.0 - armor) * dps).sqrt()
}

impl View {
    pub fn build(defs: &Defs, world: &World, me: PlayerId) -> View {
        let mut v = View { by_type: vec![Vec::new(); defs.buildings.len()], ..Default::default() };
        let cap = world.entities.capacity();
        v.slot_bld = vec![u32::MAX; cap];
        v.slot_unit = vec![u32::MAX; cap];
        let mut gather_of: Vec<(EntityId, bool)> = Vec::new(); // (building, is_build)
        for e in world.entities.iter() {
            if e.dead || e.owner != me {
                continue;
            }
            match e.kind {
                EntityKind::Unit(ut) => {
                    let ud = defs.unit(ut);
                    let u = e.u();
                    let job = match (&u.order, u.garrisoned_in) {
                        (_, Some(b)) => Job::Garrisoned(b),
                        (Order::Idle, _) if u.path_goal.is_some() => Job::Moving,
                        (Order::Idle, _) => Job::Idle,
                        (Order::Gather { building }, _) => Job::Gather(*building),
                        (Order::Build { target }, _) => Job::Build(*target),
                        (Order::Move { .. }, _) => Job::Moving,
                        (Order::Attack { .. }, _) | (Order::Capture { .. }, _) => Job::Fight,
                        (Order::Trade { from, to, .. }, _) => Job::Trade(*from, *to),
                        (Order::WorkRare { tile }, _) => Job::Rare(*tile),
                        (Order::Explore { .. }, _) => Job::Explore,
                        _ => Job::Other,
                    };
                    match job {
                        Job::Gather(b) => gather_of.push((b, false)),
                        Job::Build(b) => gather_of.push((b, true)),
                        _ => {}
                    }
                    let max = world.unit_type_stat(defs, me, ut, UnitStat::Hp).max(1.0);
                    let hp = (e.hp / max).clamp(0.0, 1.0);
                    let idx = v.units.len();
                    let power = type_power(defs, world, me, ut) * hp.sqrt();
                    v.units.push(U {
                        id: e.id,
                        ut,
                        class: ud.class,
                        domain: ud.domain,
                        pos: e.pos,
                        hp,
                        job,
                        pop: ud.pop,
                        power,
                        since_combat: u.since_combat,
                        can_capture: ud.abilities.iter().any(|a| matches!(a, Ability::Capture)),
                        has_target: e.target.is_some(),
                        goal: match u.order {
                            Order::Move { target, .. } => Some(target),
                            _ => None,
                        },
                        victim: match u.order {
                            Order::Attack { target } | Order::Capture { target } => Some(target),
                            _ => None,
                        },
                        ability_ready: u.ability_cooldown <= 0.0,
                    });
                    v.slot_unit[e.id.index as usize] = idx as u32;
                    match ud.class {
                        UnitClass::Worker => v.workers.push(idx),
                        UnitClass::Scholar => v.scholars.push(idx),
                        UnitClass::Caravan => v.caravans.push(idx),
                        UnitClass::FishingBoat => v.boats.push(idx),
                        UnitClass::Scout => v.scouts.push(idx),
                        UnitClass::Supply => v.supply.push(idx),
                        UnitClass::Spy => v.spies.push(idx),
                        UnitClass::Leader => v.leader = Some(idx),
                        c if c.is_military() => {
                            v.military.push(idx);
                            v.mil_pop += ud.pop as u32;
                            v.mil_power += power;
                            if ud.domain == Domain::Land {
                                v.land_pop += ud.pop as u32;
                                v.land_power += power;
                            }
                        }
                        _ => {}
                    }
                }
                EntityKind::Building(bt) => {
                    let bd = defs.building(bt);
                    let b = e.b();
                    let max = world.building_type_stat(defs, me, bt, BuildingStat::Hp).max(1.0);
                    let idx = v.blds.len();
                    let gather = bd.gather.as_ref().and_then(|g| g.resource);
                    let capacity = bd.gather.as_ref().map_or(0, |g| if g.max_workers == 0 { 8 } else { g.max_workers as usize });
                    v.blds.push(B {
                        id: e.id,
                        bt,
                        pos: e.pos,
                        origin: b.origin,
                        constructed: b.constructed,
                        hp: (e.hp / max).clamp(0.0, 1.0),
                        queue: b.queue.len(),
                        city: b.city,
                        garrison: b.garrison.len(),
                        garrison_cap: world.building_type_stat(defs, me, bt, BuildingStat::Garrison).max(0.0) as usize,
                        assigned: 0,
                        builders: 0,
                        queue_has_era: b.queue.iter().any(|q| matches!(q, crate::entity::ProdItem::AdvanceEra)),
                        has_research: b.queue.iter().any(|q| matches!(q, crate::entity::ProdItem::Research(_))),
                        gather,
                        capacity,
                        train: b
                            .queue
                            .iter()
                            .filter_map(|q| match q {
                                crate::entity::ProdItem::Train(l) => Some(*l),
                                _ => None,
                            })
                            .collect(),
                    });
                    v.slot_bld[e.id.index as usize] = idx as u32;
                    v.by_type[bt.idx()].push(idx);
                    if bd.is_city {
                        if b.constructed {
                            v.cities.push(idx);
                        } else {
                            v.city_sites.push(idx);
                        }
                    }
                }
            }
        }
        for (b, build) in gather_of {
            if let Some(i) = v.bld_index(b) {
                if build {
                    v.blds[i].builders += 1;
                } else {
                    v.blds[i].assigned += 1;
                }
            }
        }
        for b in &v.blds {
            if let Some(r) = b.gather {
                v.res_slots[r.idx()] += b.capacity;
                v.res_workers[r.idx()] += b.assigned;
            }
        }
        v.scan_foes(defs, world, me);
        v
    }

    fn scan_foes(&mut self, defs: &Defs, world: &World, me: PlayerId) {
        for e in world.entities.iter() {
            if e.dead || !e.on_map() || e.owner == NEUTRAL || !world.is_enemy(me, e.owner) {
                continue;
            }
            let (fighter, class, domain, power) = match e.kind {
                EntityKind::Unit(ut) => {
                    if !fog::is_entity_visible(defs, world, me, e) {
                        continue;
                    }
                    let ud = defs.unit(ut);
                    let max = world.unit_type_stat(defs, e.owner, ut, UnitStat::Hp).max(1.0);
                    let hpf = (e.hp / max).clamp(0.0, 1.0);
                    let fighter = ud.class.is_military() || ud.class == UnitClass::Leader;
                    (fighter, Some(ud.class), ud.domain, type_power(defs, world, e.owner, ut) * hpf.sqrt())
                }
                EntityKind::Building(bt) => {
                    if !world.fog.visible_pos(me, e.pos) {
                        continue;
                    }
                    (false, None, Domain::Land, building_power(defs, world, e, bt))
                }
            };
            let tile = Map::tile_of(e.pos);
            let mut intruder = territory::owner_at(world, tile) == me;
            if !intruder && fighter && world.spatial.cw > 0 {
                world.spatial.query(e.pos, 9.0, |i| {
                    if !intruder {
                        if let Some(o) = world.entities.by_index(i) {
                            intruder = o.owner == me && o.is_building() && !o.dead && o.pos.distance(e.pos) < 9.0;
                        }
                    }
                });
            }
            self.foes.push(Foe { id: e.id, owner: e.owner, kind: e.kind, pos: e.pos, power, fighter, class, domain, intruder });
        }
    }

    pub fn bld_index(&self, id: EntityId) -> Option<usize> {
        let i = *self.slot_bld.get(id.index as usize)?;
        (i != u32::MAX && self.blds[i as usize].id == id).then_some(i as usize)
    }

    pub fn unit_index(&self, id: EntityId) -> Option<usize> {
        let i = *self.slot_unit.get(id.index as usize)?;
        (i != u32::MAX && self.units[i as usize].id == id).then_some(i as usize)
    }

    pub fn count(&self, bt: Option<BuildingTypeId>) -> usize {
        bt.map_or(0, |b| self.by_type[b.idx()].len())
    }

    pub fn count_built(&self, bt: Option<BuildingTypeId>) -> usize {
        bt.map_or(0, |b| self.by_type[b.idx()].iter().filter(|i| self.blds[**i].constructed).count())
    }

    pub fn of_type(&self, bt: Option<BuildingTypeId>) -> impl Iterator<Item = &B> + '_ {
        let list: &[usize] = match bt {
            Some(b) => &self.by_type[b.idx()],
            None => &[],
        };
        list.iter().map(move |i| &self.blds[*i])
    }

    /// The capital (or first constructed city).
    pub fn home(&self, p: &PlayerState) -> Option<&B> {
        p.capital
            .and_then(|c| self.bld_index(c))
            .filter(|i| self.blds[*i].constructed)
            .map(|i| &self.blds[i])
            .or_else(|| self.cities.first().map(|i| &self.blds[*i]))
    }

    pub fn nearest_city(&self, pos: Vec2) -> Option<&B> {
        self.cities.iter().map(|i| &self.blds[*i]).min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
    }
}

/// Does `a` cover the positive components of `cost`? (Negative budget components
/// only matter for resources the cost actually uses.)
pub fn affords(a: &Res, cost: &Res) -> bool {
    Resource::ALL.iter().all(|&r| cost[r] <= 0.0 || a[r] + 1e-3 >= cost[r])
}

/// Shared state of one think.
pub struct Ctx<'a> {
    pub defs: &'a Defs,
    pub world: &'a World,
    pub map: &'a MapCache,
    pub me: PlayerId,
    pub p: &'a PlayerState,
    pub prm: Params,
    pub ids: Ids,
    pub v: View,
    pub now: f32,
    pub cmds: Vec<Command>,
    /// Resources not yet committed during this think.
    pub avail: Res,
    /// Envelope banks per spending category (see `budget`).
    pub bank: [Res; super::budget::CATS],
    /// Unclaimed resources every category may use.
    pub free: Res,
    /// Part of a category's funds kept for a goal (era advance, city).
    pub hold: [Res; super::budget::CATS],
    /// What each category is saving for (registered with `want`).
    pub goal: [Res; super::budget::CATS],
    /// Population room left (cap − used − planned).
    pub pop_room: i32,
    /// Footprints placed during this think (origin, size).
    pub planned: Vec<(IVec2, (u8, u8))>,
    /// Units already given an order during this think (index into `v.units`).
    pub busy: Vec<bool>,
    /// Enemy fighters are inside our land.
    pub threatened: bool,
    /// Construction projects started this think.
    pub new_projects: usize,
    /// Economy targets computed this think.
    pub tg: super::economy::Targets,
}

impl<'a> Ctx<'a> {
    pub fn push(&mut self, c: Command) {
        self.cmds.push(c);
    }

    pub fn mark(&mut self, ui: usize) {
        if let Some(b) = self.busy.get_mut(ui) {
            *b = true;
        }
    }

    pub fn is_busy(&self, ui: usize) -> bool {
        self.busy.get(ui).copied().unwrap_or(true)
    }

    /// Current unit type of a line for this player.
    pub fn line_unit(&self, line: Option<UnitLineId>) -> Option<UnitTypeId> {
        line.and_then(|l| self.p.line_unit(self.defs, l))
    }

    /// Territory owner of a tile.
    pub fn owner(&self, t: IVec2) -> PlayerId {
        territory::owner_at(self.world, t)
    }

    /// Per-worker gather rate of a resource, per minute.
    pub fn worker_rate(&self, r: Resource) -> f32 {
        let ut = self.line_unit(self.ids.worker).or_else(|| self.ids.worker.and_then(|l| self.p.line_tiers[l.idx()].first().copied()));
        let base = ut.map_or(0.35, |u| self.world.unit_type_stat(self.defs, self.me, u, UnitStat::GatherRate));
        (base * self.p.mods.gather_rate[r.idx()] * 60.0).max(1.0)
    }

    pub fn era(&self) -> u8 {
        self.p.era
    }

    /// Units of `line` queued at all own buildings.
    pub fn queued(&self, line: Option<UnitLineId>) -> usize {
        let Some(l) = line else { return 0 };
        self.v.blds.iter().map(|b| b.train.iter().filter(|x| **x == l).count()).sum()
    }

    /// Queue a unit at building index `bi` (updates the local view and budget).
    pub fn train(&mut self, cat: super::budget::Cat, bi: usize, line: UnitLineId, cost: crate::res::Res, pop: u8) {
        let b = &mut self.v.blds[bi];
        b.queue += 1;
        b.train.push(line);
        let id = b.id;
        self.buy(cat, cost);
        self.pop_room -= pop as i32;
        self.cmds.push(Command::Train { building: id, line, count: 1 });
    }

    /// Cost and pop of the current unit of `line`, if available.
    pub fn line_cost(&self, line: UnitLineId) -> Option<(UnitTypeId, crate::res::Res, u8)> {
        let ut = self.p.line_unit(self.defs, line)?;
        Some((ut, crate::systems::production::train_cost(self.defs, self.world, self.me, ut), self.defs.unit(ut).pop))
    }
}
