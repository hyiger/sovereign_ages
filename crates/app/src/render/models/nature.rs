//! Trees, deposits and small props (rally flag, projectiles).
//!
//! Foliage, ore flecks and gems use the team mask so the per-instance colour
//! can vary their tint (autumn leaves, ore types, rare resource colours).

use super::parts::*;
use crate::render::mesh::{ry, t, v3, MeshBuilder};
use glam::Vec3;
use std::f32::consts::TAU;

pub const KEYS: &[&str] = &[
    "tree_conifer",
    "tree_conifer2",
    "tree_snow",
    "tree_broad",
    "tree_broad2",
    "tree_palm",
    "tree_willow",
    "rocks_ore0",
    "rocks_ore1",
    "rocks_ore2",
    "oil_pool",
    "rare_gems",
    "flag",
    "proj_arrow",
    "proj_shell",
    "proj_rocket",
    "proj_bomb",
    "proj_torpedo",
];

pub fn build(key: &str, b: &mut MeshBuilder) -> bool {
    match key {
        "tree_conifer" => conifer(b, 1.0, false),
        "tree_conifer2" => conifer(b, 1.25, false),
        "tree_snow" => conifer(b, 1.1, true),
        "tree_broad" => broadleaf(b, 0),
        "tree_broad2" => broadleaf(b, 1),
        "tree_palm" => palm(b),
        "tree_willow" => willow(b),
        "rocks_ore0" => rocks(b, 0),
        "rocks_ore1" => rocks(b, 1),
        "rocks_ore2" => rocks(b, 2),
        "oil_pool" => oil_pool(b),
        "rare_gems" => gems(b),
        "flag" => flag(b),
        "proj_arrow" => arrow(b),
        "proj_shell" => {
            b.c(IRON);
            b.sphere(Vec3::ZERO, 0.08, 6);
        }
        "proj_rocket" => rocket(b),
        "proj_bomb" => bomb(b),
        "proj_torpedo" => {
            b.c(METAL_D);
            b.rod(v3(-0.3, 0.0, 0.0), v3(0.25, 0.0, 0.0), 0.05, 0.05, 6);
            b.sphere(v3(0.25, 0.0, 0.0), 0.05, 5);
        }
        _ => return false,
    }
    true
}

fn conifer(b: &mut MeshBuilder, h: f32, snow: bool) {
    b.c(0x6b4a2c);
    b.cyl(Vec3::ZERO, 0.07, 0.4 * h, 5);
    let tiers = [(0.3f32, 0.52f32, 0.75f32), (0.75, 0.42, 0.65), (1.15, 0.3, 0.6)];
    for (y, r, th) in tiers {
        b.ct(0x2f5a2a, 1.0);
        b.cone(v3(0.0, y * h, 0.0), r, th * h, 7);
        if snow {
            b.c(WHITE);
            b.cone(v3(0.0, (y + th * 0.55) * h, 0.0), r * 0.48, th * 0.45 * h, 7);
        }
    }
}

fn broadleaf(b: &mut MeshBuilder, variant: u32) {
    b.c(0x6b4a2c);
    b.rod(Vec3::ZERO, v3(0.0, 0.7, 0.0), 0.08, 0.06, 6);
    b.rod(v3(0.0, 0.5, 0.0), v3(0.18, 0.8, 0.08), 0.04, 0.03, 5);
    b.ct(0x4a8a32, 1.0);
    if variant == 0 {
        b.sphere(v3(0.0, 1.05, 0.0), 0.42, 7);
        b.sphere(v3(0.22, 0.9, 0.15), 0.3, 6);
        b.sphere(v3(-0.2, 0.92, -0.12), 0.3, 6);
    } else {
        b.ellipsoid(v3(0.0, 1.1, 0.0), v3(0.38, 0.5, 0.38), 7);
        b.sphere(v3(-0.15, 0.85, 0.2), 0.26, 6);
    }
}

