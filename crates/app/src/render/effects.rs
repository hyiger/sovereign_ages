//! CPU-simulated particle effects fed by simulation events: muzzle flashes,
//! impact puffs, explosions, death debris and building-collapse dust. Particles
//! are drawn as instanced billboards by the overlay pipeline.

use super::overlay::{OInst, K_DEBRIS, K_GLOW, K_SMOKE, K_STREAK};
use crate::camera::{ground_height, AIR_HEIGHT, WATER_LEVEL};
use glam::{Vec2, Vec3, Vec4};
use sovereign_sim::prelude::*;

const MAX_PARTICLES: usize = 6000;

#[derive(Clone, Copy)]
struct Particle {
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    size0: f32,
    size1: f32,
    c0: Vec4,
    c1: Vec4,
    kind: f32,
    gravity: f32,
    drag: f32,
    rot: f32,
    spin: f32,
    seed: f32,
    /// Streaks: direction (length = half length).
    dir: Vec3,
}

pub struct Effects {
    parts: Vec<Particle>,
    pending: Vec<GameEvent>,
    rng: std::cell::Cell<u32>,
}

impl Default for Effects {
    fn default() -> Self {
        Self::new()
    }
}

fn smoke_col(v: f32, a: f32) -> Vec4 {
    Vec4::new(v, v, v * 0.98, a)
}

impl Effects {
    pub fn new() -> Self {
        Effects { parts: Vec::with_capacity(1024), pending: Vec::new(), rng: std::cell::Cell::new(0x9e37_79b9) }
    }

    /// Store events until the next frame, when the world is available for heights.
    pub fn queue(&mut self, events: &[GameEvent]) {
        for e in events {
            if matches!(
                e,
                GameEvent::Attack { .. }
                    | GameEvent::Hit { .. }
                    | GameEvent::Died { .. }
                    | GameEvent::BuildingComplete { .. }
                    | GameEvent::CityCaptured { .. }
            ) {
                self.pending.push(e.clone());
            }
        }
        // never let a stalled renderer accumulate unbounded work
        if self.pending.len() > 4000 {
            let n = self.pending.len() - 4000;
            self.pending.drain(0..n);
        }
    }

    fn rand(&self) -> f32 {
        let mut r = self.rng.get();
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        self.rng.set(r);
        (r & 0xffffff) as f32 / 16_777_216.0
    }

    fn rsym(&self) -> f32 {
        self.rand() * 2.0 - 1.0
    }

