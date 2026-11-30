//! What the AI remembers about its enemies: cities it has seen (or, after
//! `Params::intel_time`, the enemy capitals — standing in for scouting reports
//! so a lost scout never stalls the game), the unit types it has seen in enemy
//! armies (decayed weights, used for counters), and the largest enemy army
//! power seen recently.

use super::view::Ctx;
use crate::entity::EntityKind;
use crate::ids::*;
use glam::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnownCity {
    pub id: EntityId,
    pub owner: PlayerId,
    pub pos: Vec2,
    /// Game time last seen.
    pub seen: f32,
    /// hp fraction when last seen.
    pub hp: f32,
    /// Game time our own units last saw it (−1: only known from a scouting report).
    #[serde(default = "never")]
    pub eyes: f32,
    /// Enemy fighter power seen within 15 tiles of it at that time.
    #[serde(default)]
    pub guards: f32,
    /// Armed buildings (the city itself included) within 14 tiles at that time.
    #[serde(default)]
    pub forts: f32,
}

fn never() -> f32 {
    -1.0
}

impl KnownCity {
    /// Seen with our own eyes within the last `secs` seconds.
    pub fn scouted(&self, now: f32, secs: f32) -> bool {
        self.eyes >= 0.0 && now - self.eyes <= secs
    }
}

/// An enemy fighter seen recently.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeenUnit {
    pub id: EntityId,
    pub owner: PlayerId,
    pub power: f32,
    pub land: bool,
    pub seen: f32,
}

/// Seconds an unseen enemy unit is still counted in its army.
pub const UNIT_MEMORY: f32 = 600.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Memory {
    /// Enemy fighters seen in the last `UNIT_MEMORY` seconds (sorted by id).
    #[serde(default)]
    pub units: Vec<SeenUnit>,
    pub cities: Vec<KnownCity>,
    /// Decayed weight per enemy military unit type seen.
    pub seen: Vec<(UnitTypeId, f32)>,
    /// Decayed maximum of visible enemy land army power.
    pub enemy_power: f32,
    /// Decayed maximum of visible enemy naval / air power.
    pub enemy_navy: f32,
    pub enemy_air: f32,
    pub last_update: f32,
    /// Strongest defence met at a target city (city, power), from earlier waves.
    #[serde(default)]
    pub defence: Vec<(EntityId, f32)>,
}

