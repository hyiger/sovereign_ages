//! Terrain mesh (with board skirts), water surface, fog-of-war texture and
//! territory texture. Pipelines live in `TerrainPipelines` (created once);
//! `TerrainRenderer` holds the per-world GPU data.

use super::util::{srgb, BLEND_PREMUL};
use crate::gpu::{DEPTH_FORMAT, MSAA};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::fog::{EXPLORED, VISIBLE};
use wgpu::util::DeviceExt;

/// Height of the water surface (world units); shared with entity placement.
pub use crate::camera::WATER_LEVEL;
/// Depth of the board skirt below sea level.
const SKIRT_DEPTH: f32 = -3.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct WaterVertex {
    pos: [f32; 3],
    /// x = water depth at this corner, y = 1 outside the map.
    info: [f32; 2],
}

/// Ground colour of a tile (linear RGB) before lighting.
pub fn terrain_color(t: &Tile) -> Vec3 {
    let c = match t.terrain {
        Terrain::DeepWater => srgb(0x3e5a52),
        Terrain::ShallowWater => srgb(0x9a9668),
        Terrain::Sand => srgb(0xd0bf8c),
        Terrain::Grass => srgb(0x6c9c44),
        Terrain::Plains => srgb(0xa6aa5c),
        Terrain::Desert => srgb(0xdcb479),
        Terrain::Tundra => srgb(0x93a184),
        Terrain::Snow => srgb(0xf2f5f8),
        Terrain::Hills => srgb(0x7f954f),
        Terrain::Mountain => srgb(0x9a9186),
        Terrain::Marsh => srgb(0x627e52),
    };
    let c = if t.forest > 0 && !t.terrain.is_water() {
        let k = 0.18 * t.forest.min(3) as f32;
        c * (1.0 - k) + srgb(0x3d5a26) * k
    } else {
        c
    };
    match t.deposit {
        Some(DepositKind::Ore) => c.lerp(srgb(0x8f857a), 0.55),
        Some(DepositKind::Oil) => c.lerp(srgb(0x3a3630), 0.45),
        Some(DepositKind::Rare(_)) => c.lerp(srgb(0xd9b25a), 0.3),
        _ => c,
    }
}

/// Render pipelines for terrain and water (independent of the world).
pub struct TerrainPipelines {
    terrain: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
}

impl TerrainPipelines {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, layout: &wgpu::BindGroupLayout) -> Self {
        let shader = super::util::shader(device, "terrain.wgsl", include_str!("terrain.wgsl"));
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain-pl"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        let terrain = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain-pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_terrain"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_terrain"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let water = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("water-pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_water"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<WaterVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_water"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(BLEND_PREMUL), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        TerrainPipelines { terrain, water }
    }
}

pub struct TerrainRenderer {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
    water_vbuf: wgpu::Buffer,
    water_ibuf: wgpu::Buffer,
    water_index_count: u32,
    pub fog_view: wgpu::TextureView,
    pub terr_view: wgpu::TextureView,
    fog_tex: wgpu::Texture,
    terr_tex: wgpu::Texture,
    map_w: u32,
    map_h: u32,
    fog_version: u64,
    fog_player: PlayerId,
    fog_reveal: bool,
    terr_version: u64,
    fog_buf: Vec<u8>,
    terr_buf: Vec<u8>,
}

