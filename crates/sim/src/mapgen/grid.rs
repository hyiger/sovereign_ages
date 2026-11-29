//! Grid utilities for the map generator: BFS distance fields, connected
//! component labelling and least-cost paths. All traversal orders are fixed,
//! so results are deterministic.

use crate::map::Map;
use glam::{IVec2, Vec2};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
pub const N8: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

/// Label value for tiles that are not part of any component.
pub const NONE: u32 = u32::MAX;

/// Chessboard (8-connected) BFS distance from every source tile, capped at `cap`.
pub fn bfs_dist(w: i32, h: i32, is_source: impl Fn(usize) -> bool, cap: u16) -> Vec<u16> {
    let n = (w * h) as usize;
    let mut dist = vec![cap; n];
    let mut queue: Vec<usize> = Vec::with_capacity(n / 4);
    for (i, d) in dist.iter_mut().enumerate() {
        if is_source(i) {
            *d = 0;
            queue.push(i);
        }
    }
    let mut head = 0;
    while head < queue.len() {
        let i = queue[head];
        head += 1;
        let d = dist[i];
        if d + 1 >= cap {
            continue;
        }
        let x = (i as i32) % w;
        let y = (i as i32) / w;
        for (dx, dy) in N8 {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let j = (ny * w + nx) as usize;
            if dist[j] > d + 1 {
                dist[j] = d + 1;
                queue.push(j);
            }
        }
    }
    dist
}

/// Connected components of tiles where `pass(i)` holds. Returns per-tile labels
/// (`NONE` for impassable tiles) and the size of each component.
pub fn label(w: i32, h: i32, pass: impl Fn(usize) -> bool, diag: bool) -> (Vec<u32>, Vec<u32>) {
    let n = (w * h) as usize;
    let mut labels = vec![NONE; n];
    let mut sizes = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let nb: &[(i32, i32)] = if diag { &N8 } else { &N4 };
    for start in 0..n {
        if labels[start] != NONE || !pass(start) {
            continue;
        }
        let id = sizes.len() as u32;
        let mut size = 0u32;
        labels[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            size += 1;
            let x = (i as i32) % w;
            let y = (i as i32) / w;
            for &(dx, dy) in nb {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let j = (ny * w + nx) as usize;
                if labels[j] == NONE && pass(j) {
                    labels[j] = id;
                    stack.push(j);
                }
            }
        }
        sizes.push(size);
    }
    (labels, sizes)
}

/// 4-connected components of land-passable tiles.
pub fn land_labels(map: &Map) -> (Vec<u32>, Vec<u32>) {
    label(map.w as i32, map.h as i32, |i| map.tiles[i].terrain.land_passable(), false)
}

/// 8-connected components of land-passable tiles (what a unit that may cut
/// corners could reach). Used to prove islands are separated.
pub fn land_labels_diag(map: &Map) -> (Vec<u32>, Vec<u32>) {
    label(map.w as i32, map.h as i32, |i| map.tiles[i].terrain.land_passable(), true)
}

/// Least-cost 4-connected path from any tile with `is_from` to the first tile
/// with `is_to`. `cost(i)` is the cost of entering tile `i` (`None` = blocked).
/// Returns the path including both endpoints, or `None`.
pub fn least_cost_path(
    w: i32,
    h: i32,
    is_from: impl Fn(usize) -> bool,
    is_to: impl Fn(usize) -> bool,
    cost: impl Fn(usize) -> Option<u32>,
) -> Option<Vec<usize>> {
    let n = (w * h) as usize;
    let mut best = vec![u32::MAX; n];
    let mut parent = vec![u32::MAX; n];
    let mut heap = BinaryHeap::new();
    for (i, b) in best.iter_mut().enumerate() {
        if is_from(i) {
            *b = 0;
            heap.push(Reverse((0u32, i as u32)));
        }
    }
    while let Some(Reverse((c, i))) = heap.pop() {
        let i = i as usize;
        if c > best[i] {
            continue;
        }
        if is_to(i) && c > 0 {
            let mut path = vec![i];
            let mut k = i;
            while parent[k] != u32::MAX {
                k = parent[k] as usize;
                path.push(k);
            }
            path.reverse();
            return Some(path);
        }
        let x = (i as i32) % w;
        let y = (i as i32) / w;
        for (dx, dy) in N4 {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let j = (ny * w + nx) as usize;
            let Some(step) = cost(j) else { continue };
            let nc = c.saturating_add(step);
            if nc < best[j] {
                best[j] = nc;
                parent[j] = i as u32;
                heap.push(Reverse((nc, j as u32)));
            }
        }
    }
    None
}

/// Distance from a world point to the centre of tile (x, y).
#[inline]
pub fn tile_dist(p: Vec2, x: i32, y: i32) -> f32 {
    (Map::center(IVec2::new(x, y)) - p).length()
}

/// Inclusive tile bounds of a disc of radius `r` around `p`, clipped to the map.
pub fn disc_bounds(map: &Map, p: Vec2, r: f32) -> (i32, i32, i32, i32) {
    let x0 = ((p.x - r - 1.0).floor() as i32).max(0);
    let y0 = ((p.y - r - 1.0).floor() as i32).max(0);
    let x1 = ((p.x + r + 1.0).ceil() as i32).min(map.w as i32 - 1);
    let y1 = ((p.y + r + 1.0).ceil() as i32).min(map.h as i32 - 1);
    (x0, y0, x1, y1)
}

/// Tiles whose centre lies within [r0, r1] of `p`, in row-major order.
pub fn annulus(map: &Map, p: Vec2, r0: f32, r1: f32) -> Vec<IVec2> {
    let (x0, y0, x1, y1) = disc_bounds(map, p, r1);
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = tile_dist(p, x, y);
            if d >= r0 && d <= r1 {
                out.push(IVec2::new(x, y));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_paths() {
        // 5x3: wall in column 2 except bottom row
        let w = 5;
        let h = 3;
        let wall = |i: usize| (i as i32 % w) == 2 && (i as i32 / w) < 2;
        let (l, s) = label(w, h, |i| !wall(i), false);
        assert_eq!(s.len(), 1);
        assert_eq!(l[0], l[4]);
        let p = least_cost_path(w, h, |i| i == 0, |i| i == 4, |i| if wall(i) { None } else { Some(1) }).unwrap();
        assert_eq!(*p.first().unwrap(), 0);
        assert_eq!(*p.last().unwrap(), 4);
        let d = bfs_dist(w, h, |i| i == 0, 100);
        assert_eq!(d[4], 4);
        assert_eq!(d[14], 4);
    }
}
