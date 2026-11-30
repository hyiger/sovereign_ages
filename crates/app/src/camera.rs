//! RTS camera. World convention: sim (x, y) maps to render (X, Z); height is +Y.
//!
//! Public API used by the UI:
//! * `update(dt)` — call once per frame; smooths zoom (exponential), rotation and `focus_on` glides.
//! * `zoom(steps)` (+ = in), `rotate(radians)`, `pan(dx, dy)`, `edge_pan(mouse, screen, dt)`,
//!   `focus_on(pos)` (smooth), `jump_to(pos)`, `clamp_to(w, h)`.
//! * `screen_to_ground`, `world_to_screen`, `sim_to_screen`, `ground_footprint` (minimap frustum).
//! * `pick_entity` / `pick_entity_for` (fog-aware), `entity_screen_rect`, `entities_in_rect` (box select).
//! * `entity_base(world, defs, e, pos)` — where the renderer places an entity (shared with picking).
//!
//! The camera tilts toward the horizon as it zooms in (more perspective close
//! up, more top-down far out).

use crate::render::terrain::surface_height;
use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};
use sovereign_sim::prelude::*;

/// Height of the water surface.
pub const WATER_LEVEL: f32 = 0.0;
/// Flight height of aircraft.
pub const AIR_HEIGHT: f32 = 6.0;

#[derive(Clone, Debug)]
pub struct Camera {
    /// Ground point the camera looks at (sim coordinates).
    pub target: Vec2,
    /// Distance from target along the view ray (world units).
    pub distance: f32,
    /// Rotation around the vertical axis (radians).
    pub yaw: f32,
    /// Angle above the horizon when fully zoomed out (radians).
    pub pitch: f32,
    /// Extra tilt toward the horizon when fully zoomed in (radians).
    pub tilt: f32,
    pub fov_y: f32,
    pub aspect: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    /// Distance the smooth zoom is heading to.
    pub zoom_target: f32,
    /// Yaw the smooth rotation is heading to.
    pub yaw_target: f32,
    /// Ground point a `focus_on` glide is heading to.
    pub glide: Option<Vec2>,
    /// Values after the last `update`/`zoom` (detects direct field writes).
    applied: (f32, f32),
    /// `target` after the last `update`/`focus_on` (a direct write cancels a glide).
    applied_target: Vec2,
    /// True once `update` has been called (otherwise zoom/rotate apply instantly).
    smoothing: bool,
}

impl Default for Camera {
    fn default() -> Self {
        let d = 38.0;
        let yaw = std::f32::consts::FRAC_PI_4;
        Camera {
            target: Vec2::new(64.0, 64.0),
            distance: d,
            yaw,
            pitch: 1.05,
            tilt: 0.34,
            fov_y: 0.65,
            aspect: 16.0 / 9.0,
            min_distance: 10.0,
            max_distance: 140.0,
            zoom_target: d,
            yaw_target: yaw,
            glide: None,
            applied: (d, yaw),
            applied_target: Vec2::new(64.0, 64.0),
            smoothing: false,
        }
    }
}

/// Convert a sim position + height to a render-space point.
#[inline]
pub fn to_render(p: Vec2, height: f32) -> Vec3 {
    Vec3::new(p.x, height, p.y)
}

/// Ground height for land objects (never below the water surface).
pub fn ground_height(world: &World, p: Vec2) -> f32 {
    surface_height(&world.map, p).max(WATER_LEVEL + 0.04)
}

/// Render-space base position of an entity at sim position `pos` (feet / waterline / flight altitude).
pub fn entity_base(world: &World, defs: &Defs, e: &Entity, pos: Vec2) -> Vec3 {
    match e.kind {
        EntityKind::Unit(ut) => match defs.unit(ut).domain {
            Domain::Land => to_render(pos, ground_height(world, pos)),
            Domain::Water => to_render(pos, WATER_LEVEL),
            Domain::Air => to_render(pos, AIR_HEIGHT),
        },
        EntityKind::Building(bt) => building_base(world, defs.building(bt).footprint, pos),
    }
}

