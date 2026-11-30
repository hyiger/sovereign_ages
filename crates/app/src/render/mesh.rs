//! Procedural low-poly mesh construction.
//!
//! `MeshBuilder` emits flat-shaded polygons (one normal per face) with a base
//! colour and a team-colour mask. Primitives are placed through a transform
//! stack. Closed primitives orient their faces away from the primitive centre
//! so back-face culling is safe; open surfaces (flags, sails) use `face2`.
//!
//! Model space: +X is the model's front, +Y is up, ground at y = 0.

use super::util::srgb;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct MVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// 0 = base colour, 1 = fully replaced by the instance (team) colour;
    /// negative values mark self-illuminated surfaces (strength = -team).
    pub team: f32,
}

pub struct MeshBuilder {
    pub verts: Vec<MVertex>,
    pub idx: Vec<u32>,
    xf: Mat4,
    stack: Vec<Mat4>,
    col: Vec3,
    team: f32,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Translation matrix shorthand.
#[inline]
pub fn t(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}
#[inline]
pub fn ry(a: f32) -> Mat4 {
    Mat4::from_rotation_y(a)
}
#[inline]
pub fn rx(a: f32) -> Mat4 {
    Mat4::from_rotation_x(a)
}
#[inline]
pub fn rz(a: f32) -> Mat4 {
    Mat4::from_rotation_z(a)
}
#[inline]
pub fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn newell(p: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..p.len() {
        let a = p[i];
        let b = p[(i + 1) % p.len()];
        n.x += (a.y - b.y) * (a.z + b.z);
        n.y += (a.z - b.z) * (a.x + b.x);
        n.z += (a.x - b.x) * (a.y + b.y);
    }
    n
}

impl MeshBuilder {
    pub fn new() -> Self {
        MeshBuilder { verts: Vec::new(), idx: Vec::new(), xf: Mat4::IDENTITY, stack: Vec::new(), col: Vec3::ONE, team: 0.0 }
    }

    // ----- state ------------------------------------------------------------

    /// Set the base colour (sRGB hex), no team tint.
    pub fn c(&mut self, hex: u32) -> &mut Self {
        self.col = srgb(hex);
        self.team = 0.0;
        self
    }

    /// Self-illuminated surface (fire, windows, lamps): encoded as a negative team mask.
    pub fn glow(&mut self, hex: u32, strength: f32) -> &mut Self {
        self.col = srgb(hex);
        self.team = -strength.clamp(0.01, 1.0);
        self
    }

    /// Base colour plus a team mask (0..1).
    pub fn ct(&mut self, hex: u32, mask: f32) -> &mut Self {
        self.col = srgb(hex);
        self.team = mask;
        self
    }

    pub fn push(&mut self, m: Mat4) {
        self.stack.push(self.xf);
        self.xf *= m;
    }

    pub fn pop(&mut self) {
        self.xf = self.stack.pop().unwrap_or(Mat4::IDENTITY);
    }

    /// Run `f` with an extra local transform.
    pub fn with(&mut self, m: Mat4, f: impl FnOnce(&mut Self)) {
        self.push(m);
        f(self);
        self.pop();
    }

    // ----- faces ------------------------------------------------------------

    /// Planar polygon in local coordinates, oriented away from `inside` (local).
    pub fn face_out(&mut self, pts: &[Vec3], inside: Vec3) {
        let w: Vec<Vec3> = pts.iter().map(|p| self.xf.transform_point3(*p)).collect();
        let c = self.xf.transform_point3(inside);
        let n = newell(&w);
        if n.length_squared() < 1e-14 {
            return;
        }
        let mut n = n.normalize();
        let centroid = w.iter().copied().sum::<Vec3>() / w.len() as f32;
        let flip = n.dot(centroid - c) < 0.0;
        if flip {
            n = -n;
        }
        self.emit(&w, n, flip);
    }

