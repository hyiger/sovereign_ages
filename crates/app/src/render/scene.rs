//! Per-frame instance building (entities, projectiles, ghosts, overlays) and
//! the instanced model pipelines (opaque, alpha-to-coverage, shadow).

use super::decor::Decor;
use super::effects::Effects;
use super::models::*;
use super::overlay::*;
use super::util::{srgb, srgb_u8, DynBuffer};
use super::{PlacementGhost, SceneParams};
use crate::camera::{entity_base, ground_height, is_visible_to, to_render, AIR_HEIGHT, WATER_LEVEL};
use crate::gpu::{DEPTH_FORMAT, MSAA};
use glam::{Vec2, Vec3};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat::Projectile;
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
        let bar_h = (3.0 * px).clamp(0.035, 0.3);
        let flag_model = lib.must("flag");

        for e in world.entities.iter() {
            if !e.on_map() || !is_visible_to(world, defs, viewer, e) {
                continue;
            }
            let selected = self.selected.get(e.id.index as usize).copied().unwrap_or(false);
            let hover = hovered == Some(e.id);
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
                    let ring_y = match ud.domain {
                        Domain::Air => ground_height(world, pos) + 0.05,
                        Domain::Water => WATER_LEVEL + 0.04,
                        Domain::Land => base.y + 0.05,
                    };
                    let rc = Vec3::new(base.x, ring_y, base.z);
                    let r = ud.radius.max(0.28) * 1.3 + 0.08;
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
                        let hw = (16.0 * px).clamp(0.22, 1.2) * if ud.pop > 1 { 1.3 } else { 1.0 };
                        bar(&mut ov.top, Vec3::new(p.x, top, p.z), hw, bar_h, hp_frac, health_color(hp_frac));
                    }
                }
                EntityKind::Building(bt) => {
                    let bd = defs.building(bt);
                    let era = world.players.get(e.owner as usize).map_or(0, |p| p.era);
                    let model = lib.building(bt, era);
                    let info = lib.info(model);
                    let fp = bd.footprint.0.max(bd.footprint.1) as f32;
                    let s = if info.footprint > 0.0 { fp / info.footprint } else { 1.0 };
                    let bs = e.b();
                    let yaw = if info.key == "dock" { dock_yaw(world, bs.origin, bd.footprint) } else { 0.0 };
                    let mut inst = Instance::new(base, yaw, s, team);
                    inst.color[3] = if hover {
                        0.45
                    } else if selected {
                        0.12
                    } else {
                        0.0
                    };
                    if !bs.constructed {
                        inst.params[0] = info.height * bs.build_progress.clamp(0.03, 1.0);
                    }
                    self.opaque[model as usize].push(inst);

                    // smoke from badly damaged buildings
                    if bs.constructed && hp_frac < 0.5 {
                        let top = base + Vec3::Y * info.height * s * 0.7;
                        effects.burning(top, (0.6 - hp_frac) * 2.0, fi.dt);
                    }
                    let half = fp * 0.5 + 0.18;
                    let rc = base + Vec3::Y * 0.1;
                    if selected {
                        ring(&mut ov.decals, rc, half, team * 1.2 + Vec3::splat(0.08), 0.95, 0.9, 1.0);
                    } else if hover {
                        ring(&mut ov.decals, rc, half, Vec3::ONE, 0.6, 0.93, 1.0);
                    }
                    let top = base.y + info.height * s + 0.35;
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

        // projectiles
        let tick_dt = 1.0 / defs.rules.ticks_per_second.max(1) as f32;
        for pr in &world.projectiles {
            if !world.fog.visible(viewer, Map::tile_of(pr.pos)) {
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
                    h += world.map.height_at(Map::center(tt));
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
                    let y = ground_height(world, c) + 0.05;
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
        if pr.fx == AttackFx::Shell {
            inst.params[3] = MODE_NORMAL;
        }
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