/// Render-space base of a building with footprint `f` centred at sim position `pos`
/// (mean ground height over the footprint, never below the water surface).
pub fn building_base(world: &World, f: (u8, u8), pos: Vec2) -> Vec3 {
    let (hx, hy) = (f.0 as f32 * 0.5 - 0.3, f.1 as f32 * 0.5 - 0.3);
    let mut s = surface_height(&world.map, pos);
    for (dx, dy) in [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)] {
        s += surface_height(&world.map, pos + Vec2::new(dx, dy));
    }
    to_render(pos, (s / 5.0).max(WATER_LEVEL))
}

/// Approximate pick volume of an entity: (horizontal radius, height, vertical offset of the bottom).
#[allow(dead_code)]
pub fn entity_pick_shape(defs: &Defs, e: &Entity) -> (f32, f32, f32) {
    match e.kind {
        EntityKind::Unit(ut) => {
            let u = defs.unit(ut);
            let r = u.radius.max(0.3) * 1.15;
            match (u.domain, u.class) {
                (Domain::Air, _) => (r.max(0.6), 0.6, -0.3),
                (Domain::Water, _) => (r.max(0.5), 0.9, -0.1),
                (_, UnitClass::LightCavalry | UnitClass::HeavyCavalry | UnitClass::RangedCavalry | UnitClass::Scout) => (r, 1.25, 0.0),
                (_, UnitClass::Siege | UnitClass::Artillery | UnitClass::Armor | UnitClass::AntiAir) => (r.max(0.5), 0.9, 0.0),
                _ => (r, 0.95, 0.0),
            }
        }
        EntityKind::Building(bt) => {
            let f = defs.building(bt).footprint;
            let r = f.0.max(f.1) as f32 * 0.5;
            (r * 0.95, r * 0.9 + 0.4, 0.0)
        }
    }
}

