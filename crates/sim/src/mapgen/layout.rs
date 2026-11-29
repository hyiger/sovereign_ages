//! Macro layout chosen before any terrain exists: start positions and the
//! kind-specific features the terrain is shaped around (player islands,
//! lakes, oases, landmass sites and bridges, rivers).

use super::noise::{self, Noise};
use crate::map::MapKind;
use crate::rng::Rng;
use glam::Vec2;

/// A round feature with a noisy outline (island, lake, oasis pond).
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub c: Vec2,
    /// Nominal radius (outline varies ±~30 %).
    pub r: f32,
    /// Radius that is always inside the feature.
    pub core: f32,
}

#[derive(Clone, Debug, Default)]
pub struct River {
    pub pts: Vec<Vec2>,
    pub radius: Vec<f32>,
    /// Indices into `pts` where a ford crosses the river.
    pub fords: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Start positions (integer coordinates: the corner shared by the four
    /// central tiles of the city footprint).
    pub starts: Vec<Vec2>,
    /// Islands / Archipelago: player islands (index = player slot), then neutral isles.
    pub islands: Vec<Blob>,
    /// Water band between player cells (separated kinds) or landmass cells (Peninsula).
    pub gap: f32,
    /// Lakes (Lakes kind) or oasis ponds (Desert kind).
    pub lakes: Vec<Blob>,
    /// Peninsula: landmass sites (starts first).
    pub sites: Vec<Vec2>,
    /// Peninsula: land bridges (a, b, half-width).
    pub bridges: Vec<(Vec2, Vec2, f32)>,
    pub rivers: Vec<River>,
    /// Width of the coastal sea band on water-border kinds.
    pub coast_w: f32,
    /// Preferred direction of each start's home grove (Desert: towards its oasis).
    pub grove_dir: Vec<Option<Vec2>>,
}

pub fn min_pair(pts: &[Vec2]) -> f32 {
    let mut m = f32::INFINITY;
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            m = m.min(pts[i].distance(pts[j]));
        }
    }
    m
}

fn nn_spread(pts: &[Vec2]) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut lo = f32::INFINITY;
    let mut hi = 0.0f32;
    for i in 0..pts.len() {
        let mut m = f32::INFINITY;
        for j in 0..pts.len() {
            if i != j {
                m = m.min(pts[i].distance(pts[j]));
            }
        }
        lo = lo.min(m);
        hi = hi.max(m);
    }
    hi - lo
}

fn perimeter_point(lo: f32, l: f32, t: f32) -> Vec2 {
    let t = t.rem_euclid(4.0 * l);
    if t < l {
        Vec2::new(lo + t, lo)
    } else if t < 2.0 * l {
        Vec2::new(lo + l, lo + (t - l))
    } else if t < 3.0 * l {
        Vec2::new(lo + l - (t - 2.0 * l), lo + l)
    } else {
        Vec2::new(lo, lo + l - (t - 3.0 * l))
    }
}

