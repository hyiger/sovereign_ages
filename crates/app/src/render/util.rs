//! Small GPU/colour helpers shared by the render modules.

use glam::Vec3;

/// sRGB channel (0..1) to linear.
#[inline]
pub fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `0xRRGGBB` sRGB colour to linear RGB.
pub fn srgb(hex: u32) -> Vec3 {
    let r = ((hex >> 16) & 255) as f32 / 255.0;
    let g = ((hex >> 8) & 255) as f32 / 255.0;
    let b = (hex & 255) as f32 / 255.0;
    Vec3::new(to_linear(r), to_linear(g), to_linear(b))
}

/// 8-bit sRGB triple (as stored in `PlayerState::color`) to linear RGB.
pub fn srgb_u8(c: (u8, u8, u8)) -> Vec3 {
    Vec3::new(to_linear(c.0 as f32 / 255.0), to_linear(c.1 as f32 / 255.0), to_linear(c.2 as f32 / 255.0))
}

/// Cheap deterministic hash (for per-tile / per-entity visual variation).
#[inline]
pub fn hash2(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Hash to 0..1.
#[inline]
pub fn hashf(x: i32, y: i32, salt: u32) -> f32 {
    (hash2(x.wrapping_add(salt as i32 * 7919), y.wrapping_sub(salt as i32 * 104_729)) & 0xffff) as f32 / 65535.0
}

/// FNV-1a over a string (stable across runs and platforms).
pub fn hash_str(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// A GPU buffer that is rewritten every frame and grows (power of two) when needed.
pub struct DynBuffer {
    pub buf: wgpu::Buffer,
    cap: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl DynBuffer {
    pub fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages, initial: u64) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let cap = initial.max(256).next_power_of_two();
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: cap, usage, mapped_at_creation: false });
        DynBuffer { buf, cap, usage, label }
    }

    /// Upload `data`, reallocating only if it does not fit.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        let need = data.len() as u64;
        if need > self.cap {
            self.cap = need.next_power_of_two();
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: self.cap,
                usage: self.usage,
                mapped_at_creation: false,
            });
        }
        if need > 0 {
            queue.write_buffer(&self.buf, 0, data);
        }
    }
}

/// Create a WGSL shader module with `common.wgsl` prepended.
pub fn shader(device: &wgpu::Device, label: &str, src: &str) -> wgpu::ShaderModule {
    let full = format!("{}\n{}", include_str!("common.wgsl"), src);
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(full.into()) })
}

/// Premultiplied-alpha blending.
pub const BLEND_PREMUL: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};