impl Camera {
    /// Pitch actually used, after the zoom-dependent tilt.
    pub fn effective_pitch(&self) -> f32 {
        let span = (self.max_distance - self.min_distance).max(1.0);
        let t = ((self.distance - self.min_distance) / span).clamp(0.0, 1.0);
        let k = (1.0 - t).powf(1.6);
        // never flatter than ~20 degrees, whatever pitch the UI sets
        (self.pitch - self.tilt * k).max(0.35)
    }
    pub fn eye(&self) -> Vec3 {
        let t = to_render(self.target, 0.0);
        let p = self.effective_pitch();
        let dir = Vec3::new(self.yaw.cos() * p.cos(), p.sin(), self.yaw.sin() * p.cos());
        t + dir * self.distance
    }
    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye(), to_render(self.target, 0.0), Vec3::Y)
    }
    pub fn proj(&self) -> Mat4 {
        self.proj_aspect(self.aspect)
    }
    fn proj_aspect(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.05).clamp(0.3, 2.0);
        glam::camera::rh::proj::directx::perspective(self.fov_y, aspect.max(0.1), near, self.distance * 6.0 + 400.0)
    }
    /// View-projection for a specific viewport size (aspect taken from `screen`).
    pub fn view_proj_for(&self, screen: Vec2) -> Mat4 {
        self.proj_aspect(screen.x / screen.y.max(1.0)) * self.view()
    }
    /// Ground-plane basis vectors (sim space) for screen-relative panning.
    pub fn ground_axes(&self) -> (Vec2, Vec2) {
        // forward = from eye toward target projected onto the ground
        let fwd = -Vec2::new(self.yaw.cos(), self.yaw.sin());
        let right = Vec2::new(-fwd.y, fwd.x);
        (fwd, right)
    }
    /// Pan by a screen-space delta in pixels (points) of a ~720 px tall view: the
    /// ground under the cursor moves about as far as the pointer, at any zoom.
    pub fn pan(&mut self, screen_dx: f32, screen_dy: f32) {
        let (fwd, right) = self.ground_axes();
        let k = self.distance * 2.0 * (self.fov_y * 0.5).tan() / 720.0;
        self.target += (right * -screen_dx + fwd * screen_dy) * k;
        self.glide = None;
    }
    /// Zoom by wheel steps (positive = in). Exponential and smoothed by `update`.
    pub fn zoom(&mut self, steps: f32) {
        self.sync_external();
        self.zoom_target = (self.zoom_target * 0.88f32.powf(steps)).clamp(self.min_distance, self.max_distance);
        if !self.smoothing {
            self.distance = self.zoom_target;
        }
        self.applied.0 = self.distance;
    }
    /// Move the view centre immediately.
    pub fn jump_to(&mut self, pos: Vec2) {
        self.target = pos;
        self.glide = None;
    }
    fn sync_external(&mut self) {
        if (self.distance - self.applied.0).abs() > 1e-4 {
            self.zoom_target = self.distance;
        }
        if (self.yaw - self.applied.1).abs() > 1e-5 {
            self.yaw_target = self.yaw;
        }
    }
    /// Advance smoothing (call once per frame with real seconds).
    pub fn update(&mut self, dt: f32) {
        self.smoothing = true;
        self.sync_external();
        let dt = dt.clamp(0.0, 0.1);
        let kz = 1.0 - (-dt * 12.0).exp();
        self.distance += (self.zoom_target - self.distance) * kz;
        if (self.distance - self.zoom_target).abs() < 1e-3 {
            self.distance = self.zoom_target;
        }
        let ky = 1.0 - (-dt * 10.0).exp();
        self.yaw += (self.yaw_target - self.yaw) * ky;
        if self.glide.is_some() && self.target.distance_squared(self.applied_target) > 1e-8 {
            // the target was set directly (minimap click, hotkey jump): that wins
            self.glide = None;
        }
        if let Some(g) = self.glide {
            let kg = 1.0 - (-dt * 7.0).exp();
            self.target += (g - self.target) * kg;
            if self.target.distance(g) < 0.05 {
                self.target = g;
                self.glide = None;
            }
        }
        self.applied = (self.distance, self.yaw);
        self.applied_target = self.target;
    }
    pub fn clamp_to(&mut self, w: f32, h: f32) {
        let lo = Vec2::ZERO;
        let hi = Vec2::new(w, h);
        let in_sync = self.target.distance_squared(self.applied_target) <= 1e-8;
        self.target = self.target.clamp(lo, hi.max(lo));
        if in_sync {
            self.applied_target = self.target;
        }
        if let Some(g) = self.glide.as_mut() {
            *g = g.clamp(lo, hi.max(lo));
        }
    }
    /// Ray from a screen pixel (origin, direction) in render space.
    pub fn screen_ray(&self, px: Vec2, screen: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(px.x / screen.x * 2.0 - 1.0, 1.0 - px.y / screen.y * 2.0);
        let inv = self.view_proj_for(screen).inverse();
        let near = inv * glam::Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        let far = inv * glam::Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let near = near.xyz() / near.w;
        let far = far.xyz() / far.w;
        (near, (far - near).normalize())
    }
    /// The ground area covered by the view (sim coords) in screen-corner order
    /// TL, TR, BR, BL. Rays above the horizon are clamped to `max_dist` from the target.
    pub fn ground_footprint(&self, screen: Vec2, max_dist: f32) -> [Vec2; 4] {
        let corners = [Vec2::new(0.0, 0.0), Vec2::new(screen.x, 0.0), screen, Vec2::new(0.0, screen.y)];
        corners.map(|c| {
            let (o, d) = self.screen_ray(c, screen);
            let flat = Vec2::new(d.x, d.z).normalize_or_zero();
            let hit = if d.y < -1e-4 { Some((o.y / -d.y).max(0.0)) } else { None };
            let p = match hit {
                Some(t) => Vec2::new(o.x + d.x * t, o.z + d.z * t),
                None => Vec2::new(o.x, o.z) + flat * max_dist * 2.0,
            };
            let off = p - self.target;
            if off.length() > max_dist {
                self.target + off.normalize() * max_dist
            } else {
                p
            }
        })
    }
}