/// Maximally spread start positions inside the square [margin, n - margin]².
/// Tries square-perimeter and ring layouts plus best-candidate (Poisson-like)
/// sampling with retries and keeps the layout with the largest minimum
/// distance (ties broken towards equal nearest-neighbour distances).
pub fn place_starts(rng: &mut Rng, n: f32, players: usize, margin: f32, perimeter_only: bool) -> Vec<Vec2> {
    if players == 0 {
        return Vec::new();
    }
    let margin = margin.min(n * 0.45);
    let lo = margin;
    let hi = n - margin;
    let l = hi - lo;
    if players == 1 {
        let a = rng.range_f32(0.0, std::f32::consts::TAU);
        return vec![(Vec2::splat(n * 0.5) + noise::dir(a) * l * 0.25).round()];
    }
    let mut cands: Vec<Vec<Vec2>> = Vec::new();
    let per = 4.0 * l;
    let step = per / players as f32;
    for k in 0..10 {
        let t0 = match k {
            0 => 0.0,
            1 => step * 0.5,
            _ => rng.f32() * step,
        };
        cands.push((0..players).map(|i| perimeter_point(lo, l, t0 + i as f32 * step)).collect());
    }
    if !perimeter_only {
        let c = Vec2::splat(n * 0.5);
        for _ in 0..6 {
            let rot = rng.range_f32(0.0, std::f32::consts::TAU);
            let r = l * 0.5;
            cands.push(
                (0..players)
                    .map(|i| c + noise::dir(rot + i as f32 / players as f32 * std::f32::consts::TAU) * r)
                    .collect(),
            );
        }
        for _ in 0..14 {
            let mut pts = vec![Vec2::new(rng.range_f32(lo, hi), rng.range_f32(lo, hi))];
            while pts.len() < players {
                let mut best = Vec2::ZERO;
                let mut best_d = -1.0;
                for _ in 0..48 {
                    let q = Vec2::new(rng.range_f32(lo, hi), rng.range_f32(lo, hi));
                    let d = pts.iter().map(|p| p.distance(q)).fold(f32::INFINITY, f32::min);
                    if d > best_d {
                        best_d = d;
                        best = q;
                    }
                }
                pts.push(best);
            }
            // a few relaxation passes pushing each point away from its nearest neighbour
            for _ in 0..12 {
                for i in 0..pts.len() {
                    let mut nearest = None;
                    let mut nd = f32::INFINITY;
                    for j in 0..pts.len() {
                        if i != j {
                            let d = pts[i].distance(pts[j]);
                            if d < nd {
                                nd = d;
                                nearest = Some(j);
                            }
                        }
                    }
                    if let Some(j) = nearest {
                        let away = (pts[i] - pts[j]).normalize_or_zero();
                        let q = pts[i] + away * 2.0;
                        pts[i] = Vec2::new(q.x.clamp(lo, hi), q.y.clamp(lo, hi));
                    }
                }
            }
            cands.push(pts);
        }
    }
    let score = |pts: &[Vec2]| min_pair(pts) - 0.3 * nn_spread(pts);
    let mut best = 0;
    let mut best_s = f32::NEG_INFINITY;
    for (i, c) in cands.iter().enumerate() {
        let s = score(c);
        if s > best_s + 1e-3 {
            best_s = s;
            best = i;
        }
    }
    let mut pts = cands.swap_remove(best);
    for p in pts.iter_mut() {
        let j = Vec2::new(rng.range_f32(-2.0, 2.0), rng.range_f32(-2.0, 2.0));
        let q = *p + j;
        *p = Vec2::new(q.x.clamp(lo, hi), q.y.clamp(lo, hi)).round();
    }
    rng.shuffle(&mut pts);
    pts
}

fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = (noise::sin(a), noise::cos(a));
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn default_margin(n: f32) -> f32 {
    (n * 0.12).clamp(20.0, 34.0)
}

pub fn build(kind: MapKind, n: u32, players: usize, rng: &mut Rng) -> Layout {
    let nf = n as f32;
    let mut lay = Layout { grove_dir: vec![None; players], ..Default::default() };
    match kind {
        MapKind::Islands | MapKind::Archipelago => islands(&mut lay, kind == MapKind::Archipelago, nf, players, rng),
        MapKind::Continental => {
            lay.coast_w = (nf * 0.06).clamp(8.0, 18.0);
            lay.starts = place_starts(rng, nf, players, lay.coast_w + 13.0, true);
        }
        MapKind::Lakes => {
            lay.starts = place_starts(rng, nf, players, default_margin(nf), false);
            lakes(&mut lay, nf, rng);
        }
        MapKind::Desert => {
            lay.starts = place_starts(rng, nf, players, default_margin(nf), false);
            oases(&mut lay, nf, rng);
        }
        MapKind::Peninsula => {
            lay.coast_w = (nf * 0.05).clamp(6.0, 13.0);
            lay.starts = place_starts(rng, nf, players, lay.coast_w + 18.0, false);
            peninsula(&mut lay, nf, rng);
        }
        MapKind::Rivers => {
            lay.starts = place_starts(rng, nf, players, default_margin(nf), false);
            rivers(&mut lay, nf, rng);
        }
        MapKind::Highlands | MapKind::Steppe | MapKind::Tundra => {
            lay.starts = place_starts(rng, nf, players, default_margin(nf), false);
        }
    }
    lay
}

