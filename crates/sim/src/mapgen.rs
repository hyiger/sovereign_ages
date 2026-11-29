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
//! on Islands/Archipelago/Lakes/Continental a coast within 22 tiles with fish
//! and a dock site. All of it is reachable by land from `s`. On land-connected
//! kinds all starts are mutually reachable by land; on Islands/Archipelago no
//! two starts share an island. The outer 2 tiles are the kind's base terrain.
//!
//! Pipeline (deterministic from `seed`, identical for any thread count):
//! 1. `layout` — starts (spread with square/ring/best-candidate layouts) and
//!    kind features: player islands, lakes, oases, landmass sites + bridges, rivers.
//! 2. `fields` — warped fBm elevation, ridged mountains, climate and vegetation
//!    noise, computed row-parallel with rayon.
//! 3. `post::terrain` — water depth, mountains/hills, beaches, marsh, biomes,
//!    forests, 2-tile border; `post::cleanup` — mountain-locked pockets, land bridges.
//! 4. `deposits` — map-wide ore veins, oil, fish, rares.
//! 5. `starts::secure` — home features per start, validated and repaired.
//! 6. `post::heights` — render heights (water < 0, mountains up to ~6).

mod deposits;
mod fields;
mod grid;
mod kinds;
mod layout;
mod noise;
mod post;
mod starts;

pub use kinds::{describe, traits, KindTraits};
pub use starts::{check_start, validate, StartCheck};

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
    pub city_fp: (u8, u8),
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

pub fn generate(defs: &Defs, kind: MapKind, size: MapSize, players: usize, seed: u64) -> GeneratedMap {
    generate_sized(defs, kind, size.tiles(), players, seed)
}

/// Generate a square map with an explicit edge length (clamped to 96..=512).
pub fn generate_sized(defs: &Defs, kind: MapKind, edge: u32, players: usize, seed: u64) -> GeneratedMap {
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
        city_fp,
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
