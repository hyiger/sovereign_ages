//! The Varn Expanse: static province map of the Grand Campaign plus small
//! geometry helpers used by the rules (adjacency) and the client (drawing,
//! picking, triangulated fills).
//!
//! Map space is 1000 × 700 units, y pointing down (screen convention). Province
//! outlines tile each landmass without overlaps; adjacency (`adj`) includes the
//! sea links listed in `sea_links()`.

use super::provinces::{PROVINCES, SEA_LINKS};
use crate::map::MapKind;
use crate::res::Res;
use serde::{Deserialize, Serialize};

/// Index into `provinces()`.
pub type ProvinceId = u8;

pub const MAP_W: f32 = 1000.0;
pub const MAP_H: f32 = 700.0;
/// Name of the campaign continent.
pub const CONTINENT_NAME: &str = "the Varn Expanse";

/// Strategic terrain of a province. Decides the battle map and combat modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProvinceTerrain {
    Plains,
    Forest,
    Hills,
    Mountains,
    River,
    Lakes,
    Marsh,
    Steppe,
    Desert,
    Tundra,
    Coast,
    Isles,
}

impl ProvinceTerrain {
    pub fn name(self) -> &'static str {
        match self {
            ProvinceTerrain::Plains => "Plains",
            ProvinceTerrain::Forest => "Forest",
            ProvinceTerrain::Hills => "Hills",
            ProvinceTerrain::Mountains => "Mountains",
            ProvinceTerrain::River => "River Valley",
            ProvinceTerrain::Lakes => "Lakelands",
            ProvinceTerrain::Marsh => "Marshes",
            ProvinceTerrain::Steppe => "Steppe",
            ProvinceTerrain::Desert => "Desert",
            ProvinceTerrain::Tundra => "Tundra",
            ProvinceTerrain::Coast => "Coast",
            ProvinceTerrain::Isles => "Isles",
        }
    }

    /// Map preset used for real-time battles fought here.
    pub fn map_kind(self) -> MapKind {
        match self {
            ProvinceTerrain::Plains | ProvinceTerrain::Forest => MapKind::Continental,
            ProvinceTerrain::Hills | ProvinceTerrain::Mountains => MapKind::Highlands,
            ProvinceTerrain::River => MapKind::Rivers,
            ProvinceTerrain::Lakes | ProvinceTerrain::Marsh => MapKind::Lakes,
            ProvinceTerrain::Steppe => MapKind::Steppe,
            ProvinceTerrain::Desert => MapKind::Desert,
            ProvinceTerrain::Tundra => MapKind::Tundra,
            ProvinceTerrain::Coast => MapKind::Peninsula,
            ProvinceTerrain::Isles => MapKind::Islands,
        }
    }

    /// Defender strength multiplier in auto-resolved battles.
    pub fn defense(self) -> f32 {
        match self {
            ProvinceTerrain::Mountains => 1.35,
            ProvinceTerrain::Hills => 1.2,
            ProvinceTerrain::Forest | ProvinceTerrain::Isles => 1.15,
            ProvinceTerrain::Marsh | ProvinceTerrain::River => 1.1,
            ProvinceTerrain::Tundra | ProvinceTerrain::Lakes => 1.05,
            _ => 1.0,
        }
    }

    /// Cavalry effectiveness (open ground favours horsemen).
    pub fn cavalry(self) -> f32 {
        match self {
            ProvinceTerrain::Steppe | ProvinceTerrain::Plains | ProvinceTerrain::Desert => 1.2,
            ProvinceTerrain::Mountains | ProvinceTerrain::Marsh | ProvinceTerrain::Forest => 0.75,
            ProvinceTerrain::Isles => 0.8,
            _ => 1.0,
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            ProvinceTerrain::Plains => "Open farmland. Cavalry ride freely.",
            ProvinceTerrain::Forest => "Dense woods slow horsemen and shelter defenders.",
            ProvinceTerrain::Hills => "Rolling uplands favour the defender.",
            ProvinceTerrain::Mountains => "Passes and peaks: the hardest ground to take.",
            ProvinceTerrain::River => "Fertile valleys cut by fords and bridges.",
            ProvinceTerrain::Lakes => "Lakes split the land into narrow approaches.",
            ProvinceTerrain::Marsh => "Bogs and reeds bog down any assault.",
            ProvinceTerrain::Steppe => "Endless grass, ideal for cavalry.",
            ProvinceTerrain::Desert => "Sand seas with scattered oases.",
            ProvinceTerrain::Tundra => "Frozen plains at the edge of the world.",
            ProvinceTerrain::Coast => "A seaboard province with harbours.",
            ProvinceTerrain::Isles => "Islands reachable only by sea crossings.",
        }
    }
}