fn islands(lay: &mut Layout, archipelago: bool, n: f32, players: usize, rng: &mut Rng) {
    let ri_target = if archipelago { 15.0 + 0.012 * n } else { 9.0 + 0.1 * n };
    let gap = if archipelago { 4.0 } else { 7.0 };
    lay.gap = gap;
    lay.coast_w = 6.0;
    // pick the margin that allows the largest player islands
    let mut best: Option<(f32, Vec<Vec2>)> = None;
    for m in [ri_target * 1.15 + 6.0, ri_target + 5.0, 19.5] {
        let mut r = rng.fork(m as u64);
        let starts = place_starts(&mut r, n, players, m, false);
        let md = if starts.len() >= 2 { min_pair(&starts) } else { n };
        let ri = ri_target.min(md * 0.5 - 1.0).min(m - 3.0);
        if best.as_ref().is_none_or(|b| ri > b.0 + 0.01) {
            best = Some((ri, starts));
        }
    }
    let (ri, starts) = best.unwrap_or((ri_target, Vec::new()));
    let ri = ri.max(13.5);
    let core = ri * 0.5;
    // big islands are centred inland of their start so the start keeps a
    // shore within reach (its coast is ~16 tiles away on the outer side)
    let off = (ri - 16.0).max(0.0);
    let centre = Vec2::splat(n * 0.5);
    lay.islands = starts.iter().map(|&s| Blob { c: s + (centre - s).normalize_or_zero() * off, r: ri, core }).collect();
    lay.starts = starts;
    let (count, rmin, rmax) = if archipelago {
        ((n * n / 700.0) as usize, 3.0, 11.0)
    } else {
        (players + (n * n / 2600.0) as usize, 4.0, 8.0 + n / 40.0)
    };
    let np = lay.islands.len();
    for k in 0..count {
        for attempt in 0..40 {
            // the first neutral island of Islands maps tries for a large contested centre isle
            let big = rmax * 1.5 - attempt as f32 * 2.0;
            let (r, c) = if !archipelago && k == 0 && big >= rmin {
                (big, Vec2::splat(n * 0.5) + Vec2::new(rng.range_f32(-4.0, 4.0), rng.range_f32(-4.0, 4.0)))
            } else {
                // skew towards small isles
                let r = rmin + (rmax - rmin) * rng.f32() * rng.f32().max(0.35);
                (r, Vec2::new(rng.range_f32(8.0 + r, n - 8.0 - r), rng.range_f32(8.0 + r, n - 8.0 - r)))
            };
            let ok_players = lay.islands[..np].iter().all(|b| {
                let need = if archipelago { b.r * 1.1 + r + 2.0 } else { b.r * 1.1 + r + 7.0 };
                b.c.distance(c) >= need
            });
            let ok_isles = lay.islands[np..].iter().all(|b| {
                let need = if archipelago { (b.r + r) * 0.45 } else { b.r + r + 4.0 };
                b.c.distance(c) >= need
            });
            if ok_players && ok_isles {
                lay.islands.push(Blob { c, r, core: 0.0 });
                break;
            }
        }
    }
}

