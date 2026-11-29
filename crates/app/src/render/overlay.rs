//! Instanced overlay quads (see overlay.wgsl): ground decals, particles and
//! screen-facing bars. Three ordered batches per frame share one buffer.

use super::util::{DynBuffer, BLEND_PREMUL};
use crate::gpu::{DEPTH_FORMAT, MSAA};
use bytemuck::{Pod, Zeroable};

pub const K_RING: f32 = 0.0;
pub const K_DISC: f32 = 1.0;
pub const K_TILE: f32 = 2.0;
pub const K_BAR: f32 = 3.0;
pub const K_SMOKE: f32 = 4.0;
pub const K_GLOW: f32 = 5.0;
pub const K_STREAK: f32 = 6.0;
pub const K_RIPPLE: f32 = 7.0;
pub const K_DOT: f32 = 8.0;
pub const K_DEBRIS: f32 = 9.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct OInst {
    /// xyz centre, w = kind.
    pub pos_kind: [f32; 4],
    /// half width, half height, rotation, kind parameter.
    pub size: [f32; 4],
    /// Straight-alpha linear colour.
    pub color: [f32; 4],
    pub extra: [f32; 4],
}

/// Overlay batches for one frame, in draw order.
#[derive(Default)]
pub struct OverlayBatches {
    /// Ground decals (after models and water, depth-tested).
    pub decals: Vec<OInst>,
    /// Particles (depth-tested, no depth write).
    pub particles: Vec<OInst>,
    /// Bars and other always-on-top markers.
    pub top: Vec<OInst>,
}

impl OverlayBatches {
    pub fn clear(&mut self) {
        self.decals.clear();
        self.particles.clear();
        self.top.clear();
    }
}

pub struct OverlayRenderer {
    depth_pipe: wgpu::RenderPipeline,
    top_pipe: wgpu::RenderPipeline,
    buf: DynBuffer,
    staging: Vec<OInst>,
    ranges: [std::ops::Range<u32>; 3],
}

impl OverlayRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, layout: &wgpu::BindGroupLayout) -> Self {
        let shader = super::util::shader(device, "overlay.wgsl", include_str!("overlay.wgsl"));
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay-pl"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let mk = |label: &str, compare: wgpu::CompareFunction| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_overlay"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<OInst>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &ATTRS,
                    })],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: MSAA, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_overlay"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(BLEND_PREMUL), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        OverlayRenderer {
            depth_pipe: mk("overlay-depth", wgpu::CompareFunction::LessEqual),
            top_pipe: mk("overlay-top", wgpu::CompareFunction::Always),
            buf: DynBuffer::new(device, "overlay-instances", wgpu::BufferUsages::VERTEX, 64 * 1024),
            staging: Vec::new(),
            ranges: [0..0, 0..0, 0..0],
        }
    }

    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, b: &OverlayBatches) {
        self.staging.clear();
        let mut start = 0u32;
        for (i, list) in [&b.decals, &b.particles, &b.top].into_iter().enumerate() {
            self.staging.extend_from_slice(list);
            let end = self.staging.len() as u32;
            self.ranges[i] = start..end;
            start = end;
        }
        self.buf.write(device, queue, bytemuck::cast_slice(&self.staging));
    }

    /// Draw batch `i` (0 = decals, 1 = particles, 2 = top).
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, i: usize) {
        let r = self.ranges[i].clone();
        if r.is_empty() {
            return;
        }
        pass.set_pipeline(if i == 2 { &self.top_pipe } else { &self.depth_pipe });
        pass.set_vertex_buffer(0, self.buf.buf.slice(..));
        pass.draw(0..6, r);
    }
}