/// Special feature of a province. Holding it improves tribute and/or grants
/// starting resources in every battle the owning empire fights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProvinceBonus {
    Granary,
    Timber,
    Ore,
    Port,
    Academy,
    /// A rare resource (index derived from the province, see `rare_index`).
    Rare,
}

impl ProvinceBonus {
    pub fn name(self) -> &'static str {
        match self {
            ProvinceBonus::Granary => "Granary",
            ProvinceBonus::Timber => "Old-growth Timber",
            ProvinceBonus::Ore => "Rich Ore Veins",
            ProvinceBonus::Port => "Harbour",
            ProvinceBonus::Academy => "Ancient Academy",
            ProvinceBonus::Rare => "Rare Resource",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            ProvinceBonus::Granary => "+150 Food in every battle you fight.",
            ProvinceBonus::Timber => "+150 Timber in every battle you fight.",
            ProvinceBonus::Ore => "+150 Ore in every battle you fight.",
            ProvinceBonus::Port => "+1 tribute; +100 Gold in every battle you fight.",
            ProvinceBonus::Academy => "+120 Knowledge in every battle you fight.",
            ProvinceBonus::Rare => "+2 tribute; +100 Gold in every battle you fight.",
        }
    }

    /// Extra tribute per turn.
    pub fn tribute(self) -> u32 {
        match self {
            ProvinceBonus::Port => 1,
            ProvinceBonus::Rare => 2,
            _ => 0,
        }
    }

    /// Starting resources granted to the holder in every battle.
    pub fn battle_res(self) -> Res {
        match self {
            ProvinceBonus::Granary => Res { food: 150.0, ..Res::ZERO },
            ProvinceBonus::Timber => Res { timber: 150.0, ..Res::ZERO },
            ProvinceBonus::Ore => Res { ore: 150.0, ..Res::ZERO },
            ProvinceBonus::Port => Res { gold: 100.0, ..Res::ZERO },
            ProvinceBonus::Academy => Res { knowledge: 120.0, ..Res::ZERO },
            ProvinceBonus::Rare => Res { gold: 100.0, ..Res::ZERO },
        }
    }
}

/// Static description of one province.
#[derive(Debug)]
pub struct ProvinceDef {
    pub name: &'static str,
    pub terrain: ProvinceTerrain,
    /// Base tribute per turn.
    pub tribute: u32,
    pub bonus: Option<ProvinceBonus>,
    /// Landmass index (0 = mainland).
    pub land: u8,
    /// Label / marker anchor (inside the outline).
    pub label: (f32, f32),
    /// Adjacent provinces (land borders and sea links), sorted.
    pub adj: &'static [u8],
    /// Closed outline (last point connects to the first).
    pub outline: &'static [(f32, f32)],
}

pub fn provinces() -> &'static [ProvinceDef] {
    &PROVINCES
}

pub fn province(id: ProvinceId) -> &'static ProvinceDef {
    &PROVINCES[id as usize]
}

pub fn province_count() -> usize {
    PROVINCES.len()
}

/// Adjacencies across water.
pub fn sea_links() -> &'static [(u8, u8)] {
    &SEA_LINKS
}

pub fn is_sea_link(a: ProvinceId, b: ProvinceId) -> bool {
    SEA_LINKS.iter().any(|&(x, y)| (x == a && y == b) || (x == b && y == a))
}

pub fn are_adjacent(a: ProvinceId, b: ProvinceId) -> bool {
    province(a).adj.contains(&b)
}

pub fn province_by_name(name: &str) -> Option<ProvinceId> {
    PROVINCES.iter().position(|p| p.name == name).map(|i| i as ProvinceId)
}