/// UI-facing helpers (picking, box selection, edge pan, rotation, projection).
#[allow(dead_code)]
impl Camera {
    pub fn view_proj(&self) -> Mat4 {
        self.proj() * self.view()
    }
    /// Pan when the mouse is within `margin` pixels of the screen edge. Returns true if it panned.
    pub fn edge_pan(&mut self, mouse: Vec2, screen: Vec2, dt: f32) -> bool {
        let margin = 6.0;
        let mut d = Vec2::ZERO;
        if mouse.x <= margin {
            d.x -= 1.0;
        }
        if mouse.x >= screen.x - 1.0 - margin {
            d.x += 1.0;
        }
        if mouse.y <= margin {
            d.y += 1.0;
        }
        if mouse.y >= screen.y - 1.0 - margin {
            d.y -= 1.0;
        }
        if d == Vec2::ZERO {
            return false;
        }
        self.pan(-d.x * 900.0 * dt, d.y * 900.0 * dt);
        true
    }
    /// Rotate around the target (radians, smoothed by `update`).
    pub fn rotate(&mut self, delta: f32) {
        self.sync_external();
        self.yaw_target += delta;
        if !self.smoothing {
            self.yaw = self.yaw_target;
        }
        self.applied.1 = self.yaw;
    }
    /// Smoothly move the view centre to a sim position.
    pub fn focus_on(&mut self, pos: Vec2) {
        if self.smoothing {
            self.glide = Some(pos);
            self.applied_target = self.target;
        } else {
            self.target = pos;
        }
    }
    /// Intersect a screen ray with the horizontal plane Y = `height`; returns sim coords.
    pub fn screen_to_ground(&self, px: Vec2, screen: Vec2, height: f32) -> Option<Vec2> {
        let (o, d) = self.screen_ray(px, screen);
        if d.y.abs() < 1e-5 {
            return None;
        }
        let t = (height - o.y) / d.y;
        if t < 0.0 {
            return None;
        }
        let p = o + d * t;
        Some(Vec2::new(p.x, p.z))
    }
    /// Intersect a screen ray with the drawn terrain (ray-marched over `surface_height`).
    pub fn screen_to_terrain(&self, world: &World, px: Vec2, screen: Vec2) -> Option<Vec2> {
        let (o, d) = self.screen_ray(px, screen);
        if d.y >= -1e-4 {
            return None;
        }
        // start where the ray is at a safe height above any terrain, march down
        let top = 8.0;
        let mut t = ((top - o.y) / d.y).max(0.0);
        let step = 0.25;
        let mut prev = t;
        for _ in 0..4000 {
            let p = o + d * t;
            let h = surface_height(&world.map, Vec2::new(p.x, p.z)).max(WATER_LEVEL);
            if p.y <= h {
                // refine between prev and t
                let (mut a, mut b) = (prev, t);
                for _ in 0..12 {
                    let m = (a + b) * 0.5;
                    let q = o + d * m;
                    if q.y <= surface_height(&world.map, Vec2::new(q.x, q.z)).max(WATER_LEVEL) {
                        b = m;
                    } else {
                        a = m;
                    }
                }
                let q = o + d * b;
                return Some(Vec2::new(q.x, q.z));
            }
            if p.y < -10.0 {
                break;
            }
            prev = t;
            t += step;
        }
        self.screen_to_ground(px, screen, 0.0)
    }
    /// Project a render-space point to screen pixels (None if behind the camera).
    pub fn world_to_screen(&self, p: Vec3, screen: Vec2) -> Option<Vec2> {
        let c = self.view_proj_for(screen) * p.extend(1.0);
        if c.w <= 0.0 {
            return None;
        }
        let n = c.xyz() / c.w;
        Some(Vec2::new((n.x + 1.0) * 0.5 * screen.x, (1.0 - n.y) * 0.5 * screen.y))
    }
    /// Project a sim position at a given height to screen pixels.
    pub fn sim_to_screen(&self, p: Vec2, height: f32, screen: Vec2) -> Option<Vec2> {
        self.world_to_screen(to_render(p, height), screen)
    }
    /// Screen-space bounding rectangle (min, max) of an entity, if it is in front of the camera.
    pub fn entity_screen_rect(&self, world: &World, defs: &Defs, e: &Entity, screen: Vec2) -> Option<(Vec2, Vec2)> {
        let base = entity_base(world, defs, e, e.pos);
        let (r, h, off) = entity_pick_shape(defs, e);
        let vp = self.view_proj_for(screen);
        let right = {
            let (_, rgt) = self.ground_axes();
            Vec3::new(rgt.x, 0.0, rgt.y)
        };
        let fwd = {
            let (f, _) = self.ground_axes();
            Vec3::new(f.x, 0.0, f.y)
        };
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        let mut any = false;
        for y in [base.y + off, base.y + off + h] {
            for dx in [-r, r] {
                for dz in [-r, r] {
                    let p = Vec3::new(base.x, y, base.z) + right * dx + fwd * dz;
                    let c = vp * p.extend(1.0);
                    if c.w <= 0.0 {
                        continue;
                    }
                    let n = c.xyz() / c.w;
                    let s = Vec2::new((n.x + 1.0) * 0.5 * screen.x, (1.0 - n.y) * 0.5 * screen.y);
                    lo = lo.min(s);
                    hi = hi.max(s);
                    any = true;
                }
            }
        }
        any.then_some((lo, hi))
    }
    fn pick_inner(&self, world: &World, defs: &Defs, viewer: Option<PlayerId>, px: Vec2, screen: Vec2) -> Option<EntityId> {
        let eye = self.eye();
        let mut best: Option<(i32, f32, EntityId)> = None;
        for e in world.entities.iter() {
            if !e.on_map() {
                continue;
            }
            if let Some(v) = viewer {
                if !is_visible_to(world, defs, v, e) {
                    continue;
                }
            }
            let Some((lo, hi)) = self.entity_screen_rect(world, defs, e, screen) else { continue };
            // shrink building rects a little so units in front of them win
            let pad = if e.is_building() { -(hi - lo) * 0.08 } else { Vec2::splat(3.0) };
            if px.x < lo.x - pad.x || px.x > hi.x + pad.x || px.y < lo.y - pad.y || px.y > hi.y + pad.y {
                continue;
            }
            let prio = if e.is_building() { 1 } else { 0 };
            let base = entity_base(world, defs, e, e.pos);
            let depth = base.distance(eye);
            let better = match best {
                None => true,
                Some((bp, bd, _)) => prio < bp || (prio == bp && depth < bd),
            };
            if better {
                best = Some((prio, depth, e.id));
            }
        }
        best.map(|b| b.2)
    }
    /// Entity under a screen pixel (units preferred over buildings, then nearest). Ignores fog.
    pub fn pick_entity(&self, world: &World, defs: &Defs, px: Vec2, screen: Vec2) -> Option<EntityId> {
        self.pick_inner(world, defs, None, px, screen)
    }
    /// Like `pick_entity` but only entities `viewer` can currently see (see `is_visible_to`).
    pub fn pick_entity_for(&self, world: &World, defs: &Defs, viewer: PlayerId, px: Vec2, screen: Vec2) -> Option<EntityId> {
        self.pick_inner(world, defs, Some(viewer), px, screen)
    }
    /// Entities whose screen-space centre lies inside the rectangle spanned by `a` and `b`
    /// (box selection). With `viewer`, only entities visible to that player.
    pub fn entities_in_rect(&self, world: &World, defs: &Defs, viewer: Option<PlayerId>, a: Vec2, b: Vec2, screen: Vec2) -> Vec<EntityId> {
        let lo = a.min(b);
        let hi = a.max(b);
        let vp = self.view_proj_for(screen);
        let mut out = Vec::new();
        for e in world.entities.iter() {
            if !e.on_map() {
                continue;
            }
            if let Some(v) = viewer {
                if !is_visible_to(world, defs, v, e) {
                    continue;
                }
            }
            let base = entity_base(world, defs, e, e.pos);
            let (_, h, off) = entity_pick_shape(defs, e);
            let c = vp * (base + Vec3::Y * (off + h * 0.5)).extend(1.0);
            if c.w <= 0.0 {
                continue;
            }
            let n = c.xyz() / c.w;
            let s = Vec2::new((n.x + 1.0) * 0.5 * screen.x, (1.0 - n.y) * 0.5 * screen.y);
            if s.x >= lo.x && s.x <= hi.x && s.y >= lo.y && s.y <= hi.y {
                out.push(e.id);
            }
        }
        out
    }
}

