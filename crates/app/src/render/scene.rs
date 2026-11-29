//! Per-frame instance building (entities, projectiles, ghosts, overlays) and
//! the instanced model pipelines (opaque, alpha-to-coverage, shadow).
//!
//! Fog of war: own/allied entities are drawn live; other units only while
//! `fog::is_entity_visible`; other buildings live while visible, otherwise as
//! last seen (`FogMemory`: never-seen ones stay hidden, ones destroyed out of
//! sight linger until their site is seen again, no health/smoke/progress leaks).
//! Models standing on never-explored tiles are culled on the GPU (decor too).
//! Everything on the ground is placed with `terrain::surface_height`, the drawn surface.

use super::decor::Decor;
use super::effects::Effects;
use super::models::*;
use super::overlay::*;
use super::util::{srgb, srgb_u8, DynBuffer};
use super::{PlacementGhost, SceneParams};
use super::terrain::surface_height;
use crate::camera::{building_base, entity_base, ground_height, is_friendly_to, sees_all, to_render, AIR_HEIGHT, WATER_LEVEL};
use crate::gpu::{DEPTH_FORMAT, MSAA};
use glam::{Vec2, Vec3};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat::Projectile;
use sovereign_sim::systems::fog;
use std::collections::HashMap;
use std::ops::Range;

pub struct ModelRenderer {
    opaque: wgpu::RenderPipeline,
    a2c: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    inst: DynBuffer,
    staging: Vec<Instance>,
    draws_opaque: Vec<(ModelId, Range<u32>)>,
    draws_trans: Vec<(ModelId, Range<u32>)>,
}

impl ModelRenderer {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scene_layout: &wgpu::BindGroupLayout,
        shadow_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = super::util::shader(device, "models.wgsl", include_str!("models.wgsl"));
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("models-pl"),
            bind_group_layouts: &[Some(scene_layout)],
            immediate_size: 0,
        });
        let spl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow-pl"),
            bind_group_layouts: &[Some(shadow_layout)],
            immediate_size: 0,
        });
        let buffers = [Some(vertex_layout()), Some(instance_layout())];
        let mk = |label: &str, a2c: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_model"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState { cull_mode: if a2c { None } else { Some(wgpu::Face::Back) }, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: MSAA, mask: !0, alpha_to_coverage_enabled: a2c },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_model"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque = mk("models-opaque", false);
        let a2c = mk("models-a2c", true);
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("models-shadow"),
            layout: Some(&spl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_shadow"), compilation_options: Default::default(), buffers: &buffers },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: super::shadow::SHADOW_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        ModelRenderer {
            opaque,
            a2c,
            shadow,
            inst: DynBuffer::new(device, "model-instances", wgpu::BufferUsages::VERTEX, 256 * 1024),
            staging: Vec::new(),
            draws_opaque: Vec::new(),
            draws_trans: Vec::new(),
        }
    }

    /// Flatten per-model buckets into the instance buffer (one draw per model).
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, opaque: &[Vec<Instance>], trans: &[Vec<Instance>]) {
        self.staging.clear();
        self.draws_opaque.clear();
        self.draws_trans.clear();
        for (list, draws) in [(opaque, &mut self.draws_opaque), (trans, &mut self.draws_trans)] {
            for (m, v) in list.iter().enumerate() {
                if v.is_empty() {
                    continue;
                }
                let a = self.staging.len() as u32;
                self.staging.extend_from_slice(v);
                draws.push((m as ModelId, a..self.staging.len() as u32));
            }
        }
        self.inst.write(device, queue, bytemuck::cast_slice(&self.staging));
    }

    fn draw_list<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, lib: &'a ModelLib, list: &[(ModelId, Range<u32>)]) {
        if list.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, lib.vbuf.slice(..));
        pass.set_vertex_buffer(1, self.inst.buf.slice(..));
        pass.set_index_buffer(lib.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        for (m, r) in list {
            let info = lib.info(*m);
            pass.draw_indexed(info.first_index..info.first_index + info.index_count, info.base_vertex, r.clone());
        }
    }

    pub fn draw_opaque<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, lib: &'a ModelLib, decor: Option<(&'a Decor, Vec2, Vec2)>) {
        pass.set_pipeline(&self.opaque);
        self.draw_list(pass, lib, &self.draws_opaque);
        if let Some((d, lo, hi)) = decor {
            pass.set_vertex_buffer(0, lib.vbuf.slice(..));
            pass.set_index_buffer(lib.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            d.draw(pass, lib, lo, hi);
        }
    }

    pub fn draw_translucent<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, lib: &'a ModelLib) {
        if self.draws_trans.is_empty() {
            return;
        }
        pass.set_pipeline(&self.a2c);
        self.draw_list(pass, lib, &self.draws_trans);
    }

    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, lib: &'a ModelLib, decor: Option<(&'a Decor, Vec2, Vec2)>) {
        pass.set_pipeline(&self.shadow);
        self.draw_list(pass, lib, &self.draws_opaque);
        if let Some((d, lo, hi)) = decor {
            pass.set_vertex_buffer(0, lib.vbuf.slice(..));
            pass.set_index_buffer(lib.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            d.draw(pass, lib, lo, hi);
        }
    }
}

