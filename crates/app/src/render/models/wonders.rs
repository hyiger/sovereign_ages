//! Ten monumental wonder shapes (5×5 footprint).

use super::parts::*;
use crate::render::mesh::{ry, t, v3, MeshBuilder};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub fn build(shape: &str, b: &mut MeshBuilder) {
    match shape {
        "ziggurat" => ziggurat(b),
        "colossus" => colossus(b),
        "domed_hall" => domed_hall(b),
        "spire" => spire(b),
        "garden" => garden(b),
        "observatory" => observatory(b),
        "lighthouse" => lighthouse(b),
        "arch" => arch(b),
        "glass_tower" => glass_tower(b),
        _ => launch_gantry(b),
    }
}

fn base(b: &mut MeshBuilder, col: u32) {
    plinth(b, 5.0, STONE_D);
    b.c(col);
    b.boxab(v3(-2.42, 0.06, -2.42), v3(2.42, 0.12, 2.42));
}

fn ziggurat(b: &mut MeshBuilder) {
    base(b, 0xd8bf8a);
    let sand = [0xd9b77a, 0xcfa968, 0xc49a58, 0xb98c4c];
    let mut y = 0.12;
    for (i, s) in [4.2f32, 3.3, 2.4, 1.5].iter().enumerate() {
        b.c(sand[i]);
        b.boxab(v3(-s * 0.5, y, -s * 0.5), v3(s * 0.5, y + 0.55, s * 0.5));
        b.ct(sand[i], 0.5);
        b.boxab(v3(-s * 0.5 - 0.01, y + 0.45, -s * 0.5 - 0.01), v3(s * 0.5 + 0.01, y + 0.52, s * 0.5 + 0.01));
        y += 0.55;
    }
    // central stair on the front
    b.c(0xe6caa0);
    b.loft(
        &[Vec2::new(0.6, -0.35), Vec2::new(2.35, -0.35), Vec2::new(2.35, 0.35), Vec2::new(0.6, 0.35)],
        &[Vec2::new(0.6, -0.3), Vec2::new(0.8, -0.3), Vec2::new(0.8, 0.3), Vec2::new(0.6, 0.3)],
        0.12,
        y - 0.02,
    );
    // shrine with sacred flame
    b.c(0x9a4a2c);
    b.boxab(v3(-0.45, y, -0.45), v3(0.45, y + 0.5, 0.45));
    b.ct(GOLD, 0.4);
    b.pyramid(v3(0.0, y + 0.5, 0.0), 1.0, 1.0, 0.25);
    b.c(BRONZE);
    b.frustum(v3(0.0, y + 0.75, 0.0), 0.08, 0.2, 0.2, 8);
    b.glow(FIRE, 1.0);
    b.cone(v3(0.0, y + 0.95, 0.0), 0.18, 0.45, 6);
    for (x, z) in [(2.0, 2.0), (2.0, -2.0), (-2.0, 2.0), (-2.0, -2.0)] {
        banner(b, v3(x, 0.12, z), 1.4, 0.4, 0.3);
    }
}

fn colossus(b: &mut MeshBuilder) {
    base(b, 0x9fb0b8);
    // harbour-style pedestal
    b.c(STONE);
    b.loft(
        &[Vec2::new(-1.3, -1.3), Vec2::new(1.3, -1.3), Vec2::new(1.3, 1.3), Vec2::new(-1.3, 1.3)],
        &[Vec2::new(-0.95, -0.95), Vec2::new(0.95, -0.95), Vec2::new(0.95, 0.95), Vec2::new(-0.95, 0.95)],
        0.12,
        1.0,
    );
    b.c(STONE_D);
    b.boxab(v3(-1.0, 1.0, -1.0), v3(1.0, 1.15, 1.0));
    // bronze giant (scaled figure), team sash
    b.with(t(0.0, 1.15, 0.0) * Mat4::from_scale(Vec3::splat(4.0)), |b| {
        figure(b, &Fig { pose: Pose::Raise, tunic: 0xc79a4a, team: 0.0, pants: 0xb88a3a, skin: 0xc79a4a, belt: 0xb08030, ..Default::default() });
        b.c(0xc79a4a);
        // radiant crown
        for i in 0..7 {
            let a = i as f32 / 7.0 * TAU;
            b.cone(HEAD + v3(a.cos() * 0.08, 0.05, a.sin() * 0.08), 0.015, 0.09, 3);
        }
        b.ct(CLOTH, 1.0);
        b.bar(v3(0.08, 0.64, -0.13), v3(0.085, 0.4, 0.13), 0.01, 0.05);
        // torch
        let h = right_hand(Pose::Raise);
        b.c(GOLD);
        b.rod(h, h + v3(0.02, 0.18, 0.0), 0.02, 0.03, 6);
        b.glow(FIRE, 1.0);
        b.cone(h + v3(0.02, 0.18, 0.0), 0.04, 0.1, 6);
        // tablet
        b.c(0xb88a3a);
        b.cube(left_hand(Pose::Raise) + v3(0.0, 0.0, -0.03), v3(0.06, 0.16, 0.1));
    });
}