impl Memory {
    pub fn update(&mut self, ctx: &Ctx) {
        let dt = (ctx.now - self.last_update).max(0.0);
        self.last_update = ctx.now;
        let decay_units = (-dt / 240.0).exp();
        let decay_power = (-dt / 200.0).exp();
        for s in &mut self.seen {
            s.1 *= decay_units;
        }
        self.seen.retain(|s| s.1 > 0.05);
        self.enemy_power *= decay_power;
        self.enemy_navy *= decay_power;
        self.enemy_air *= decay_power;

        let defs = ctx.defs;
        let world = ctx.world;
        let mut counts: Vec<(UnitTypeId, f32)> = Vec::new();
        let (mut land, mut navy, mut air) = (0.0f32, 0.0f32, 0.0f32);
        for f in &ctx.v.foes {
            match f.kind {
                EntityKind::Unit(ut) if f.fighter && defs.unit(ut).class.is_military() => {
                    match counts.iter_mut().find(|c| c.0 == ut) {
                        Some(c) => c.1 += 1.0,
                        None => counts.push((ut, 1.0)),
                    }
                    match defs.unit(ut).domain {
                        crate::defs::Domain::Land => land += f.power,
                        crate::defs::Domain::Water => navy += f.power,
                        crate::defs::Domain::Air => air += f.power,
                    }
                }
                EntityKind::Building(bt) if defs.building(bt).is_city => {
                    let e = world.entities.get(f.id);
                    let hp = e.map_or(1.0, |e| (e.hp / world.max_hp(defs, e).max(1.0)).clamp(0.0, 1.0));
                    let guards: f32 = ctx.v.foes.iter().filter(|g| g.fighter && g.pos.distance(f.pos) < 15.0).map(|g| g.power).sum();
                    let forts: f32 = ctx
                        .v
                        .foes
                        .iter()
                        .filter(|g| g.kind_is_building() && g.power > 0.0 && g.pos.distance(f.pos) < 14.0)
                        .map(|g| g.power)
                        .sum();
                    match self.cities.iter_mut().find(|c| c.id == f.id) {
                        Some(c) => {
                            c.owner = f.owner;
                            c.pos = f.pos;
                            c.seen = ctx.now;
                            c.hp = hp;
                            c.eyes = ctx.now;
                            c.guards = guards;
                            c.forts = forts;
                        }
                        None => {
                            self.cities.push(KnownCity { id: f.id, owner: f.owner, pos: f.pos, seen: ctx.now, hp, eyes: ctx.now, guards, forts })
                        }
                    }
                }
                _ => {}
            }
        }
        for f in &ctx.v.foes {
            if !f.fighter {
                continue;
            }
            let land = !matches!(f.domain, crate::defs::Domain::Water);
            let rec = SeenUnit { id: f.id, owner: f.owner, power: f.power, land, seen: ctx.now };
            match self.units.binary_search_by(|u| u.id.cmp(&f.id)) {
                Ok(i) => self.units[i] = rec,
                Err(i) => self.units.insert(i, rec),
            }
        }
        let now = ctx.now;
        self.units.retain(|u| now - u.seen < UNIT_MEMORY && world.entities.alive(u.id));
        for (ut, n) in counts {
            match self.seen.iter_mut().find(|s| s.0 == ut) {
                Some(s) => s.1 = s.1.max(n),
                None => self.seen.push((ut, n)),
            }
        }
        self.enemy_power = self.enemy_power.max(land);
        self.enemy_navy = self.enemy_navy.max(navy);
        self.enemy_air = self.enemy_air.max(air);

        // forget cities that are gone or no longer hostile
        let me = ctx.me;
        self.cities.retain(|c| match world.entities.get(c.id) {
            Some(e) if !e.dead => world.is_enemy(me, e.owner),
            _ => false,
        });
        for c in &mut self.cities {
            if let Some(e) = world.entities.get(c.id) {
                c.owner = e.owner;
            }
        }
        // scouting reports: after a while the enemy capitals are known
        if ctx.now >= ctx.prm.intel_time {
            for (pi, p) in world.players.iter().enumerate() {
                if !p.alive || !world.is_enemy(me, pi as PlayerId) {
                    continue;
                }
                let mine_known = self.cities.iter().any(|c| c.owner == pi as PlayerId);
                if mine_known {
                    continue;
                }
                let target = p.capital.and_then(|c| world.entities.get(c)).filter(|e| !e.dead).or_else(|| {
                    world.cities(defs, pi as PlayerId).find(|e| e.is_constructed())
                });
                if let Some(e) = target {
                    let hp = (e.hp / world.max_hp(defs, e).max(1.0)).clamp(0.0, 1.0);
                    self.cities.push(KnownCity { id: e.id, owner: e.owner, pos: e.pos, seen: ctx.now, hp, eyes: -1.0, guards: 0.0, forts: 0.0 });
                }
            }
        }
        let live = |id: EntityId| world.entities.get(id).is_some_and(|e| !e.dead && world.is_enemy(me, e.owner));
        self.defence.retain(|d| live(d.0));
        // stable order (by id) so target selection never depends on discovery order quirks
        self.cities.sort_by_key(|c| c.id);
    }

    /// Remembered land army power of one enemy.
    pub fn army_power(&self, owner: PlayerId) -> f32 {
        self.units.iter().filter(|u| u.owner == owner && u.land).map(|u| u.power).sum()
    }

    /// Remembered land army power of the strongest enemy.
    pub fn strongest_army(&self) -> f32 {
        let mut per = [0.0f32; crate::ids::MAX_PLAYERS];
        for u in self.units.iter().filter(|u| u.land) {
            if let Some(p) = per.get_mut(u.owner as usize) {
                *p += u.power;
            }
        }
        per.iter().copied().fold(0.0, f32::max)
    }

    /// Remember the defence a wave met at a city.
    pub fn record_defence(&mut self, city: EntityId, power: f32) {
        match self.defence.iter_mut().find(|d| d.0 == city) {
            Some(d) => d.1 = d.1.max(power),
            None => self.defence.push((city, power)),
        }
    }

    pub fn defence_at(&self, city: EntityId) -> f32 {
        self.defence.iter().find(|d| d.0 == city).map_or(0.0, |d| d.1)
    }

    /// Has any fighter of this enemy been seen in the memory window?
    pub fn knows_army(&self, owner: PlayerId) -> bool {
        self.units.iter().any(|u| u.owner == owner)
    }

}