/// Builds model instances and overlay quads from the world each frame.
#[derive(Default)]
pub struct SceneBuilder {
    pub opaque: Vec<Vec<Instance>>,
    pub trans: Vec<Vec<Instance>>,
    selected: Vec<bool>,
    memory: FogMemory,
}

/// What the viewer last saw of a non-allied building.
#[derive(Clone, Copy, Debug)]
struct SeenBuilding {
    bt: BuildingTypeId,
    owner: PlayerId,
    era: u8,
    pos: Vec2,
    origin: IVec2,
    /// Construction progress when last seen (None = finished).
    progress: Option<f32>,
}

impl SeenBuilding {
    fn of(world: &World, bt: BuildingTypeId, e: &Entity) -> Self {
        let b = e.b();
        SeenBuilding {
            bt,
            owner: e.owner,
            era: world.players.get(e.owner as usize).map_or(0, |p| p.era),
            pos: e.pos,
            origin: b.origin,
            progress: (!b.constructed).then_some(b.build_progress),
        }
    }
}

/// Fog-of-war memory: non-allied buildings are drawn as they were last seen
/// while fog hides them (never-seen ones are not drawn at all, ones destroyed out
/// of sight linger until the spot is seen again). No live state (health,
/// construction, smoke) leaks through.
#[derive(Default)]
struct FogMemory {
    viewer: Option<PlayerId>,
    seen: HashMap<EntityId, SeenBuilding>,
}

/// How an on-map entity is shown to the viewer this frame.
#[derive(Debug)]
enum Shown {
    /// Live state (own/allied, or currently visible).
    Live,
    /// Hidden by fog: draw this remembered snapshot instead.
    Remembered(SeenBuilding),
    Hidden,
}

impl FogMemory {
    /// Start a frame: forget everything when the viewer changed or sees the whole map.
    fn begin(&mut self, viewer: PlayerId, all_seen: bool) {
        if all_seen || self.viewer != Some(viewer) {
            self.seen.clear();
            self.viewer = Some(viewer);
        }
    }

    /// Classify an on-map entity and refresh the memory of visible buildings.
    fn observe(&mut self, world: &World, defs: &Defs, viewer: PlayerId, all_seen: bool, e: &Entity) -> Shown {
        if all_seen || is_friendly_to(world, viewer, e) {
            if e.is_building() && !self.seen.is_empty() {
                // captured by the viewer's team: live from now on
                self.seen.remove(&e.id);
            }
            return Shown::Live;
        }
        let visible = fog::is_entity_visible(defs, world, viewer, e);
        match e.kind {
            EntityKind::Building(bt) if visible => {
                self.seen.insert(e.id, SeenBuilding::of(world, bt, e));
                Shown::Live
            }
            EntityKind::Building(_) => self.seen.get(&e.id).copied().map_or(Shown::Hidden, Shown::Remembered),
            EntityKind::Unit(_) if visible => Shown::Live,
            EntityKind::Unit(_) => Shown::Hidden,
        }
    }

    /// Remembered buildings that no longer exist (destroyed or removed out of
    /// sight): calls `draw` for each while its site stays hidden, and forgets
    /// it once the viewer sees the site again.
    fn ghosts(&mut self, world: &World, defs: &Defs, viewer: PlayerId, mut draw: impl FnMut(&SeenBuilding)) {
        self.seen.retain(|id, s| {
            if world.entities.get(*id).is_some_and(|e| !e.dead && e.is_building()) {
                return true; // still standing: handled by `observe`
            }
            let Some(bd) = defs.buildings.get(s.bt.idx()) else { return false };
            if Map::footprint_tiles(s.origin, bd.footprint).any(|t| world.fog.visible(viewer, t)) {
                return false;
            }
            draw(s);
            true
        });
    }
}

