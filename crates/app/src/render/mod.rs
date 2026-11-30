//! Frame rendering: shadow pass, MSAA 3D scene resolved into the target, then egui on top.
//!
//! Scene pass order: terrain → models (opaque, then alpha-to-coverage ghosts)
//! → water → ground decals → particles → bars (always on top).
//!
//! Modules: `terrain` (ground, water, fog/territory textures), `models`
//! (procedural mesh library), `scene` (per-frame instances), `decor` (trees and
//! deposits), `overlay` (rings, bars, particles), `effects` (event-driven
//! particles), `shadow` (sun shadow map), `showcase` (model test scene).

mod decor;
mod effects;
pub mod mesh;
pub mod models;
mod overlay;
mod scene;
mod shadow;
pub mod showcase;
pub mod terrain;
mod util;

use crate::camera::Camera;
use crate::gpu::{Gpu, SceneTargets};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};
use sovereign_sim::prelude::*;
use terrain::{TerrainPipelines, TerrainRenderer};

/// Everything the scene renderer needs for one frame.
pub struct SceneParams<'a> {
    pub world: &'a World,
    pub defs: &'a Defs,
    pub camera: &'a Camera,
    /// Player whose fog of war is shown.
    pub viewer: PlayerId,
    /// Interpolation factor between previous and current tick (0..1).
    pub alpha: f32,
    /// Selected entity ids (for selection rings).
    pub selection: &'a [EntityId],
    /// Entity under the mouse cursor (hover highlight).
    pub hovered: Option<EntityId>,
    /// Building placement ghost while the player is choosing a site.
    pub placement: Option<PlacementGhost>,
    /// Real (wall-clock) seconds since the client started, for animations.
    pub real_time: f32,
}

/// Building placement preview.
#[derive(Clone, Copy, Debug)]
pub struct PlacementGhost {
    pub building: BuildingTypeId,
    /// Footprint origin (top-left tile).
    pub origin: IVec2,
    pub valid: bool,
}

