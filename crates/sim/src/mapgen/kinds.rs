//! Per-map-kind tuning: climate, relief, vegetation and deposit densities.

use crate::map::{MapKind, Terrain};

/// Structural properties of a map kind (what the generator guarantees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KindTraits {
    /// Every start can reach every other start over land.
    pub land_connected: bool,
    /// Every start is on its own island (no land route between starts).
    pub separated: bool,
    /// Every start has a coast with fish and a dock site within 22 tiles.
    pub needs_coast: bool,
    /// The 2-tile map border is deep water (otherwise it is `base` land).
    pub water_border: bool,
    /// Terrain of the 2-tile map border.
    pub base: Terrain,
}

pub fn traits(kind: MapKind) -> KindTraits {
    use MapKind::*;
    let (land_connected, separated, needs_coast, water_border, base) = match kind {
        Continental => (true, false, true, true, Terrain::DeepWater),
        Highlands => (true, false, false, false, Terrain::Grass),
        Islands => (false, true, true, true, Terrain::DeepWater),
        Lakes => (true, false, true, false, Terrain::Grass),
        Steppe => (true, false, false, false, Terrain::Plains),
        Desert => (true, false, false, false, Terrain::Desert),
        Tundra => (true, false, false, false, Terrain::Tundra),
        Archipelago => (false, true, true, true, Terrain::DeepWater),
        Peninsula => (true, false, false, true, Terrain::DeepWater),
        Rivers => (true, false, false, false, Terrain::Grass),
    };
    KindTraits { land_connected, separated, needs_coast, water_border, base }
}

pub fn describe(kind: MapKind) -> &'static str {
    match kind {
        MapKind::Continental => "One great landmass ringed by sea: open land fronts, coastal fishing and room to expand.",
        MapKind::Highlands => "Rugged hills split by impassable mountain ridges; armies must fight for the passes.",
        MapKind::Islands => "Each nation starts on its own island with small neutral isles between; navies decide the war.",
        MapKind::Lakes => "Green lowlands dotted with great lakes that channel armies and feed fishing fleets.",
        MapKind::Steppe => "Wide open grassland with scattered groves: little cover, long sightlines, fast cavalry wars.",
        MapKind::Desert => "Sand seas and rocky ridges; timber grows only around precious oases, but oil runs deep.",
        MapKind::Tundra => "Frozen plains and snowfields under dense taiga, with bogs and frozen lakes; rich in oil.",
        MapKind::Archipelago => "A maze of small islands and shallow straits; every nation holds one island of its own.",
        MapKind::Peninsula => "Broad land masses split by sea channels and joined only by narrow land bridges.",
        MapKind::Rivers => "Fertile valleys cut by shallow rivers; armies cross only at the fords.",
    }
}

/// Generator tuning for one map kind. Fractions are of land tiles unless noted.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub traits: KindTraits,
    /// Fraction of land that is impassable mountain.
    pub mountain_frac: f32,
    /// Fraction of land that is hills.
    pub hill_frac: f32,
    /// Feature size of ridges (tiles).
    pub ridge_scale: f32,
    /// Large-scale mask so mountains form ranges in some regions only (0 = everywhere).
    pub range_mask: f32,
    /// Fraction of eligible land covered by forest.
    pub forest_frac: f32,
    /// Forest cluster feature size (tiles).
    pub forest_scale: f32,
    /// Maximum forest density.
    pub forest_max: u8,
    /// Marsh tendency near water (0..1).
    pub marsh: f32,
    /// Sand beach tendency (0..1).
    pub beach: f32,
    /// Shallow-water band width around land (tiles).
    pub shallow_w: u16,
    /// Mean temperature (0 cold .. 1 hot) and north–south amplitude.
    pub temp: (f32, f32),
    /// Mean moisture (0 dry .. 1 wet) and noise amplitude.
    pub moist: (f32, f32),
    /// Moisture bonus close to water.
    pub wet_near_water: f32,
    /// Ore veins per 1000 land tiles (excluding home veins).
    pub ore_density: f32,
    /// Land oil deposits per 1000 land tiles.
    pub oil_land: f32,
    /// Offshore oil deposits per 1000 shallow-water tiles.
    pub oil_sea: f32,
    /// Fish shoals per 100 coastal shallow tiles.
    pub fish: f32,
}