impl TerrainRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, map: &Map) -> Self {
        let heights = corner_heights(map);
        let (vbuf, ibuf, index_count) = build_mesh(device, map, &heights);
        let (water_vbuf, water_ibuf, water_index_count) = build_water(device, map, &heights);
        let mk_tex = |label: &str, fmt: wgpu::TextureFormat| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: map.w, height: map.h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let fog_tex = mk_tex("fog", wgpu::TextureFormat::R8Unorm);
        let terr_tex = mk_tex("territory", wgpu::TextureFormat::Rgba8UnormSrgb);
        let r = TerrainRenderer {
            vbuf,
            ibuf,
            index_count,
            water_vbuf,
            water_ibuf,
            water_index_count,
            fog_view: fog_tex.create_view(&Default::default()),
            terr_view: terr_tex.create_view(&Default::default()),
            fog_tex,
            terr_tex,
            map_w: map.w,
            map_h: map.h,
            fog_version: u64::MAX,
            fog_player: u8::MAX,
            fog_reveal: false,
            terr_version: u64::MAX,
            fog_buf: Vec::new(),
            terr_buf: Vec::new(),
        };
        r.write_fog(queue, &vec![255u8; (map.w * map.h) as usize]);
        r.write_territory(queue, &vec![0u8; (map.w * map.h * 4) as usize]);
        r
    }

    fn write_fog(&self, queue: &wgpu::Queue, data: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.fog_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.map_w), rows_per_image: Some(self.map_h) },
            wgpu::Extent3d { width: self.map_w, height: self.map_h, depth_or_array_layers: 1 },
        );
    }

    fn write_territory(&self, queue: &wgpu::Queue, data: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.terr_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.map_w * 4), rows_per_image: Some(self.map_h) },
            wgpu::Extent3d { width: self.map_w, height: self.map_h, depth_or_array_layers: 1 },
        );
    }

    /// Upload fog/territory textures if the simulation changed them.
    pub fn sync(&mut self, queue: &wgpu::Queue, world: &World, viewer: PlayerId) {
        let n = (self.map_w * self.map_h) as usize;
        if world.fog.version != self.fog_version || viewer != self.fog_player || world.fog.reveal_all != self.fog_reveal {
            self.fog_version = world.fog.version;
            self.fog_player = viewer;
            self.fog_reveal = world.fog.reveal_all;
            let mut buf = std::mem::take(&mut self.fog_buf);
            buf.clear();
            match world.fog.vis.get(viewer as usize) {
                Some(v) if !world.fog.reveal_all && v.len() == n => buf.extend(v.iter().map(|&x| match x {
                    VISIBLE => 255u8,
                    EXPLORED => 128,
                    _ => 0,
                })),
                _ => buf.resize(n, 255),
            }
            self.write_fog(queue, &buf);
            self.fog_buf = buf;
        }
        if world.territory.version != self.terr_version {
            self.terr_version = world.territory.version;
            let mut buf = std::mem::take(&mut self.terr_buf);
            buf.clear();
            buf.resize(n * 4, 0);
            for (i, &o) in world.territory.owner.iter().enumerate().take(n) {
                if o != NEUTRAL {
                    if let Some(p) = world.players.get(o as usize) {
                        buf[i * 4] = p.color.0;
                        buf[i * 4 + 1] = p.color.1;
                        buf[i * 4 + 2] = p.color.2;
                        buf[i * 4 + 3] = 255;
                    }
                }
            }
            self.write_territory(queue, &buf);
            self.terr_buf = buf;
        }
    }

    pub fn draw_terrain<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, p: &'a TerrainPipelines) {
        pass.set_pipeline(&p.terrain);
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count, 0, 0..1);
    }

    pub fn draw_water<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, p: &'a TerrainPipelines) {
        if self.water_index_count == 0 {
            return;
        }
        pass.set_pipeline(&p.water);
        pass.set_vertex_buffer(0, self.water_vbuf.slice(..));
        pass.set_index_buffer(self.water_ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.water_index_count, 0, 0..1);
    }
}

/// Height of the rendered terrain at tile corner (`cx`, `cy`): the mean of the
/// (up to four) tiles sharing it, with water tiles pushed below and land tiles
/// above sea level so shorelines stay crisp.
pub fn corner_height(map: &Map, cx: i32, cy: i32) -> f32 {
    let mut s = 0.0;
    let mut n = 0.0;
    let mut water = 0;
    for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let (x, y) = (cx + dx, cy + dy);
        if map.in_bounds(x, y) {
            let t = map.tile(x, y);
            if t.terrain.is_water() {
                water += 1;
                s += t.height.min(-0.3);
            } else {
                s += t.height.max(0.05);
            }
            n += 1.0;
        }
    }
    let v = if n > 0.0 { s / n } else { 0.0 };
    if water as f32 == n {
        v.min(-0.3)
    } else {
        v
    }
}

/// Height of the rendered terrain surface at a sim position — exactly the
/// triangles of the terrain mesh (same corner heights and diagonal split).
/// Everything placed on the ground uses this rather than `Map::height_at`
/// (bilinear between tile centres), which on hills differs from the drawn
/// surface by up to a unit and would leave units and trees floating or buried.
pub fn surface_height(map: &Map, p: glam::Vec2) -> f32 {
    let (w, h) = (map.w as i32, map.h as i32);
    if w <= 0 || h <= 0 {
        return 0.0;
    }
    let x0 = (p.x.floor() as i32).clamp(0, w - 1);
    let y0 = (p.y.floor() as i32).clamp(0, h - 1);
    let fx = (p.x - x0 as f32).clamp(0.0, 1.0);
    let fy = (p.y - y0 as f32).clamp(0.0, 1.0);
    let a = corner_height(map, x0, y0);
    let b = corner_height(map, x0 + 1, y0);
    let c = corner_height(map, x0 + 1, y0 + 1);
    let d = corner_height(map, x0, y0 + 1);
    if (a - c).abs() <= (b - d).abs() {
        // split along a–c: triangles (a, b, c) and (a, c, d)
        if fx >= fy {
            a + (b - a) * fx + (c - b) * fy
        } else {
            a + (c - d) * fx + (d - a) * fy
        }
    } else if fx + fy <= 1.0 {
        // split along b–d: triangles (a, b, d) and (b, c, d)
        a + (b - a) * fx + (d - a) * fy
    } else {
        c + (d - c) * (1.0 - fx) + (b - c) * (1.0 - fy)
    }
}

