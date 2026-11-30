//! GPU device setup. On macOS wgpu selects the Metal backend; on Linux (CI /
//! headless screenshots) Vulkan, including the software lavapipe driver.

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// MSAA sample count for the 3D scene.
pub const MSAA: u32 = 4;

pub struct Gpu {
    /// Kept alive for as long as the device (surfaces are created from it).
    _instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Create a device. `surface` (if any) must be compatible with the chosen adapter.
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'static>>) -> Gpu {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .expect("no compatible GPU adapter found");
        let info = adapter.get_info();
        eprintln!("[gpu] adapter: {} ({:?}, {:?})", info.name, info.backend, info.device_type);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sovereign-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("failed to create GPU device");
        Gpu { _instance: instance, adapter, device, queue }
    }

    pub fn new_instance() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    }
}

/// Multisampled color target + resolve-compatible depth buffer for the 3D scene.
pub struct SceneTargets {
    pub size: (u32, u32),
    pub msaa_color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
}

impl SceneTargets {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, w: u32, h: u32) -> SceneTargets {
        let w = w.max(1);
        let h = h.max(1);
        let mk = |label: &str, fmt: wgpu::TextureFormat| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: MSAA,
                    dimension: wgpu::TextureDimension::D2,
                    format: fmt,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        SceneTargets { size: (w, h), msaa_color: mk("msaa-color", format), depth: mk("depth", DEPTH_FORMAT) }
    }
}
