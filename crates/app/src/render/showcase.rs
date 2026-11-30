//! `--scene showcase`: a hand-built world with one of every unit and building
//! model (cities in all eight eras, all wonder shapes), forests of every tree
//! type, deposits, water with ships, damaged and under-construction entities,
//! projectiles and a few explosions — for screenshot verification.
//!
//! Model keys missing from the loaded content get synthetic defs appended to a
//! copy of `Defs`, so the scene works with placeholder or full data.

use super::models::{canonical_footprint, key_domain, BUILDING_KEYS, UNIT_KEYS, WONDER_SHAPES};
use super::PlacementGhost;
use glam::{IVec2, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat::Projectile;
use sovereign_sim::systems::fog::{EXPLORED, UNEXPLORED, VISIBLE};

pub struct Showcase {
    pub defs: Defs,
    pub world: World,
    pub selection: Vec<EntityId>,
    pub hovered: Option<EntityId>,
    pub ghost: Option<PlacementGhost>,
    pub events: Vec<GameEvent>,
    /// Suggested camera target and distance.
    pub focus: Vec2,
    pub distance: f32,
}

pub const MAP_W: u32 = 100;
pub const MAP_H: u32 = 62;
const WATER_Y: i32 = 48;

fn class_for(key: &str) -> (UnitClass, ArmorClass, u8) {
    use ArmorClass as A;
    use UnitClass as C;
    match key {
        "worker" => (C::Worker, A::Civilian, 0),
        "scholar" => (C::Scholar, A::Civilian, 0),
        "caravan" => (C::Caravan, A::Civilian, 1),
        "fishing_boat" => (C::FishingBoat, A::Ship, 0),
        "scout" => (C::Scout, A::Cavalry, 0),
        "spy" => (C::Spy, A::Infantry, 3),
        "supply" => (C::Supply, A::Siege, 1),
        "leader" => (C::Leader, A::Infantry, 0),
        "club" => (C::LightInfantry, A::Infantry, 0),
        "spear" => (C::HeavyInfantry, A::Infantry, 0),
        "sword" => (C::LightInfantry, A::Infantry, 2),
        "bow" => (C::RangedInfantry, A::Ranged, 0),
        "crossbow" => (C::RangedInfantry, A::Ranged, 3),
        "musket" => (C::RangedInfantry, A::Ranged, 4),
        "rifle" => (C::RangedInfantry, A::Ranged, 5),
        "mg" => (C::RangedInfantry, A::Ranged, 6),
        "rocket_inf" => (C::HeavyInfantry, A::Infantry, 6),
        "cav_light" => (C::LightCavalry, A::Cavalry, 1),
        "cav_heavy" => (C::HeavyCavalry, A::Cavalry, 3),
        "cav_ranged" => (C::RangedCavalry, A::Cavalry, 2),
        "chariot" => (C::HeavyCavalry, A::Cavalry, 1),
        "elephant" => (C::HeavyCavalry, A::Cavalry, 2),
        "ram" => (C::Siege, A::Siege, 1),
        "catapult" => (C::Siege, A::Siege, 2),
        "trebuchet" => (C::Siege, A::Siege, 3),
        "cannon" => (C::Artillery, A::Siege, 4),
        "artillery" => (C::Artillery, A::Siege, 6),
        "rocket_artillery" => (C::Artillery, A::Armored, 7),
        "aa_gun" => (C::AntiAir, A::Siege, 6),
        "armored_car" => (C::LightCavalry, A::Armored, 6),
        "tank" => (C::Armor, A::Armored, 6),
        "galley" => (C::LightShip, A::Ship, 1),
        "frigate" => (C::HeavyShip, A::Ship, 4),
        "ironclad" => (C::HeavyShip, A::Ship, 5),
        "destroyer" => (C::LightShip, A::Ship, 6),
        "battleship" => (C::HeavyShip, A::Ship, 6),
        "submarine" => (C::Submarine, A::Ship, 6),
        "fighter" => (C::Fighter, A::Aircraft, 6),
        "jet" => (C::Fighter, A::Aircraft, 7),
        "bomber" => (C::Bomber, A::Aircraft, 6),
        _ => (C::Helicopter, A::Aircraft, 7),
    }
}

fn radius_for(key: &str) -> f32 {
    match key {
        "battleship" | "frigate" | "galley" | "destroyer" | "ironclad" => 0.9,
        "submarine" | "fishing_boat" => 0.6,
        "elephant" | "trebuchet" | "tank" | "rocket_artillery" | "bomber" => 0.65,
        "ram" | "catapult" | "cannon" | "artillery" | "aa_gun" | "armored_car" | "caravan" | "supply" | "chariot" | "fighter" | "jet"
        | "helicopter" => 0.55,
        "cav_light" | "cav_heavy" | "cav_ranged" | "scout" => 0.45,
        _ => 0.32,
    }
}

/// Copy of `base` with synthetic defs for every model key the content does not use yet.
pub fn augmented_defs(base: &Defs) -> Defs {
    let mut d = base.clone();
    let line0 = UnitLineId(0);
    let line_id = d.unit_lines.first().map(|l| l.id.clone()).unwrap_or_default();
    for key in UNIT_KEYS {
        if d.units.iter().any(|u| u.model == *key) {
            continue;
        }
        let (class, armor_class, era) = class_for(key);
        let ranged = matches!(
            class,
            UnitClass::RangedInfantry | UnitClass::RangedCavalry | UnitClass::Artillery | UnitClass::Siege | UnitClass::Armor | UnitClass::AntiAir
        ) || key_domain(key) != Domain::Land;
        let id = format!("showcase_{key}");
        d.unit_ids.insert(id.clone(), UnitTypeId(d.units.len() as u16));
        d.units.push(UnitDef {
            id,
            name: key.replace('_', " "),
            line: line_id.clone(),
            era,
            class,
            armor_class,
            domain: key_domain(key),
            hp: 100.0,
            speed: 2.0,
            sight: 6.0,
            radius: radius_for(key),
            pop: 1,
            attack: Some(AttackDef { damage: 5.0, range: if ranged { 6.0 } else { 0.6 }, cooldown: 1.5, ..Default::default() }),
            model: key.to_string(),
            ..Default::default()
        });
        d.unit_line.push(line0);
    }
    let add_building = |d: &mut Defs, id: String, model: String, category: BuildingCategory, fp: u8, is_city: bool| {
        d.building_ids.insert(id.clone(), BuildingTypeId(d.buildings.len() as u16));
        d.buildings.push(BuildingDef {
            id,
            name: model.replace('_', " "),
            category,
            hp: 1000.0,
            footprint: (fp, fp),
            sight: 6.0,
            is_city,
            model,
            ..Default::default()
        });
        d.building_trains.push(Vec::new());
        d.building_techs.push(Vec::new());
        d.building_requires.push(None);
    };
    for key in BUILDING_KEYS {
        if d.buildings.iter().any(|b| b.model == *key) {
            continue;
        }
        let cat = match *key {
            "farm" | "lumber_camp" | "mine" | "oil_well" | "market" | "granary" | "lumber_mill" | "foundry" | "factory" => BuildingCategory::Economy,
            "academy" | "temple" => BuildingCategory::Research,
            "tower" | "fort" => BuildingCategory::Defense,
            "capitol" => BuildingCategory::Government,
            "city" => BuildingCategory::City,
            _ => BuildingCategory::Military,
        };
        add_building(&mut d, format!("showcase_{key}"), key.to_string(), cat, canonical_footprint(key) as u8, *key == "city");
    }
    for shape in WONDER_SHAPES {
        let key = format!("wonder_{shape}");
        if d.buildings.iter().any(|b| b.model == key) {
            continue;
        }
        add_building(&mut d, format!("showcase_{key}"), key, BuildingCategory::Wonder, 5, false);
    }
    d
}

fn unit_by_model(d: &Defs, key: &str) -> Option<UnitTypeId> {
    d.units.iter().position(|u| u.model == key).map(|i| UnitTypeId(i as u16))
}

fn building_by_model(d: &Defs, key: &str) -> Option<BuildingTypeId> {
    d.buildings.iter().position(|b| b.model == key).map(|i| BuildingTypeId(i as u16))
}

fn paint(world: &mut World, x0: i32, y0: i32, x1: i32, y1: i32, f: impl Fn(i32, i32, &mut Tile)) {
    for y in y0.max(0)..y1.min(world.map.h as i32) {
        for x in x0.max(0)..x1.min(world.map.w as i32) {
            f(x, y, world.map.tile_mut(x, y));
        }
    }
}

/// Build the showcase world. With `fog`, player 0 sees the west part, has explored a band, and the east is unexplored.
pub fn build(base: &Defs, fog: bool) -> Showcase {
    let defs = augmented_defs(base);
    let mut world = World::new_flat(&defs, MAP_W, MAP_H, 8);
    for (i, p) in world.players.iter_mut().enumerate() {
        p.era = i as u8;
    }
    let h = |x: i32, y: i32| ((x as f32 * 0.31).sin() * (y as f32 * 0.27).cos()) * 0.12 + 0.35;

    // ---- terrain ----------------------------------------------------------------
    paint(&mut world, 0, 0, MAP_W as i32, MAP_H as i32, |x, y, t| {
        t.terrain = Terrain::Grass;
        t.height = h(x, y);
    });
    // plains band and hills in the north-east
    paint(&mut world, 56, 0, 86, 16, |_, _, t| t.terrain = Terrain::Plains);
    paint(&mut world, 86, 0, 100, 18, |x, y, t| {
        let d = ((x as f32 - 94.0).powi(2) + (y as f32 - 7.0).powi(2)).sqrt();
        t.terrain = if d < 3.5 { Terrain::Mountain } else { Terrain::Hills };
        t.height = (4.5 - d * 0.55).max(0.6);
    });
    // beach + sea
    paint(&mut world, 0, WATER_Y - 2, MAP_W as i32, WATER_Y, |_, _, t| {
        t.terrain = Terrain::Sand;
        t.height = 0.14;
    });
    paint(&mut world, 0, WATER_Y, MAP_W as i32, MAP_H as i32, |x, y, t| {
        let deep = y > WATER_Y + 4 + ((x as f32 * 0.4).sin() * 1.5) as i32;
        t.terrain = if deep { Terrain::DeepWater } else { Terrain::ShallowWater };
        t.height = if deep { -1.2 } else { -0.35 };
    });
    // a small island
    paint(&mut world, 70, 53, 76, 58, |_, _, t| {
        t.terrain = Terrain::Sand;
        t.height = 0.2;
    });
    // forests of every biome on the east side
    paint(&mut world, 64, 18, 86, 34, |x, y, t| {
        let n = ((x * 7 + y * 13) % 5) as u8;
        t.forest = 1 + (n % 3);
        if (x + y) % 9 == 0 {
            t.forest = 0;
        }
    });
    paint(&mut world, 86, 18, 100, 32, |x, y, t| {
        t.terrain = Terrain::Snow;
        t.height = 0.5 + ((x + y) % 3) as f32 * 0.05;
        t.forest = if (x * 3 + y) % 4 == 0 { 0 } else { 2 };
    });
    paint(&mut world, 86, 32, 100, 44, |_, _, t| {
        t.terrain = Terrain::Tundra;
        t.forest = 2;
    });
    paint(&mut world, 60, 36, 72, 46, |x, y, t| {
        t.terrain = Terrain::Desert;
        t.forest = if (x + y * 2) % 3 == 0 { 1 } else { 0 };
    });
    paint(&mut world, 72, 36, 86, 46, |x, y, t| {
        t.terrain = Terrain::Marsh;
        t.height = 0.12;
        t.forest = if (x * 5 + y) % 3 == 0 { 0 } else { 1 };
    });
    // deposits
    paint(&mut world, 60, 3, 65, 7, |x, y, t| {
        if (x + y) % 2 == 0 {
            t.deposit = Some(DepositKind::Ore)
        }
    });
    paint(&mut world, 67, 3, 71, 6, |x, y, t| {
        if (x * y) % 3 != 1 {
            t.deposit = Some(DepositKind::Oil)
        }
    });
    for (i, x) in (73..85).step_by(2).enumerate() {
        world.map.tile_mut(x, 5).deposit = Some(DepositKind::Rare(i as u8));
    }
    for (x, y) in [(20, 53), (24, 55), (45, 56), (50, 52), (60, 57), (80, 52), (85, 56)] {
        world.map.tile_mut(x, y).deposit = Some(DepositKind::Fish);
    }

    let mut selection = Vec::new();

    // ---- cities: one per era, each owned by a different player -----------------------
    let city_bt = building_by_model(&defs, "city").or_else(|| defs.city_building());
    if let Some(bt) = city_bt {
        for era in 0..8u8 {
            let id = world.spawn_building(&defs, era, bt, IVec2::new(3 + era as i32 * 6, 2), true);
            if era == 3 {
                selection.push(id);
            }
        }
    }

    // ---- wonders ------------------------------------------------------------------------
    for (i, shape) in WONDER_SHAPES.iter().enumerate() {
        if let Some(bt) = building_by_model(&defs, &format!("wonder_{shape}")) {
            let owner = (i % 3) as PlayerId;
            let id = world.spawn_building(&defs, owner, bt, IVec2::new(3 + i as i32 * 7 % 70, if i < 10 { 9 } else { 15 }), true);
            if i == 9 {
                // a wonder under construction
                let e = world.entities.get_mut(id).unwrap();
                let b = e.b_mut();
                b.constructed = false;
                b.build_progress = 0.55;
                e.hp = 400.0;
            }
        }
    }

    // ---- regular buildings: two rows ----------------------------------------------------------
    let mut slot = 0;
    for key in BUILDING_KEYS.iter().filter(|k| **k != "city" && **k != "dock") {
        let Some(bt) = building_by_model(&defs, key) else { continue };
        let row = slot / 10;
        let col = slot % 10;
        let origin = IVec2::new(3 + col * 6, 17 + row * 6);
        let owner = if *key == "barracks" { 0 } else { (slot % 3) as PlayerId };
        let id = world.spawn_building(&defs, owner, bt, origin, true);
        let max = world.max_hp(&defs, world.entities.get(id).unwrap());
        let e = world.entities.get_mut(id).unwrap();
        match *key {
            "barracks" => {
                e.b_mut().rally = Some(e.pos + Vec2::new(4.0, 2.5));
                selection.push(id);
            }
            "market" | "stable" => e.hp = max * 0.35,
            "foundry" => {
                let b = e.b_mut();
                b.constructed = false;
                b.build_progress = 0.3;
            }
            "range" => {
                let b = e.b_mut();
                b.constructed = false;
                b.build_progress = 0.75;
            }
            _ => {}
        }
        slot += 1;
    }
    // dock on the shore
    if let Some(bt) = building_by_model(&defs, "dock") {
        world.spawn_building(&defs, 1, bt, IVec2::new(48, WATER_Y - 2), true);
    }

    // ---- units ----------------------------------------------------------------------------------
    let mut land = 0;
    let mut ship = 0;
    let mut air = 0;
    let mut hovered = None;
    let mut unit_ids: Vec<(String, EntityId)> = Vec::new();
    for key in UNIT_KEYS {
        let Some(ut) = unit_by_model(&defs, key) else { continue };
        let (pos, owner) = match key_domain(key) {
            Domain::Land => {
                let p = Vec2::new(4.0 + (land % 12) as f32 * 2.3, 31.0 + (land / 12) as f32 * 3.2);
                land += 1;
                (p, (land % 3) as PlayerId)
            }
            Domain::Water => {
                let p = Vec2::new(8.0 + ship as f32 * 4.6, WATER_Y as f32 + 5.5 + (ship % 2) as f32 * 2.0);
                ship += 1;
                (p, (ship % 3) as PlayerId)
            }
            Domain::Air => {
                let p = Vec2::new(36.0 + air as f32 * 4.0, 40.5);
                air += 1;
                (p, (air % 3) as PlayerId)
            }
        };
        let id = world.spawn_unit(&defs, owner, ut, pos);
        let e = world.entities.get_mut(id).unwrap();
        e.facing = 0.25;
        unit_ids.push((key.to_string(), id));
        match *key {
            "spear" | "sword" | "bow" => selection.push(id),
            "tank" | "cav_heavy" | "frigate" => e.hp *= 0.55,
            "catapult" | "galley" => e.hp *= 0.22,
            "musket" => hovered = Some(id),
            _ => {}
        }
    }
    // a patrol on the hill slopes (ground placement and rings on steep terrain)
    for (i, key) in ["sword", "spear", "bow", "cav_light", "worker", "musket", "tank", "catapult"].iter().enumerate() {
        let Some(ut) = unit_by_model(&defs, key) else { continue };
        let a = i as f32 * 0.785;
        let id = world.spawn_unit(&defs, 2, ut, Vec2::new(94.0 + a.cos() * 4.6, 8.0 + a.sin() * 4.6));
        world.entities.get_mut(id).unwrap().facing = a + 1.57;
        if i % 3 == 0 {
            selection.push(id);
        }
    }
    if let Some(bt) = building_by_model(&defs, "tower") {
        let id = world.spawn_building(&defs, 2, bt, IVec2::new(88, 13), true);
        selection.push(id);
    }
    let uid = |k: &str| unit_ids.iter().find(|(kk, _)| kk == k).map(|(_, id)| *id);

    // ---- projectiles -------------------------------------------------------------------------
    let mut proj = |src: Option<EntityId>, from: Vec2, to: Vec2, frac: f32, fx: AttackFx, arc: f32| {
        world.projectiles.push(Projectile {
            owner: 0,
            source: src.unwrap_or(EntityId::INVALID),
            target: None,
            pos: from.lerp(to, frac),
            dest: to,
            start: from,
            speed: 12.0,
            damage: 1.0,
            splash: 0.0,
            fx,
            arc,
            source_kind: None,
            age: 0.0,
        });
    };
    proj(uid("bow"), Vec2::new(10.0, 31.0), Vec2::new(18.0, 35.0), 0.4, AttackFx::Arrow, 1.2);
    proj(uid("bow"), Vec2::new(10.0, 31.5), Vec2::new(18.0, 36.0), 0.6, AttackFx::Arrow, 1.2);
    proj(uid("cannon"), Vec2::new(12.0, 38.0), Vec2::new(26.0, 30.0), 0.45, AttackFx::Shell, 2.5);
    proj(uid("rocket_artillery"), Vec2::new(16.0, 40.0), Vec2::new(30.0, 35.0), 0.5, AttackFx::Rocket, 2.0);
    proj(uid("bomber"), Vec2::new(44.0, 40.5), Vec2::new(46.0, 36.0), 0.5, AttackFx::Bomb, 0.0);
    proj(uid("submarine"), Vec2::new(30.0, 56.0), Vec2::new(36.0, 53.0), 0.5, AttackFx::Torpedo, 0.0);
    proj(uid("rifle"), Vec2::new(20.0, 34.0), Vec2::new(28.0, 31.0), 0.5, AttackFx::Bullet, 0.0);

    // ---- effects -----------------------------------------------------------------------------
    let events = vec![
        GameEvent::Hit { target: EntityId::INVALID, pos: Vec2::new(32.0, 44.0), damage: 50.0, fx: AttackFx::Bomb },
        GameEvent::Hit { target: EntityId::INVALID, pos: Vec2::new(26.0, 44.5), damage: 30.0, fx: AttackFx::Shell },
        GameEvent::Died { id: EntityId::INVALID, owner: 2, pos: Vec2::new(40.0, 44.5), was_building: true, killer: Some(0) },
        GameEvent::Died { id: EntityId::INVALID, owner: 1, pos: Vec2::new(20.0, 44.0), was_building: false, killer: Some(0) },
        GameEvent::Hit { target: EntityId::INVALID, pos: Vec2::new(40.0, 54.0), damage: 30.0, fx: AttackFx::Torpedo },
        GameEvent::Attack {
            attacker: uid("rifle").unwrap_or(EntityId::INVALID),
            target: EntityId::INVALID,
            from: Vec2::new(20.0, 34.0),
            to: Vec2::new(27.0, 31.0),
            fx: AttackFx::Bullet,
        },
        GameEvent::Attack {
            attacker: uid("cannon").unwrap_or(EntityId::INVALID),
            target: EntityId::INVALID,
            from: Vec2::new(12.0, 38.0),
            to: Vec2::new(26.0, 30.0),
            fx: AttackFx::Shell,
        },
        GameEvent::Hit { target: EntityId::INVALID, pos: Vec2::new(14.0, 44.0), damage: 10.0, fx: AttackFx::Melee },
    ];

    // ---- territory around every building --------------------------------------------------------
    let owners: Vec<(Vec2, PlayerId, f32)> = world
        .entities
        .iter()
        .filter(|e| e.is_building())
        .map(|e| {
            let fp = defs.building(e.building_type().unwrap()).footprint.0 as f32;
            (e.pos, e.owner, fp * 0.5 + 2.5)
        })
        .collect();
    for y in 0..MAP_H as i32 {
        for x in 0..MAP_W as i32 {
            let c = Map::center(IVec2::new(x, y));
            let mut best: Option<(f32, PlayerId)> = None;
            for &(p, o, r) in &owners {
                let d = (c - p).abs().max_element();
                if d <= r && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, o));
                }
            }
            if let Some((_, o)) = best {
                let i = world.map.idx(x, y);
                if !world.map.tiles[i].terrain.is_water() {
                    world.territory.owner[i] = o;
                }
            }
        }
    }
    world.territory.version += 1;

    // ---- fog of war for player 0 ---------------------------------------------------------------
    if fog {
        world.fog.reveal_all = false;
        let w = MAP_W as i32;
        for y in 0..MAP_H as i32 {
            for x in 0..w {
                let v = if x < 66 {
                    VISIBLE
                } else if x < 82 {
                    EXPLORED
                } else {
                    UNEXPLORED
                };
                world.fog.vis[0][(y * w + x) as usize] = v;
            }
        }
        world.fog.version += 1;
    }

    // ---- placement ghost ---------------------------------------------------------------------
    let ghost = building_by_model(&defs, "market").map(|bt| PlacementGhost { building: bt, origin: IVec2::new(30, 41), valid: true });

    world.rebuild_spatial(&defs);
    Showcase { defs, world, selection, hovered, ghost, events, focus: Vec2::new(40.0, 28.0), distance: 75.0 }
}

