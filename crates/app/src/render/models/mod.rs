//! Procedural model library.
//!
//! Every model is generated at startup from primitives into one shared vertex
//! and index buffer; each model is a draw range. Unit and building defs name a
//! model with their `model` key; unknown or empty keys fall back by
//! `UnitClass` (and era) or `BuildingCategory`. City Centers have one variant
//! per era (`city@0` … `city@7`); keys starting with `wonder_` map to one of ten
//! monumental shapes (by name hint, otherwise by a stable hash of the key).

mod buildings;
mod nature;
pub mod parts;
mod units;
mod wonders;

use super::mesh::{MVertex, MeshBuilder};
use super::util::hash_str;
use bytemuck::{Pod, Zeroable};
use sovereign_sim::prelude::*;
use std::collections::HashMap;
use wgpu::util::DeviceExt;

pub type ModelId = u16;

/// Unit model keys understood by the renderer.
pub const UNIT_KEYS: &[&str] = &[
    "worker",
    "scholar",
    "caravan",
    "fishing_boat",
    "scout",
    "spy",
    "supply",
    "leader",
    "club",
    "spear",
    "sword",
    "bow",
    "crossbow",
    "musket",
    "rifle",
    "mg",
    "rocket_inf",
    "cav_light",
    "cav_heavy",
    "cav_ranged",
    "chariot",
    "elephant",
    "ram",
    "catapult",
    "trebuchet",
    "cannon",
    "artillery",
    "rocket_artillery",
    "aa_gun",
    "armored_car",
    "tank",
    "galley",
    "frigate",
    "ironclad",
    "destroyer",
    "battleship",
    "submarine",
    "fighter",
    "jet",
    "bomber",
    "helicopter",
];

/// Unit keys that are ships (float on the water surface).
pub const SHIP_KEYS: &[&str] = &["fishing_boat", "galley", "frigate", "ironclad", "destroyer", "battleship", "submarine"];
/// Unit keys that are aircraft.
pub const AIR_KEYS: &[&str] = &["fighter", "jet", "bomber", "helicopter"];

/// Building model keys (wonders are separate).
pub const BUILDING_KEYS: &[&str] = &[
    "city",
    "farm",
    "lumber_camp",
    "mine",
    "oil_well",
    "market",
    "academy",
    "temple",
    "granary",
    "lumber_mill",
    "foundry",
    "barracks",
    "range",
    "stable",
    "workshop",
    "dock",
    "tower",
    "fort",
    "capitol",
    "airfield",
    "factory",
];

/// The ten monumental wonder shapes.
pub const WONDER_SHAPES: &[&str] =
    &["ziggurat", "colossus", "domed_hall", "spire", "garden", "observatory", "lighthouse", "arch", "glass_tower", "launch_gantry"];

pub const CITY_ERAS: u8 = 8;

/// Canonical footprint (tiles, square) a building model is authored for.
pub fn canonical_footprint(key: &str) -> f32 {
    match key {
        "city" | "fort" | "airfield" | "factory" => 4.0,
        "lumber_camp" | "mine" | "oil_well" | "tower" => 2.0,
        k if k.starts_with("wonder") => 5.0,
        _ => 3.0,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct Instance {
    /// xyz world position, w = yaw (radians, about +Y).
    pub pos: [f32; 4],
    /// x = horizontal scale, y = vertical scale, z = pitch, w = roll.
    pub xf: [f32; 4],
    /// rgb team colour (linear), a = highlight.
    pub color: [f32; 4],
    /// x = construction clip height in model units (< 0 = none), y = brightness, z = sway, w = mode.
    pub params: [f32; 4],
}

pub const MODE_NORMAL: f32 = 0.0;
pub const MODE_GHOST_OK: f32 = 1.0;
pub const MODE_GHOST_BAD: f32 = 2.0;
pub const MODE_FOLIAGE: f32 = 3.0;
pub const MODE_GLINT: f32 = 4.0;

impl Instance {
    pub fn new(pos: glam::Vec3, yaw: f32, scale: f32, color: glam::Vec3) -> Self {
        Instance {
            pos: [pos.x, pos.y, pos.z, yaw],
            xf: [scale, scale, 0.0, 0.0],
            color: [color.x, color.y, color.z, 0.0],
            params: [-1.0, 1.0, 0.0, MODE_NORMAL],
        }
    }
}

pub fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
    wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Instance>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &ATTRS }
}

pub fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32];
    wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<MVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ATTRS }
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub key: String,
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
    /// Top of the model (model units).
    pub height: f32,
    /// Canonical footprint (tiles) for building models, 0 for others.
    pub footprint: f32,
}