pub struct EguiFrame {
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub textures: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

/// Debug/scripted overrides used when `SceneParams` leaves a field empty (screenshots).
#[derive(Default, Clone, Copy)]
pub struct SceneOverrides {
    pub placement: Option<PlacementGhost>,
    pub hovered: Option<EntityId>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light_vp: [[f32; 4]; 4],
    eye: [f32; 4],
    light_dir: [f32; 4],
    sun: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
    haze: [f32; 4],
    map: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    screen: [f32; 4],
}

/// World-dependent GPU resources.
struct WorldRes {
    key: (u64, u32, u32, u64, usize),
    terrain: TerrainRenderer,
    decor: decor::Decor,
    /// Real time of the last decoration rebuild (rebuilds are throttled).
    decor_time: f32,
    bind_group: wgpu::BindGroup,
    /// Shadow-pass bind group (globals + fog texture, so unexplored decor casts no shadows).
    shadow_bg: wgpu::BindGroup,
}

pub struct Renderer {
    pub format: wgpu::TextureFormat,
    pub targets: SceneTargets,
    pub egui: egui_wgpu::Renderer,
    /// Scripted overrides (headless screenshots).
    pub overrides: SceneOverrides,
    scene_layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    lin_sampler: wgpu::Sampler,
    shadow: shadow::ShadowMap,
    shadow_layout: wgpu::BindGroupLayout,
    terrain_pipes: TerrainPipelines,
    models: models::ModelLib,
    model_pipes: scene::ModelRenderer,
    overlay: overlay::OverlayRenderer,
    effects: effects::Effects,
    builder: scene::SceneBuilder,
    batches: overlay::OverlayBatches,
    world: Option<WorldRes>,
    last_time: Option<f32>,
    /// Print per-frame CPU timings and instance counts (env `SOVEREIGN_RENDER_STATS`).
    stats: bool,
}

/// Background colour (matches the horizon haze).
pub const SKY: wgpu::Color = wgpu::Color { r: 0.42, g: 0.55, b: 0.70, a: 1.0 };

const LIGHT_DIR: Vec3 = Vec3::new(0.52, 0.78, -0.36);

impl Renderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, w: u32, h: u32) -> Renderer {
        let device = &gpu.device;
        let egui = egui_wgpu::Renderer::new(device, format, egui_wgpu::RendererOptions::default());
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene-bgl"),
            entries: &[
                uniform_entry,
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("shadow-bgl"), entries: &[uniform_entry, tex_entry(1)] });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let lin_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let t0 = std::time::Instant::now();
        let models = models::ModelLib::new(device);
        eprintln!("[render] {} procedural models built in {:.1} ms", models.len(), t0.elapsed().as_secs_f32() * 1000.0);
        Renderer {
            format,
            targets: SceneTargets::new(device, format, w, h),
            egui,
            overrides: SceneOverrides::default(),
            terrain_pipes: TerrainPipelines::new(device, format, &scene_layout),
            model_pipes: scene::ModelRenderer::new(device, format, &scene_layout, &shadow_layout),
            overlay: overlay::OverlayRenderer::new(device, format, &scene_layout),
            scene_layout,
            globals,
            lin_sampler,
            shadow: shadow::ShadowMap::new(device),
            shadow_layout,
            models,
            effects: effects::Effects::new(),
            builder: scene::SceneBuilder::default(),
            batches: overlay::OverlayBatches::default(),
            world: None,
            last_time: None,
            stats: std::env::var_os("SOVEREIGN_RENDER_STATS").is_some(),
        }
    }

    /// Feed this frame's simulation events (attacks, hits, deaths…) to the effects system.
    pub fn on_events(&mut self, events: &[GameEvent]) {
        self.effects.queue(events);
    }

    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32) {
        if self.targets.size != (w.max(1), h.max(1)) {
            self.targets = SceneTargets::new(&gpu.device, self.format, w, h);
        }
    }

    /// (Re)build world-dependent GPU resources when a new match starts or the map changes.
    fn ensure_world(&mut self, gpu: &Gpu, world: &World, now: f32) {
        let key = (world.setup.seed, world.map.w, world.map.h, world.setup.map_kind as u64, world.map.tiles.as_ptr() as usize);
        let rebuild = self.world.as_ref().is_none_or(|w| w.key != key);
        if rebuild {
            let terrain = TerrainRenderer::new(&gpu.device, &gpu.queue, &world.map);
            let decor = decor::Decor::new(&gpu.device, &gpu.queue, &world.map, &self.models);
            let bind_group = self.make_bind_group(&gpu.device, &terrain);
            let shadow_bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow-bg"),
                layout: &self.shadow_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&terrain.fog_view) },
                ],
            });
            self.world = Some(WorldRes { key, terrain, decor, decor_time: now, bind_group, shadow_bg });
            // a new match: forget what the previous one's fog of war remembered
            self.builder.forget();
        } else if let Some(w) = self.world.as_mut() {
            // buildings placed/destroyed: re-cull deposits under footprints
            // (throttled: at most once a second, the buffer is reused)
            if w.decor.version != world.map.passability_version && (now - w.decor_time).abs() >= 1.0 {
                w.decor.rebuild(&gpu.device, &gpu.queue, &world.map, &self.models);
                w.decor_time = now;
            }
        }
    }

    fn make_bind_group(&self, device: &wgpu::Device, terrain: &TerrainRenderer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bg"),
            layout: &self.scene_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&terrain.fog_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&terrain.terr_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.lin_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.shadow.view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.shadow.sampler) },
            ],
        })
    }

    pub fn render(&mut self, gpu: &Gpu, target: &wgpu::TextureView, scene: Option<SceneParams>, mut ui: EguiFrame) {
        let (w, h) = self.targets.size;
        let screen = Vec2::new(w as f32, h as f32);
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let mut views: Option<(Vec2, Vec2, Vec2, Vec2)> = None;

        if let Some(sp) = &scene {
            self.ensure_world(gpu, sp.world, sp.real_time);
            self.models.sync_defs(sp.defs);
            let wr = self.world.as_mut().unwrap();
            wr.terrain.sync(&gpu.queue, sp.world, sp.viewer);

            let mut cam = sp.camera.clone();
            cam.aspect = w as f32 / h.max(1) as f32;
            let view = cam.view();
            let vp = cam.proj() * view;
            let inv = view.inverse();
            let light = LIGHT_DIR.normalize();
            let (light_vp, texel, (slo, shi)) = shadow::light_matrix(&cam, screen, light);
            let eye = cam.eye();
            let px_per_unit = h as f32 / (2.0 * cam.distance * (cam.fov_y * 0.5).tan());
            let g = Globals {
                view_proj: vp.to_cols_array_2d(),
                light_vp: light_vp.to_cols_array_2d(),
                eye: [eye.x, eye.y, eye.z, sp.real_time],
                light_dir: [light.x, light.y, light.z, 1.0],
                sun: [1.62, 1.52, 1.34, texel],
                sky: [0.40, 0.46, 0.56, cam.distance * 1.1],
                ground: [0.26, 0.23, 0.18, 1.0],
                haze: [0.42, 0.55, 0.70, 0.010],
                map: [sp.world.map.w as f32, sp.world.map.h as f32, sp.world.time, if sp.world.fog.reveal_all { 1.0 } else { 0.0 }],
                cam_right: [inv.x_axis.x, inv.x_axis.y, inv.x_axis.z, if self.format.is_srgb() { 0.0 } else { 1.0 }],
                cam_up: [inv.y_axis.x, inv.y_axis.y, inv.y_axis.z, px_per_unit],
                screen: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            };
            gpu.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));

            // effects clock
            let dt = match self.last_time {
                Some(t0) => (sp.real_time - t0).clamp(0.0, 0.1),
                None => 0.0,
            };
            self.last_time = Some(sp.real_time);
            self.effects.process(sp.world, sp.defs);
            self.effects.update(dt);

            // view box on the ground for culling decorations
            let fp = cam.ground_footprint(screen, (cam.distance * 4.0).max(80.0));
            let mut vlo = Vec2::splat(f32::MAX);
            let mut vhi = Vec2::splat(f32::MIN);
            for p in fp {
                vlo = vlo.min(p);
                vhi = vhi.max(p);
            }
            // overlay sizes (bars, rings) are authored in points so they keep their size on Retina displays
            let ppp = if ui.pixels_per_point.is_finite() { ui.pixels_per_point.clamp(1.0, 4.0) } else { 1.0 };
            let fi = scene::FrameInfo { dt, units_per_px: ppp / px_per_unit.max(1e-3), view_lo: vlo, view_hi: vhi };
            self.batches.clear();
            let ghost = sp.placement.or(self.overrides.placement);
            let hovered = sp.hovered.or(self.overrides.hovered);
            let t0 = std::time::Instant::now();
            self.builder.build(sp, &self.models, &wr.decor, &mut self.effects, &mut self.batches, &fi, ghost, hovered);
            self.effects.emit(&mut self.batches.particles, sp.world);
            if self.stats {
                let n: usize = self.builder.opaque.iter().map(|v| v.len()).sum();
                eprintln!(
                    "[render] build {:.3} ms: {} model instances, {} decals, {} particles, {} bars",
                    t0.elapsed().as_secs_f64() * 1000.0,
                    n,
                    self.batches.decals.len(),
                    self.batches.particles.len(),
                    self.batches.top.len()
                );
            }
            self.model_pipes.upload(&gpu.device, &gpu.queue, &self.builder.opaque, &self.builder.trans);
            self.overlay.upload(&gpu.device, &gpu.queue, &self.batches);
            views = Some((vlo, vhi, slo, shi));
        }

        // shadow pass
        if let (Some((_, _, slo, shi)), Some(wr)) = (views, self.world.as_ref()) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow.view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &wr.shadow_bg, &[]);
            self.model_pipes.draw_shadow(&mut pass, &self.models, Some((&wr.decor, slo, shi)));
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.msaa_color,
                    depth_slice: None,
                    resolve_target: Some(target),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if scene.is_some() { SKY } else { wgpu::Color { r: 0.02, g: 0.025, b: 0.04, a: 1.0 } }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some((vlo, vhi, _, _)), Some(wr)) = (views, self.world.as_ref()) {
                pass.set_bind_group(0, &wr.bind_group, &[]);
                wr.terrain.draw_terrain(&mut pass, &self.terrain_pipes);
                self.model_pipes.draw_opaque(&mut pass, &self.models, Some((&wr.decor, vlo, vhi)));
                self.model_pipes.draw_translucent(&mut pass, &self.models);
                wr.terrain.draw_water(&mut pass, &self.terrain_pipes);
                self.overlay.draw(&mut pass, 0);
                self.overlay.draw(&mut pass, 1);
                self.overlay.draw(&mut pass, 2);
            }
        }

        // egui
        let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: ui.pixels_per_point };
        for (id, deltas) in &ui.textures.set {
            for delta in deltas.iter() {
                self.egui.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let cmd_bufs = self.egui.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &ui.primitives, &sd);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            self.egui.render(&mut pass, &ui.primitives, &sd);
        }
        gpu.queue.submit(cmd_bufs.into_iter().chain(std::iter::once(encoder.finish())));
        // Free only after submitting: this pass may still draw a texture whose handle
        // was dropped during it (e.g. the minimap when "Quit to Menu" ends the match),
        // and a destroyed texture in a submitted command buffer is a validation error.
        for id in &ui.textures.free {
            self.egui.free_texture(id);
        }
        ui.textures.clear();
    }
}