/// `--scene stress`: 8 players with 200 units each (1600 total, a mix of every land,
/// sea and air model), cities and a few buildings, for performance checks.
pub fn build_stress(base: &Defs) -> Showcase {
    let defs = augmented_defs(base);
    let n = 192u32;
    let mut world = World::new_flat(&defs, n, n, 8);
    let c = n as f32 * 0.5;
    paint(&mut world, 0, 0, n as i32, n as i32, |x, y, t| {
        t.height = ((x as f32 * 0.13).sin() * (y as f32 * 0.11).cos()) * 0.4 + 0.5;
        let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
        if d < 14.0 {
            t.terrain = Terrain::ShallowWater;
            t.height = -0.6;
        } else if (x * 7 + y * 3) % 11 < 3 && d > 60.0 {
            t.forest = 1 + ((x + y) % 3) as u8;
        }
    });
    let land: Vec<UnitTypeId> = UNIT_KEYS.iter().filter(|k| key_domain(k) == Domain::Land).filter_map(|k| unit_by_model(&defs, k)).collect();
    let ships: Vec<UnitTypeId> = UNIT_KEYS.iter().filter(|k| key_domain(k) == Domain::Water).filter_map(|k| unit_by_model(&defs, k)).collect();
    let air: Vec<UnitTypeId> = UNIT_KEYS.iter().filter(|k| key_domain(k) == Domain::Air).filter_map(|k| unit_by_model(&defs, k)).collect();
    let city_bt = building_by_model(&defs, "city").or_else(|| defs.city_building());
    for p in 0..8u8 {
        world.players[p as usize].era = p;
        let a = p as f32 / 8.0 * std::f32::consts::TAU;
        let home = Vec2::new(c + a.cos() * 60.0, c + a.sin() * 60.0);
        if let Some(bt) = city_bt {
            world.spawn_building(&defs, p, bt, Map::footprint_origin(home, (4, 4)), true);
        }
        let front = Vec2::new(c + a.cos() * 28.0, c + a.sin() * 28.0);
        for i in 0..200 {
            let k = i as f32;
            let (ut, pos) = if i < 12 && !ships.is_empty() {
                (ships[i % ships.len()], Vec2::new(c + (a + k * 0.04).cos() * 8.0, c + (a + k * 0.04).sin() * 8.0))
            } else if i < 20 && !air.is_empty() {
                (air[i % air.len()], front + Vec2::new((k * 1.7).sin(), (k * 1.3).cos()) * 6.0)
            } else {
                let r = (k * 0.618).fract() * 9.0;
                (land[i % land.len()], front + Vec2::new((k * 2.4).cos(), (k * 2.4).sin()) * r)
            };
            let id = world.spawn_unit(&defs, p, ut, pos);
            let e = world.entities.get_mut(id).unwrap();
            e.facing = a + std::f32::consts::PI;
            e.prev_pos = e.pos - Vec2::new(e.facing.cos(), e.facing.sin()) * 0.1;
            if i % 5 == 0 {
                e.hp *= 0.6;
            }
        }
    }
    world.rebuild_spatial(&defs);
    Showcase { defs, world, selection: Vec::new(), hovered: None, ghost: None, events: Vec::new(), focus: Vec2::new(c, c), distance: 90.0 }
}
