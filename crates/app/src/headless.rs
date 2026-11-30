//! Offscreen rendering for automated screenshots and scripted UI flows (used in
//! CI and development). Input can be injected per frame (`next_events`), the
//! simulated window resized (`resize`) and its display scale set (`native_ppp`,
//! 2.0 = Retina).

use crate::client::Client;
use crate::gpu::Gpu;
use crate::render::{EguiFrame, Renderer};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub struct Headless {
    pub gpu: Gpu,
    pub renderer: Renderer,
    pub egui_ctx: egui::Context,
    pub w: u32,
    pub h: u32,
    /// Extra input events injected into every frame (e.g. a pointer position for hover shots).
    pub extra_events: Vec<egui::Event>,
    /// Input events for the next frame only (scripted clicks and key presses).
    pub next_events: Vec<egui::Event>,
    /// Display scale of the simulated screen (2.0 = Retina).
    pub native_ppp: f32,
    target: wgpu::Texture,
}

fn make_target(gpu: &Gpu, w: u32, h: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless-target"),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl Headless {
    pub fn new(w: u32, h: u32) -> Headless {
        let gpu = Gpu::new(Gpu::new_instance(), None);
        let renderer = Renderer::new(&gpu, FORMAT, w, h);
        let target = make_target(&gpu, w, h);
        let egui_ctx = egui::Context::default();
        crate::ui::style::apply(&egui_ctx);
        Headless { gpu, renderer, egui_ctx, w: w.max(1), h: h.max(1), extra_events: Vec::new(), next_events: Vec::new(), native_ppp: 1.0, target }
    }

    /// Change the simulated window size (pixels), like a window resize.
    pub fn resize(&mut self, w: u32, h: u32) {
        self.w = w.max(1);
        self.h = h.max(1);
        self.target = make_target(&self.gpu, self.w, self.h);
        self.renderer.resize(&self.gpu, self.w, self.h);
    }

    /// Points per pixel the next pass will use (display scale × UI zoom).
    pub fn points_per_pixel(&self) -> f32 {
        (self.native_ppp * self.egui_ctx.zoom_factor()).max(0.1)
    }

    /// Input for one pass: the simulated screen in points, the display scale and
    /// this frame's events.
    fn raw_input(&mut self) -> egui::RawInput {
        let ppp = self.points_per_pixel();
        let mut events = self.extra_events.clone();
        events.append(&mut self.next_events);
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.w as f32 / ppp, self.h as f32 / ppp))),
            events,
            // advance egui's clock so fade-in animations settle within a few frames
            time: Some(self.egui_ctx.input(|i| i.time) + 0.5),
            focused: true,
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.native_ppp);
        raw
    }

    /// Render one frame of the client (scene + UI). egui needs a couple of
    /// passes to settle layout, so callers usually render 2-3 frames before capturing.
    pub fn frame(&mut self, client: &mut Client) {
        client.screen = glam::Vec2::new(self.w as f32, self.h as f32);
        client.pixels_per_point = self.native_ppp;
        let raw = self.raw_input();
        let out = self.egui_ctx.run_pass(raw, |ctx| client.ui(ctx));
        let primitives = self.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        let view = self.target.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer.on_events(&client.frame_events);
        self.renderer.render(
            &self.gpu,
            &view,
            client.scene(),
            EguiFrame { primitives, textures: out.textures_delta, pixels_per_point: out.pixels_per_point },
        );
    }

    /// Render one UI-only frame (no 3D scene) drawn by `ui`, e.g. a menu or the
    /// campaign map. Like `frame`, render 2-3 times before capturing.
    pub fn frame_ui(&mut self, mut ui: impl FnMut(&egui::Context)) {
        let raw = self.raw_input();
        let out = self.egui_ctx.run_pass(raw, |ctx| ui(ctx));
        let primitives = self.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        let view = self.target.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer.render(&self.gpu, &view, None, EguiFrame { primitives, textures: out.textures_delta, pixels_per_point: out.pixels_per_point });
    }

    /// Read back the last frame and write it as a PNG.
    pub fn save_png(&self, path: &str) -> std::io::Result<()> {
        let bpr_unpadded = self.w * 4;
        let bpr = bpr_unpadded.div_ceil(256) * 256;
        let buf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bpr * self.h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(self.h) } },
            wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().expect("map callback").expect("map failed");
        let data = slice.get_mapped_range().expect("mapped range");
        let mut pixels = Vec::with_capacity((bpr_unpadded * self.h) as usize);
        for row in 0..self.h {
            let s = (row * bpr) as usize;
            pixels.extend_from_slice(&data[s..s + bpr_unpadded as usize]);
        }
        drop(data);
        buf.unmap();
        let file = std::fs::File::create(path)?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), self.w, self.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(std::io::Error::other)?;
        wr.write_image_data(&pixels).map_err(std::io::Error::other)?;
        Ok(())
    }
}