fn domed_hall(b: &mut MeshBuilder) {
    base(b, STONE);
    b.c(0xeee6d6);
    b.boxab(v3(-2.0, 0.12, -2.0), v3(2.0, 0.32, 2.0));
    b.boxab(v3(-1.6, 0.32, -1.6), v3(1.6, 1.5, 1.6));
    // colonnade on all sides
    for i in 0..4 {
        b.with(ry(i as f32 * FRAC_PI_2), |b| {
            b.c(WHITE);
            for k in 0..7 {
                let z = -1.5 + k as f32 * 0.5;
                b.cyl(v3(1.85, 0.32, z), 0.08, 1.18, 7);
            }
            b.boxab(v3(1.55, 1.5, -1.95), v3(1.98, 1.65, 1.95));
            b.glow(0xffd98a, 0.3);
            for k in 0..3 {
                b.boxab(v3(1.6, 0.6, -0.8 + k as f32 * 0.8 - 0.1), v3(1.62, 1.1, -0.8 + k as f32 * 0.8 + 0.1));
            }
        });
    }
    b.c(0xeee6d6);
    b.boxab(v3(-1.95, 1.5, -1.95), v3(1.95, 1.65, 1.95));
    // drum + dome + lantern
    b.cyl(v3(0.0, 1.65, 0.0), 1.15, 0.55, 18);
    b.c(WHITE);
    for i in 0..12 {
        let a = i as f32 / 12.0 * TAU;
        b.cyl(v3(a.cos() * 1.2, 1.65, a.sin() * 1.2), 0.05, 0.55, 5);
    }
    b.ct(0x6aa092, 0.35);
    b.dome(v3(0.0, 2.2, 0.0), 1.15, 1.2, 18);
    b.c(WHITE);
    b.cyl(v3(0.0, 3.35, 0.0), 0.2, 0.35, 8);
    b.c(GOLD);
    b.cone(v3(0.0, 3.7, 0.0), 0.15, 0.4, 8);
    banner(b, v3(2.2, 0.12, 2.2), 1.6, 0.45, 0.3);
    banner(b, v3(2.2, 0.12, -2.2), 1.6, 0.45, 0.3);
}