fn palm(b: &mut MeshBuilder) {
    b.c(0x8a6a44);
    let pts = [v3(0.0, 0.0, 0.0), v3(0.05, 0.4, 0.0), v3(0.14, 0.8, 0.0), v3(0.26, 1.15, 0.0), v3(0.38, 1.4, 0.0)];
    for w in pts.windows(2) {
        b.rod(w[0], w[1], 0.065, 0.055, 6);
    }
    let top = pts[4];
    b.ct(0x4f8a2c, 1.0);
    for i in 0..7 {
        let a = i as f32 / 7.0 * TAU;
        b.with(t(top.x, top.y, top.z) * ry(a), |b| {
            b.face2(&[v3(0.0, 0.03, -0.06), v3(0.35, 0.05, -0.1), v3(0.7, -0.25, 0.0), v3(0.35, 0.05, 0.1), v3(0.0, 0.03, 0.06)]);
        });
    }
    b.c(0x6a4a24);
    b.sphere(top + v3(0.05, -0.08, 0.05), 0.06, 5);
    b.sphere(top + v3(-0.05, -0.08, 0.02), 0.06, 5);
}

fn willow(b: &mut MeshBuilder) {
    b.c(0x5a4630);
    b.rod(Vec3::ZERO, v3(0.0, 0.75, 0.0), 0.09, 0.07, 6);
    b.ct(0x5a7a3a, 1.0);
    b.dome(v3(0.0, 0.9, 0.0), 0.5, 0.45, 8);
    b.frustum(v3(0.0, 0.25, 0.0), 0.55, 0.5, 0.65, 8);
}

fn rocks(b: &mut MeshBuilder, variant: u32) {
    let layout: &[(f32, f32, f32)] = match variant {
        0 => &[(0.0, 0.0, 0.28), (0.25, 0.15, 0.18), (-0.2, 0.2, 0.16), (0.1, -0.25, 0.14)],
        1 => &[(0.1, 0.05, 0.24), (-0.18, -0.1, 0.22), (0.2, -0.22, 0.12)],
        _ => &[(-0.05, 0.1, 0.32), (0.28, -0.12, 0.15), (-0.25, -0.2, 0.13), (0.2, 0.3, 0.1)],
    };
    for (i, &(x, z, r)) in layout.iter().enumerate() {
        b.c(if i % 2 == 0 { 0x8a8278 } else { 0x7a7268 });
        b.with(t(x, 0.0, z) * ry(i as f32 * 1.3), |b| {
            b.ellipsoid(v3(0.0, r * 0.35, 0.0), v3(r, r * 0.8, r * 0.85), 6);
            b.ellipsoid(v3(r * 0.3, r * 0.6, -r * 0.2), v3(r * 0.55, r * 0.5, r * 0.5), 5);
        });
        b.ct(0x9a6a3a, 1.0);
        b.cube(v3(x + r * 0.4, r * 0.8, z + r * 0.3), Vec3::splat(r * 0.3));
        b.cube(v3(x - r * 0.3, r * 0.55, z - r * 0.5), Vec3::splat(r * 0.22));
    }
}

fn oil_pool(b: &mut MeshBuilder) {
    b.c(0x4a4034);
    let rim: Vec<Vec3> = (0..9)
        .map(|i| {
            let a = i as f32 / 9.0 * TAU;
            let r = 0.42 + (i as f32 * 2.3).sin() * 0.06;
            v3(a.cos() * r, 0.02, -a.sin() * r)
        })
        .collect();
    b.face(&rim);
    b.c(0x0e0c0b);
    let pool: Vec<Vec3> = rim.iter().map(|p| v3(p.x * 0.8, 0.035, p.z * 0.8)).collect();
    b.face(&pool);
    b.c(0x2a2622);
    b.sphere(v3(0.1, 0.05, 0.05), 0.04, 4);
    b.sphere(v3(-0.12, 0.045, -0.08), 0.03, 4);
    b.c(0x3a342c);
    b.ellipsoid(v3(0.38, 0.06, 0.25), v3(0.1, 0.08, 0.09), 4);
}