/// Height of every tile corner ((w+1) × (h+1)).
fn corner_heights(map: &Map) -> Vec<f32> {
    let (w, h) = (map.w as i32, map.h as i32);
    let mut heights = vec![0.0f32; ((w + 1) * (h + 1)) as usize];
    for cy in 0..=h {
        for cx in 0..=w {
            heights[(cy * (w + 1) + cx) as usize] = corner_height(map, cx, cy);
        }
    }
    heights
}

fn build_mesh(device: &wgpu::Device, map: &Map, heights: &[f32]) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let (w, h) = (map.w as i32, map.h as i32);
    let hc = |cx: i32, cy: i32| heights[(cy.clamp(0, h) * (w + 1) + cx.clamp(0, w)) as usize];
    let normal = |cx: i32, cy: i32| {
        let dx = hc(cx + 1, cy) - hc(cx - 1, cy);
        let dz = hc(cx, cy + 1) - hc(cx, cy - 1);
        Vec3::new(-dx, 2.0, -dz).normalize()
    };
    let tile_cols: Vec<Vec3> = map.tiles.iter().map(terrain_color).collect();
    let corner_col = |cx: i32, cy: i32| {
        let mut s = Vec3::ZERO;
        let mut n = 0.0f32;
        for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
            let (x, y) = (cx + dx, cy + dy);
            if map.in_bounds(x, y) {
                s += tile_cols[map.idx(x, y)];
                n += 1.0;
            }
        }
        s / n.max(1.0)
    };
    let mut verts: Vec<Vertex> = Vec::with_capacity(((w + 1) * (h + 1)) as usize + (w + h) as usize * 8);
    for cy in 0..=h {
        for cx in 0..=w {
            verts.push(Vertex { pos: [cx as f32, hc(cx, cy), cy as f32], normal: normal(cx, cy).to_array(), color: corner_col(cx, cy).to_array() });
        }
    }
    let vi = |cx: i32, cy: i32| (cy * (w + 1) + cx) as u32;
    let mut idx: Vec<u32> = Vec::with_capacity((w * h * 6) as usize + (w + h) as usize * 12);
    for y in 0..h {
        for x in 0..w {
            let (a, b, c, d) = (vi(x, y), vi(x + 1, y), vi(x + 1, y + 1), vi(x, y + 1));
            // split along the flatter diagonal
            if (hc(x, y) - hc(x + 1, y + 1)).abs() <= (hc(x + 1, y) - hc(x, y + 1)).abs() {
                idx.extend_from_slice(&[a, c, b, a, d, c]);
            } else {
                idx.extend_from_slice(&[a, d, b, b, d, c]);
            }
        }
    }
    // board skirts around the map edge
    let soil_top = srgb(0x6b5236);
    let soil_bot = srgb(0x3a2c1e);
    let mut skirt = |p0: (i32, i32), p1: (i32, i32), n: Vec3| {
        let base = verts.len() as u32;
        let (h0, h1) = (hc(p0.0, p0.1), hc(p1.0, p1.1));
        verts.push(Vertex { pos: [p0.0 as f32, h0, p0.1 as f32], normal: n.to_array(), color: soil_top.to_array() });
        verts.push(Vertex { pos: [p1.0 as f32, h1, p1.1 as f32], normal: n.to_array(), color: soil_top.to_array() });
        verts.push(Vertex { pos: [p1.0 as f32, SKIRT_DEPTH, p1.1 as f32], normal: n.to_array(), color: soil_bot.to_array() });
        verts.push(Vertex { pos: [p0.0 as f32, SKIRT_DEPTH, p0.1 as f32], normal: n.to_array(), color: soil_bot.to_array() });
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    for x in 0..w {
        skirt((x, 0), (x + 1, 0), -Vec3::Z);
        skirt((x, h), (x + 1, h), Vec3::Z);
    }
    for y in 0..h {
        skirt((0, y), (0, y + 1), -Vec3::X);
        skirt((w, y), (w, y + 1), Vec3::X);
    }
    let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("terrain-vb"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("terrain-ib"),
        contents: bytemuck::cast_slice(&idx),
        usage: wgpu::BufferUsages::INDEX,
    });
    (vbuf, ibuf, idx.len() as u32)
}