pub struct ModelLib {
    pub vbuf: wgpu::Buffer,
    pub ibuf: wgpu::Buffer,
    pub models: Vec<ModelInfo>,
    by_key: HashMap<String, ModelId>,
    /// Cached resolution per unit type / building type (rebuilt when defs change).
    unit_cache: Vec<ModelId>,
    building_cache: Vec<(ModelId, bool)>,
    defs_key: (usize, usize, usize),
}

/// Every model key generated at startup.
fn all_keys() -> Vec<String> {
    let mut keys: Vec<String> = UNIT_KEYS.iter().map(|s| s.to_string()).collect();
    for k in BUILDING_KEYS {
        if *k == "city" {
            for era in 0..CITY_ERAS {
                keys.push(format!("city@{era}"));
            }
        } else {
            keys.push(k.to_string());
        }
    }
    for w in WONDER_SHAPES {
        keys.push(format!("wonder:{w}"));
    }
    keys.extend(nature::KEYS.iter().map(|s| s.to_string()));
    keys
}

fn build_model(key: &str, b: &mut MeshBuilder) {
    if let Some(era) = key.strip_prefix("city@") {
        buildings::city(b, era.parse().unwrap_or(0));
    } else if let Some(shape) = key.strip_prefix("wonder:") {
        wonders::build(shape, b);
    } else if !units::build(key, b) && !buildings::build(key, b) && !nature::build(key, b) {
        // unknown: a plain crate so the problem is visible but harmless
        b.c(0xaa66cc).block(glam::Vec3::ZERO, glam::Vec3::splat(0.5));
    }
}

impl ModelLib {
    pub fn new(device: &wgpu::Device) -> Self {
        let mut verts: Vec<MVertex> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let mut models = Vec::new();
        let mut by_key = HashMap::new();
        for key in all_keys() {
            let mut b = MeshBuilder::new();
            build_model(&key, &mut b);
            let height = b.bounds().0;
            let footprint = if key.starts_with("city@") {
                canonical_footprint("city")
            } else if key.starts_with("wonder:") {
                5.0
            } else if BUILDING_KEYS.contains(&key.as_str()) {
                canonical_footprint(&key)
            } else {
                0.0
            };
            let info = ModelInfo {
                footprint,
                key: key.clone(),
                first_index: idx.len() as u32,
                index_count: b.idx.len() as u32,
                base_vertex: verts.len() as i32,
                height,
            };
            verts.extend_from_slice(&b.verts);
            idx.extend_from_slice(&b.idx);
            by_key.insert(key, models.len() as ModelId);
            models.push(info);
        }
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("models-vb"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("models-ib"),
            contents: bytemuck::cast_slice(&idx),
            usage: wgpu::BufferUsages::INDEX,
        });
        ModelLib { vbuf, ibuf, models, by_key, unit_cache: Vec::new(), building_cache: Vec::new(), defs_key: (0, 0, 0) }
    }

    pub fn id(&self, key: &str) -> Option<ModelId> {
        self.by_key.get(key).copied()
    }

    /// Model id for a key that is known to exist (panics otherwise — internal keys only).
    pub fn must(&self, key: &str) -> ModelId {
        self.id(key).unwrap_or_else(|| panic!("missing model {key}"))
    }

    pub fn info(&self, id: ModelId) -> &ModelInfo {
        &self.models[id as usize]
    }

    pub fn len(&self) -> usize {
        self.models.len()
    }

    /// Refresh the per-type caches if `defs` changed.
    pub fn sync_defs(&mut self, defs: &Defs) {
        let key = (defs as *const Defs as usize, defs.units.len(), defs.buildings.len());
        if key == self.defs_key {
            return;
        }
        self.defs_key = key;
        self.unit_cache = defs.units.iter().map(|u| self.resolve_unit(u)).collect();
        self.building_cache = defs.buildings.iter().map(|b| self.resolve_building(b)).collect();
    }

    /// Model for a unit type (cached; call `sync_defs` first).
    pub fn unit(&self, ut: UnitTypeId) -> ModelId {
        self.unit_cache.get(ut.idx()).copied().unwrap_or(0)
    }

    /// Model for a building type; cities pick their era variant.
    pub fn building(&self, bt: BuildingTypeId, era: u8) -> ModelId {
        match self.building_cache.get(bt.idx()) {
            Some(&(id, true)) => id + era.min(CITY_ERAS - 1) as ModelId,
            Some(&(id, false)) => id,
            None => 0,
        }
    }

    pub fn resolve_unit(&self, u: &UnitDef) -> ModelId {
        if let Some(id) = self.id(&u.model) {
            if UNIT_KEYS.contains(&u.model.as_str()) {
                return id;
            }
        }
        self.must(unit_fallback(u.class, u.era, u.domain))
    }

    /// (model id, is_city) for a building def.
    pub fn resolve_building(&self, b: &BuildingDef) -> (ModelId, bool) {
        if b.is_city || b.model == "city" {
            return (self.must("city@0"), true);
        }
        if b.model.starts_with("wonder") || (b.category == BuildingCategory::Wonder && !BUILDING_KEYS.contains(&b.model.as_str())) {
            let k = if b.model.is_empty() { b.id.as_str() } else { b.model.as_str() };
            return (self.must(&format!("wonder:{}", wonder_shape(k))), false);
        }
        if BUILDING_KEYS.contains(&b.model.as_str()) {
            if let Some(id) = self.id(&b.model) {
                return (id, false);
            }
        }
        let key = match b.category {
            BuildingCategory::City => return (self.must("city@0"), true),
            BuildingCategory::Economy => match b.gather.as_ref().and_then(|g| g.needs) {
                Some(DepositKind::Ore) => "mine",
                Some(DepositKind::Oil) => "oil_well",
                Some(DepositKind::Forest) => "lumber_camp",
                Some(DepositKind::Fish) => "dock",
                _ => "market",
            },
            BuildingCategory::Military => "barracks",
            BuildingCategory::Research => "academy",
            BuildingCategory::Defense => {
                if b.footprint.0 >= 3 {
                    "fort"
                } else {
                    "tower"
                }
            }
            BuildingCategory::Government => "capitol",
            BuildingCategory::Wonder => unreachable!(),
        };
        (self.must(key), false)
    }
}