    fn rdir(&self, up: f32) -> Vec3 {
        let v = Vec3::new(self.rsym(), self.rand() * up, self.rsym());
        v.normalize_or_zero()
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(&mut self, kind: f32, pos: Vec3, vel: Vec3, life: f32, size0: f32, size1: f32, c0: Vec4, c1: Vec4, gravity: f32, drag: f32) {
        if self.parts.len() >= MAX_PARTICLES {
            return;
        }
        let rot = self.rand() * std::f32::consts::TAU;
        let spin = self.rsym() * 2.0;
        let seed = self.rand();
        self.parts.push(Particle { pos, vel, age: 0.0, life, size0, size1, c0, c1, kind, gravity, drag, rot, spin, seed, dir: Vec3::X });
    }

    fn streak(&mut self, from: Vec3, to: Vec3, life: f32, width: f32, col: Vec4) {
        if self.parts.len() >= MAX_PARTICLES {
            return;
        }
        let mid = (from + to) * 0.5;
        let d = (to - from) * 0.5;
        self.parts.push(Particle {
            pos: mid,
            vel: Vec3::ZERO,
            age: 0.0,
            life,
            size0: width,
            size1: width,
            c0: col,
            c1: col * Vec4::new(1.0, 1.0, 1.0, 0.0),
            kind: K_STREAK,
            gravity: 0.0,
            drag: 0.0,
            rot: 0.0,
            spin: 0.0,
            seed: 0.0,
            dir: d,
        });
    }

    // ----- effect recipes ---------------------------------------------------------

    pub fn muzzle_flash(&mut self, p: Vec3, big: bool) {
        let s = if big { 0.55 } else { 0.22 };
        self.spawn(K_GLOW, p, Vec3::ZERO, 0.09, s, s * 1.3, Vec4::new(1.0, 0.85, 0.45, 1.0), Vec4::new(1.0, 0.5, 0.1, 0.0), 0.0, 0.0);
        let n = if big { 4 } else { 1 };
        for _ in 0..n {
            let v = self.rdir(0.6) * 0.4 + Vec3::Y * 0.3;
            self.spawn(K_SMOKE, p, v, 0.9 + self.rand() * 0.6, s * 0.6, s * 2.2, smoke_col(0.78, 0.5), smoke_col(0.85, 0.0), -0.1, 1.2);
        }
    }

    pub fn sparks(&mut self, p: Vec3, n: usize) {
        for _ in 0..n {
            let v = self.rdir(1.0) * (1.5 + self.rand() * 1.5);
            self.spawn(K_GLOW, p, v, 0.25 + self.rand() * 0.15, 0.07, 0.03, Vec4::new(1.0, 0.85, 0.5, 1.0), Vec4::new(1.0, 0.4, 0.1, 0.0), 6.0, 1.0);
        }
    }

    pub fn dust(&mut self, p: Vec3, n: usize, size: f32, col: Vec3) {
        for _ in 0..n {
            let v = self.rdir(0.5) * (0.4 + self.rand() * 0.5) + Vec3::Y * 0.25;
            let off = Vec3::new(self.rsym(), 0.0, self.rsym()) * size * 0.3;
            self.spawn(K_SMOKE, p + off, v, 0.7 + self.rand() * 0.5, size * 0.6, size * 1.8, col.extend(0.7), col.extend(0.0), -0.05, 1.5);
        }
    }

    pub fn debris(&mut self, p: Vec3, n: usize, col: Vec3, speed: f32) {
        for _ in 0..n {
            let v = self.rdir(1.4) * speed * (0.5 + self.rand() * 0.7) + Vec3::Y * speed * 0.6;
            let s = 0.05 + self.rand() * 0.06;
            let c = col * (0.7 + self.rand() * 0.5);
            self.spawn(K_DEBRIS, p, v, 0.7 + self.rand() * 0.5, s, s, c.extend(1.0), c.extend(0.0), 9.0, 0.3);
        }
    }

    pub fn explosion(&mut self, p: Vec3, scale: f32) {
        self.spawn(
            K_GLOW,
            p + Vec3::Y * 0.2 * scale,
            Vec3::ZERO,
            0.3,
            0.7 * scale,
            1.7 * scale,
            Vec4::new(1.0, 0.8, 0.4, 1.0),
            Vec4::new(1.0, 0.3, 0.05, 0.0),
            0.0,
            0.0,
        );
        for _ in 0..(4.0 * scale + 2.0) as usize {
            let v = self.rdir(1.2) * 1.6 * scale;
            self.spawn(
                K_GLOW,
                p,
                v,
                0.35 + self.rand() * 0.2,
                0.35 * scale,
                0.7 * scale,
                Vec4::new(1.0, 0.6, 0.2, 0.9),
                Vec4::new(0.9, 0.2, 0.05, 0.0),
                -0.5,
                2.5,
            );
        }
        for _ in 0..(6.0 * scale + 3.0) as usize {
            let v = self.rdir(1.0) * 0.9 * scale + Vec3::Y * 0.7;
            let g = 0.18 + self.rand() * 0.12;
            self.spawn(
                K_SMOKE,
                p + Vec3::Y * 0.2,
                v,
                1.6 + self.rand() * 1.2,
                0.5 * scale,
                1.9 * scale,
                smoke_col(g, 0.85),
                smoke_col(g + 0.25, 0.0),
                -0.15,
                1.3,
            );
        }
        self.debris(p, (6.0 * scale) as usize + 2, Vec3::new(0.25, 0.2, 0.16), 3.2 * scale.sqrt());
        self.sparks(p, (5.0 * scale) as usize + 2);
    }

    pub fn splash(&mut self, p: Vec3, scale: f32) {
        for _ in 0..(8.0 * scale) as usize + 3 {
            let v = Vec3::new(self.rsym() * 0.6, 2.5 + self.rand() * 2.0, self.rsym() * 0.6) * scale.sqrt();
            self.spawn(
                K_SMOKE,
                p,
                v,
                0.8 + self.rand() * 0.3,
                0.15 * scale,
                0.45 * scale,
                Vec4::new(0.85, 0.93, 1.0, 0.9),
                Vec4::new(0.9, 0.95, 1.0, 0.0),
                7.0,
                0.6,
            );
        }
        self.dust(p, 3, 0.5 * scale, Vec3::new(0.9, 0.95, 1.0));
    }

    pub fn collapse(&mut self, p: Vec3, r: f32) {
        let dust = Vec3::new(0.62, 0.56, 0.47);
        for _ in 0..24 {
            let off = Vec3::new(self.rsym() * r, self.rand() * 0.8, self.rsym() * r);
            let v = Vec3::new(off.x, 0.0, off.z).normalize_or_zero() * (0.6 + self.rand() * 0.8) + Vec3::Y * (0.4 + self.rand() * 0.6);
            self.spawn(K_SMOKE, p + off, v, 2.0 + self.rand() * 1.5, 0.6, 2.4, dust.extend(0.85), (dust * 1.15).extend(0.0), -0.08, 0.9);
        }
        self.debris(p + Vec3::Y * 0.6, 22, Vec3::new(0.45, 0.38, 0.3), 3.5);
        for _ in 0..5 {
            let off = Vec3::new(self.rsym() * r * 0.6, 0.3, self.rsym() * r * 0.6);
            self.spawn(
                K_GLOW,
                p + off,
                Vec3::Y * 0.6,
                0.6 + self.rand() * 0.4,
                0.4,
                0.8,
                Vec4::new(1.0, 0.6, 0.2, 0.9),
                Vec4::new(0.8, 0.2, 0.05, 0.0),
                -0.4,
                1.0,
            );
        }
    }

    /// Continuous smoke from a burning (damaged) building; call per frame with dt.
    pub fn burning(&mut self, p: Vec3, intensity: f32, dt: f32) {
        if self.rand() < dt * 6.0 * intensity {
            let off = Vec3::new(self.rsym() * 0.5, 0.0, self.rsym() * 0.5);
            let v = Vec3::new(0.15, 0.9 + self.rand() * 0.4, 0.05);
            let g = 0.15 + self.rand() * 0.1;
            self.spawn(K_SMOKE, p + off, v, 2.2 + self.rand(), 0.35, 1.4, smoke_col(g, 0.7), smoke_col(g + 0.2, 0.0), -0.05, 0.4);
            if self.rand() < 0.5 {
                self.spawn(K_GLOW, p + off, Vec3::Y * 0.5, 0.4, 0.25, 0.1, Vec4::new(1.0, 0.55, 0.15, 0.9), Vec4::new(1.0, 0.2, 0.0, 0.0), -0.2, 0.0);
            }
        }
    }

    /// Smoke trail puff behind a rocket.
    pub fn trail(&mut self, p: Vec3, dt: f32) {
        if self.rand() < dt * 40.0 {
            self.spawn(K_SMOKE, p, Vec3::Y * 0.2, 0.8, 0.12, 0.45, smoke_col(0.85, 0.55), smoke_col(0.9, 0.0), 0.0, 1.0);
        }
    }

    // ----- event processing ----------------------------------------------------------

    /// Turn queued events into particles. Needs the world for heights and attacker types.
    pub fn process(&mut self, world: &World, defs: &Defs) {
        let events = std::mem::take(&mut self.pending);
        let h_at = |p: Vec2| -> f32 {
            let t = Map::tile_of(p);
            if world.map.in_bounds(t.x, t.y) && world.map.tile(t.x, t.y).terrain.is_water() {
                WATER_LEVEL
            } else {
                ground_height(world, p)
            }
        };
        let on_water = |p: Vec2| -> bool {
            let t = Map::tile_of(p);
            world.map.in_bounds(t.x, t.y) && world.map.tile(t.x, t.y).terrain.is_water()
        };
        for ev in &events {
            match ev {
                GameEvent::Attack { attacker, from, to, fx, .. } => {
                    let (base_h, muzzle) = match world.entities.get(*attacker) {
                        Some(e) => match e.kind {
                            EntityKind::Building(bt) => (h_at(*from), 0.6 * defs.building(bt).footprint.0 as f32 + 0.6),
                            EntityKind::Unit(ut) => match defs.unit(ut).domain {
                                Domain::Air => (AIR_HEIGHT, 0.0),
                                Domain::Water => (WATER_LEVEL, 0.45),
                                Domain::Land => (h_at(*from), 0.55),
                            },
                        },
                        None => (h_at(*from), 0.55),
                    };
                    let dir = (*to - *from).normalize_or_zero();
                    let p = Vec3::new(from.x + dir.x * 0.45, base_h + muzzle, from.y + dir.y * 0.45);
                    match fx {
                        AttackFx::Bullet => {
                            self.muzzle_flash(p, false);
                            let tp = Vec3::new(to.x, h_at(*to) + 0.5, to.y);
                            self.streak(p, tp, 0.07, 0.035, Vec4::new(1.0, 0.9, 0.55, 0.9));
                        }
                        AttackFx::Shell => self.muzzle_flash(p, true),
                        AttackFx::Rocket => {
                            self.muzzle_flash(p, false);
                            let back = Vec3::new(-dir.x, 0.0, -dir.y);
                            self.dust(p + back * 0.4, 3, 0.35, Vec3::splat(0.8));
                        }
                        AttackFx::Torpedo => self.splash(Vec3::new(from.x, WATER_LEVEL, from.y), 0.5),
                        _ => {}
                    }
                }
                GameEvent::Hit { pos, fx, .. } => {
                    let water = on_water(*pos);
                    let p = Vec3::new(pos.x, h_at(*pos) + 0.35, pos.y);
                    match fx {
                        AttackFx::Melee => {
                            self.sparks(p, 3);
                            self.dust(p - Vec3::Y * 0.3, 1, 0.3, Vec3::new(0.6, 0.53, 0.42));
                        }
                        AttackFx::Arrow => self.dust(p - Vec3::Y * 0.3, 1, 0.22, Vec3::new(0.6, 0.53, 0.42)),
                        AttackFx::Bullet => {
                            self.sparks(p, 2);
                            self.dust(p - Vec3::Y * 0.2, 1, 0.25, Vec3::new(0.65, 0.6, 0.5));
                        }
                        AttackFx::Shell | AttackFx::Rocket => {
                            if water {
                                self.splash(Vec3::new(pos.x, WATER_LEVEL, pos.y), 0.9);
                            } else {
                                self.explosion(p - Vec3::Y * 0.2, if *fx == AttackFx::Shell { 0.9 } else { 0.7 });
                            }
                        }
                        AttackFx::Bomb => {
                            if water {
                                self.splash(Vec3::new(pos.x, WATER_LEVEL, pos.y), 1.6);
                            } else {
                                self.explosion(p - Vec3::Y * 0.2, 1.5);
                            }
                        }
                        AttackFx::Torpedo => {
                            self.splash(Vec3::new(pos.x, WATER_LEVEL, pos.y), 1.8);
                            self.explosion(Vec3::new(pos.x, WATER_LEVEL + 0.2, pos.y), 0.6);
                        }
                    }
                }
                GameEvent::Died { pos, was_building, owner, .. } => {
                    let p = Vec3::new(pos.x, h_at(*pos), pos.y);
                    let team = world.players.get(*owner as usize).map_or(Vec3::splat(0.5), |pl| super::util::srgb_u8(pl.color));
                    if *was_building {
                        self.collapse(p, 1.4);
                    } else if on_water(*pos) {
                        self.splash(p, 1.2);
                        self.explosion(p + Vec3::Y * 0.2, 0.7);
                    } else {
                        self.dust(p + Vec3::Y * 0.2, 4, 0.4, Vec3::new(0.6, 0.53, 0.42));
                        self.debris(p + Vec3::Y * 0.4, 5, Vec3::new(0.35, 0.3, 0.25), 2.2);
                        self.debris(p + Vec3::Y * 0.4, 2, team, 2.0);
                    }
                }
                GameEvent::BuildingComplete { id, .. } => {
                    if let Some(e) = world.entities.get(*id) {
                        let p = Vec3::new(e.pos.x, h_at(e.pos), e.pos.y);
                        self.dust(p, 8, 0.6, Vec3::new(0.75, 0.7, 0.6));
                    }
                }
                GameEvent::CityCaptured { city, .. } => {
                    if let Some(e) = world.entities.get(*city) {
                        let p = Vec3::new(e.pos.x, h_at(e.pos) + 1.0, e.pos.y);
                        self.spawn(K_GLOW, p, Vec3::ZERO, 0.8, 1.5, 4.0, Vec4::new(1.0, 0.95, 0.7, 0.9), Vec4::new(1.0, 0.8, 0.4, 0.0), 0.0, 0.0);
                    }
                }
                _ => {}
            }
        }
    }

    /// Advance the simulation by `dt` real seconds.
    pub fn update(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let mut i = 0;
        while i < self.parts.len() {
            let p = &mut self.parts[i];
            p.age += dt;
            if p.age >= p.life {
                self.parts.swap_remove(i);
                continue;
            }
            p.vel.y -= p.gravity * dt;
            p.vel *= (-p.drag * dt).exp();
            p.pos += p.vel * dt;
            if p.kind == K_DEBRIS && p.pos.y < -5.0 {
                p.age = p.life;
            }
            p.rot += p.spin * dt;
            i += 1;
        }
    }

    /// Append billboard instances for every live particle.
    pub fn emit(&self, out: &mut Vec<OInst>, world: &World) {
        for p in &self.parts {
            let t = (p.age / p.life).clamp(0.0, 1.0);
            let size = p.size0 + (p.size1 - p.size0) * t;
            let c = p.c0.lerp(p.c1, t);
            let mut pos = p.pos;
            if p.kind == K_DEBRIS || p.kind == K_SMOKE {
                // debris settles on the ground; smoke billboards never cut into it
                let g = ground_height(world, Vec2::new(pos.x, pos.z)).max(WATER_LEVEL);
                let k = if p.kind == K_DEBRIS { 0.5 } else { 0.7 };
                pos.y = pos.y.max(g + size * k);
            }
            if p.kind == K_STREAK {
                out.push(OInst {
                    pos_kind: [pos.x, pos.y, pos.z, K_STREAK],
                    size: [p.dir.length().max(0.05), size, 0.0, 0.0],
                    color: c.to_array(),
                    extra: [p.dir.x, p.dir.y, p.dir.z, 0.0],
                });
                continue;
            }
            out.push(OInst { pos_kind: [pos.x, pos.y, pos.z, p.kind], size: [size, size, p.rot, p.seed], color: c.to_array(), extra: [0.0; 4] });
        }
    }
}