pub struct FrameInfo {
    /// Real seconds since the previous frame (effects).
    pub dt: f32,
    /// World units per screen pixel at the camera target (bar sizing).
    pub units_per_px: f32,
    /// Ground-space box that is on screen (fish ripples).
    pub view_lo: Vec2,
    pub view_hi: Vec2,
}

const NEUTRAL_COLOR: Vec3 = Vec3::new(0.45, 0.45, 0.45);

fn team_color(world: &World, owner: PlayerId) -> Vec3 {
    if owner == NEUTRAL {
        return NEUTRAL_COLOR;
    }
    world.players.get(owner as usize).map_or(NEUTRAL_COLOR, |p| srgb_u8(p.color))
}

fn health_color(f: f32) -> Vec3 {
    // green -> yellow -> red
    if f > 0.5 {
        srgb(0x48d048).lerp(srgb(0xe8d040), ((1.0 - f) * 2.0).clamp(0.0, 1.0))
    } else {
        srgb(0xe8d040).lerp(srgb(0xe03a2a), ((0.5 - f) * 2.0).clamp(0.0, 1.0))
    }
}

/// Height for a flat ground decal of radius `r` centred at `c`: above the drawn
/// terrain everywhere under it, so slopes do not swallow part of a ring.
fn decal_height(world: &World, c: Vec2, r: f32) -> f32 {
    let mut h = ground_height(world, c);
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)] {
        h = h.max(ground_height(world, c + Vec2::new(dx, dy) * r));
    }
    h + 0.05
}

/// Selection / hover outline (rounded square) around a building footprint.
fn building_ring(out: &mut Vec<OInst>, world: &World, base: Vec3, fp: f32, team: Vec3, selected: bool, hover: bool) {
    if !selected && !hover {
        return;
    }
    let half = fp * 0.5 + 0.18;
    let y = decal_height(world, Vec2::new(base.x, base.z), half * 1.4).max(base.y + 0.1);
    let rc = Vec3::new(base.x, y, base.z);
    if selected {
        ring(out, rc, half, team * 1.2 + Vec3::splat(0.08), 0.95, 0.9, 1.0);
    } else {
        ring(out, rc, half, Vec3::ONE, 0.6, 0.93, 1.0);
    }
}

fn ring(out: &mut Vec<OInst>, c: Vec3, r: f32, col: Vec3, alpha: f32, inner: f32, square: f32) {
    out.push(OInst {
        pos_kind: [c.x, c.y, c.z, K_RING],
        size: [r, r, 0.0, inner],
        color: col.extend(alpha).to_array(),
        extra: [square, 0.0, 0.0, 0.0],
    });
}

fn bar(out: &mut Vec<OInst>, c: Vec3, half_w: f32, half_h: f32, fill: f32, col: Vec3) {
    out.push(OInst {
        pos_kind: [c.x, c.y, c.z, K_BAR],
        size: [half_w, half_h, 0.0, 0.0],
        color: col.extend(1.0).to_array(),
        extra: [fill.clamp(0.0, 1.0), 0.06, 0.06, 0.07],
    });
}

impl SceneBuilder {
    /// Drop the fog-of-war memory (new match).
    pub fn forget(&mut self) {
        self.memory.seen.clear();
        self.memory.viewer = None;
    }

    /// Model instance for a building of type `bt` centred at `pos`. Returns
    /// (model, instance, base position, scaled height, footprint size in tiles).
    #[allow(clippy::too_many_arguments)]
    fn building_instance(
        world: &World,
        defs: &Defs,
        lib: &ModelLib,
        bt: BuildingTypeId,
        era: u8,
        pos: Vec2,
        origin: IVec2,
        progress: Option<f32>,
        team: Vec3,
    ) -> (ModelId, Instance, Vec3, f32, f32) {
        let bd = defs.building(bt);
        let model = lib.building(bt, era);
        let info = lib.info(model);
        let fp = bd.footprint.0.max(bd.footprint.1) as f32;
        let s = if info.footprint > 0.0 { fp / info.footprint } else { 1.0 };
        let yaw = if info.key == "dock" { dock_yaw(world, origin, bd.footprint) } else { 0.0 };
        let base = building_base(world, bd.footprint, pos);
        let mut inst = Instance::new(base, yaw, s, team);
        if let Some(p) = progress {
            inst.params[0] = info.height * p.clamp(0.03, 1.0);
        }
        (model, inst, base, info.height * s, fp)
    }