/// Pick a wonder shape: by a name hint if the key contains one, otherwise by stable hash.
pub fn wonder_shape(key: &str) -> &'static str {
    const HINTS: &[(&str, &str)] = &[
        ("ziggurat", "ziggurat"),
        ("pyramid", "ziggurat"),
        ("colossus", "colossus"),
        ("statue", "colossus"),
        ("dome", "domed_hall"),
        ("hall", "domed_hall"),
        ("scroll", "domed_hall"),
        ("library", "domed_hall"),
        ("spire", "spire"),
        ("cathedral", "spire"),
        ("obelisk", "spire"),
        ("garden", "garden"),
        ("terrace", "garden"),
        ("observ", "observatory"),
        ("star", "observatory"),
        ("lighthouse", "lighthouse"),
        ("beacon", "lighthouse"),
        ("arch", "arch"),
        ("gate", "arch"),
        ("glass", "glass_tower"),
        ("tower", "glass_tower"),
        ("launch", "launch_gantry"),
        ("gantry", "launch_gantry"),
        ("rocket", "launch_gantry"),
        ("space", "launch_gantry"),
    ];
    let k = key.to_ascii_lowercase();
    for (hint, shape) in HINTS {
        if k.contains(hint) {
            return shape;
        }
    }
    WONDER_SHAPES[hash_str(key) as usize % WONDER_SHAPES.len()]
}

/// Fallback model key for a unit class (era picks period-appropriate gear).
pub fn unit_fallback(class: UnitClass, era: u8, domain: Domain) -> &'static str {
    match class {
        UnitClass::Worker => "worker",
        UnitClass::Scholar => "scholar",
        UnitClass::Caravan => "caravan",
        UnitClass::FishingBoat => "fishing_boat",
        UnitClass::Scout => "scout",
        UnitClass::Spy => "spy",
        UnitClass::Supply => "supply",
        UnitClass::Leader => "leader",
        UnitClass::LightInfantry => match era {
            0 => "club",
            1..=3 => "sword",
            4 => "musket",
            _ => "rifle",
        },
        UnitClass::HeavyInfantry => match era {
            0..=3 => "spear",
            4 => "musket",
            5 => "rifle",
            _ => "rocket_inf",
        },
        UnitClass::RangedInfantry => match era {
            0..=2 => "bow",
            3 => "crossbow",
            4 => "musket",
            5 => "rifle",
            _ => "mg",
        },
        UnitClass::LightCavalry => {
            if era >= 6 {
                "armored_car"
            } else {
                "cav_light"
            }
        }
        UnitClass::HeavyCavalry => match era {
            0..=1 => "chariot",
            2..=5 => "cav_heavy",
            _ => "tank",
        },
        UnitClass::RangedCavalry => {
            if era >= 6 {
                "armored_car"
            } else {
                "cav_ranged"
            }
        }
        UnitClass::Siege => match era {
            0..=1 => "ram",
            2 => "catapult",
            3 => "trebuchet",
            _ => "cannon",
        },
        UnitClass::Artillery => match era {
            0..=3 => "catapult",
            4..=5 => "cannon",
            6 => "artillery",
            _ => "rocket_artillery",
        },
        UnitClass::AntiAir => "aa_gun",
        UnitClass::Armor => "tank",
        UnitClass::LightShip => match era {
            0..=3 => "galley",
            4 => "frigate",
            5 => "ironclad",
            _ => "destroyer",
        },
        UnitClass::HeavyShip => match era {
            0..=4 => "frigate",
            5 => "ironclad",
            _ => "battleship",
        },
        UnitClass::Submarine => "submarine",
        UnitClass::Fighter => {
            if era >= 7 {
                "jet"
            } else {
                "fighter"
            }
        }
        UnitClass::Bomber => "bomber",
        UnitClass::Helicopter => "helicopter",
    }
    .pipe_domain(domain)
}