fn spire(b: &mut MeshBuilder) {
    base(b, STONE);
    // nave
    b.c(0xd8d0c0);
    b.boxab(v3(-2.1, 0.12, -0.75), v3(0.9, 1.6, 0.75));
    b.ct(0x5a6070, 0.4);
    b.gable(v3(-0.6, 1.6, 0.0), 3.1, 1.6, 0.8);
    // transept
    b.c(0xd8d0c0);
    b.boxab(v3(-1.2, 0.12, -1.6), v3(-0.4, 1.4, 1.6));
    b.ct(0x5a6070, 0.4);
    b.with(t(-0.8, 1.4, 0.0) * ry(FRAC_PI_2), |b| b.gable(Vec3::ZERO, 3.3, 0.9, 0.55));
    // buttresses + stained glass
    for k in 0..5 {
        let x = -1.9 + k as f32 * 0.6;
        for s in [1.0f32, -1.0] {
            b.c(0xc8c0b0);
            b.bar(v3(x, 0.12, 1.05 * s), v3(x, 1.4, 0.75 * s), 0.1, 0.12);
            b.glow([0x5a8ad8, 0xd84a5a, 0xe0c040][k % 3], 0.6);
            b.boxab(v3(x + 0.2, 0.6, 0.745 * s - 0.01), v3(x + 0.38, 1.3, 0.745 * s + 0.01));
        }
    }
    // west front tower with tall spire
    b.c(0xd8d0c0);
    b.boxab(v3(0.8, 0.12, -0.6), v3(2.0, 2.6, 0.6));
    b.glow(0xd84a5a, 0.7);
    b.rod(v3(2.0, 1.8, 0.0), v3(2.02, 1.8, 0.0), 0.3, 0.3, 12);
    b.c(0xd8d0c0);
    b.frustum_ex(v3(1.4, 2.6, 0.0), 0.62, 0.5, 0.7, 8, PI / 8.0, true, true);
    b.ct(0x5a6070, 0.3);
    b.frustum_ex(v3(1.4, 3.3, 0.0), 0.5, 0.0, 2.6, 8, PI / 8.0, true, true);
    b.c(GOLD);
    b.rod(v3(1.4, 5.9, 0.0), v3(1.4, 6.3, 0.0), 0.03, 0.03, 4);
    b.bar(v3(1.4, 6.15, -0.12), v3(1.4, 6.15, 0.12), 0.03, 0.03);
    b.c(WOOD_D);
    b.boxab(v3(2.0, 0.12, -0.25), v3(2.03, 0.9, 0.25));
}

fn garden(b: &mut MeshBuilder) {
    base(b, 0xc9b48a);
    let mut y = 0.12;
    for (i, s) in [4.3f32, 3.3, 2.3].iter().enumerate() {
        b.c(0xd4b88a);
        b.boxab(v3(-s * 0.5, y, -s * 0.5), v3(s * 0.5, y + 0.7, s * 0.5));
        // planted rim
        b.c(0x5f9a3a);
        b.boxab(v3(-s * 0.5 - 0.05, y + 0.6, -s * 0.5 - 0.05), v3(s * 0.5 + 0.05, y + 0.78, s * 0.5 + 0.05));
        // arches
        b.c(0x6a4a30);
        for k in 0..(4 + i * 0) {
            let z = -s * 0.4 + k as f32 * s * 0.8 / 3.0;
            b.boxab(v3(s * 0.5, y + 0.1, z - 0.1), v3(s * 0.5 + 0.01, y + 0.45, z + 0.1));
        }
        // trees on the terrace
        let n = 6 - i * 2;
        for k in 0..n {
            let a = k as f32 / n as f32 * TAU + 0.3;
            let p = v3(a.cos() * s * 0.38, y + 0.78, a.sin() * s * 0.38);
            b.c(WOOD);
            b.cyl(p, 0.04, 0.25, 5);
            b.ct(0x3f8a3a, 0.0);
            b.sphere(p + v3(0.0, 0.35, 0.0), 0.2, 6);
        }
        y += 0.7;
    }
    // waterfall cascade on the front
    b.glow(0x7ac8e8, 0.35);
    for i in 0..3 {
        let s = [4.3f32, 3.3, 2.3][i];
        let yy = 0.12 + i as f32 * 0.7;
        b.boxab(v3(s * 0.5 + 0.02, yy, -0.18), v3(s * 0.5 + 0.06, yy + 0.7, 0.18));
    }
    b.c(0x3e8aa8);
    b.boxab(v3(2.1, 0.12, -0.5), v3(2.4, 0.16, 0.5));
    // pavilion on top
    b.c(WHITE);
    for (x, z) in [(0.5, 0.5), (0.5, -0.5), (-0.5, 0.5), (-0.5, -0.5)] {
        b.cyl(v3(x, y, z), 0.06, 0.6, 6);
    }
    b.ct(0x3a7a6a, 0.6);
    b.dome(v3(0.0, y + 0.6, 0.0), 0.75, 0.5, 10);
    banner(b, v3(0.0, y + 1.1, 0.0), 0.6, 0.35, 0.22);
}

