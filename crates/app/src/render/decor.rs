//! Static map decorations: trees on forest tiles, ore rock clusters, oil
//! pools, rare-resource gem crates, plus the list of fish shoals (drawn as
//! animated ripples). Instances live in one static buffer sorted by
//! (model, chunk) so a rectangle of chunks is one contiguous range per row.

use super::models::{Instance, ModelId, ModelLib, MODE_FOLIAGE, MODE_GLINT};
use super::util::{hash2, hashf, srgb, DynBuffer};
use super::terrain::surface_height;
use glam::{Vec2, Vec3};
use sovereign_sim::prelude::*;

pub const CHUNK: i32 = 16;

pub struct Decor {
    buf: DynBuffer,
    count: u32,
    /// Per drawn model: (model, start offset per chunk + final end).
    index: Vec<(ModelId, Vec<u32>)>,
    cw: i32,
    ch: i32,
    pub fish: Vec<Vec2>,
    pub version: u64,
}

const RARE_COLORS: [u32; 8] = [0xf0a830, 0x3ad08a, 0xe0304a, 0x3a7ae8, 0xa64ae0, 0xf0e050, 0xf4f0ff, 0x30d8e0];

impl Decor {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, map: &Map, lib: &ModelLib) -> Self {
        let mut d = Decor {
            buf: DynBuffer::new(device, "decor-instances", wgpu::BufferUsages::VERTEX, 64 * 1024),
            count: 0,
            index: Vec::new(),
            cw: 0,
            ch: 0,
            fish: Vec::new(),
            version: 0,
        };
        d.rebuild(device, queue, map, lib);
        d
    }

    /// Recompute all decoration instances (e.g. after buildings covered or uncovered deposits).
    /// The GPU buffer is reused and only grows.
    pub fn rebuild(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, map: &Map, lib: &ModelLib) {
        let cw = (map.w as i32 + CHUNK - 1) / CHUNK;
        let ch = (map.h as i32 + CHUNK - 1) / CHUNK;
        let nchunks = (cw * ch) as usize;
        let k = |s: &str| lib.must(s);
        let models = [
            k("tree_conifer"),
            k("tree_conifer2"),
            k("tree_snow"),
            k("tree_broad"),
            k("tree_broad2"),
            k("tree_palm"),
            k("tree_willow"),
            k("rocks_ore0"),
            k("rocks_ore1"),
            k("rocks_ore2"),
            k("oil_pool"),
            k("rare_gems"),
        ];
        // bucket[model slot][chunk] -> instances
        let mut buckets: Vec<Vec<Vec<Instance>>> = vec![vec![Vec::new(); nchunks]; models.len()];
        let mut fish = Vec::new();
        let greens_conifer = [srgb(0x2c5a2c), srgb(0x356a30), srgb(0x2a4f2e), srgb(0x3a6a3a)];
        let greens_broad = [srgb(0x4f8f34), srgb(0x5f9e3a), srgb(0x6aa33a), srgb(0x4a8240)];
        let autumn = [srgb(0xc98a2c), srgb(0xb8542a), srgb(0xd8b040)];
        for y in 0..map.h as i32 {
            for x in 0..map.w as i32 {
                let tile = map.tile(x, y);
                let ci = ((y / CHUNK) * cw + x / CHUNK) as usize;
                let occupied = map.is_occupied(x, y);
                let h = hash2(x, y);
                let center = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if tile.forest > 0 && !tile.terrain.is_water() && !occupied {
                    let n = tile.forest.clamp(1, 3) as usize;
                    let offs: &[(f32, f32)] = match n {
                        1 => &[(0.0, 0.0)],
                        2 => &[(-0.22, -0.18), (0.22, 0.2)],
                        _ => &[(-0.25, -0.22), (0.25, -0.12), (-0.02, 0.27)],
                    };
                    for (i, &(ox, oy)) in offs.iter().enumerate() {
                        let s = i as u32 + 1;
                        let jit = Vec2::new(hashf(x, y, s * 3) - 0.5, hashf(x, y, s * 5) - 0.5) * 0.22;
                        let p = center + Vec2::new(ox, oy) + jit;
                        let r = hashf(x, y, s * 7);
                        let (slot, col) = match tile.terrain {
                            Terrain::Snow => (2, greens_conifer[(h as usize + i) % 4]),
                            Terrain::Tundra => (if r < 0.5 { 0 } else { 1 }, greens_conifer[(h as usize + i) % 4]),
                            Terrain::Sand | Terrain::Desert => (5, srgb(0x4f8a2c)),
                            Terrain::Marsh => (if r < 0.6 { 6 } else { 3 }, srgb(0x5a7a3a)),
                            Terrain::Hills | Terrain::Mountain => (if r < 0.65 { 0 } else { 1 }, greens_conifer[(h as usize + i) % 4]),
                            _ => {
                                if r < 0.3 {
                                    (0, greens_conifer[(h as usize + i) % 4])
                                } else {
                                    let leaf =
                                        if hashf(x, y, s * 11) < 0.07 { autumn[(h as usize + i) % 3] } else { greens_broad[(h as usize + i) % 4] };
                                    (if r < 0.65 { 3 } else { 4 }, leaf)
                                }
                            }
                        };
                        let scale = 0.8 + hashf(x, y, s * 13) * 0.45;
                        let ground = surface_height(map, p).max(0.04);
                        let mut inst = Instance::new(Vec3::new(p.x, ground - 0.02, p.y), hashf(x, y, s * 17) * std::f32::consts::TAU, scale, col);
                        inst.params[2] = 0.6 + hashf(x, y, s * 19) * 0.6;
                        inst.params[3] = MODE_FOLIAGE;
                        buckets[slot][ci].push(inst);
                    }
                }
                match tile.deposit {
                    Some(DepositKind::Ore) if !occupied => {
                        let slot = 7 + (h % 3) as usize;
                        let ground = surface_height(map, center).max(0.04);
                        let fleck = [srgb(0xb0703a), srgb(0x9a8a7a), srgb(0x6a4a3a)][(h >> 4) as usize % 3];
                        let inst =
                            Instance::new(Vec3::new(center.x, ground - 0.03, center.y), hashf(x, y, 23) * std::f32::consts::TAU, 1.0 + hashf(x, y, 29) * 0.35, fleck);
                        buckets[slot][ci].push(inst);
                    }
                    Some(DepositKind::Oil) if !occupied => {
                        let ground = surface_height(map, center).max(0.04);
                        let inst =
                            Instance::new(Vec3::new(center.x, ground, center.y), hashf(x, y, 31) * std::f32::consts::TAU, 1.0 + hashf(x, y, 37) * 0.2, Vec3::ONE);
                        buckets[10][ci].push(inst);
                    }
                    Some(DepositKind::Rare(r)) if !occupied => {
                        let ground = surface_height(map, center).max(0.04);
                        let mut inst = Instance::new(
                            Vec3::new(center.x, ground - 0.01, center.y),
                            hashf(x, y, 41) * std::f32::consts::TAU,
                            1.2,
                            srgb(RARE_COLORS[r as usize % RARE_COLORS.len()]),
                        );
                        inst.params[3] = MODE_GLINT;
                        buckets[11][ci].push(inst);
                    }
                    Some(DepositKind::Fish) => fish.push(center),
                    _ => {}
                }
            }
        }
        let mut all: Vec<Instance> = Vec::new();
        let mut index = Vec::new();
        for (slot, chunks) in buckets.into_iter().enumerate() {
            if chunks.iter().all(|c| c.is_empty()) {
                continue;
            }
            let mut starts = Vec::with_capacity(nchunks + 1);
            for c in chunks {
                starts.push(all.len() as u32);
                all.extend(c);
            }
            starts.push(all.len() as u32);
            index.push((models[slot], starts));
        }
        self.buf.write(device, queue, bytemuck::cast_slice(&all));
        self.count = all.len() as u32;
        self.index = index;
        self.cw = cw;
        self.ch = ch;
        self.fish = fish;
        self.version = map.passability_version;
    }

    /// Chunk rectangle (inclusive) covering a ground-space box.
    fn chunk_rect(&self, lo: Vec2, hi: Vec2) -> Option<(i32, i32, i32, i32)> {
        let cx0 = ((lo.x / CHUNK as f32).floor() as i32).max(0);
        let cy0 = ((lo.y / CHUNK as f32).floor() as i32).max(0);
        let cx1 = ((hi.x / CHUNK as f32).floor() as i32).min(self.cw - 1);
        let cy1 = ((hi.y / CHUNK as f32).floor() as i32).min(self.ch - 1);
        (cx0 <= cx1 && cy0 <= cy1).then_some((cx0, cy0, cx1, cy1))
    }

    /// Issue draws for every decoration in chunks overlapping the ground box (`lo`, `hi`).
    /// The caller has set the pipeline, bind group, and model vertex/index buffers (slot 0).
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, lib: &ModelLib, lo: Vec2, hi: Vec2) {
        if self.count == 0 {
            return;
        }
        let Some((cx0, cy0, cx1, cy1)) = self.chunk_rect(lo - Vec2::splat(2.0), hi + Vec2::splat(2.0)) else { return };
        pass.set_vertex_buffer(1, self.buf.buf.slice(..));
        for (model, starts) in &self.index {
            let info = lib.info(*model);
            for cy in cy0..=cy1 {
                let a = starts[(cy * self.cw + cx0) as usize];
                let b = starts[(cy * self.cw + cx1) as usize + 1];
                if b > a {
                    pass.draw_indexed(info.first_index..info.first_index + info.index_count, info.base_vertex, a..b);
                }
            }
        }
    }
}
