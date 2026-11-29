//! Terrain mesh, fog-of-war texture and territory texture.

use crate::gpu::{DEPTH_FORMAT, MSAA};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use sovereign_sim::systems::fog::{EXPLORED, VISIBLE};
use sovereign_sim::prelude::*;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Globals {
    pub view_proj: [[f32; 4]; 4],
    pub light_dir: [f32; 4],
    pub map_size: [f32; 4],
    pub eye: [f32; 4],
}

impl Globals {
    pub fn new(view_proj: Mat4, eye: Vec3, map_w: u32, map_h: u32, time: f32, reveal: bool) -> Self {
        let l = Vec3::new(0.45, 0.85, 0.3).normalize();
        Globals {
            view_proj: view_proj.to_cols_array_2d(),
            light_dir: [l.x, l.y, l.z, 0.0],
            map_size: [map_w as f32, map_h as f32, time, if reveal { 1.0 } else { 0.0 }],
            eye: [eye.x, eye.y, eye.z, 1.0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

pub fn terrain_color(t: &Tile) -> Vec3 {
    let c = match t.terrain {
        Terrain::DeepWater => Vec3::new(0.07, 0.20, 0.38),
        Terrain::ShallowWater => Vec3::new(0.16, 0.38, 0.52),
        Terrain::Sand => Vec3::new(0.80, 0.74, 0.52),
        Terrain::Grass => Vec3::new(0.33, 0.55, 0.22),
        Terrain::Plains => Vec3::new(0.55, 0.58, 0.30),
        Terrain::Desert => Vec3::new(0.86, 0.70, 0.45),
        Terrain::Tundra => Vec3::new(0.52, 0.56, 0.48),
        Terrain::Snow => Vec3::new(0.90, 0.92, 0.95),
        Terrain::Hills => Vec3::new(0.44, 0.48, 0.25),
        Terrain::Mountain => Vec3::new(0.48, 0.45, 0.42),
        Terrain::Marsh => Vec3::new(0.30, 0.40, 0.28),
    };
    let c = if t.forest > 0 { c * (1.0 - 0.12 * t.forest as f32) + Vec3::new(0.0, 0.04, 0.0) } else { c };
    match t.deposit {
        Some(DepositKind::Ore) => Vec3::new(0.55, 0.45, 0.40),
        Some(DepositKind::Oil) => Vec3::new(0.12, 0.12, 0.12),
        Some(DepositKind::Rare(_)) => c.lerp(Vec3::new(0.9, 0.75, 0.2), 0.5),
        _ => c,
    }
}

pub struct TerrainRenderer {
    pipeline: wgpu::RenderPipeline,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
    pub globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    fog_tex: wgpu::Texture,
    terr_tex: wgpu::Texture,
    map_w: u32,
    map_h: u32,
    fog_version: u64,
    fog_player: PlayerId,
    terr_version: u64,
    pub layout: wgpu::BindGroupLayout,
}

impl TerrainRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, map: &Map) -> Self {
        let (vbuf, ibuf, index_count) = build_mesh(device, map);
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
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
        let terr_tex = mk_tex("territory", wgpu::TextureFormat::Rgba8Unorm);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fog-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain-bg"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&fog_tex.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&terr_tex.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("terrain.wgsl").into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain-pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain-pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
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
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let r = TerrainRenderer {
            pipeline,
            vbuf,
            ibuf,
            index_count,
            globals,
            bind_group,
            fog_tex,
            terr_tex,
            map_w: map.w,
            map_h: map.h,
            fog_version: u64::MAX,
            fog_player: u8::MAX,
            terr_version: u64::MAX,
            layout,
        };
        // initialise textures to fully visible / unowned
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
        if world.fog.version != self.fog_version || viewer != self.fog_player {
            self.fog_version = world.fog.version;
            self.fog_player = viewer;
            let data: Vec<u8> = match world.fog.vis.get(viewer as usize) {
                Some(v) if !world.fog.reveal_all => v
                    .iter()
                    .map(|&x| match x {
                        VISIBLE => 255,
                        EXPLORED => 128,
                        _ => 0,
                    })
                    .collect(),
                _ => vec![255; (self.map_w * self.map_h) as usize],
            };
            self.write_fog(queue, &data);
        }
        if world.territory.version != self.terr_version {
            self.terr_version = world.territory.version;
            let mut data = vec![0u8; (self.map_w * self.map_h * 4) as usize];
            for (i, &o) in world.territory.owner.iter().enumerate() {
                if o != NEUTRAL {
                    if let Some(p) = world.players.get(o as usize) {
                        data[i * 4] = p.color.0;
                        data[i * 4 + 1] = p.color.1;
                        data[i * 4 + 2] = p.color.2;
                        data[i * 4 + 3] = 255;
                    }
                }
            }
            self.write_territory(queue, &data);
        }
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count, 0, 0..1);
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }
}

/// One quad per tile with shared, height-averaged corners; water is flattened.
fn build_mesh(device: &wgpu::Device, map: &Map) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let (w, h) = (map.w as i32, map.h as i32);
    let corner_h = |cx: i32, cy: i32| -> f32 {
        let mut s = 0.0;
        let mut n = 0.0;
        for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
            let (x, y) = (cx + dx, cy + dy);
            if map.in_bounds(x, y) {
                let t = map.tile(x, y);
                s += if t.terrain.is_water() { t.height.min(-0.15) } else { t.height };
                n += 1.0;
            }
        }
        if n > 0.0 {
            s / n
        } else {
            0.0
        }
    };
    let mut heights = vec![0.0f32; ((w + 1) * (h + 1)) as usize];
    for cy in 0..=h {
        for cx in 0..=w {
            heights[(cy * (w + 1) + cx) as usize] = corner_h(cx, cy);
        }
    }
    let hc = |cx: i32, cy: i32| heights[(cy.clamp(0, h) * (w + 1) + cx.clamp(0, w)) as usize];
    let normal = |cx: i32, cy: i32| {
        let dx = hc(cx + 1, cy) - hc(cx - 1, cy);
        let dz = hc(cx, cy + 1) - hc(cx, cy - 1);
        Vec3::new(-dx, 2.0, -dz).normalize()
    };
    let mut verts: Vec<Vertex> = Vec::with_capacity((w * h * 4) as usize);
    let mut idx: Vec<u32> = Vec::with_capacity((w * h * 6) as usize);
    for y in 0..h {
        for x in 0..w {
            let t = map.tile(x, y);
            let col = terrain_color(t);
            // subtle per-tile variation so large fields are not flat colour
            let n = ((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663)) % 1000;
            let col = col * (0.95 + n as f32 / 1000.0 * 0.1);
            let base = verts.len() as u32;
            for (cx, cy) in [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)] {
                let nrm = normal(cx, cy);
                verts.push(Vertex { pos: [cx as f32, hc(cx, cy), cy as f32], normal: nrm.to_array(), color: col.to_array() });
            }
            idx.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
        }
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
