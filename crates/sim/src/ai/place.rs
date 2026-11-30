//! Building placement: scan candidate origins around an anchor (normally a
//! city), filter them with cheap tile tests (terrain, forest, occupancy,
//! territory, a free ring so units can walk around, clear city exits), score
//! them by purpose (compact for generic buildings, forest for lumber camps, ore
//! for mines, fish for docks), and confirm the best few with the authoritative
//! `production::can_place`.

use super::view::Ctx;
use crate::defs::DepositKind;
use crate::ids::*;
use crate::map::Map;
use crate::systems::production;
use glam::{IVec2, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SiteKind {
    /// Compact placement near the anchor, outside the farm ring.
    Generic,
    /// Farm close to `anchor` (the city it belongs to).
    Farm,
    /// Lumber camp: most forest within its work radius.
    Camp,
    /// Must cover a deposit of this kind.
    Deposit(DepositKind),
    /// Coastal; with `true` fish must be in reach (fishing docks), otherwise any
    /// sizable water will do (transport and navy).
    Dock(bool),
    /// Defensive building toward a direction (anchor is the point to guard).
    Guard,
}

#[derive(Clone, Copy, Debug)]
pub struct SiteReq {
    pub bt: BuildingTypeId,
    pub anchor: Vec2,
    pub r_max: i32,
    pub kind: SiteKind,
}

/// Distance (centre to centre) that non-farm buildings keep from city centres
/// so the farm ring stays free.
const FARM_RING: f32 = 8.5;
/// Free tiles kept around city footprints (exits).
const CITY_CLEAR: i32 = 2;

fn overlaps(a: IVec2, sa: (u8, u8), b: IVec2, sb: (u8, u8), gap: i32) -> bool {
    a.x - gap < b.x + sb.0 as i32 && b.x - gap < a.x + sa.0 as i32 && a.y - gap < b.y + sb.1 as i32 && b.y - gap < a.y + sa.1 as i32
}

/// Cheap validity test of an origin (no entity scans).
fn quick_ok(ctx: &Ctx, bt: BuildingTypeId, o: IVec2, gap: i32, kind: SiteKind) -> bool {
    let bd = ctx.defs.building(bt);
    let fp = bd.footprint;
    let map = &ctx.world.map;
    let (w, h) = (fp.0 as i32, fp.1 as i32);
    let need = match kind {
        SiteKind::Deposit(k) => Some(k),
        _ => None,
    };
    let mut covers = need.is_none();
    for y in o.y..o.y + h {
        for x in o.x..o.x + w {
            if !map.in_bounds(x, y) {
                return false;
            }
            let t = map.tile(x, y);
            if !t.terrain.buildable() || t.forest > 0 || map.is_occupied(x, y) {
                return false;
            }
            match t.deposit {
                Some(d) if Some(d) == need => covers = true,
                Some(DepositKind::Rare(_)) | Some(DepositKind::Ore) | Some(DepositKind::Oil) => return false,
                _ => {}
            }
            if bd.placement.own_territory && ctx.owner(IVec2::new(x, y)) != ctx.me {
                return false;
            }
        }
    }
    if !covers {
        return false;
    }
    // free ring (units walk around and between buildings)
    if gap > 0 {
        for y in o.y - gap..o.y + h + gap {
            for x in o.x - gap..o.x + w + gap {
                if x >= o.x && x < o.x + w && y >= o.y && y < o.y + h {
                    continue;
                }
                if map.in_bounds(x, y) && map.is_occupied(x, y) {
                    // farms may touch farms
                    let other = ctx.world.building_at(IVec2::new(x, y)).and_then(|id| ctx.world.entities.get(id)).and_then(|e| e.building_type());
                    if !(kind == SiteKind::Farm && other.is_some() && other == ctx.ids.farm) {
                        return false;
                    }
                }
            }
        }
    }
    for (po, ps) in &ctx.planned {
        if overlaps(o, fp, *po, *ps, gap.max(1)) {
            return false;
        }
    }
    // keep city exits clear
    let city_fp = ctx.ids.city.map_or((4, 4), |c| ctx.defs.building(c).footprint);
    let clear = if kind == SiteKind::Farm { 1 } else { CITY_CLEAR };
    for &ci in ctx.v.cities.iter().chain(ctx.v.city_sites.iter()) {
        let c = &ctx.v.blds[ci];
        if overlaps(o, fp, c.origin, city_fp, clear) {
            return false;
        }
    }
    true
}

fn dist_to_cities(ctx: &Ctx, p: Vec2) -> f32 {
    ctx.v.cities.iter().map(|i| ctx.v.blds[*i].pos.distance(p)).fold(f32::INFINITY, f32::min)
}

/// Score of a valid candidate (higher is better), or None to reject it.
fn score(ctx: &Ctx, req: &SiteReq, o: IVec2, relaxed: bool) -> Option<f32> {
    let fp = ctx.defs.building(req.bt).footprint;
    let c = Map::footprint_center(o, fp);
    let d = c.distance(req.anchor);
    match req.kind {
        SiteKind::Generic => {
            let dc = dist_to_cities(ctx, c);
            if !relaxed && dc < FARM_RING + fp.0.max(fp.1) as f32 * 0.5 {
                return None;
            }
            Some(-d)
        }
        SiteKind::Guard => Some(-d),
        SiteKind::Farm => {
            // farms belong to the nearest constructed city and must be within its reach
            let reach = ctx.defs.building(req.bt).placement.near_city.unwrap_or(9.0) - 0.05;
            if d > reach {
                return None;
            }
            Some(-d)
        }
        SiteKind::Camp => {
            let n = ctx.map.forest.around(o, fp, 5) as f32;
            if n < 6.0 {
                return None;
            }
            let dc = dist_to_cities(ctx, c);
            if dc < 5.0 {
                return None;
            }
            Some(n.min(16.0) * 2.0 - d * 0.6)
        }
        SiteKind::Deposit(_) => Some(-d),
        SiteKind::Dock(need_fish) => {
            // touches a sizable body of water (and has fish in reach)
            let (w, h) = (fp.0 as i32, fp.1 as i32);
            let mut body = 0u16;
            let mut consider = |x: i32, y: i32| {
                let b = ctx.map.water_at(IVec2::new(x, y));
                if b != 0 && ctx.map.water_size.get(b as usize).copied().unwrap_or(0) >= 24 {
                    body = b;
                }
            };
            for dx in 0..w {
                consider(o.x + dx, o.y - 1);
                consider(o.x + dx, o.y + h);
            }
            for dy in 0..h {
                consider(o.x - 1, o.y + dy);
                consider(o.x + w, o.y + dy);
            }
            if body == 0 {
                return None;
            }
            let fish = ctx.map.fish.around(o, fp, 9) as f32;
            if fish < 1.0 && need_fish {
                return None;
            }
            Some(fish.min(8.0) * 3.0 - d * 0.5)
        }
    }
}

/// Find a placement for `req`; None when nothing valid exists in range.
pub fn find_site(ctx: &Ctx, req: SiteReq) -> Option<IVec2> {
    let fp = ctx.defs.building(req.bt).footprint;
    let a = Map::tile_of(req.anchor) - IVec2::new(fp.0 as i32 / 2, fp.1 as i32 / 2);
    let gaps: &[(i32, bool)] = match req.kind {
        SiteKind::Farm => &[(1, false), (0, true)],
        SiteKind::Deposit(_) | SiteKind::Dock(_) | SiteKind::Camp => &[(1, false), (0, true)],
        _ => &[(1, false), (1, true), (0, true)],
    };
    for &(gap, relaxed) in gaps {
        let mut cands: Vec<(f32, IVec2)> = Vec::new();
        for dy in -req.r_max..=req.r_max {
            for dx in -req.r_max..=req.r_max {
                let o = a + IVec2::new(dx, dy);
                if !quick_ok(ctx, req.bt, o, gap, req.kind) {
                    continue;
                }
                if let Some(s) = score(ctx, &req, o, relaxed) {
                    cands.push((s, o));
                }
            }
        }
        // best first; ties broken by position for determinism
        cands.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.x.cmp(&y.1.x)).then(x.1.y.cmp(&y.1.y)));
        for (_, o) in cands.iter().take(6) {
            if production::can_place(ctx.defs, ctx.world, ctx.me, req.bt, *o).is_ok() {
                return Some(*o);
            }
        }
    }
    None
}