fn gems(b: &mut MeshBuilder) {
    // open crate
    b.c(WOOD_L);
    b.boxab(v3(-0.32, 0.0, -0.2), v3(0.0, 0.2, 0.15));
    b.c(WOOD_D);
    b.boxab(v3(-0.33, 0.18, -0.21), v3(0.01, 0.22, 0.16));
    // crystals (tinted per rare by the instance colour)
    let crystals = [(0.15, 0.0, 0.1, 0.5, 0.0), (0.28, 0.12, 0.07, 0.35, 0.4), (0.05, -0.18, 0.06, 0.3, -0.35), (0.25, -0.15, 0.05, 0.25, 0.2)];
    for (x, z, r, h, tilt) in crystals {
        b.with(t(x, 0.0, z) * glam::Mat4::from_rotation_z(tilt * 0.6) * glam::Mat4::from_rotation_x(tilt * 0.4), |b| {
            b.ct(WHITE, 0.85);
            b.cyl(Vec3::ZERO, r, h * 0.7, 5);
            b.cone(v3(0.0, h * 0.7, 0.0), r, h * 0.3, 5);
        });
    }
    b.ct(WHITE, 0.85);
    b.sphere(v3(-0.16, 0.24, -0.02), 0.07, 4);
}

fn flag(b: &mut MeshBuilder) {
    b.c(WOOD_D);
    b.rod(Vec3::ZERO, v3(0.0, 1.1, 0.0), 0.025, 0.02, 5);
    b.c(GOLD);
    b.sphere(v3(0.0, 1.12, 0.0), 0.04, 5);
    b.ct(CLOTH, 1.0);
    b.face2(&[v3(0.0, 1.07, 0.0), v3(0.42, 1.0, 0.0), v3(0.36, 0.84, 0.0), v3(0.42, 0.7, 0.0), v3(0.0, 0.76, 0.0)]);
    b.c(STONE_D);
    b.cyl(Vec3::ZERO, 0.08, 0.05, 6);
}

fn arrow(b: &mut MeshBuilder) {
    b.c(WOOD_L);
    b.bar(v3(-0.25, 0.0, 0.0), v3(0.22, 0.0, 0.0), 0.018, 0.018);
    b.c(METAL_D);
    b.rod(v3(0.22, 0.0, 0.0), v3(0.3, 0.0, 0.0), 0.03, 0.0, 4);
    b.c(WHITE);
    b.face2(&[v3(-0.25, 0.0, 0.0), v3(-0.15, 0.0, 0.0), v3(-0.22, 0.05, 0.0)]);
    b.face2(&[v3(-0.25, 0.0, 0.0), v3(-0.15, 0.0, 0.0), v3(-0.22, -0.05, 0.0)]);
}

fn rocket(b: &mut MeshBuilder) {
    b.push(glam::Mat4::from_scale(Vec3::splat(0.7)));
    b.c(OLIVE_D);
    b.rod(v3(-0.18, 0.0, 0.0), v3(0.12, 0.0, 0.0), 0.035, 0.035, 6);
    b.c(RED);
    b.rod(v3(0.12, 0.0, 0.0), v3(0.2, 0.0, 0.0), 0.035, 0.0, 6);
    b.c(IRON);
    b.face2(&[v3(-0.18, 0.0, 0.0), v3(-0.1, 0.0, 0.0), v3(-0.2, 0.07, 0.0)]);
    b.face2(&[v3(-0.18, 0.0, 0.0), v3(-0.1, 0.0, 0.0), v3(-0.2, -0.07, 0.0)]);
    b.glow(FIRE, 1.0);
    b.rod(v3(-0.18, 0.0, 0.0), v3(-0.3, 0.0, 0.0), 0.03, 0.0, 5);
    b.pop();
}

fn bomb(b: &mut MeshBuilder) {
    b.c(OLIVE_D);
    b.ellipsoid(Vec3::ZERO, v3(0.16, 0.06, 0.06), 6);
    b.c(IRON);
    b.face2(&[v3(-0.12, 0.0, 0.0), v3(-0.22, 0.07, 0.0), v3(-0.22, -0.07, 0.0)]);
    b.face2(&[v3(-0.12, 0.0, 0.0), v3(-0.22, 0.0, 0.07), v3(-0.22, 0.0, -0.07)]);
}