    /// Planar polygon oriented by its winding (counter-clockwise = front).
    pub fn face(&mut self, pts: &[Vec3]) {
        let w: Vec<Vec3> = pts.iter().map(|p| self.xf.transform_point3(*p)).collect();
        let n = newell(&w);
        if n.length_squared() < 1e-14 {
            return;
        }
        self.emit(&w, n.normalize(), false);
    }

    /// Double-sided planar polygon (sails, flags, thin panels).
    pub fn face2(&mut self, pts: &[Vec3]) {
        let w: Vec<Vec3> = pts.iter().map(|p| self.xf.transform_point3(*p)).collect();
        let n = newell(&w);
        if n.length_squared() < 1e-14 {
            return;
        }
        let n = n.normalize();
        self.emit(&w, n, false);
        self.emit(&w, -n, true);
    }

    fn emit(&mut self, w: &[Vec3], n: Vec3, flip: bool) {
        let base = self.verts.len() as u32;
        for p in w {
            self.verts.push(MVertex { pos: p.to_array(), normal: n.to_array(), color: self.col.to_array(), team: self.team });
        }
        for i in 1..(w.len() as u32 - 1) {
            if flip {
                self.idx.extend_from_slice(&[base, base + i + 1, base + i]);
            } else {
                self.idx.extend_from_slice(&[base, base + i, base + i + 1]);
            }
        }
    }

    // ----- primitives -------------------------------------------------------

    /// Axis-aligned box from its centre and full size.
    pub fn cube(&mut self, c: Vec3, s: Vec3) {
        let h = s * 0.5;
        self.boxab(c - h, c + h);
    }

    /// Box standing on y = `c.y` (centre of its bottom face) with full size `s`.
    pub fn block(&mut self, c: Vec3, s: Vec3) {
        self.cube(c + Vec3::Y * s.y * 0.5, s);
    }

