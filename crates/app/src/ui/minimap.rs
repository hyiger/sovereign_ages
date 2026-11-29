//! Minimap: a CPU-rendered texture (terrain, territory tint and borders, fog)
//! refreshed about four times a second, drawn rotated to match the camera yaw,
//! with unit/building dots, alert pings and the camera frustum on top.
//! Left-click/drag moves the camera; right-click orders the selection to move.

use super::style::{self, pal};
use crate::client::Session;
use crate::input;
use egui::{epaint, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureOptions, Vec2};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::fog::{EXPLORED, UNEXPLORED};

#[derive(Default)]
pub struct Minimap {
    tex: Option<egui::TextureHandle>,
    base: Vec<[u8; 3]>,
    base_key: (u32, u32, u64, u64),
    last_refresh: f64,
    tex_versions: (u64, u64),
    /// (sim pos, colour, half-size in tiles, is building)
    dots: Vec<(glam::Vec2, Color32, f32, bool)>,
    pings: Vec<(glam::Vec2, Color32, f64)>,
}

fn terrain_rgb(t: &Tile) -> [u8; 3] {
    let c: [f32; 3] = match t.terrain {
        Terrain::DeepWater => [22, 52, 92],
        Terrain::ShallowWater => [40, 92, 128],
        Terrain::Sand => [196, 180, 128],
        Terrain::Grass => [84, 132, 58],
        Terrain::Plains => [136, 140, 78],
        Terrain::Desert => [206, 170, 110],
        Terrain::Tundra => [126, 134, 116],
        Terrain::Snow => [222, 226, 232],
        Terrain::Hills => [112, 118, 66],
        Terrain::Mountain => [120, 112, 104],
        Terrain::Marsh => [76, 98, 70],
    }
    .map(|v: i32| v as f32);
    let mut c = c;
    if t.forest > 0 {
        let k = 1.0 - 0.16 * t.forest as f32;
        c = [c[0] * k * 0.8, c[1] * k * 0.95 + 8.0, c[2] * k * 0.7];
    }
    match t.deposit {
        Some(DepositKind::Ore) => c = [150.0, 128.0, 116.0],
        Some(DepositKind::Oil) => c = [30.0, 28.0, 34.0],
        Some(DepositKind::Rare(_)) => c = [230.0, 190.0, 60.0],
        Some(DepositKind::Fish) => c = [c[0] + 20.0, c[1] + 30.0, c[2] + 34.0],
        _ => {}
    }
    c.map(|v| v.clamp(0.0, 255.0) as u8)
}

impl Minimap {
    pub fn ping(&mut self, pos: glam::Vec2, color: Color32, now: f64) {
        self.pings.push((pos, color, now));
        if self.pings.len() > 12 {
            self.pings.remove(0);
        }
    }