fn observatory(b: &mut MeshBuilder) {
    base(b, STONE);
    // round hall
    b.c(0xe8e0d0);
    b.cyl(v3(0.0, 0.12, 0.0), 1.9, 0.4, 20);
    b.cyl(v3(0.0, 0.52, 0.0), 1.5, 1.4, 18);
    b.glow(0xffd98a, 0.3);
    for i in 0..8 {
        let a = i as f32 / 8.0 * TAU;
        b.with(ry(a), |b| b.boxab(v3(1.49, 0.9, -0.1), v3(1.52, 1.5, 0.1)));
    }
    b.c(0xe8e0d0);
    b.cyl(v3(0.0, 1.92, 0.0), 1.6, 0.12, 18);
    // dome with an opening slit and telescope
    b.ct(0x8aa0b4, 0.35);
    b.dome(v3(0.0, 2.04, 0.0), 1.4, 1.35, 16);
    b.c(BLACK);
    b.with(t(0.0, 2.04, 0.0) * ry(0.5), |b| {
        // opening slit: a dark strip hugging the dome from the crown down its front
        let arc = |a: f32| v3(a.cos() * 1.43, a.sin() * 1.38, 0.0);
        let steps = 6;
        for k in 0..steps {
            let a0 = FRAC_PI_2 - k as f32 / steps as f32 * 1.0;
            let a1 = FRAC_PI_2 - (k + 1) as f32 / steps as f32 * 1.0;
            b.bar(arc(a0), arc(a1), 0.34, 0.03);
        }
        b.c(BRONZE);
        b.rod(v3(0.2, 0.9, 0.0), v3(1.3, 1.6, 0.0), 0.14, 0.11, 8);
        b.c(GOLD);
        b.rod(v3(1.3, 1.6, 0.0), v3(1.36, 1.64, 0.0), 0.13, 0.13, 8);
    });
    // armillary sphere in the plaza
    b.c(STONE_D);
    b.cyl(v3(2.0, 0.12, 2.0), 0.15, 0.5, 6);
    b.c(GOLD);
    for a in [0.0f32, FRAC_PI_2, PI / 4.0] {
        b.with(t(2.0, 0.85, 2.0) * ry(a), |b| {
            for i in 0..10 {
                let a0 = i as f32 / 10.0 * TAU;
                let a1 = (i + 1) as f32 / 10.0 * TAU;
                b.bar(v3(a0.cos() * 0.3, a0.sin() * 0.3, 0.0), v3(a1.cos() * 0.3, a1.sin() * 0.3, 0.0), 0.025, 0.025);
            }
        });
    }
    banner(b, v3(-2.1, 0.12, 2.1), 1.5, 0.4, 0.3);
}

fn lighthouse(b: &mut MeshBuilder) {
    base(b, 0xb8b0a0);
    b.c(STONE);
    b.boxab(v3(-1.8, 0.12, -1.8), v3(1.8, 1.0, 1.8));
    b.c(STONE_D);
    b.boxab(v3(-1.85, 1.0, -1.85), v3(1.85, 1.1, 1.85));
    // tiers
    b.c(0xe8e0d0);
    b.loft(
        &[Vec2::new(-1.2, -1.2), Vec2::new(1.2, -1.2), Vec2::new(1.2, 1.2), Vec2::new(-1.2, 1.2)],
        &[Vec2::new(-0.95, -0.95), Vec2::new(0.95, -0.95), Vec2::new(0.95, 0.95), Vec2::new(-0.95, 0.95)],
        1.1,
        3.2,
    );
    b.c(STONE_D);
    b.boxab(v3(-1.05, 3.2, -1.05), v3(1.05, 3.32, 1.05));
    b.c(0xe8e0d0);
    b.frustum_ex(v3(0.0, 3.32, 0.0), 0.75, 0.62, 1.4, 8, PI / 8.0, true, true);
    b.c(STONE_D);
    b.frustum(v3(0.0, 4.72, 0.0), 0.75, 0.75, 0.1, 10);
    b.c(0xe8e0d0);
    b.cyl(v3(0.0, 4.82, 0.0), 0.45, 0.55, 10);
    // the light
    b.glow(0xfff0a0, 1.0);
    b.cyl(v3(0.0, 5.37, 0.0), 0.4, 0.4, 10);
    b.ct(BRONZE, 0.4);
    b.dome(v3(0.0, 5.77, 0.0), 0.45, 0.4, 10);
    b.c(GOLD);
    b.cone(v3(0.0, 6.15, 0.0), 0.08, 0.3, 6);
    b.glow(0xffd98a, 0.3);
    for i in 0..4 {
        b.with(ry(i as f32 * FRAC_PI_2), |b| {
            b.boxab(v3(0.955, 2.0, -0.08), v3(0.97, 2.4, 0.08));
            b.boxab(v3(1.79, 0.4, -0.3), v3(1.81, 0.75, 0.3));
        });
    }
    banner(b, v3(1.7, 1.1, 1.7), 1.2, 0.4, 0.28);
}

