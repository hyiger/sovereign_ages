//! Frame rendering: 3D scene (MSAA) resolved into the target, then egui on top.

pub mod terrain;

use crate::camera::Camera;
use crate::gpu::{Gpu, SceneTargets};
use sovereign_sim::prelude::*;
use terrain::{Globals, TerrainRenderer};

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

pub struct Renderer {
    pub format: wgpu::TextureFormat,
    pub targets: SceneTargets,
    pub terrain: Option<TerrainRenderer>,
    /// Map generation id the terrain mesh was built for (seed, w, h).
    terrain_key: Option<(u64, u32, u32, u64)>,
    pub egui: egui_wgpu::Renderer,
}

pub const SKY: wgpu::Color = wgpu::Color { r: 0.035, g: 0.05, b: 0.08, a: 1.0 };

impl Renderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, w: u32, h: u32) -> Renderer {
        let egui = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        Renderer { format, targets: SceneTargets::new(&gpu.device, format, w, h), terrain: None, terrain_key: None, egui }
    }

    /// Feed this frame's simulation events (attacks, hits, deaths…) to the effects system.
    pub fn on_events(&mut self, _events: &[GameEvent]) {}

    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32) {
        if self.targets.size != (w.max(1), h.max(1)) {
            self.targets = SceneTargets::new(&gpu.device, self.format, w, h);
        }
    }

    /// (Re)build world-dependent GPU resources when a new match starts.
    fn ensure_world(&mut self, gpu: &Gpu, world: &World) {
        let key = (world.setup.seed, world.map.w, world.map.h, world.setup.map_kind as u64);
        if self.terrain_key != Some(key) {
            self.terrain = Some(TerrainRenderer::new(&gpu.device, &gpu.queue, self.format, &world.map));
            self.terrain_key = Some(key);
        }
    }

    pub fn render(&mut self, gpu: &Gpu, target: &wgpu::TextureView, scene: Option<SceneParams>, mut ui: EguiFrame) {
        let (w, h) = self.targets.size;
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });

        if let Some(sp) = &scene {
            self.ensure_world(gpu, sp.world);
            let t = self.terrain.as_mut().unwrap();
            t.sync(&gpu.queue, sp.world, sp.viewer);
            let mut cam = sp.camera.clone();
            cam.aspect = w as f32 / h as f32;
            let g = Globals::new(cam.view_proj(), cam.eye(), sp.world.map.w, sp.world.map.h, sp.world.time, sp.world.fog.reveal_all);
            gpu.queue.write_buffer(&t.globals, 0, bytemuck::bytes_of(&g));
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.msaa_color,
                    depth_slice: None,
                    resolve_target: Some(target),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(SKY), store: wgpu::StoreOp::Discard },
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
            if scene.is_some() {
                if let Some(t) = &self.terrain {
                    t.draw(&mut pass);
                }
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
        for id in &ui.textures.free {
            self.egui.free_texture(id);
        }
        ui.textures.clear();
        gpu.queue.submit(cmd_bufs.into_iter().chain(std::iter::once(encoder.finish())));
    }
}