    fn refresh(&mut self, ctx: &egui::Context, defs: &Defs, w: &World, viewer: PlayerId, now: f64) {
        let (mw, mh) = (w.map.w, w.map.h);
        let key = (mw, mh, w.setup.seed, w.setup.map_kind as u64);
        if self.base_key != key || self.base.len() != (mw * mh) as usize {
            self.base = w.map.tiles.iter().map(terrain_rgb).collect();
            self.base_key = key;
            self.tex = None;
            self.tex_versions = (u64::MAX, u64::MAX);
        }
        let versions = (w.fog.version, w.territory.version);
        if self.tex.is_none() || versions != self.tex_versions {
            self.tex_versions = versions;
            let n = (mw * mh) as usize;
            // built fresh: the texture manager takes ownership of the image
            let mut pixels = vec![Color32::BLACK; n];
            let fog = w.fog.vis.get(viewer as usize);
            let terr = &w.territory.owner;
            let pcol: Vec<[f32; 3]> = w.players.iter().map(|p| [p.color.0 as f32, p.color.1 as f32, p.color.2 as f32]).collect();
            for y in 0..mh as usize {
                for x in 0..mw as usize {
                    let i = y * mw as usize + x;
                    let b = self.base[i];
                    let mut c = [b[0] as f32, b[1] as f32, b[2] as f32];
                    let o = terr.get(i).copied().unwrap_or(NEUTRAL);
                    if o != NEUTRAL && (o as usize) < pcol.len() {
                        let pc = pcol[o as usize];
                        let edge = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                            nx < 0 || ny < 0 || nx >= mw as i32 || ny >= mh as i32 || terr[ny as usize * mw as usize + nx as usize] != o
                        });
                        let k = if edge { 0.85 } else { 0.32 };
                        for j in 0..3 {
                            c[j] = c[j] * (1.0 - k) + pc[j] * k;
                        }
                    }
                    if !w.fog.reveal_all {
                        match fog.map(|f| f[i]).unwrap_or(UNEXPLORED) {
                            UNEXPLORED => c = [6.0, 6.0, 8.0],
                            EXPLORED => c = c.map(|v| v * 0.48),
                            _ => {}
                        }
                    }
                    pixels[i] = Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8);
                }
            }
            let img = egui::ColorImage::new([mw as usize, mh as usize], pixels);
            match self.tex.as_mut() {
                // a partial (whole-area) update writes into the existing GPU texture;
                // a full `set` would make the renderer allocate a new texture each refresh
                Some(t) => t.set_partial([0, 0], img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("minimap", img, TextureOptions::LINEAR)),
            }
        }
        // entity dots
        self.dots.clear();
        for e in w.entities.iter() {
            if e.dead || !e.on_map() || e.owner == NEUTRAL {
                continue;
            }
            if e.owner != viewer && !input::visible_to(defs, w, viewer, e) {
                continue;
            }
            let pc = w.players.get(e.owner as usize).map_or(Color32::GRAY, |p| style::player_color(p.color));
            match e.kind {
                EntityKind::Unit(_) => self.dots.push((e.pos, pc, 0.0, false)),
                EntityKind::Building(b) => {
                    let f = defs.building(b).footprint;
                    self.dots.push((e.pos, pc, f.0.max(f.1) as f32 * 0.5, true));
                }
            }
        }
        self.last_refresh = now;
    }
}

/// Mapping between sim coordinates and the (rotated) minimap.
struct Xf {
    center: Pos2,
    mid: glam::Vec2,
    right: glam::Vec2,
    fwd: glam::Vec2,
    k: f32,
}

impl Xf {
    fn to_screen(&self, p: glam::Vec2) -> Pos2 {
        let d = p - self.mid;
        Pos2::new(self.center.x + d.dot(self.right) * self.k, self.center.y - d.dot(self.fwd) * self.k)
    }
    fn to_world(&self, q: Pos2) -> glam::Vec2 {
        let ox = (q.x - self.center.x) / self.k;
        let oy = (q.y - self.center.y) / self.k;
        self.mid + self.right * ox - self.fwd * oy
    }
}