/// Water quads over water tiles (plus a one-tile margin for shorelines) and an ocean around the board.
fn build_water(device: &wgpu::Device, map: &Map, heights: &[f32]) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let (w, h) = (map.w as i32, map.h as i32);
    let hc = |cx: i32, cy: i32| heights[(cy.clamp(0, h) * (w + 1) + cx.clamp(0, w)) as usize];
    let near_water = |x: i32, y: i32| {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if !map.in_bounds(nx, ny) || map.tile(nx, ny).terrain.is_water() {
                    return true;
                }
            }
        }
        false
    };
    let mut verts: Vec<WaterVertex> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();
    let mut quad = |verts: &mut Vec<WaterVertex>, c: [(f32, f32, f32, f32); 4]| {
        let base = verts.len() as u32;
        for (x, z, d, o) in c {
            verts.push(WaterVertex { pos: [x, WATER_LEVEL, z], info: [d, o] });
        }
        idx.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    };
    for y in 0..h {
        for x in 0..w {
            if !near_water(x, y) {
                continue;
            }
            // skip pure land tiles whose corners are all well above water
            let corners = [hc(x, y), hc(x + 1, y), hc(x + 1, y + 1), hc(x, y + 1)];
            if corners.iter().all(|&c| c > WATER_LEVEL + 0.25) {
                continue;
            }
            let d = |cx: i32, cy: i32| WATER_LEVEL - hc(cx, cy);
            quad(
                &mut verts,
                [
                    (x as f32, y as f32, d(x, y), 0.0),
                    ((x + 1) as f32, y as f32, d(x + 1, y), 0.0),
                    ((x + 1) as f32, (y + 1) as f32, d(x + 1, y + 1), 0.0),
                    (x as f32, (y + 1) as f32, d(x, y + 1), 0.0),
                ],
            );
        }
    }
    // surrounding ocean (four slabs)
    let m = (w.max(h) as f32) * 2.0;
    let (fw, fh) = (w as f32, h as f32);
    let deep = 6.0;
    for (x0, z0, x1, z1) in [(-m, -m, fw + m, 0.0), (-m, fh, fw + m, fh + m), (-m, 0.0, 0.0, fh), (fw, 0.0, fw + m, fh)] {
        quad(&mut verts, [(x0, z0, deep, 1.0), (x1, z0, deep, 1.0), (x1, z1, deep, 1.0), (x0, z1, deep, 1.0)]);
    }
    let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("water-vb"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("water-ib"),
        contents: bytemuck::cast_slice(&idx),
        usage: wgpu::BufferUsages::INDEX,
    });
    (vbuf, ibuf, idx.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn surface_height_follows_the_mesh() {
        // a hill tile next to low grass: the drawn surface (corner averages) is far
        // below the tile's own height, and placement must follow the drawn surface
        let mut map = Map::new(8, 8);
        for (i, t) in map.tiles.iter_mut().enumerate() {
            t.terrain = Terrain::Grass;
            t.height = 0.3 + (i % 3) as f32 * 0.07;
        }
        let i = map.idx(4, 4);
        map.tiles[i].terrain = Terrain::Hills;
        map.tiles[i].height = 2.2;
        for (cx, cy) in [(4, 4), (5, 4), (5, 5), (4, 5), (0, 0), (8, 8)] {
            let s = surface_height(&map, Vec2::new(cx as f32, cy as f32));
            assert!((s - corner_height(&map, cx, cy)).abs() < 1e-5, "corner {cx},{cy}");
        }
        let centre = Vec2::new(4.5, 4.5);
        let drawn = surface_height(&map, centre);
        assert!(map.height_at(centre) - drawn > 0.5, "tile-centre height floats above the mesh");
        // continuous across tile edges and diagonals
        for k in 0..200 {
            let p = Vec2::new(1.0 + k as f32 * 0.031, 1.3 + k as f32 * 0.027);
            let a = surface_height(&map, p);
            let b = surface_height(&map, p + Vec2::splat(1e-3));
            assert!((a - b).abs() < 0.01, "jump at {p}");
        }
    }
}