    pub fn boxab(&mut self, a: Vec3, b: Vec3) {
        let c = (a + b) * 0.5;
        let p = |x: f32, y: f32, z: f32| Vec3::new(if x > 0.0 { b.x } else { a.x }, if y > 0.0 { b.y } else { a.y }, if z > 0.0 { b.z } else { a.z });
        let f = [
            [p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(1., -1., 1.)],
            [p(-1., -1., -1.), p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.)],
            [p(-1., 1., -1.), p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.)],
            [p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.)],
            [p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)],
            [p(-1., -1., -1.), p(-1., 1., -1.), p(1., 1., -1.), p(1., -1., -1.)],
        ];
        for q in f {
            self.face_out(&q, c);
        }
    }

    /// Vertical frustum: base centre `c`, bottom radius `r0`, top radius `r1`, height `h`.
    pub fn frustum(&mut self, c: Vec3, r0: f32, r1: f32, h: f32, seg: u32) {
        self.frustum_ex(c, r0, r1, h, seg, 0.0, true, true);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn frustum_ex(&mut self, c: Vec3, r0: f32, r1: f32, h: f32, seg: u32, rot: f32, cap_bottom: bool, cap_top: bool) {
        let seg = seg.max(3);
        let inside = c + Vec3::Y * h * 0.4;
        let ring = |r: f32, y: f32| -> Vec<Vec3> {
            (0..seg)
                .map(|i| {
                    let a = rot + i as f32 / seg as f32 * TAU;
                    c + Vec3::new(a.cos() * r, y, a.sin() * r)
                })
                .collect()
        };
        let lo = ring(r0, 0.0);
        let hi = ring(r1, h);
        for i in 0..seg as usize {
            let j = (i + 1) % seg as usize;
            if r1 <= 1e-5 {
                self.face_out(&[lo[i], lo[j], c + Vec3::Y * h], inside);
            } else if r0 <= 1e-5 {
                self.face_out(&[c, hi[j], hi[i]], inside);
            } else {
                self.face_out(&[lo[i], lo[j], hi[j], hi[i]], inside);
            }
        }
        if cap_bottom && r0 > 1e-5 {
            self.face_out(&lo, inside);
        }
        if cap_top && r1 > 1e-5 {
            self.face_out(&hi, inside);
        }
    }

    pub fn cyl(&mut self, c: Vec3, r: f32, h: f32, seg: u32) {
        self.frustum(c, r, r, h, seg);
    }

    pub fn cone(&mut self, c: Vec3, r: f32, h: f32, seg: u32) {
        self.frustum(c, r, 0.0, h, seg);
    }

    /// Low-poly sphere centred at `c`.
    pub fn sphere(&mut self, c: Vec3, r: f32, seg: u32) {
        self.ellipsoid(c, Vec3::splat(r), seg);
    }

    pub fn ellipsoid(&mut self, c: Vec3, rad: Vec3, seg: u32) {
        let lon = seg.max(4);
        let lat = (seg / 2).max(2);
        let pt = |i: u32, j: u32| -> Vec3 {
            let th = j as f32 / lat as f32 * PI;
            let ph = i as f32 / lon as f32 * TAU;
            c + Vec3::new(th.sin() * ph.cos() * rad.x, th.cos() * rad.y, th.sin() * ph.sin() * rad.z)
        };
        for j in 0..lat {
            for i in 0..lon {
                let a = pt(i, j);
                let b = pt(i + 1, j);
                let cc = pt(i + 1, j + 1);
                let d = pt(i, j + 1);
                if j == 0 {
                    self.face_out(&[a, cc, d], c);
                } else if j == lat - 1 {
                    self.face_out(&[a, b, cc], c);
                } else {
                    self.face_out(&[a, b, cc, d], c);
                }
            }
        }
    }

    /// Hemisphere dome on y = c.y.
    pub fn dome(&mut self, c: Vec3, r: f32, h: f32, seg: u32) {
        let lon = seg.max(4);
        let lat = (seg / 4).max(2);
        let inside = c + Vec3::Y * h * 0.3;
        let pt = |i: u32, j: u32| -> Vec3 {
            let th = (1.0 - j as f32 / lat as f32) * PI * 0.5;
            let ph = i as f32 / lon as f32 * TAU;
            c + Vec3::new(th.cos() * ph.cos() * r, th.sin() * h, th.cos() * ph.sin() * r)
        };
        for j in 0..lat {
            for i in 0..lon {
                let a = pt(i, j);
                let b = pt(i + 1, j);
                let cc = pt(i + 1, j + 1);
                let d = pt(i, j + 1);
                if j == 0 {
                    self.face_out(&[d, cc, a], inside);
                } else {
                    self.face_out(&[a, b, cc, d], inside);
                }
            }
        }
    }

    /// Gable roof: base rectangle `w` (x) × `d` (z) on y = c.y, ridge along X at height `h`.
    pub fn gable(&mut self, c: Vec3, w: f32, d: f32, h: f32) {
        let (hx, hz) = (w * 0.5, d * 0.5);
        let a = c + v3(-hx, 0.0, -hz);
        let b = c + v3(hx, 0.0, -hz);
        let cc = c + v3(hx, 0.0, hz);
        let dd = c + v3(-hx, 0.0, hz);
        let r0 = c + v3(-hx, h, 0.0);
        let r1 = c + v3(hx, h, 0.0);
        let inside = c + Vec3::Y * h * 0.3;
        self.face_out(&[a, b, r1, r0], inside);
        self.face_out(&[dd, cc, r1, r0], inside);
        self.face_out(&[a, dd, r0], inside);
        self.face_out(&[b, cc, r1], inside);
        self.face_out(&[a, b, cc, dd], inside);
    }

    /// Hip roof / truncated pyramid: base `w`×`d`, top `tw`×`td` at height `h`.
    pub fn hip(&mut self, c: Vec3, w: f32, d: f32, tw: f32, td: f32, h: f32) {
        let b = [v3(-w, 0.0, -d), v3(w, 0.0, -d), v3(w, 0.0, d), v3(-w, 0.0, d)].map(|p| c + p * 0.5);
        let tp = [v3(-tw, 0.0, -td), v3(tw, 0.0, -td), v3(tw, 0.0, td), v3(-tw, 0.0, td)].map(|p| c + p * 0.5 + Vec3::Y * h);
        let inside = c + Vec3::Y * h * 0.3;
        for i in 0..4 {
            let j = (i + 1) % 4;
            if tw <= 1e-5 && td <= 1e-5 {
                self.face_out(&[b[i], b[j], tp[i]], inside);
            } else {
                self.face_out(&[b[i], b[j], tp[j], tp[i]], inside);
            }
        }
        self.face_out(&b, inside);
        if tw > 1e-5 && td > 1e-5 {
            self.face_out(&tp, inside);
        }
    }

    pub fn pyramid(&mut self, c: Vec3, w: f32, d: f32, h: f32) {
        self.hip(c, w, d, 0.0, 0.0, h);
    }

    /// Extrude a convex XZ polygon between heights y0 and y1.
    pub fn extrude(&mut self, poly: &[Vec2], y0: f32, y1: f32) {
        self.loft(poly, poly, y0, y1);
    }

    /// Connect a bottom polygon (y0) to a top polygon (y1) with the same vertex count (both convex).
    pub fn loft(&mut self, bottom: &[Vec2], top: &[Vec2], y0: f32, y1: f32) {
        let n = bottom.len().min(top.len());
        let cb = bottom.iter().copied().sum::<Vec2>() / n as f32;
        let ct = top.iter().copied().sum::<Vec2>() / n as f32;
        let mid = (cb + ct) * 0.5;
        let inside = Vec3::new(mid.x, (y0 + y1) * 0.5, mid.y);
        let lo: Vec<Vec3> = bottom.iter().map(|p| Vec3::new(p.x, y0, p.y)).collect();
        let hi: Vec<Vec3> = top.iter().map(|p| Vec3::new(p.x, y1, p.y)).collect();
        for i in 0..n {
            let j = (i + 1) % n;
            self.face_out(&[lo[i], lo[j], hi[j], hi[i]], inside);
        }
        self.face_out(&lo, inside);
        self.face_out(&hi, inside);
    }

    /// Rectangular bar from `a` to `b` with cross-section `w` (side) × `h` (up).
    pub fn bar(&mut self, a: Vec3, b: Vec3, w: f32, h: f32) {
        let d = b - a;
        let len = d.length();
        if len < 1e-6 {
            return;
        }
        let rot = Quat::from_rotation_arc(Vec3::X, d / len);
        let m = Mat4::from_rotation_translation(rot, a);
        self.with(m, |b| b.boxab(v3(0.0, -h * 0.5, -w * 0.5), v3(len, h * 0.5, w * 0.5)));
    }

    /// Cylinder (or frustum) from `a` to `b`.
    pub fn rod(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, seg: u32) {
        let d = b - a;
        let len = d.length();
        if len < 1e-6 {
            return;
        }
        let rot = Quat::from_rotation_arc(Vec3::Y, d / len);
        let m = Mat4::from_rotation_translation(rot, a);
        self.with(m, |b| b.frustum(Vec3::ZERO, r0, r1, len, seg));
    }

    /// Wheel lying in the XY plane (axle along Z) centred at `c`.
    pub fn wheel(&mut self, c: Vec3, r: f32, w: f32, seg: u32) {
        self.rod(c - Vec3::Z * w * 0.5, c + Vec3::Z * w * 0.5, r, r, seg);
    }

    /// Bounds of what has been built so far: (max height, max horizontal radius).
    pub fn bounds(&self) -> (f32, f32) {
        let mut h: f32 = 0.0;
        let mut r: f32 = 0.0;
        for v in &self.verts {
            h = h.max(v.pos[1]);
            r = r.max((v.pos[0] * v.pos[0] + v.pos[2] * v.pos[2]).sqrt());
        }
        (h, r)
    }
}