/// True when `viewer` sees everything: reveal-map matches and spectators (a viewer
/// that is not a player slot).
pub fn sees_all(world: &World, viewer: PlayerId) -> bool {
    world.fog.reveal_all || viewer as usize >= world.players.len()
}

/// Own or allied entity (always shown with its live state).
pub fn is_friendly_to(world: &World, viewer: PlayerId, e: &Entity) -> bool {
    e.owner == viewer || (e.owner != NEUTRAL && (e.owner as usize) < world.players.len() && world.is_friendly(viewer, e.owner))
}

/// Picking rule (matches the UI's): own/allied always, others only while
/// currently visible. The renderer additionally draws enemy buildings as last
/// seen while fog hides them; those cannot be picked.
pub fn is_visible_to(world: &World, defs: &Defs, viewer: PlayerId, e: &Entity) -> bool {
    sees_all(world, viewer) || is_friendly_to(world, viewer, e) || sovereign_sim::systems::fog::is_entity_visible(defs, world, viewer, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_ground_round_trip() {
        let cam = Camera { target: Vec2::new(50.0, 40.0), ..Default::default() };
        let screen = Vec2::new(1280.0, 800.0);
        let centre = cam.screen_to_ground(screen * 0.5, screen, 0.0).unwrap();
        assert!(centre.distance(cam.target) < 0.05, "centre ray hits {centre}");
        let p = Vec2::new(53.0, 37.0);
        let s = cam.sim_to_screen(p, 0.0, screen).unwrap();
        let back = cam.screen_to_ground(s, screen, 0.0).unwrap();
        assert!(back.distance(p) < 0.01);
    }

    #[test]
    fn zoom_is_smooth_and_tilts() {
        let mut cam = Camera::default();
        cam.update(0.016);
        let far_pitch = cam.effective_pitch();
        cam.zoom(10.0);
        let before = cam.distance;
        cam.update(0.016);
        assert!(cam.distance < before && cam.distance > cam.zoom_target, "zoom should ease toward the target");
        for _ in 0..200 {
            cam.update(0.016);
        }
        assert!((cam.distance - cam.zoom_target).abs() < 1e-3);
        assert!(cam.effective_pitch() < far_pitch, "zooming in tilts toward the horizon");
    }

    #[test]
    fn direct_target_write_cancels_glide() {
        let mut cam = Camera::default();
        cam.update(0.016);
        cam.focus_on(Vec2::new(10.0, 10.0));
        cam.update(0.016);
        cam.clamp_to(128.0, 128.0);
        assert!(cam.glide.is_some(), "glide in progress");
        cam.target = Vec2::new(90.0, 90.0); // e.g. a minimap click
        cam.update(0.016);
        assert!(cam.glide.is_none());
        assert_eq!(cam.target, Vec2::new(90.0, 90.0));
    }

    #[test]
    fn pan_tracks_the_pointer() {
        // dragging by N pixels of a 720 px tall view moves the ground by N pixels
        let mut cam = Camera { target: Vec2::new(50.0, 50.0), ..Default::default() };
        let screen = Vec2::new(1280.0, 720.0);
        let centre = cam.target;
        cam.pan(100.0, 0.0);
        let s = cam.sim_to_screen(centre, 0.0, screen).unwrap();
        assert!((s.x - 740.0).abs() < 4.0 && (s.y - 360.0).abs() < 4.0, "sideways drag moved the ground to {s}");
        cam.pan(-100.0, 100.0);
        let s = cam.sim_to_screen(centre, 0.0, screen).unwrap();
        assert!((s.x - 640.0).abs() < 4.0 && (60.0..140.0).contains(&(s.y - 360.0)), "downward drag moved the ground to {s}");
    }

    #[test]
    fn footprint_surrounds_target() {
        let cam = Camera { target: Vec2::new(60.0, 60.0), ..Default::default() };
        let fp = cam.ground_footprint(Vec2::new(1600.0, 900.0), 200.0);
        let lo = fp.iter().fold(Vec2::splat(f32::MAX), |a, p| a.min(*p));
        let hi = fp.iter().fold(Vec2::splat(f32::MIN), |a, p| a.max(*p));
        assert!(lo.x < 60.0 && lo.y < 60.0 && hi.x > 60.0 && hi.y > 60.0);
    }
}