fn lakes(lay: &mut Layout, n: f32, rng: &mut Rng) {
    let centre = Vec2::splat(n * 0.5);
    let starts = lay.starts.clone();
    for (i, &s) in starts.iter().enumerate() {
        let r = rng.range_f32(6.5, 9.0);
        let base = (centre - s).normalize_or(Vec2::X);
        let jitter = rng.range_f32(-1.1, 1.1);
        let mut best = None;
        let mut best_score = f32::NEG_INFINITY;
        for k in 0..12 {
            let a = jitter + k as f32 * std::f32::consts::TAU / 12.0;
            let d = rotate(base, a);
            let c = s + d * (14.0 + r);
            let edge = c.x.min(c.y).min(n - c.x).min(n - c.y);
            if edge < r + 3.0 {
                continue;
            }
            let others = starts
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, &o)| o.distance(c))
                .fold(f32::INFINITY, f32::min);
            if others < 14.0 + r * 1.2 {
                continue;
            }
            // prefer facing the centre, then away from rivals
            let score = -(k.min(12 - k) as f32) * 3.0 + others.min(60.0) * 0.05;
            if score > best_score {
                best_score = score;
                best = Some(c);
            }
        }
        if let Some(c) = best {
            lay.lakes.push(Blob { c, r, core: r * 0.4 });
        }
    }
    let big = 2 + (n / 110.0) as usize;
    for _ in 0..big {
        let mut r = n * rng.range_f32(0.07, 0.12);
        'tries: for _shrink in 0..4 {
            for _ in 0..60 {
                let c = Vec2::new(rng.range_f32(r * 0.5, n - r * 0.5), rng.range_f32(r * 0.5, n - r * 0.5));
                let ok_s = starts.iter().all(|s| s.distance(c) >= r * 1.25 + 16.0);
                let ok_l = lay.lakes.iter().all(|b| b.c.distance(c) >= (b.r + r) * 0.9);
                if ok_s && ok_l {
                    lay.lakes.push(Blob { c, r, core: r * 0.4 });
                    break 'tries;
                }
            }
            r *= 0.8;
        }
    }
}

fn oases(lay: &mut Layout, n: f32, rng: &mut Rng) {
    let centre = Vec2::splat(n * 0.5);
    let starts = lay.starts.clone();
    for (i, &s) in starts.iter().enumerate() {
        let base = (centre - s).normalize_or(Vec2::X);
        let d = rotate(base, rng.range_f32(-1.6, 1.6));
        let r = rng.range_f32(2.0, 2.8);
        lay.lakes.push(Blob { c: s + d * 13.0, r, core: r });
        lay.grove_dir[i] = Some(d);
    }
    let count = 2 + (n * n / 9000.0) as usize;
    for _ in 0..count {
        for _ in 0..50 {
            let r = rng.range_f32(2.0, 3.6);
            let c = Vec2::new(rng.range_f32(10.0, n - 10.0), rng.range_f32(10.0, n - 10.0));
            if starts.iter().all(|s| s.distance(c) >= 24.0) && lay.lakes.iter().all(|b| b.c.distance(c) >= 20.0) {
                lay.lakes.push(Blob { c, r, core: r });
                break;
            }
        }
    }
}

