//! Windowed runtime: winit event loop, surface management, frame pacing.
//!
//! macOS notes: Retina scaling comes from the window scale factor (egui's
//! pixels_per_point; the 3D scene renders at full physical resolution); Cmd+Q
//! is handled by winit's default app menu (and `Client`); Ctrl+Cmd+F / F11
//! toggle fullscreen; a hidden (occluded/minimised) window stops redrawing and
//! pauses the match until it is shown again.

use crate::audio::Audio;
use crate::client::Client;
use crate::gpu::Gpu;
use crate::render::{EguiFrame, Renderer};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowId};

struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    last_frame: Instant,
    /// Minimised or fully covered: stop the redraw loop instead of spinning a core.
    occluded: bool,
}

pub struct App {
    client: Client,
    running: Option<Running>,
    audio: Audio,
}

impl App {
    pub fn new(client: Client, audio: Audio) -> App {
        App { client, running: None, audio }
    }
}

pub fn run(mut client: Client) {
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    if client.settings.music_seed == 0 {
        // first launch: pick the score's theme once and remember it
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        client.settings.music_seed = t.max(1);
        client.settings.save();
    }
    let audio = Audio::start(client.settings.music_seed);
    let mut app = App::new(client, audio);
    event_loop.run_app(&mut app).expect("run app");
    app.audio.shutdown();
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("Sovereign Ages").with_inner_size(LogicalSize::new(1600.0, 960.0)).with_min_inner_size(LogicalSize::new(1024.0, 680.0));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let instance = Gpu::new_instance();
        let surface = instance.create_surface(window.clone()).expect("create surface");
        let gpu = Gpu::new(instance, Some(&surface));
        let size = window.inner_size();
        let mut config = surface.get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1)).expect("surface unsupported by adapter");
        let caps = surface.get_capabilities(&gpu.adapter);
        if let Some(f) = caps.formats.iter().copied().find(|f| f.is_srgb()) {
            config.format = f;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu, config.format, config.width, config.height);
        let egui_ctx = egui::Context::default();
        crate::ui::style::apply(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        self.client.screen = glam::Vec2::new(config.width as f32, config.height as f32);
        self.running = Some(Running { window, surface, config, gpu, renderer, egui_ctx, egui_state, last_frame: Instant::now(), occluded: false });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.running.as_mut() else { return };
        let resp = r.egui_state.on_window_event(&r.window, &event);
        self.client.on_event(&event, resp.consumed);
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(focused) => self.audio.set_focused(focused),
            WindowEvent::Occluded(occluded) => {
                self.audio.set_occluded(occluded);
                r.occluded = occluded;
                // pause the match while nobody can see it (resumes when shown)
                self.client.set_occluded(occluded);
                el.set_control_flow(if occluded { ControlFlow::Wait } else { ControlFlow::Poll });
                if !occluded {
                    r.last_frame = Instant::now();
                    r.window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                r.config.width = size.width.max(1);
                r.config.height = size.height.max(1);
                r.surface.configure(&r.gpu.device, &r.config);
                r.renderer.resize(&r.gpu, r.config.width, r.config.height);
                self.client.screen = glam::Vec2::new(r.config.width as f32, r.config.height as f32);
            }
            WindowEvent::RedrawRequested => {
                if self.client.quit_requested {
                    el.exit();
                    return;
                }
                // Acquire the swapchain image BEFORE running egui: if the frame is
                // skipped (common on macOS while the window is still appearing),
                // egui's texture uploads for this pass would otherwise be lost and
                // later partial updates would hit unallocated textures.
                // The simulation only advances for frames that are drawn, so a
                // skipped frame neither loses events nor moves time unseen.
                let frame = match r.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        let size = r.window.inner_size();
                        r.config.width = size.width.max(1);
                        r.config.height = size.height.max(1);
                        r.surface.configure(&r.gpu.device, &r.config);
                        return;
                    }
                    _ => return,
                };
                let now = Instant::now();
                let dt = (now - r.last_frame).as_secs_f32();
                r.last_frame = now;
                self.client.pixels_per_point = r.window.scale_factor() as f32;
                self.client.update(dt);
                let raw = r.egui_state.take_egui_input(&r.window);
                let client = &mut self.client;
                let out = r.egui_ctx.run_pass(raw, |ctx| client.ui(ctx));
                self.audio.frame(&self.client, &out.platform_output, dt);
                if std::mem::take(&mut self.client.toggle_fullscreen) {
                    let full = r.window.fullscreen().is_some();
                    r.window.set_fullscreen(if full { None } else { Some(Fullscreen::Borderless(None)) });
                }
                if self.client.quit_requested {
                    el.exit();
                    return;
                }
                r.egui_state.handle_platform_output(&r.window, out.platform_output);
                let primitives = r.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                r.renderer.on_events(&self.client.frame_events);
                r.renderer.resize(&r.gpu, r.config.width, r.config.height);
                r.renderer.render(
                    &r.gpu,
                    &view,
                    self.client.scene(),
                    EguiFrame { primitives, textures: out.textures_delta, pixels_per_point: out.pixels_per_point },
                );
                r.window.pre_present_notify();
                r.gpu.queue.present(frame);
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        self.client.on_exit();
        self.audio.shutdown();
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(r) = self.running.as_ref().filter(|r| !r.occluded) {
            r.window.request_redraw();
        }
    }
}
