//! Procedural map generation.
//!
//! Public API:
//! * `generate(defs, kind, size, players, seed) -> GeneratedMap` — terrain,
//!   heights, forests, ore/oil/fish/rare deposits, and one start position per
//!   player (fair spacing, each with buildable land for a city, nearby forest,
//!   ore, farmland, and on water maps a coast).
//! * `generate_sized(defs, kind, edge, players, seed)` — same with an explicit edge length.
//! * `describe(kind) -> &'static str` — one-line description for the setup screen.
//! * `traits(kind) -> KindTraits` — what the kind guarantees (land-connected
//!   starts, starts on separate islands, coast at every start, border terrain).
//! * `check_start(defs, kind, &map, start) -> StartCheck` — what one start offers.
//! * `validate(defs, kind, &GeneratedMap) -> Result<(), String>` — checks every guarantee.
//!
//! Guarantees for every start `s` (centre of the capital footprint):
//! the city footprint (and the 4×4 around `s`) is buildable, forest- and
//! deposit-free; ≥ 5 non-overlapping 3×3 farm sites within 9 tiles; a forest
//! patch of ≥ 16 tiles 7–16 tiles away; ≥ 2 ore veins (with a 2×2 mine site)
//! 8–18 tiles away; ≥ 1 rare 12–25 tiles away (when the data defines rares);
//! on Islands/Archipelago/Lakes/Continental a coast within 22 tiles and a
//! dock site inside the capital's starting borders (`dock_radius`, ~12 tiles:
//! docks are own-territory buildings) touching water with room for boats
//! (≥ 24 tiles) and a fish shoal on that water within the dock's gather radius. All of it is reachable
//! by land from `s`. On land-connected kinds all starts are mutually reachable
//! by land; on Islands/Archipelago no two starts share an island. The outer 2
//! tiles are the kind's base terrain. Map-wide: ore veins are 2–4 tile
//! clusters with a mine site, land oil has room for a 2×2 well, rares come to
//! 2–4 per player.
//!
//! Pipeline (deterministic from `seed`, identical for any thread count):
//! 1. `layout` — starts (spread with square/ring/best-candidate layouts) and
//!    kind features: player islands, lakes, oases, landmass sites + bridges, rivers.
//! 2. `fields` — warped fBm elevation, ridged mountains, climate and vegetation
//!    noise, computed row-parallel with rayon.
//! 3. `post::terrain` — water depth, mountains/hills, beaches, marsh, biomes,
//!    forests, 2-tile border; `post::cleanup` — mountain-locked pockets, land bridges.
//! 4. `deposits` — map-wide ore veins, oil, fish, rares.
//! 5. `starts::secure` — home features per start, validated and repaired;
//!    `deposits::tidy` drops deposits nobody could work.
//! 6. `post::heights` — render heights (water < 0, mountains up to ~6).
//!
//! Should the repairs ever leave a guarantee unmet, `generate` rebuilds the
//! map from a seed derived from the requested one (at most `MAX_ATTEMPTS`
//! passes), so the result is still a pure function of the arguments.

mod deposits;
mod fields;
mod grid;
mod kinds;
mod layout;
mod noise;
mod post;
mod starts;

pub use kinds::{describe, traits, KindTraits};
pub use starts::{check_start, dock_radius, validate, StartCheck};

use crate::defs::Defs;
use crate::map::{Map, MapKind, MapSize};
use crate::rng::Rng;
use glam::Vec2;

pub struct GeneratedMap {
    pub map: Map,
    /// Start position (centre of the capital footprint) per player slot.
    pub starts: Vec<Vec2>,
}

/// Shared generator state passed between the stages.
pub(crate) struct Gen<'a> {
    pub defs: &'a Defs,
    pub kind: MapKind,
    pub p: kinds::Params,
    pub n: i32,
    pub lay: layout::Layout,
    pub f: Vec<fields::Field>,
    /// River mask: 0 none, 1 river, 2 ford.
    pub river: Vec<u8>,
    pub map: Map,
    pub rng: Rng,
    /// Ridge thresholds for mountains and hills.
    pub mt: f32,
    pub ht: f32,
}

/// Generation attempts per call: should the repair pass ever leave a start
/// short of its guarantees, the map is rebuilt from a seed derived from the
/// requested one (still fully deterministic).
pub const MAX_ATTEMPTS: u32 = 3;

pub fn generate(defs: &Defs, kind: MapKind, size: MapSize, players: usize, seed: u64) -> GeneratedMap {
    generate_sized(defs, kind, size.tiles(), players, seed)
}

/// Generate a square map with an explicit edge length (clamped to 96..=512).
pub fn generate_sized(defs: &Defs, kind: MapKind, edge: u32, players: usize, seed: u64) -> GeneratedMap {
    let mut attempt = 0;
    loop {
        let s = if attempt == 0 { seed } else { seed ^ (attempt as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) };
        let g = build(defs, kind, edge, players, s);
        attempt += 1;
        if attempt >= MAX_ATTEMPTS || validate(defs, kind, &g).is_ok() {
            return g;
        }
    }
}

/// One deterministic pass of the pipeline (see the module docs).
fn build(defs: &Defs, kind: MapKind, edge: u32, players: usize, seed: u64) -> GeneratedMap {
    let n = edge.clamp(96, 512);
    let mut rng = Rng::new(seed ^ 0x6d61_7067_656e);
    let p = kinds::params(kind);
    let city_fp = starts::city_footprint(defs);
    let mut lay = layout::build(kind, n, players, &mut rng.fork(1));
    // a start is the exact centre of the capital footprint
    for s in lay.starts.iter_mut() {
        *s = Map::footprint_center(Map::footprint_origin(*s, city_fp), city_fp);
    }
    let seeds = fields::Seeds::new(&mut rng.fork(2));
    let f = fields::compute(kind, &p, &lay, &seeds, n);
    let mut g = Gen {
        defs,
        kind,
        p,
        n: n as i32,
        lay,
        f,
        river: Vec::new(),
        map: Map::new(n, n),
        rng: rng.fork(3),
        mt: 1.0,
        ht: 1.0,
    };
    post::terrain(&mut g);
    post::cleanup(&mut g);
    deposits::place(&mut g);
    starts::secure(&mut g);
    post::heights(&mut g);
    GeneratedMap { map: g.map, starts: g.lay.starts }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The repair pass itself (no reseeding) must fix these layouts.
    #[test]
    fn repairs_hold_without_reseeding() {
        let d = crate::data::load_embedded();
        let cases = [
            // the only shore within 22 tiles of start 1 lay behind a coastal
            // mountain range: no dock site could be made from reachable shore
            (MapKind::Continental, MapSize::Large, 8, 3_031_933u64),
            // a lone start far inland gets a dug pond, which needs its own fish
            // (sea fish across a land strip are out of a pond dock's reach)
            (MapKind::Continental, MapSize::Small, 1, 1_205_928),
            (MapKind::Continental, MapSize::Large, 1, 3_134_663),
        ];
        for (kind, size, players, seed) in cases {
            let g = build(&d, kind, size.tiles(), players, seed);
            if let Err(e) = validate(&d, kind, &g) {
                panic!("{kind:?} {size:?} {players}p seed {seed}:\n{e}");
            }
        }
    }

    /// A request that cannot be satisfied still returns after `MAX_ATTEMPTS`.
    #[test]
    fn impossible_requests_return() {
        let d = crate::data::load_embedded();
        let g = generate_sized(&d, MapKind::Islands, 96, 16, 1);
        assert_eq!(g.starts.len(), 16);
    }
}
