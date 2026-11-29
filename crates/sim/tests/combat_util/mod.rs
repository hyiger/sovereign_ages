//! Shared helpers for the combat integration tests.
//!
//! `base_defs` loads the embedded content and normalises the unit/building types
//! the tests use to known stats, so the tests do not depend on (changing) data
//! numbers. Units are looked up by canonical line id, buildings by canonical id.
#![allow(dead_code)]

use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat;
use std::sync::Arc;

pub fn tier0(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap_or_else(|| panic!("line {line}")).idx()][0]
}

pub fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap_or_else(|| panic!("building {id}"))
}

pub fn targets(land: bool, water: bool, air: bool, buildings: bool) -> Targets {
    Targets { land, water, air, buildings }
}

pub fn melee(damage: f32) -> AttackDef {
    AttackDef { damage, range: 0.6, cooldown: 1.0, targets: targets(true, false, false, true), ..Default::default() }
}

pub fn ranged(damage: f32, range: f32, speed: f32, cooldown: f32) -> AttackDef {
    AttackDef { damage, range, cooldown, projectile_speed: speed, targets: targets(true, true, false, true), ..Default::default() }
}

pub fn unit_mut<'a>(d: &'a mut Defs, line: &str) -> &'a mut UnitDef {
    let u = tier0(d, line);
    &mut d.units[u.idx()]
}

pub fn building_mut<'a>(d: &'a mut Defs, id: &str) -> &'a mut BuildingDef {
    let b = bt(d, id);
    &mut d.buildings[b.idx()]
}

fn reset_unit(d: &mut Defs, line: &str, f: impl FnOnce(&mut UnitDef)) {
    let u = unit_mut(d, line);
    let mut n = UnitDef {
        id: u.id.clone(),
        name: u.name.clone(),
        line: u.line.clone(),
        era: u.era,
        nation: None,
        pop: 1,
        speed: 2.0,
        sight: 8.0,
        radius: 0.35,
        train_time: 10.0,
        ..Default::default()
    };
    f(&mut n);
    *u = n;
}

pub fn base_defs() -> Defs {
    let mut d = sovereign_sim::data::load_embedded();
    for n in &mut d.nations {
        n.powers.clear();
    }
    d.rules.ticks_per_second = 20;
    d.rules.capture_hp_frac = 0.25;
    d.rules.capture_time = 6.0;
    d.rules.idle_heal_frac = 0.0;

    reset_unit(&mut d, "heavy_inf", |u| {
        u.class = UnitClass::HeavyInfantry;
        u.armor_class = ArmorClass::Infantry;
        u.hp = 100.0;
        u.cost = Res { food: 50.0, timber: 30.0, ..Res::ZERO };
        u.attack = Some(melee(10.0));
        u.abilities = vec![Ability::Capture];
        u.model = "spear".into();
    });
    reset_unit(&mut d, "ranged_inf", |u| {
        u.class = UnitClass::RangedInfantry;
        u.armor_class = ArmorClass::Ranged;
        u.hp = 60.0;
        u.sight = 9.0;
        u.attack = Some(ranged(6.0, 6.0, 10.0, 2.0));
        u.model = "bow".into();
    });
    reset_unit(&mut d, "light_cav", |u| {
        u.class = UnitClass::LightCavalry;
        u.armor_class = ArmorClass::Cavalry;
        u.hp = 120.0;
        u.sight = 10.0;
        u.radius = 0.45;
        u.speed = 3.5;
        u.attack = Some(melee(9.0));
        u.model = "cav_light".into();
    });
    reset_unit(&mut d, "siege", |u| {
        u.class = UnitClass::Siege;
        u.armor_class = ArmorClass::Siege;
        u.hp = 200.0;
        u.sight = 9.0;
        u.radius = 0.6;
        u.pop = 2;
        u.attack = Some(AttackDef {
            damage: 40.0,
            range: 7.0,
            cooldown: 4.0,
            splash: 2.0,
            projectile_speed: 8.0,
            targets: targets(true, false, false, true),
            ..Default::default()
        });
        u.model = "catapult".into();
    });
    reset_unit(&mut d, "worker", |u| {
        u.class = UnitClass::Worker;
        u.armor_class = ArmorClass::Civilian;
        u.hp = 40.0;
        u.cost = Res { food: 50.0, ..Res::ZERO };
        u.radius = 0.3;
        u.attack = Some(AttackDef { damage: 2.0, range: 0.6, cooldown: 1.5, targets: targets(true, false, false, false), ..Default::default() });
        u.model = "worker".into();
    });
    reset_unit(&mut d, "scout", |u| {
        u.class = UnitClass::Scout;
        u.armor_class = ArmorClass::Cavalry;
        u.hp = 70.0;
        u.sight = 12.0;
        u.radius = 0.4;
        u.model = "scout".into();
    });
    reset_unit(&mut d, "supply", |u| {
        u.class = UnitClass::Supply;
        u.armor_class = ArmorClass::Siege;
        u.hp = 100.0;
        u.radius = 0.5;
        u.abilities = vec![Ability::Supply { radius: 6.0, heal_per_sec: 2.0 }];
        u.model = "supply".into();
    });
    reset_unit(&mut d, "fishing_boat", |u| {
        u.class = UnitClass::FishingBoat;
        u.armor_class = ArmorClass::Ship;
        u.domain = Domain::Water;
        u.hp = 60.0;
        u.radius = 0.5;
        u.model = "fishing_boat".into();
    });

    let city_attack = AttackDef { damage: 6.0, range: 8.0, cooldown: 2.0, projectile_speed: 18.0, targets: targets(true, true, false, false), ..Default::default() };
    {
        let b = building_mut(&mut d, "city");
        b.hp = 2000.0;
        b.armor = 0.0;
        b.footprint = (4, 4);
        b.garrison = 10;
        b.attack = Some(city_attack.clone());
        b.effects.clear();
        b.category = BuildingCategory::City;
        b.is_city = true;
        b.model = "city".into();
    }
    {
        let b = building_mut(&mut d, "tower");
        b.hp = 800.0;
        b.armor = 0.0;
        b.footprint = (2, 2);
        b.garrison = 3;
        b.attack = Some(city_attack.clone());
        b.effects.clear();
        b.category = BuildingCategory::Defense;
        b.is_city = false;
        b.model = "tower".into();
    }
    for (id, hp, fp, cat) in [
        ("farm", 300.0, (3, 3), BuildingCategory::Economy),
        ("barracks", 1200.0, (3, 3), BuildingCategory::Military),
        ("wonder_ziggurat", 5000.0, (5, 5), BuildingCategory::Wonder),
    ] {
        let b = building_mut(&mut d, id);
        b.hp = hp;
        b.armor = 0.0;
        b.footprint = fp;
        b.attack = None;
        b.effects.clear();
        b.category = cat;
        b.is_city = false;
        b.cost = Res { timber: 100.0, ..Res::ZERO };
    }
    d
}