pub fn show(ui: &mut egui::Ui, s: &mut Session, defs: &Defs, side: f32, now: f64) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let w = &s.game.world;
    let stale = now - s.hud.minimap.last_refresh >= 0.25 || now < s.hud.minimap.last_refresh;
    if s.hud.minimap.tex.is_none() || stale {
        s.hud.minimap.refresh(&ctx, defs, w, s.viewer, now);
    }
    let mm = &s.hud.minimap;
    let (mw, mh) = (w.map.w as f32, w.map.h as f32);
    let (fwd, right) = s.camera.ground_axes();
    let xf = Xf { center: rect.center(), mid: glam::Vec2::new(mw * 0.5, mh * 0.5), right, fwd, k: side / (mw.max(mh) * std::f32::consts::SQRT_2) * 0.98 };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 3.0, pal::INSET);
    let corners = [glam::Vec2::new(0.0, 0.0), glam::Vec2::new(mw, 0.0), glam::Vec2::new(mw, mh), glam::Vec2::new(0.0, mh)];
    let pts: Vec<Pos2> = corners.iter().map(|c| xf.to_screen(*c)).collect();
    if let Some(t) = &mm.tex {
        let mut mesh = epaint::Mesh::with_texture(t.id());
        let uvs = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
        for i in 0..4 {
            mesh.vertices.push(epaint::Vertex { pos: pts[i], uv: uvs[i], color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
    // dots
    let mut mesh = epaint::Mesh::default();
    for (p, c, half, bld) in &mm.dots {
        let q = xf.to_screen(*p);
        let r = if *bld { (half * xf.k).max(2.2) } else { 1.4 };
        if *bld {
            mesh.add_colored_rect(Rect::from_center_size(q, Vec2::splat(r * 2.0 + 2.0)), Color32::from_black_alpha(200));
        }
        mesh.add_colored_rect(Rect::from_center_size(q, Vec2::splat(r * 2.0)), *c);
    }
    painter.add(Shape::mesh(mesh));
    // map border
    painter.add(Shape::closed_line(pts.clone(), Stroke::new(1.0, pal::BRONZE_DIM)));
    // pings
    for (p, c, t0) in &mm.pings {
        let age = (now - t0) as f32;
        if (0.0..3.0).contains(&age) {
            let q = xf.to_screen(*p);
            for k in 0..2 {
                let a = ((age * 1.6 + k as f32 * 0.5) % 1.0).clamp(0.0, 1.0);
                painter.circle_stroke(q, 3.0 + a * 14.0, Stroke::new(1.5, c.gamma_multiply(1.0 - a)));
            }
        }
    }
    // camera frustum
    let screen_px = glam::Vec2::new(ui.ctx().content_rect().width(), ui.ctx().content_rect().height()) * ui.ctx().pixels_per_point();
    let mut cam = s.camera.clone();
    cam.aspect = screen_px.x / screen_px.y.max(1.0);
    let fr: Vec<Pos2> = [glam::Vec2::new(0.0, 0.0), glam::Vec2::new(screen_px.x, 0.0), screen_px, glam::Vec2::new(0.0, screen_px.y)]
        .iter()
        .filter_map(|c| cam.screen_to_ground(*c, screen_px, 0.0).or_else(|| cam.screen_to_ground(glam::Vec2::new(c.x, screen_px.y * 0.3), screen_px, 0.0)))
        .filter(|g| g.is_finite())
        .map(|g| xf.to_screen(g))
        .collect();
    if fr.len() == 4 && screen_px.min_element() >= 2.0 {
        painter.add(Shape::closed_line(fr, Stroke::new(1.5, Color32::from_white_alpha(220))));
    }
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0, pal::BRONZE_DARK), StrokeKind::Inside);

    // interaction
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    if let Some(q) = pointer {
        let raw = xf.to_world(q);
        let inside = raw.x >= 0.0 && raw.y >= 0.0 && raw.x <= mw && raw.y <= mh;
        // dragging past the map edge keeps the camera on the nearest edge point
        let target = raw.clamp(glam::Vec2::ZERO, glam::Vec2::new(mw, mh));
        let (shift, now, mods) = ui.input(|i| (i.modifiers.shift, i.time, i.modifiers));
        let aiming = input::targets_ground(s.input.targeting) && !s.spectating();
        if inside && aiming && input::primary_clicked(ui, &resp) {
            // attack-move / patrol / rally aimed at a map point
            input::apply_targeting(defs, s, None, Some(target), shift, now);
        } else if !aiming && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) && !input::mac_ctrl_click(mods) && (inside || resp.dragged()) {
            s.camera.target = target;
        }
        if inside && input::secondary_clicked(ui, &resp) && !s.spectating() {
            if s.input.targeting != input::Targeting::None {
                s.input.targeting = input::Targeting::None;
            } else {
                input::context_order(defs, s, None, Some(target), shift, false, now);
            }
        }
    }
    resp.on_hover_text("Minimap — left-click/drag to look, right-click to move the selection (or set a building's rally point)");
    s.hud.minimap.pings.retain(|(_, _, t0)| now - t0 < 3.0 || now < *t0);
}