fn peninsula(lay: &mut Layout, n: f32, rng: &mut Rng) {
    let players = lay.starts.len();
    lay.gap = (n * 0.045).clamp(7.0, 13.0);
    let mut sites = lay.starts.clone();
    let neutral = ((players as f32 * 0.5 * (n / 192.0) * (n / 192.0)).round() as usize).clamp(2, 10);
    let lo = lay.coast_w + 14.0;
    let hi = n - lo;
    for _ in 0..neutral {
        let mut best = None;
        let mut best_d = 0.0;
        for _ in 0..64 {
            let q = Vec2::new(rng.range_f32(lo, hi), rng.range_f32(lo, hi));
            let d = sites.iter().map(|p| p.distance(q)).fold(f32::INFINITY, f32::min);
            if d > best_d {
                best_d = d;
                best = Some(q);
            }
        }
        // only add a neutral landmass where it has room to be one
        if let Some(q) = best {
            if best_d > lay.gap * 2.0 + 16.0 {
                sites.push(q);
            }
        }
    }
    // minimum spanning tree (Prim) over sites, plus a few loop edges
    let k = sites.len();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    if k >= 2 {
        let mut in_tree = vec![false; k];
        in_tree[0] = true;
        for _ in 1..k {
            let mut best = (usize::MAX, usize::MAX, f32::INFINITY);
            for i in 0..k {
                if !in_tree[i] {
                    continue;
                }
                for j in 0..k {
                    if in_tree[j] {
                        continue;
                    }
                    let d = sites[i].distance(sites[j]);
                    if d < best.2 {
                        best = (i, j, d);
                    }
                }
            }
            in_tree[best.1] = true;
            edges.push((best.0, best.1));
        }
        let longest = edges.iter().map(|&(a, b)| sites[a].distance(sites[b])).fold(0.0, f32::max);
        let mut extra: Vec<(f32, usize, usize)> = Vec::new();
        for i in 0..k {
            for j in i + 1..k {
                if edges.iter().any(|&(a, b)| (a == i && b == j) || (a == j && b == i)) {
                    continue;
                }
                let d = sites[i].distance(sites[j]);
                if d > longest * 1.3 {
                    continue;
                }
                // skip edges that pass close to a third site
                let clear = (0..k).filter(|&m| m != i && m != j).all(|m| seg_dist(sites[m], sites[i], sites[j]) > d * 0.35);
                if clear {
                    extra.push((d, i, j));
                }
            }
        }
        extra.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        for &(_, i, j) in extra.iter().take(k / 3 + 1) {
            edges.push((i, j));
        }
    }
    lay.bridges = edges.iter().map(|&(a, b)| (sites[a], sites[b], rng.range_f32(1.4, 2.0))).collect();
    lay.sites = sites;
}

/// Distance from `p` to segment ab.
pub fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// A river that covers less than `LOOP_MIN` tiles of ground in `LOOP_WINDOW`
/// steps is circling (it cannot turn tightly enough to hit its target):
/// the circle is cut off.
pub const LOOP_WINDOW: usize = 40;
pub const LOOP_MIN: f32 = 12.0;
/// Tributaries join their parent river at least this far from every start.
const JOIN_START_CLEAR: f32 = 26.0;

