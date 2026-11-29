//! Directional-light shadow map: a 2048² depth texture whose orthographic
//! frustum is fitted to the visible ground footprint and snapped to texels to
//! avoid shimmering while the camera moves.

use crate::camera::Camera;
use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

pub const SHADOW_SIZE: u32 = 2048;
pub const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Tallest thing that casts shadows (wonders, aircraft).
const MAX_CASTER_HEIGHT: f32 = 9.0;

pub struct ShadowMap {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl ShadowMap {
    pub fn new(device: &wgpu::Device) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow-map"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        ShadowMap { view: tex.create_view(&Default::default()), sampler }
    }
}

/// Light view-projection fitted to the camera. Returns (matrix, world size of one texel,
/// ground-space bounds of the shadow frustum (min, max) for caster culling).
pub fn light_matrix(cam: &Camera, screen: Vec2, light_dir: Vec3) -> (Mat4, f32, (Vec2, Vec2)) {
    let max_dist = (cam.distance * 2.6).clamp(30.0, 150.0);
    let fp = cam.ground_footprint(screen, max_dist);
    let center2 = fp.iter().copied().sum::<Vec2>() / 4.0;
    let center = Vec3::new(center2.x, 0.0, center2.y);
    let up = if light_dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let view = glam::camera::rh::view::look_at_mat4(center + light_dir * 200.0, center, up);

    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    let mut glo = Vec2::splat(f32::MAX);
    let mut ghi = Vec2::splat(f32::MIN);
    for p in fp {
        glo = glo.min(p);
        ghi = ghi.max(p);
        for y in [-1.0, MAX_CASTER_HEIGHT] {
            let v = (view * Vec3::new(p.x, y, p.y).extend(1.0)).xyz();
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    // square, quantised extent so the texel size changes only in steps
    let margin = 2.0;
    let extent = ((hi.x - lo.x).max(hi.y - lo.y) + margin * 2.0).max(8.0);
    let extent = (extent / 8.0).ceil() * 8.0;
    let texel = extent / SHADOW_SIZE as f32;
    let cx = ((lo.x + hi.x) * 0.5 / texel).round() * texel;
    let cy = ((lo.y + hi.y) * 0.5 / texel).round() * texel;
    let half = extent * 0.5;
    // casters can sit outside the footprint between it and the light: extend toward the light
    let near = (-hi.z - 60.0).max(1.0);
    let far = -lo.z + 20.0;
    let proj = glam::camera::rh::proj::directx::orthographic(cx - half, cx + half, cy - half, cy + half, near, far);
    // ground-space region whose casters can land inside the frustum (light offset included)
    let shift = Vec2::new(light_dir.x, light_dir.z) / light_dir.y.max(0.2) * MAX_CASTER_HEIGHT;
    let gmin = glo.min(glo + shift) - Vec2::splat(margin + 2.0);
    let gmax = ghi.max(ghi + shift) + Vec2::splat(margin + 2.0);
    (proj * view, texel, (gmin, gmax))
}