    /// Draw a building as remembered by the fog of war (model and selection ring only).
    #[allow(clippy::too_many_arguments)]
    fn remembered(&mut self, world: &World, defs: &Defs, lib: &ModelLib, ov: &mut OverlayBatches, s: &SeenBuilding, selected: bool, hover: bool) {
        if s.bt.idx() >= defs.buildings.len() {
            return;
        }
        let team = team_color(world, s.owner);
        let (model, mut inst, base, _, fp) = Self::building_instance(world, defs, lib, s.bt, s.era, s.pos, s.origin, s.progress, team);
        inst.color[3] = if hover { 0.45 } else { 0.0 };
        self.opaque[model as usize].push(inst);
        building_ring(&mut ov.decals, world, base, fp, team, selected, hover);
    }

    fn reset(&mut self, n: usize) {
        if self.opaque.len() != n {
            self.opaque = vec![Vec::new(); n];
            self.trans = vec![Vec::new(); n];
        }
        for v in self.opaque.iter_mut().chain(self.trans.iter_mut()) {
            v.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        sp: &SceneParams,
        lib: &ModelLib,
        decor: &Decor,
        effects: &mut Effects,
        ov: &mut OverlayBatches,
        fi: &FrameInfo,
        ghost: Option<PlacementGhost>,
        hovered: Option<EntityId>,
    ) {
        self.reset(lib.len());
        let world = sp.world;
        let defs = sp.defs;
        let t = sp.real_time;
        let viewer = sp.viewer;
        let alpha = sp.alpha.clamp(0.0, 1.0);
        self.selected.clear();
        self.selected.resize(world.entities.capacity(), false);
        for id in sp.selection {
            if world.entities.contains(*id) {
                if let Some(s) = self.selected.get_mut(id.index as usize) {
                    *s = true;
                }
            }
        }
        // bars and rings keep a roughly constant on-screen size
        let px = fi.units_per_px.clamp(0.004, 0.2);
        let bar_h = (3.0 * px).clamp(0.035, 0.22);
        let flag_model = lib.must("flag");
        let all_seen = sees_all(world, viewer);
        self.memory.begin(viewer, all_seen);

        for e in world.entities.iter() {
            if !e.on_map() {
                continue;
            }
            let selected = self.selected.get(e.id.index as usize).copied().unwrap_or(false);
            let hover = hovered == Some(e.id);
            match self.memory.observe(world, defs, viewer, all_seen, e) {
                Shown::Live => {}
                Shown::Remembered(s) => {
                    self.remembered(world, defs, lib, ov, &s, selected, hover);
                    continue;
                }
                Shown::Hidden => continue,
            }
            let pos = e.prev_pos.lerp(e.pos, alpha);
            let base = entity_base(world, defs, e, pos);
            let team = team_color(world, e.owner);
            let max_hp = world.max_hp(defs, e).max(1.0);
            let hp_frac = (e.hp / max_hp).clamp(0.0, 1.0);
            match e.kind {
                EntityKind::Unit(ut) => {
                    let ud = defs.unit(ut);
                    let model = lib.unit(ut);
                    let info = lib.info(model);
                    let phase = e.id.index as f32 * 1.618;
                    let moving = (e.pos - e.prev_pos).length_squared() > 1e-6;
                    let fwd = Vec3::new(e.facing.cos(), 0.0, e.facing.sin());
                    let mut p = base;
                    let (mut pitch, mut roll) = (0.0f32, 0.0f32);
                    let cavalry = matches!(ud.class, UnitClass::LightCavalry | UnitClass::HeavyCavalry | UnitClass::RangedCavalry | UnitClass::Scout);
                    match ud.domain {
                        Domain::Land => {
                            if moving {
                                let k = if cavalry { 0.07 } else { 0.045 };
                                let f = if cavalry { 11.0 } else { 9.0 };
                                p.y += (t * f + phase).sin().abs() * k;
                                if cavalry {
                                    pitch = (t * f + phase).sin() * 0.05;
                                }
                            }
                        }
                        Domain::Water => {
                            p.y += (t * 1.4 + phase).sin() * 0.035;
                            roll = (t * 1.1 + phase).sin() * 0.05;
                            pitch = (t * 0.8 + phase * 1.3).sin() * 0.025;
                        }
                        Domain::Air => {
                            p.y += (t * 1.3 + phase).sin() * 0.15;
                            if moving {
                                pitch = -0.05;
                                roll = (t * 0.7 + phase).sin() * 0.12;
                            }
                        }
                    }
                    // recoil / lunge right after an attack
                    if let Some(att) = &ud.attack {
                        if e.attack_cooldown > 0.0 {
                            let el = att.cooldown - e.attack_cooldown;
                            if (0.0..0.25).contains(&el) {
                                let k = 1.0 - el / 0.25;
                                if att.range > 1.5 {
                                    p -= fwd * 0.08 * k;
                                } else {
                                    p += fwd * 0.12 * k;
                                }
                            }
                        }
                    }
                    let mut inst = Instance::new(p, -e.facing, 1.0, team);
                    inst.xf[2] = pitch;
                    inst.xf[3] = roll;
                    inst.color[3] = if hover {
                        0.6
                    } else if selected {
                        0.2
                    } else {
                        0.0
                    };
                    self.opaque[model as usize].push(inst);

                    // overlays
                    let r = ud.radius.max(0.28) * 1.3 + 0.08;
                    let ring_y = match ud.domain {
                        Domain::Air => ground_height(world, pos) + 0.05,
                        Domain::Water => WATER_LEVEL + 0.04,
                        // only rings need the slope-proof height (it samples the terrain)
                        Domain::Land if selected || hover => decal_height(world, pos, r),
                        Domain::Land => base.y + 0.05,
                    };
                    let rc = Vec3::new(base.x, ring_y, base.z);
                    if ud.domain == Domain::Air {
                        ov.decals.push(OInst {
                            pos_kind: [rc.x, rc.y, rc.z, K_DISC],
                            size: [0.7, 0.7, 0.0, 0.0],
                            color: [0.0, 0.0, 0.0, 0.28],
                            extra: [0.0; 4],
                        });
                    }
                    if selected {
                        ring(&mut ov.decals, rc, r, team * 1.2 + Vec3::splat(0.08), 0.95, 0.74, 0.0);
                    } else if hover {
                        ring(&mut ov.decals, rc, r, Vec3::ONE, 0.6, 0.82, 0.0);
                    }
                    if selected || hp_frac < 0.999 {
                        let top = p.y + info.height.max(0.5) + 0.22;
                        // capped so zoomed-out armies are not buried under their own bars
                        let hw = (16.0 * px).clamp(0.22, 0.8) * if ud.pop > 1 { 1.3 } else { 1.0 };
                        bar(&mut ov.top, Vec3::new(p.x, top, p.z), hw, bar_h, hp_frac, health_color(hp_frac));
                    }
                }
                EntityKind::Building(bt) => {
                    let era = world.players.get(e.owner as usize).map_or(0, |p| p.era);
                    let bs = e.b();
                    let progress = (!bs.constructed).then_some(bs.build_progress);
                    let (model, mut inst, base, height, fp) =
                        Self::building_instance(world, defs, lib, bt, era, pos, bs.origin, progress, team);
                    inst.color[3] = if hover {
                        0.45
                    } else if selected {
                        0.12
                    } else {
                        0.0
                    };
                    self.opaque[model as usize].push(inst);

                    // smoke from badly damaged buildings
                    if bs.constructed && hp_frac < 0.5 {
                        let top = base + Vec3::Y * height * 0.7;
                        effects.burning(top, (0.6 - hp_frac) * 2.0, fi.dt);
                    }
                    building_ring(&mut ov.decals, world, base, fp, team, selected, hover);
                    let top = base.y + height + 0.35;
                    let hw = (fp * 0.32).max((22.0 * px).clamp(0.3, 2.2));
                    let mut y = top;
                    if selected || hp_frac < 0.999 {
                        bar(&mut ov.top, Vec3::new(base.x, y, base.z), hw, bar_h, hp_frac, health_color(hp_frac));
                        y += bar_h * 2.8;
                    }
                    if !bs.constructed {
                        bar(&mut ov.top, Vec3::new(base.x, y, base.z), hw, bar_h * 0.8, bs.build_progress, srgb(0x7ec8ff));
                    }
                    // rally flag + dotted line for own selected buildings
                    if selected && e.owner == viewer {
                        if let Some(rp) = bs.rally {
                            let fy = ground_height(world, rp);
                            self.opaque[flag_model as usize].push(Instance::new(to_render(rp, fy), 0.6 + (t * 0.8).sin() * 0.1, 1.0, team));
                            let from = Vec2::new(base.x, base.z);
                            let d = rp - from;
                            let n = (d.length() / 0.7) as i32;
                            for k in 1..n {
                                let q = from + d * (k as f32 / n as f32);
                                let qy = ground_height(world, q) + 0.06;
                                ov.decals.push(OInst {
                                    pos_kind: [q.x, qy, q.y, K_DOT],
                                    size: [0.09, 0.09, 0.0, 0.0],
                                    color: (team * 1.2).extend(0.8).to_array(),
                                    extra: [0.0; 4],
                                });
                            }
                        }
                    }
                }
            }
        }

        // remembered buildings that no longer exist (destroyed or removed out of
        // sight) stay on the map until the viewer sees their site again
        if !self.memory.seen.is_empty() {
            let mut memory = std::mem::take(&mut self.memory);
            memory.ghosts(world, defs, viewer, |s| self.remembered(world, defs, lib, ov, s, false, false));
            self.memory = memory;
        }

        // projectiles
        let tick_dt = 1.0 / defs.rules.ticks_per_second.max(1) as f32;
        for pr in &world.projectiles {
            if !all_seen && !world.fog.visible(viewer, Map::tile_of(pr.pos)) {
                continue;
            }
            self.projectile(world, defs, lib, effects, ov, pr, alpha, tick_dt, fi.dt);
        }

        // placement ghost
        if let Some(g) = ghost {
            if (g.building.idx()) < defs.buildings.len() {
                let bd = defs.building(g.building);
                let era = world.players.get(viewer as usize).map_or(0, |p| p.era);
                let model = lib.building(g.building, era);
                let info = lib.info(model);
                let center = Map::footprint_center(g.origin, bd.footprint);
                let fp = bd.footprint.0.max(bd.footprint.1) as f32;
                let s = if info.footprint > 0.0 { fp / info.footprint } else { 1.0 };
                let mut h = 0.0;
                for tt in Map::footprint_tiles(g.origin, bd.footprint) {
                    h += surface_height(&world.map, Map::center(tt));
                }
                let h = (h / (bd.footprint.0 as f32 * bd.footprint.1 as f32).max(1.0)).max(WATER_LEVEL);
                let yaw = if info.key == "dock" { dock_yaw(world, g.origin, bd.footprint) } else { 0.0 };
                let mut inst = Instance::new(to_render(center, h), yaw, s, team_color(world, viewer));
                inst.params[3] = if g.valid { MODE_GHOST_OK } else { MODE_GHOST_BAD };
                self.trans[model as usize].push(inst);
                for tt in Map::footprint_tiles(g.origin, bd.footprint) {
                    let ok = world.map.in_bounds(tt.x, tt.y) && {
                        let tile = world.map.tile(tt.x, tt.y);
                        !world.map.is_occupied(tt.x, tt.y) && tile.forest == 0 && (tile.terrain.buildable() || bd.placement.coastal)
                    };
                    let col = if !ok {
                        srgb(0xff3a2a)
                    } else if g.valid {
                        srgb(0x50ff70)
                    } else {
                        srgb(0xffa030)
                    };
                    let c = Map::center(tt);
                    let y = decal_height(world, c, 0.5);
                    ov.decals.push(OInst {
                        pos_kind: [c.x, y, c.y, K_TILE],
                        size: [0.48, 0.48, 0.0, 0.0],
                        color: col.extend(0.75).to_array(),
                        extra: [0.0; 4],
                    });
                }
            }
        }

        // fish shoals ripple on screen
        for f in &decor.fish {
            if f.x < fi.view_lo.x - 1.0 || f.y < fi.view_lo.y - 1.0 || f.x > fi.view_hi.x + 1.0 || f.y > fi.view_hi.y + 1.0 {
                continue;
            }
            let ph = super::util::hashf(f.x as i32, f.y as i32, 3);
            ov.decals.push(OInst {
                pos_kind: [f.x, WATER_LEVEL + 0.02, f.y, K_RIPPLE],
                size: [0.5, 0.5, 0.0, 0.0],
                color: [0.9, 0.97, 1.0, 0.55],
                extra: [ph, 0.0, 0.0, 0.0],
            });
            // a darting fish glint
            let tt = t * 0.9 + ph * 7.0;
            if (tt.fract()) < 0.08 {
                ov.particles.push(OInst {
                    pos_kind: [f.x + (ph - 0.5) * 0.6, WATER_LEVEL + 0.08, f.y + (ph * 3.1).sin() * 0.3, K_GLOW],
                    size: [0.08, 0.08, 0.0, 0.0],
                    color: [0.9, 0.95, 1.0, 0.8],
                    extra: [0.0; 4],
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn projectile(
        &mut self,
        world: &World,
        defs: &Defs,
        lib: &ModelLib,
        effects: &mut Effects,
        ov: &mut OverlayBatches,
        pr: &Projectile,
        alpha: f32,
        tick_dt: f32,
        dt: f32,
    ) {
        let total = pr.start.distance(pr.dest).max(0.01);
        let dir2 = (pr.dest - pr.start) / total;
        let cur = pr.pos - dir2 * pr.speed * tick_dt * (1.0 - alpha);
        let f = ((cur - pr.start).length() / total).clamp(0.0, 1.0);
        let src_h = match world.entities.get(pr.source) {
            Some(e) => match e.kind {
                EntityKind::Unit(ut) => match defs.unit(ut).domain {
                    Domain::Air => AIR_HEIGHT,
                    Domain::Water => WATER_LEVEL + 0.5,
                    Domain::Land => ground_height(world, pr.start) + 0.6,
                },
                EntityKind::Building(bt) => ground_height(world, pr.start) + defs.building(bt).footprint.0 as f32 * 0.45 + 0.8,
            },
            None => ground_height(world, pr.start) + 0.6,
        };
        let dst_h = match pr.target.and_then(|id| world.entities.get(id)) {
            Some(e) if e.unit_type().is_some_and(|u| defs.unit(u).domain == Domain::Air) => AIR_HEIGHT,
            Some(e) if e.unit_type().is_some_and(|u| defs.unit(u).domain == Domain::Water) => WATER_LEVEL + 0.3,
            _ => ground_height(world, pr.dest) + 0.35,
        };
        let (h0, h1) = if pr.fx == AttackFx::Torpedo { (WATER_LEVEL - 0.12, WATER_LEVEL - 0.12) } else { (src_h, dst_h) };
        let y = h0 + (h1 - h0) * f + pr.arc * 4.0 * f * (1.0 - f);
        let dydf = (h1 - h0) + pr.arc * 4.0 * (1.0 - 2.0 * f);
        let pitch = dydf.atan2(total);
        let yaw = -dir2.y.atan2(dir2.x);
        let p = Vec3::new(cur.x, y, cur.y);
        let key = match pr.fx {
            AttackFx::Arrow => "proj_arrow",
            AttackFx::Shell => "proj_shell",
            AttackFx::Rocket => "proj_rocket",
            AttackFx::Bomb => "proj_bomb",
            AttackFx::Torpedo => "proj_torpedo",
            AttackFx::Bullet | AttackFx::Melee => {
                if pr.fx == AttackFx::Bullet {
                    let d = Vec3::new(dir2.x, dydf / total, dir2.y).normalize_or_zero();
                    ov.particles.push(OInst {
                        pos_kind: [p.x, p.y, p.z, K_STREAK],
                        size: [0.3, 0.035, 0.0, 0.0],
                        color: [1.0, 0.9, 0.55, 0.95],
                        extra: [d.x, d.y, d.z, 0.0],
                    });
                }
                return;
            }
        };
        let mut inst = Instance::new(p, yaw, 1.0, Vec3::ONE);
        inst.xf[2] = pitch;
        self.opaque[lib.must(key) as usize].push(inst);
        if pr.fx == AttackFx::Rocket {
            let back = Vec3::new(-dir2.x, -dydf / total, -dir2.y).normalize_or_zero();
            effects.trail(p + back * 0.3, dt);
            ov.particles.push(OInst {
                pos_kind: [p.x + back.x * 0.32, p.y + back.y * 0.32, p.z + back.z * 0.32, K_GLOW],
                size: [0.18, 0.18, 0.0, 0.0],
                color: [1.0, 0.7, 0.3, 1.0],
                extra: [0.0; 4],
            });
        }
        if pr.fx == AttackFx::Torpedo {
            ov.decals.push(OInst {
                pos_kind: [p.x, WATER_LEVEL + 0.02, p.z, K_DISC],
                size: [0.35, 0.35, 0.0, 0.0],
                color: [0.9, 0.97, 1.0, 0.5],
                extra: [0.0; 4],
            });
        }
    }
}

/// Yaw that points a dock's +X side toward the adjacent water.
pub fn dock_yaw(world: &World, origin: IVec2, fp: (u8, u8)) -> f32 {
    let c = Map::footprint_center(origin, fp);
    let mut acc = Vec2::ZERO;
    let r = fp.0.max(fp.1) as i32 / 2 + 2;
    let ct = Map::tile_of(c);
    for dy in -r..=r {
        for dx in -r..=r {
            let (x, y) = (ct.x + dx, ct.y + dy);
            if world.map.in_bounds(x, y) && world.map.tile(x, y).terrain.is_water() {
                acc += Vec2::new(dx as f32, dy as f32);
            }
        }
    }
    if acc.length_squared() < 1e-6 {
        return 0.0;
    }
    // snap to the nearest axis so the deck stays aligned with the grid
    let a = acc.y.atan2(acc.x);
    let snapped = (a / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2;
    -snapped
}

#[cfg(test)]
mod tests {
    use super::*;
    use sovereign_sim::systems::fog::{EXPLORED, UNEXPLORED, VISIBLE};

    /// Player 0 looks at a building of player 1 on a 32×32 map.
    fn setup() -> (Defs, World, EntityId) {
        let defs = sovereign_sim::data::load_embedded();
        let mut world = World::new_flat(&defs, 32, 32, 2);
        world.fog.reveal_all = false;
        let bt = defs.buildings.iter().position(|b| !b.is_city).map(|i| BuildingTypeId(i as u16)).unwrap();
        let id = world.spawn_building(&defs, 1, bt, IVec2::new(10, 10), true);
        (defs, world, id)
    }

    fn set_fog(world: &mut World, v: u8) {
        for x in world.fog.vis[0].iter_mut() {
            *x = v;
        }
    }

    #[test]
    fn enemy_buildings_are_remembered_not_leaked() {
        let (defs, mut world, id) = setup();
        let mut mem = FogMemory::default();
        let look = |mem: &mut FogMemory, world: &World| {
            mem.begin(0, false);
            mem.observe(world, &defs, 0, false, world.entities.get(id).unwrap())
        };
        // explored but never seen: not drawn at all
        set_fog(&mut world, EXPLORED);
        assert!(matches!(look(&mut mem, &world), Shown::Hidden));
        // seen once (finished)
        set_fog(&mut world, VISIBLE);
        assert!(matches!(look(&mut mem, &world), Shown::Live));
        // fogged again while its owner changes it: the snapshot stays as seen
        set_fog(&mut world, EXPLORED);
        world.entities.get_mut(id).unwrap().b_mut().constructed = false;
        match look(&mut mem, &world) {
            Shown::Remembered(s) => {
                assert_eq!(s.owner, 1);
                assert!(s.progress.is_none(), "remembered as finished");
            }
            other => panic!("expected a remembered building, got {other:?}"),
        }
        // destroyed out of sight: the ghost lingers until the site is seen again
        world.kill(id, Some(0));
        world.cleanup_dead(&defs);
        let mut drawn = 0;
        mem.ghosts(&world, &defs, 0, |_| drawn += 1);
        assert_eq!(drawn, 1);
        set_fog(&mut world, VISIBLE);
        drawn = 0;
        mem.ghosts(&world, &defs, 0, |_| drawn += 1);
        assert_eq!(drawn, 0);
        assert!(mem.seen.is_empty(), "forgotten once the site is seen empty");
    }

    #[test]
    fn spectators_and_reveal_see_everything_live() {
        let (defs, mut world, id) = setup();
        set_fog(&mut world, UNEXPLORED);
        let mut mem = FogMemory::default();
        let e = world.entities.get(id).unwrap().clone();
        assert!(matches!(mem.observe(&world, &defs, 0, false, &e), Shown::Hidden));
        assert!(matches!(mem.observe(&world, &defs, 1, false, &e), Shown::Live), "owner");
        assert!(matches!(mem.observe(&world, &defs, 7, sees_all(&world, 7), &e), Shown::Live), "spectator slot");
        world.fog.reveal_all = true;
        assert!(matches!(mem.observe(&world, &defs, 0, sees_all(&world, 0), &e), Shown::Live), "reveal map");
    }
}