trait PipeDomain {
    fn pipe_domain(self, d: Domain) -> &'static str;
}

impl PipeDomain for &'static str {
    /// Guard against class/domain mismatches in data (e.g. a "LightShip" on land).
    fn pipe_domain(self, d: Domain) -> &'static str {
        let is_ship = SHIP_KEYS.contains(&self);
        let is_air = AIR_KEYS.contains(&self);
        match d {
            Domain::Water if !is_ship => "galley",
            Domain::Air if !is_air => "fighter",
            Domain::Land if is_ship || is_air => "worker",
            _ => self,
        }
    }
}

/// Domain implied by a unit model key (used by the showcase).
pub fn key_domain(key: &str) -> Domain {
    if SHIP_KEYS.contains(&key) {
        Domain::Water
    } else if AIR_KEYS.contains(&key) {
        Domain::Air
    } else {
        Domain::Land
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_builds_geometry() {
        for key in all_keys() {
            let mut b = MeshBuilder::new();
            build_model(&key, &mut b);
            assert!(b.idx.len() >= 3, "model {key} is empty");
            assert!(b.idx.iter().all(|&i| (i as usize) < b.verts.len()), "model {key} has bad indices");
            assert!(b.verts.iter().all(|v| v.pos.iter().chain(v.normal.iter()).all(|x| x.is_finite())), "model {key} has NaNs");
            let h = b.bounds().0;
            assert!(h > 0.0 && h < 8.0, "model {key} height {h} out of range");
        }
    }

    #[test]
    fn unit_heights_match_the_brief() {
        let h = |k: &str| {
            let mut b = MeshBuilder::new();
            build_model(k, &mut b);
            b.bounds().0
        };
        for k in ["worker", "sword", "bow", "musket", "rifle"] {
            assert!((0.8..1.05).contains(&h(k)), "{k} infantry height {}", h(k));
        }
        for k in ["cav_light", "cav_heavy", "cav_ranged"] {
            assert!((1.05..1.4).contains(&h(k)), "{k} cavalry height {}", h(k));
        }
    }

    #[test]
    fn fallbacks_always_name_a_unit_model() {
        let classes = [
            UnitClass::Worker,
            UnitClass::Scholar,
            UnitClass::Caravan,
            UnitClass::FishingBoat,
            UnitClass::Scout,
            UnitClass::Spy,
            UnitClass::Supply,
            UnitClass::Leader,
            UnitClass::LightInfantry,
            UnitClass::HeavyInfantry,
            UnitClass::RangedInfantry,
            UnitClass::LightCavalry,
            UnitClass::HeavyCavalry,
            UnitClass::RangedCavalry,
            UnitClass::Siege,
            UnitClass::Artillery,
            UnitClass::AntiAir,
            UnitClass::Armor,
            UnitClass::LightShip,
            UnitClass::HeavyShip,
            UnitClass::Submarine,
            UnitClass::Fighter,
            UnitClass::Bomber,
            UnitClass::Helicopter,
        ];
        for c in classes {
            for era in 0..8 {
                for d in [Domain::Land, Domain::Water, Domain::Air] {
                    let k = unit_fallback(c, era, d);
                    assert!(UNIT_KEYS.contains(&k), "{c:?}/{era}/{d:?} -> {k}");
                    assert_eq!(key_domain(k), d, "{c:?}/{era}/{d:?} -> {k} has the wrong domain");
                }
            }
        }
    }

    #[test]
    fn wonder_shapes_are_stable() {
        assert_eq!(wonder_shape("wonder_ziggurat"), "ziggurat");
        assert_eq!(wonder_shape("wonder_tide_colossus"), "colossus");
        let a = wonder_shape("wonder_something_unnamed");
        assert_eq!(a, wonder_shape("wonder_something_unnamed"));
        assert!(WONDER_SHAPES.contains(&a));
    }
}