pub fn params(kind: MapKind) -> Params {
    use MapKind::*;
    let t = traits(kind);
    let base = Params {
        traits: t,
        mountain_frac: 0.05,
        hill_frac: 0.12,
        ridge_scale: 64.0,
        range_mask: 0.5,
        forest_frac: 0.22,
        forest_scale: 18.0,
        forest_max: 3,
        marsh: 0.25,
        beach: 0.6,
        shallow_w: 2,
        temp: (0.58, 0.3),
        moist: (0.55, 0.28),
        wet_near_water: 0.12,
        ore_density: 1.1,
        oil_land: 0.25,
        oil_sea: 2.0,
        fish: 6.0,
    };
    match kind {
        Continental => Params { temp: (0.58, 0.45), moist: (0.52, 0.32), marsh: 0.3, ..base },
        Highlands => Params {
            mountain_frac: 0.17,
            hill_frac: 0.30,
            ridge_scale: 46.0,
            range_mask: 0.0,
            forest_frac: 0.24,
            forest_scale: 15.0,
            marsh: 0.1,
            beach: 0.2,
            temp: (0.5, 0.2),
            moist: (0.6, 0.2),
            ore_density: 1.7,
            oil_land: 0.15,
            ..base
        },
        Islands => Params {
            mountain_frac: 0.03,
            hill_frac: 0.12,
            forest_frac: 0.26,
            marsh: 0.2,
            beach: 0.9,
            shallow_w: 2,
            temp: (0.72, 0.2),
            moist: (0.62, 0.25),
            ore_density: 1.3,
            oil_sea: 3.0,
            fish: 7.0,
            ..base
        },
        Lakes => Params {
            mountain_frac: 0.03,
            hill_frac: 0.10,
            forest_frac: 0.28,
            marsh: 0.65,
            beach: 0.5,
            shallow_w: 3,
            temp: (0.55, 0.3),
            moist: (0.66, 0.2),
            wet_near_water: 0.22,
            fish: 7.0,
            ..base
        },
        Steppe => Params {
            mountain_frac: 0.02,
            hill_frac: 0.08,
            forest_frac: 0.07,
            forest_scale: 13.0,
            shallow_w: 4,
            forest_max: 2,
            marsh: 0.05,
            beach: 0.3,
            temp: (0.62, 0.2),
            moist: (0.38, 0.3),
            wet_near_water: 0.15,
            ore_density: 0.9,
            oil_land: 0.25,
            ..base
        },
        Desert => Params {
            mountain_frac: 0.06,
            hill_frac: 0.16,
            ridge_scale: 52.0,
            range_mask: 0.3,
            forest_frac: 0.5,
            forest_scale: 8.0,
            forest_max: 2,
            shallow_w: 8,
            marsh: 0.0,
            beach: 0.0,
            temp: (0.86, 0.1),
            moist: (0.08, 0.1),
            wet_near_water: 0.0,
            ore_density: 1.3,
            oil_land: 1.3,
            ..base
        },
        Tundra => Params {
            mountain_frac: 0.05,
            hill_frac: 0.14,
            forest_frac: 0.34,
            forest_scale: 16.0,
            marsh: 0.5,
            beach: 0.15,
            shallow_w: 3,
            temp: (0.21, 0.26),
            moist: (0.55, 0.25),
            wet_near_water: 0.2,
            ore_density: 1.1,
            oil_land: 1.0,
            ..base
        },
        Archipelago => Params {
            mountain_frac: 0.02,
            hill_frac: 0.10,
            forest_frac: 0.24,
            forest_scale: 12.0,
            marsh: 0.15,
            beach: 1.0,
            shallow_w: 2,
            temp: (0.72, 0.2),
            moist: (0.62, 0.25),
            ore_density: 1.4,
            oil_sea: 3.0,
            fish: 7.0,
            ..base
        },
        Peninsula => Params { mountain_frac: 0.04, hill_frac: 0.12, forest_frac: 0.24, marsh: 0.3, temp: (0.58, 0.4), ..base },
        Rivers => Params {
            mountain_frac: 0.04,
            hill_frac: 0.10,
            forest_frac: 0.25,
            marsh: 0.7,
            beach: 0.0,
            shallow_w: 3,
            temp: (0.6, 0.3),
            moist: (0.5, 0.2),
            wet_near_water: 0.35,
            fish: 3.0,
            ..base
        },
    }
}

/// Land biome from temperature and moisture (flat land only).
pub fn biome(temp: f32, moist: f32) -> Terrain {
    if temp < 0.17 {
        Terrain::Snow
    } else if temp < 0.34 {
        Terrain::Tundra
    } else if moist < 0.22 && temp > 0.55 {
        Terrain::Desert
    } else if moist < 0.45 {
        Terrain::Plains
    } else {
        Terrain::Grass
    }
}