fn rivers(lay: &mut Layout, n: f32, rng: &mut Rng) {
    let count = if n < 176.0 {
        2
    } else if n < 224.0 {
        3
    } else {
        4
    };
    let meander = Noise::new(rng.next_u32());
    let starts = lay.starts.clone();
    for k in 0..count {
        for attempt in 0..8 {
            let edge_point = |side: u32, t: f32| match side {
                0 => Vec2::new(t, 0.5),
                1 => Vec2::new(n - 0.5, t),
                2 => Vec2::new(t, n - 0.5),
                _ => Vec2::new(0.5, t),
            };
            // first two rivers cross the map in perpendicular directions; later ones are
            // tributaries that run from the map edge into the middle stretch of an earlier river
            let side = if k < 2 { (k as u32 + rng.below(2) * 2) % 4 } else { rng.below(4) };
            let from = edge_point(side, rng.range_f32(n * 0.2, n * 0.8));
            let target = if k < 2 {
                edge_point((side + 2) % 4, rng.range_f32(n * 0.2, n * 0.8))
            } else {
                let mut t = None;
                for _ in 0..12 {
                    let Some(r) = rng.pick(&lay.rivers) else { break };
                    let len = r.pts.len();
                    if len < 8 {
                        continue;
                    }
                    let q = r.pts[rng.range_i32((len / 4) as i32, (len * 3 / 4) as i32) as usize];
                    if starts.iter().all(|s| s.distance(q) >= JOIN_START_CLEAR) {
                        t = Some(q);
                        break;
                    }
                }
                t.unwrap_or_else(|| Vec2::splat(n * 0.5) + Vec2::new(rng.range_f32(-0.15, 0.15), rng.range_f32(-0.15, 0.15)) * n)
            };
            let mut pos = from;
            let mut dir = (target - from).normalize_or(Vec2::X);
            let mut pts = Vec::new();
            let mut joined = false;
            let mut looped = false;
            let salt = (k * 31 + attempt) as f32 * 7.3;
            for step in 0..(n as usize * 3) {
                pts.push(pos);
                if step >= LOOP_WINDOW && pos.distance(pts[step - LOOP_WINDOW]) < LOOP_MIN {
                    pts.truncate(step - LOOP_WINDOW + 1);
                    looped = true;
                    break;
                }
                let wob = meander.fbm(Vec2::new(step as f32, salt), 60.0, 2);
                let perp = Vec2::new(-dir.y, dir.x);
                let mut desired = (target - pos).normalize_or(dir) + perp * wob * 1.6;
                for s in &starts {
                    let v = pos - *s;
                    let d = v.length();
                    if d < 22.0 && d > 0.01 {
                        desired += v / d * (22.0 - d) / 22.0 * 4.0;
                    }
                }
                dir = (dir * 0.82 + desired.normalize_or(dir) * 0.18).normalize_or(dir);
                pos += dir;
                if pos.x < 0.0 || pos.y < 0.0 || pos.x >= n || pos.y >= n {
                    break;
                }
                if k >= 2 && step > 10 {
                    let hit = lay.rivers.iter().any(|r| r.pts.iter().any(|q| q.distance_squared(pos) < 4.0));
                    if hit {
                        joined = true;
                        break;
                    }
                    if pos.distance(target) < 2.0 {
                        break;
                    }
                }
            }
            let long_enough = pts.len() as f32 >= n * 0.45 || (joined && pts.len() as f32 >= n * 0.2);
            // a tributary must end in its parent river, never in open land
            let good = long_enough && !looped && (k < 2 || joined);
            if !good && attempt < 7 {
                continue;
            }
            if k >= 2 && !joined {
                break;
            }
            let len = pts.len().max(1) as f32;
            let scale = (n / 192.0).clamp(0.9, 1.25);
            let radius = (0..pts.len())
                .map(|i| {
                    let t = i as f32 / len;
                    (1.0 + 1.0 * t.sqrt()) * scale
                })
                .collect();
            let mut fords = Vec::new();
            let mut i = rng.range_i32(8, 18) as usize;
            while i + 6 < pts.len() {
                fords.push(i);
                i += rng.range_i32(22, 34) as usize;
            }
            lay.rivers.push(River { pts, radius, fords });
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circles(r: &River) -> Option<usize> {
        (LOOP_WINDOW..r.pts.len()).find(|&i| r.pts[i].distance(r.pts[i - LOOP_WINDOW]) < LOOP_MIN)
    }

    /// Regression: tributaries used to orbit their target point (they cannot
    /// turn tightly enough to hit it), stamping small circular lakes of river.
    #[test]
    fn rivers_never_circle_and_tributaries_join() {
        for n in [128u32, 192, 240, 288] {
            for players in [2usize, 4, 8] {
                for seed in 0..30u64 {
                    let mut rng = Rng::new(seed * 977 + n as u64 * 13 + players as u64);
                    let lay = build(MapKind::Rivers, n, players, &mut rng);
                    let tag = format!("n {n} {players}p seed {seed}");
                    assert!(lay.rivers.len() >= 2, "{tag}: two main rivers");
                    for (k, r) in lay.rivers.iter().enumerate() {
                        assert_eq!(r.pts.len(), r.radius.len(), "{tag}");
                        assert!(r.fords.iter().all(|&f| f < r.pts.len()), "{tag}");
                        if let Some(i) = circles(r) {
                            panic!("{tag}: river {k} circles at point {i} ({})", r.pts[i]);
                        }
                        if k >= 2 {
                            let end = *r.pts.last().unwrap();
                            let joined = lay.rivers[..k].iter().any(|o| o.pts.iter().any(|q| q.distance(end) <= 3.01));
                            assert!(joined, "{tag}: tributary {k} ends in open land at {end}");
                        }
                    }
                }
            }
        }
    }
}