fn arch(b: &mut MeshBuilder) {
    base(b, 0xd8d0c0);
    let stone = 0xe6dcc8;
    b.c(stone);
    // two piers
    for z in [1.25f32, -1.25] {
        b.boxab(v3(-0.75, 0.12, z - 0.75), v3(0.75, 2.6, z + 0.75));
        b.c(0xd0c6b0);
        for x in [0.78f32, -0.78] {
            b.cyl(v3(x, 0.12, z - 0.5), 0.09, 2.3, 7);
            b.cyl(v3(x, 0.12, z + 0.5), 0.09, 2.3, 7);
        }
        b.glow(0xc8a050, 0.15);
        b.boxab(v3(0.755, 0.7, z - 0.35), v3(0.77, 1.5, z + 0.35));
        b.c(stone);
    }
    // vault
    let seg = 8;
    for i in 0..seg {
        let a0 = i as f32 / seg as f32 * PI;
        let a1 = (i + 1) as f32 / seg as f32 * PI;
        let p = |a: f32, x: f32| v3(x, 2.0 + a.sin() * 0.5, a.cos() * 0.5);
        b.face_out(&[p(a0, -0.75), p(a1, -0.75), p(a1, 0.75), p(a0, 0.75)], v3(0.0, 3.5, 0.0));
    }
    b.c(stone);
    b.boxab(v3(-0.75, 2.6, -2.0), v3(0.75, 3.4, 2.0));
    b.c(0xd0c6b0);
    b.boxab(v3(-0.82, 3.4, -2.08), v3(0.82, 3.55, 2.08));
    b.ct(GOLD, 0.3);
    b.boxab(v3(0.75, 2.75, -1.6), v3(0.77, 3.25, 1.6));
    // quadriga on top (simplified): chariot + horses
    b.with(t(0.0, 3.55, 0.0) * Mat4::from_scale(Vec3::splat(1.3)), |b| {
        for z in [-0.42f32, -0.14, 0.14, 0.42] {
            b.with(t(0.35, 0.0, z) * Mat4::from_scale(Vec3::splat(0.8)), |b| horse(b, 0x9a7a3a, 0x7a5a2a));
        }
        b.c(0x9a7a3a);
        b.boxab(v3(-0.3, 0.1, -0.3), v3(0.05, 0.4, 0.3));
        b.with(t(-0.15, 0.1, 0.0), |b| {
            figure(b, &Fig { pose: Pose::Raise, tunic: 0x9a7a3a, team: 0.0, pants: 0x9a7a3a, skin: 0x9a7a3a, ..Default::default() })
        });
    });
    banner(b, v3(2.0, 0.12, 2.1), 1.6, 0.45, 0.3);
    banner(b, v3(2.0, 0.12, -2.1), 1.6, 0.45, 0.3);
}

