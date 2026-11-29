//! Uniform-grid spatial index over on-map entities, rebuilt once per tick.

use crate::entity::Entities;
use glam::Vec2;
use serde::{Deserialize, Serialize};

pub const CELL: f32 = 4.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpatialGrid {
    pub cw: u32,
    pub ch: u32,
    /// Entity slot indices per cell.
    cells: Vec<Vec<u32>>,
}

impl SpatialGrid {
    pub fn new(map_w: u32, map_h: u32) -> Self {
        let cw = (map_w as f32 / CELL).ceil() as u32;
        let ch = (map_h as f32 / CELL).ceil() as u32;
        SpatialGrid { cw, ch, cells: vec![Vec::new(); (cw * ch) as usize] }
    }

    #[inline]
    fn cell_of(&self, p: Vec2) -> (i32, i32) {
        (
            ((p.x / CELL).floor() as i32).clamp(0, self.cw as i32 - 1),
            ((p.y / CELL).floor() as i32).clamp(0, self.ch as i32 - 1),
        )
    }

    /// Rebuild from scratch. Buildings are inserted into every cell their
    /// footprint overlaps (approximated by a radius around the centre).
    pub fn rebuild(&mut self, ents: &Entities, radius_of: impl Fn(usize) -> f32) {
        for c in &mut self.cells {
            c.clear();
        }
        for (i, slot) in ents.slots().iter().enumerate() {
            let Some(e) = slot else { continue };
            if !e.on_map() {
                continue;
            }
            let r = radius_of(i);
            if r <= CELL * 0.5 {
                let (cx, cy) = self.cell_of(e.pos);
                self.cells[(cy as u32 * self.cw + cx as u32) as usize].push(i as u32);
            } else {
                let (x0, y0) = self.cell_of(e.pos - Vec2::splat(r));
                let (x1, y1) = self.cell_of(e.pos + Vec2::splat(r));
                for cy in y0..=y1 {
                    for cx in x0..=x1 {
                        self.cells[(cy as u32 * self.cw + cx as u32) as usize].push(i as u32);
                    }
                }
            }
        }
    }

    /// Visit candidate entity slot indices whose cell intersects the circle.
    /// Callers must do their own exact distance test. A large entity may be
    /// visited more than once; use `query_unique` if that matters.
    pub fn query(&self, center: Vec2, radius: f32, mut f: impl FnMut(usize)) {
        let (x0, y0) = self.cell_of(center - Vec2::splat(radius));
        let (x1, y1) = self.cell_of(center + Vec2::splat(radius));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &i in &self.cells[(cy as u32 * self.cw + cx as u32) as usize] {
                    f(i as usize);
                }
            }
        }
    }

    /// Like `query`, but each entity index is reported once (sorted ascending).
    pub fn query_unique(&self, center: Vec2, radius: f32) -> Vec<usize> {
        let mut out = Vec::new();
        self.query(center, radius, |i| out.push(i));
        out.sort_unstable();
        out.dedup();
        out
    }
}