/// Province containing a map-space point.
pub fn province_at(x: f32, y: f32) -> Option<ProvinceId> {
    PROVINCES.iter().position(|p| point_in_polygon(p.outline, (x, y))).map(|i| i as ProvinceId)
}

/// Starting capitals by empire count (4..=6), chosen for balanced regions.
/// The first entry is always the human empire's capital.
pub fn capital_names(empires: usize) -> &'static [&'static str] {
    match empires {
        0..=4 => &["Westerreach", "Iskarrow", "Korvath", "Qessra"],
        5 => &["Westerreach", "Iskarrow", "Korvath", "Ashkaru", "Pellmar"],
        _ => &["Westerreach", "Vel Hadra", "Brannoch", "Tarrow Steppe", "Qessra", "Hesperon"],
    }
}

/// Rare-resource index (into `Defs::rares`) of a `ProvinceBonus::Rare` province.
pub fn rare_index(rare_count: usize, id: ProvinceId) -> Option<usize> {
    if rare_count == 0 || province(id).bonus != Some(ProvinceBonus::Rare) {
        return None;
    }
    Some((id as usize * 7 + 3) % rare_count)
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// Even-odd point-in-polygon test.
pub fn point_in_polygon(poly: &[(f32, f32)], p: (f32, f32)) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > p.1) != (yj > p.1) {
            let x = xi + (p.1 - yi) * (xj - xi) / (yj - yi);
            if p.0 < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Signed area (shoelace). Positive = clockwise on screen (y down).
pub fn signed_area(poly: &[(f32, f32)]) -> f32 {
    let mut a = 0.0f64;
    for i in 0..poly.len() {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % poly.len()];
        a += x0 as f64 * y1 as f64 - x1 as f64 * y0 as f64;
    }
    (a * 0.5) as f32
}

/// Distance from a point to the polygon boundary.
pub fn distance_to_outline(poly: &[(f32, f32)], p: (f32, f32)) -> f32 {
    let mut best = f32::MAX;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (qx, qy) = (a.0 + dx * t - p.0, a.1 + dy * t - p.1);
        best = best.min((qx * qx + qy * qy).sqrt());
    }
    best
}

/// Do segments ab and cd properly cross (interiors intersect, not just touch)?
pub fn segments_cross(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> bool {
    fn orient(p: (f32, f32), q: (f32, f32), r: (f32, f32)) -> f64 {
        (q.0 as f64 - p.0 as f64) * (r.1 as f64 - p.1 as f64) - (q.1 as f64 - p.1 as f64) * (r.0 as f64 - p.0 as f64)
    }
    let (d1, d2, d3, d4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    let eps = 1e-6;
    if d1.abs() < eps || d2.abs() < eps || d3.abs() < eps || d4.abs() < eps {
        return false;
    }
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// Ear-clipping triangulation of a simple polygon (either winding). Returns
/// index triples into `poly`. Degenerate leftovers are fanned so the result
/// always covers the polygon.
pub fn triangulate(poly: &[(f32, f32)]) -> Vec<[u16; 3]> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    if n < 3 {
        return out;
    }
    let sign = if signed_area(poly) >= 0.0 { 1.0 } else { -1.0 };
    let pt = |i: usize| (poly[i].0 as f64, poly[i].1 as f64);
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) * sign;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut guard = 0usize;
    let mut i = 0usize;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i % m], idx[(i + 1) % m]);
        let (a, b, c) = (pt(ia), pt(ib), pt(ic));
        let mut ear = cross(a, b, c) > 1e-9;
        if ear {
            for &k in &idx {
                if k == ia || k == ib || k == ic {
                    continue;
                }
                let p = pt(k);
                if cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0 {
                    ear = false;
                    break;
                }
            }
        }
        if ear {
            out.push([ia as u16, ib as u16, ic as u16]);
            idx.remove(i % m);
            guard = 0;
            i = if i == 0 { 0 } else { i - 1 };
        } else {
            i = (i + 1) % idx.len();
        }
    }
    // remove the last triangle or fan out anything left by numerical trouble
    for k in 1..idx.len().saturating_sub(1) {
        out.push([idx[0] as u16, idx[k] as u16, idx[k + 1] as u16]);
    }
    out
}