fn glass_tower(b: &mut MeshBuilder) {
    base(b, 0xa8a6a0);
    b.c(CONCRETE);
    b.boxab(v3(-2.0, 0.12, -2.0), v3(2.0, 0.6, 2.0));
    // stepped glass shaft
    let mut y = 0.6;
    for (i, (s, h)) in [(2.6f32, 2.2f32), (2.0, 1.8), (1.4, 1.4)].iter().enumerate() {
        b.c(GLASS);
        b.boxab(v3(-s * 0.5, y, -s * 0.5), v3(s * 0.5, y + h, s * 0.5));
        b.ct(0xe0e6ea, 0.3);
        let n = (h / 0.35) as i32;
        for k in 0..n {
            b.boxab(v3(-s * 0.5 - 0.01, y + 0.3 + k as f32 * 0.35, -s * 0.5 - 0.01), v3(s * 0.5 + 0.01, y + 0.33 + k as f32 * 0.35, s * 0.5 + 0.01));
        }
        b.glow(0xbfe8ff, 0.25);
        for k in 0..4 {
            b.with(ry(k as f32 * FRAC_PI_2 + i as f32 * 0.0), |b| {
                b.boxab(v3(s * 0.5, y + 0.1, -0.03), v3(s * 0.5 + 0.015, y + h - 0.1, 0.03));
            });
        }
        y += h;
    }
    b.c(METAL);
    b.rod(v3(0.0, y, 0.0), v3(0.0, y + 1.4, 0.0), 0.08, 0.02, 6);
    b.glow(RED, 1.0);
    b.sphere(v3(0.0, y + 1.42, 0.0), 0.06, 5);
    b.ct(CLOTH, 1.0);
    b.boxab(v3(-0.66, y - 0.75, -0.72), v3(0.66, y - 0.5, -0.7));
    b.boxab(v3(-0.66, y - 0.75, 0.7), v3(0.66, y - 0.5, 0.72));
}

fn launch_gantry(b: &mut MeshBuilder) {
    base(b, 0x9a9892);
    b.c(CONCRETE);
    b.boxab(v3(-1.6, 0.12, -1.6), v3(1.6, 0.5, 1.6));
    b.c(BLACK);
    b.cyl(v3(0.3, 0.5, 0.0), 0.65, 0.02, 12);
    // rocket
    let rx0 = 0.3;
    b.c(WHITE);
    b.cyl(v3(rx0, 0.5, 0.0), 0.38, 3.4, 12);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(rx0, 2.2, 0.0), 0.385, 0.25, 12);
    b.c(WHITE);
    b.frustum(v3(rx0, 3.9, 0.0), 0.38, 0.28, 0.6, 12);
    b.cone(v3(rx0, 4.5, 0.0), 0.28, 0.8, 12);
    b.c(BLACK);
    b.cyl(v3(rx0, 1.0, 0.0), 0.385, 0.12, 12);
    for i in 0..4 {
        let a = i as f32 * FRAC_PI_2 + PI / 4.0;
        b.with(t(rx0, 0.5, 0.0) * ry(a), |b| {
            b.c(0x2a2c30);
            b.face2(&[v3(0.36, 0.0, 0.0), v3(0.75, 0.0, 0.0), v3(0.36, 0.7, 0.0)]);
        });
    }
    // lattice gantry
    let gx = -0.9;
    b.c(0xc84a2a);
    for (dx, dz) in [(0.35, 0.35), (0.35, -0.35), (-0.35, 0.35), (-0.35, -0.35)] {
        b.bar(v3(gx + dx, 0.5, dz), v3(gx + dx, 5.2, dz), 0.07, 0.07);
    }
    for k in 0..12 {
        let y0 = 0.5 + k as f32 * 0.4;
        let y1 = y0 + 0.4;
        b.bar(v3(gx + 0.35, y0, 0.35), v3(gx + 0.35, y1, -0.35), 0.03, 0.03);
        b.bar(v3(gx - 0.35, y0, -0.35), v3(gx - 0.35, y1, 0.35), 0.03, 0.03);
        b.bar(v3(gx - 0.35, y0, 0.35), v3(gx + 0.35, y1, 0.35), 0.03, 0.03);
        b.bar(v3(gx + 0.35, y0, -0.35), v3(gx - 0.35, y1, -0.35), 0.03, 0.03);
    }
    // access arms
    for y in [2.0f32, 3.6] {
        b.bar(v3(gx + 0.35, y, 0.0), v3(rx0 - 0.36, y, 0.0), 0.12, 0.08);
    }
    b.glow(RED, 1.0);
    b.sphere(v3(gx, 5.3, 0.0), 0.08, 5);
    // fuel tanks
    for z in [1.2f32, -1.2] {
        b.c(WHITE);
        b.with(t(1.4, 0.5, z), |b| b.ellipsoid(v3(0.0, 0.25, 0.0), v3(0.4, 0.25, 0.25), 8));
    }
    banner(b, v3(-1.9, 0.12, 2.0), 1.5, 0.45, 0.3);
}