pub fn defs() -> Arc<Defs> {
    Arc::new(base_defs())
}

pub fn defs_with(f: impl FnOnce(&mut Defs)) -> Arc<Defs> {
    let mut d = base_defs();
    f(&mut d);
    Arc::new(d)
}

/// Give every nation an extra power with these effects (test worlds use nation 0 for everyone).
pub fn add_power(d: &mut Defs, effects: Vec<Effect>) {
    for n in &mut d.nations {
        n.powers.push(PowerDef { name: "test".into(), desc: String::new(), effects: effects.clone() });
    }
}

pub fn world(d: &Defs, players: usize) -> World {
    World::new_flat(d, 64, 64, players)
}

pub fn unit(w: &mut World, d: &Defs, owner: PlayerId, line: &str, pos: Vec2) -> EntityId {
    w.spawn_unit(d, owner, tier0(d, line), pos)
}

/// Spawn a constructed building centred (as closely as the grid allows) on `center`.
pub fn building(w: &mut World, d: &Defs, owner: PlayerId, id: &str, center: Vec2) -> EntityId {
    let b = bt(d, id);
    let origin = Map::footprint_origin(center, d.building(b).footprint);
    w.spawn_building(d, owner, b, origin, true)
}

pub fn ent(w: &World, id: EntityId) -> &Entity {
    w.entities.get(id).expect("entity exists")
}

pub fn ent_mut(w: &mut World, id: EntityId) -> &mut Entity {
    w.entities.get_mut(id).expect("entity exists")
}

pub fn hp(w: &World, id: EntityId) -> f32 {
    ent(w, id).hp
}

pub fn set_order(w: &mut World, id: EntityId, order: Order) {
    ent_mut(w, id).u_mut().order = order;
}

pub fn set_stance(w: &mut World, id: EntityId, stance: Stance) {
    ent_mut(w, id).u_mut().stance = stance;
}

pub fn garrison(w: &mut World, unit: EntityId, building: EntityId) {
    ent_mut(w, unit).u_mut().garrisoned_in = Some(building);
    ent_mut(w, building).b_mut().garrison.push(unit);
}

/// One simulation tick of the combat system only (plus the core bookkeeping Game::step does).
pub fn step(d: &Defs, w: &mut World) {
    w.tick += 1;
    w.time += w.dt(d);
    w.rebuild_spatial(d);
    combat::update(d, w);
    w.refresh_mods(d);
    w.cleanup_dead(d);
}

pub fn steps(d: &Defs, w: &mut World, n: usize) {
    for _ in 0..n {
        step(d, w);
    }
}

pub fn secs(d: &Defs, s: f32) -> usize {
    (s * d.rules.ticks_per_second as f32).round() as usize
}

pub fn count_events(w: &World, f: impl Fn(&GameEvent) -> bool) -> usize {
    w.events.iter().filter(|e| f(e)).count()
}

pub fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}
