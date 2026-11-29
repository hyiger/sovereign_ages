//! Building models, authored for their canonical footprint (see
//! `canonical_footprint`) centred on the origin.

use super::parts::*;
use crate::render::mesh::{ry, rz, t, v3, MeshBuilder};
use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub fn build(key: &str, b: &mut MeshBuilder) -> bool {
    match key {
        "farm" => farm(b),
        "lumber_camp" => lumber_camp(b),
        "mine" => mine(b),
        "oil_well" => oil_well(b),
        "market" => market(b),
        "academy" => academy(b),
        "temple" => temple(b),
        "granary" => granary(b),
        "lumber_mill" => lumber_mill(b),
        "foundry" => foundry(b),
        "barracks" => barracks(b),
        "range" => range(b),
        "stable" => stable(b),
        "workshop" => workshop(b),
        "dock" => dock(b),
        "tower" => tower(b),
        "fort" => fort(b),
        "capitol" => capitol(b),
        "airfield" => airfield(b),
        "factory" => factory(b),
        _ => return false,
    }
    true
}

fn earth_plinth(b: &mut MeshBuilder, f: f32) {
    b.c(0x8a6a44);
    b.boxab(v3(-f * 0.48, -0.6, -f * 0.48), v3(f * 0.48, 0.04, f * 0.48));
}

fn barrel(b: &mut MeshBuilder, c: Vec3) {
    b.c(WOOD);
    b.frustum(c, 0.08, 0.09, 0.1, 7);
    b.frustum(c + v3(0.0, 0.1, 0.0), 0.09, 0.08, 0.1, 7);
}

fn crate_(b: &mut MeshBuilder, c: Vec3, s: f32) {
    b.c(WOOD_L);
    b.block(c, Vec3::splat(s));
    b.c(WOOD_D);
    b.block(c + v3(0.0, s * 0.45, 0.0), v3(s * 1.02, s * 0.1, s * 1.02));
}

fn fence(b: &mut MeshBuilder, a: Vec3, c: Vec3) {
    let d = c - a;
    let n = (d.length() / 0.35).ceil().max(1.0) as i32;
    b.c(WOOD);
    for i in 0..=n {
        let p = a + d * (i as f32 / n as f32);
        b.block(p, v3(0.05, 0.28, 0.05));
    }
    b.c(WOOD_L);
    b.bar(a + v3(0.0, 0.18, 0.0), c + v3(0.0, 0.18, 0.0), 0.025, 0.03);
    b.bar(a + v3(0.0, 0.09, 0.0), c + v3(0.0, 0.09, 0.0), 0.025, 0.03);
}

#[allow(clippy::too_many_arguments)]
fn columns(b: &mut MeshBuilder, x: f32, z0: f32, z1: f32, n: i32, y0: f32, h: f32, r: f32, col: u32) {
    b.c(col);
    for i in 0..n {
        let z = z0 + (z1 - z0) * i as f32 / (n - 1).max(1) as f32;
        b.cyl(v3(x, y0, z), r, h, 7);
        b.block(v3(x, y0 + h, z), v3(r * 2.6, 0.04, r * 2.6));
    }
}

/// Window strip: emissive panes along a wall facing +X at `x`.
#[allow(clippy::too_many_arguments)]
fn windows_x(b: &mut MeshBuilder, x: f32, z0: f32, z1: f32, y: f32, n: i32, w: f32, h: f32) {
    b.glow(0xffd98a, 0.35);
    for i in 0..n {
        let z = z0 + (z1 - z0) * (i as f32 + 0.5) / n as f32;
        b.boxab(v3(x, y, z - w * 0.5), v3(x + 0.015, y + h, z + w * 0.5));
    }
}

#[allow(clippy::too_many_arguments)]
fn windows_z(b: &mut MeshBuilder, z: f32, x0: f32, x1: f32, y: f32, n: i32, w: f32, h: f32) {
    b.glow(0xffd98a, 0.35);
    for i in 0..n {
        let x = x0 + (x1 - x0) * (i as f32 + 0.5) / n as f32;
        b.boxab(v3(x - w * 0.5, y, z), v3(x + w * 0.5, y + h, z + 0.015));
    }
}

// ----- economy ---------------------------------------------------------------------

fn farm(b: &mut MeshBuilder) {
    earth_plinth(b, 3.0);
    // crop rows
    for i in 0..7 {
        let z = -1.25 + i as f32 * 0.3;
        b.c(if i % 2 == 0 { 0xdcbc4a } else { 0x8fbf45 });
        b.boxab(v3(-1.35, 0.04, z - 0.11), v3(0.55, 0.16, z + 0.11));
    }
    // barn
    house(b, v3(1.0, 0.04, -0.75), 0.7, 0.9, 0.5, 0xa4442c, ROOF, 0.75);
    b.c(WHITE);
    b.boxab(v3(1.35, 0.06, -0.95), v3(1.36, 0.42, -0.55));
    // hay stack + fence
    b.c(THATCH);
    b.cone(v3(1.0, 0.04, 0.55), 0.3, 0.45, 7);
    b.cyl(v3(1.0, 0.04, 0.55), 0.26, 0.12, 7);
    fence(b, v3(-1.4, 0.04, 1.42), v3(1.4, 0.04, 1.42));
    fence(b, v3(-1.42, 0.04, -1.4), v3(-1.42, 0.04, 1.4));
    pennant(b, v3(1.35, 0.04, 1.3), 0.8, 0.3, 0.18);
}

fn lumber_camp(b: &mut MeshBuilder) {
    earth_plinth(b, 2.0);
    // open shed
    b.c(WOOD_D);
    for (x, z) in [(0.55, 0.6), (0.55, -0.6), (-0.55, 0.6), (-0.55, -0.6)] {
        b.block(v3(x, 0.04, z), v3(0.08, 0.7, 0.08));
    }
    b.ct(WOOD, 0.7);
    b.with(t(0.0, 0.74, 0.0) * rz(0.15), |b| b.boxab(v3(-0.72, 0.0, -0.75), v3(0.72, 0.06, 0.75)));
    // log pile
    b.c(0x7a4a24);
    for (i, y) in [(0, 0.0), (1, 0.0), (2, 0.0), (0, 1.0), (1, 1.0)] {
        let z = -0.3 + i as f32 * 0.2 + y * 0.1;
        b.rod(v3(-0.5, 0.13 + y * 0.17, z), v3(0.45, 0.13 + y * 0.17, z), 0.09, 0.09, 7);
    }
    b.c(WOOD_L);
    for (i, y) in [(0, 0.0), (1, 0.0), (2, 0.0), (0, 1.0), (1, 1.0)] {
        let z = -0.3 + i as f32 * 0.2 + y * 0.1;
        b.rod(v3(0.45, 0.13 + y * 0.17, z), v3(0.46, 0.13 + y * 0.17, z), 0.085, 0.085, 7);
    }
    // chopping block + axe
    b.c(0x7a4a24);
    b.cyl(v3(0.75, 0.04, -0.55), 0.13, 0.18, 7);
    b.c(WOOD);
    b.bar(v3(0.75, 0.22, -0.55), v3(0.68, 0.45, -0.5), 0.025, 0.025);
    b.c(METAL);
    b.cube(v3(0.75, 0.22, -0.55), v3(0.1, 0.06, 0.02));
    pennant(b, v3(-0.75, 0.04, 0.75), 0.9, 0.3, 0.18);
}

fn mine(b: &mut MeshBuilder) {
    plinth(b, 2.0, STONE_D);
    // rocky mound
    b.c(0x857a6c);
    b.hip(v3(-0.15, 0.04, 0.0), 1.6, 1.7, 0.6, 0.7, 0.75);
    b.c(0x6f665a);
    b.sphere(v3(-0.6, 0.3, 0.6), 0.3, 5);
    b.sphere(v3(-0.5, 0.25, -0.65), 0.28, 5);
    // timber entrance
    b.c(BLACK);
    b.boxab(v3(0.4, 0.04, -0.25), v3(0.52, 0.5, 0.25));
    b.c(WOOD);
    b.boxab(v3(0.45, 0.04, -0.32), v3(0.58, 0.58, -0.24));
    b.boxab(v3(0.45, 0.04, 0.24), v3(0.58, 0.58, 0.32));
    b.boxab(v3(0.45, 0.52, -0.36), v3(0.6, 0.62, 0.36));
    // rails + cart
    b.c(METAL_D);
    b.boxab(v3(0.5, 0.04, -0.15), v3(0.98, 0.06, -0.12));
    b.boxab(v3(0.5, 0.04, 0.12), v3(0.98, 0.06, 0.15));
    b.c(IRON);
    b.boxab(v3(0.62, 0.1, -0.16), v3(0.88, 0.28, 0.16));
    b.c(0x9b7b5a);
    b.sphere(v3(0.75, 0.28, 0.0), 0.1, 5);
    // ore pile
    b.c(0xa0734e);
    b.cone(v3(0.65, 0.04, 0.65), 0.3, 0.25, 6);
    b.c(0x6e3a2a);
    b.sphere(v3(0.6, 0.12, 0.58), 0.08, 4);
    b.glow(FIRE, 0.6);
    b.sphere(v3(0.6, 0.62, 0.38), 0.04, 4);
    pennant(b, v3(-0.75, 0.6, -0.1), 0.6, 0.3, 0.18);
}

fn oil_well(b: &mut MeshBuilder) {
    plinth(b, 2.0, 0x6e675c);
    // derrick (tapered lattice)
    let base = 0.38;
    let top = 0.08;
    let h = 2.2;
    let c = v3(-0.35, 0.06, -0.3);
    b.c(IRON);
    let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    for (sx, sz) in corners {
        b.bar(c + v3(sx * base, 0.0, sz * base), c + v3(sx * top, h, sz * top), 0.04, 0.04);
    }
    for k in 0..5 {
        let f0 = k as f32 / 5.0;
        let f1 = (k + 1) as f32 / 5.0;
        let r0 = base + (top - base) * f0;
        let r1 = base + (top - base) * f1;
        for i in 0..4 {
            let (ax, az) = corners[i];
            let (bx, bz) = corners[(i + 1) % 4];
            b.bar(c + v3(ax * r0, h * f0, az * r0), c + v3(bx * r1, h * f1, bz * r1), 0.02, 0.02);
        }
    }
    b.ct(METAL_D, 0.6);
    b.block(c + v3(0.0, h, 0.0), v3(0.24, 0.12, 0.24));
    // pumpjack
    b.c(0x3e3a34);
    b.boxab(v3(0.0, 0.06, 0.25), v3(0.85, 0.14, 0.55));
    b.bar(v3(0.45, 0.14, 0.4), v3(0.45, 0.6, 0.4), 0.08, 0.08);
    b.ct(0xd0a020, 0.5);
    b.bar(v3(0.05, 0.55, 0.4), v3(0.85, 0.68, 0.4), 0.08, 0.1);
    b.boxab(v3(0.82, 0.5, 0.35), v3(0.95, 0.75, 0.45));
    b.c(IRON);
    b.wheel(v3(0.1, 0.32, 0.4), 0.16, 0.06, 8);
    // tank
    b.c(0xd6d2c6);
    b.cyl(v3(0.5, 0.06, -0.5), 0.3, 0.55, 10);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(0.5, 0.42, -0.5), 0.305, 0.08, 10);
    b.c(BLACK);
    b.cyl(v3(-0.3, 0.06, 0.55), 0.16, 0.04, 8);
}

fn market(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE);
    b.c(0xd8cdb4);
    b.boxab(v3(-1.4, 0.06, -1.4), v3(1.4, 0.08, 1.4));
    // stalls with team awnings
    for (cx, cz, yaw) in [(-0.75, -0.8, 0.0), (0.75, -0.8, 0.0), (-0.75, 0.8, PI), (0.75, 0.8, PI)] {
        b.with(t(cx, 0.08, cz) * ry(yaw), |b| {
            b.c(WOOD);
            b.boxab(v3(-0.45, 0.0, -0.25), v3(0.45, 0.35, 0.25));
            b.c(WOOD_D);
            for (x, z) in [(-0.43, -0.25), (0.43, -0.25), (-0.43, 0.25), (0.43, 0.25)] {
                b.block(v3(x, 0.0, z), v3(0.04, 0.85, 0.04));
            }
            b.ct(CLOTH, 1.0);
            b.with(rz(0.0), |b| b.gable(v3(0.0, 0.85, 0.0), 1.0, 0.65, 0.22));
            // goods
            b.c(0xd04a2a);
            b.sphere(v3(-0.25, 0.4, 0.3), 0.06, 5);
            b.c(0xe0b040);
            b.sphere(v3(0.0, 0.4, 0.3), 0.06, 5);
            b.c(0x5a8a3a);
            b.sphere(v3(0.25, 0.4, 0.3), 0.06, 5);
        });
    }
    // fountain
    b.c(STONE);
    b.cyl(v3(0.0, 0.08, 0.0), 0.35, 0.18, 10);
    b.c(0x3e8aa8);
    b.cyl(v3(0.0, 0.08, 0.0), 0.3, 0.19, 10);
    b.c(STONE);
    b.cyl(v3(0.0, 0.08, 0.0), 0.06, 0.4, 6);
    barrel(b, v3(1.25, 0.08, 0.0));
    barrel(b, v3(1.2, 0.08, 0.22));
    crate_(b, v3(-1.2, 0.08, 0.05), 0.22);
    crate_(b, v3(-1.15, 0.3, 0.05), 0.16);
}

fn academy(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE);
    // stepped base
    b.c(STONE);
    b.boxab(v3(-1.25, 0.06, -1.15), v3(1.2, 0.16, 1.15));
    b.boxab(v3(-1.15, 0.16, -1.05), v3(1.1, 0.26, 1.05));
    // cella
    b.c(0xe8e0cc);
    b.boxab(v3(-1.0, 0.26, -0.85), v3(0.6, 1.1, 0.85));
    columns(b, 0.95, -0.9, 0.9, 5, 0.26, 0.84, 0.07, WHITE);
    columns(b, 0.65, -0.9, 0.9, 2, 0.26, 0.84, 0.07, WHITE);
    // entablature + pediment
    b.c(WHITE);
    b.boxab(v3(-1.05, 1.1, -1.0), v3(1.05, 1.22, 1.0));
    b.ct(0xc9603e, 0.7);
    gable_z(b, v3(0.0, 1.22, 0.0), 2.1, 2.1, 0.45);
    b.c(0x2a2a30);
    b.boxab(v3(0.6, 0.26, -0.2), v3(0.62, 0.8, 0.2));
    // dome of learning (observatory hint)
    b.c(0xc9b98f);
    b.dome(v3(-0.55, 1.4, 0.0), 0.28, 0.25, 10);
    banner(b, v3(1.15, 0.26, 0.95), 1.4, 0.35, 0.25);
}

fn temple(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    b.c(0xd6c9a8);
    b.boxab(v3(-1.35, 0.06, -1.35), v3(1.35, 0.3, 1.35));
    b.boxab(v3(-1.05, 0.3, -1.05), v3(1.05, 0.55, 1.05));
    b.boxab(v3(-0.8, 0.55, -0.8), v3(0.8, 0.8, 0.8));
    // stair
    b.c(0xc4b796);
    for i in 0..5 {
        let y = 0.06 + i as f32 * 0.15;
        b.boxab(v3(0.8 + (4 - i) as f32 * 0.12, y, -0.25), v3(1.4, y + 0.15, 0.25));
    }
    // shrine
    b.c(0xb5432c);
    for (x, z) in [(0.45, 0.45), (0.45, -0.45), (-0.45, 0.45), (-0.45, -0.45)] {
        b.cyl(v3(x, 0.8, z), 0.06, 0.6, 6);
    }
    b.c(0xe8dcc0);
    b.boxab(v3(-0.35, 0.8, -0.35), v3(0.35, 1.3, 0.35));
    b.ct(0x3a6a4a, 0.75);
    b.hip(v3(0.0, 1.4, 0.0), 1.25, 1.25, 0.2, 0.2, 0.45);
    b.c(0xe8dcc0);
    b.block(v3(0.0, 1.4, 0.0), v3(1.1, 0.06, 1.1));
    b.c(GOLD);
    b.cone(v3(0.0, 1.85, 0.0), 0.08, 0.35, 6);
    // braziers
    for z in [0.9f32, -0.9] {
        b.c(BRONZE);
        b.frustum(v3(1.15, 0.3, z), 0.05, 0.12, 0.3, 6);
        b.glow(FIRE, 0.9);
        b.cone(v3(1.15, 0.6, z), 0.09, 0.18, 5);
    }
}

fn granary(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    for (x, z, r, h) in [(-0.6, -0.6, 0.48, 1.3), (0.55, -0.55, 0.42, 1.1), (-0.55, 0.6, 0.42, 1.1)] {
        b.c(0xd8c49a);
        b.cyl(v3(x, 0.06, z), r, h, 10);
        b.c(0xb8a47a);
        b.cyl(v3(x, 0.06 + h * 0.5, z), r * 1.02, 0.06, 10);
        b.ct(ROOF, 0.75);
        b.cone(v3(x, 0.06 + h, z), r * 1.12, r * 0.9, 10);
    }
    house(b, v3(0.65, 0.06, 0.65), 0.75, 0.6, 0.45, WOOD_L, THATCH, 0.4);
    // sacks
    b.c(0xcab88a);
    for (x, z) in [(0.1, 0.1), (0.25, 0.0), (0.15, -0.1)] {
        b.ellipsoid(v3(x, 0.14, z), v3(0.1, 0.09, 0.08), 5);
    }
}

fn lumber_mill(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    house(b, v3(-0.3, 0.06, -0.3), 1.8, 1.1, 0.75, WOOD, WOOD_D, 0.65);
    // water wheel
    b.c(WOOD_D);
    b.wheel(v3(-0.3, 0.6, 0.38), 0.55, 0.12, 12);
    b.c(WOOD_L);
    for i in 0..8 {
        let a = i as f32 / 8.0 * TAU;
        b.bar(v3(-0.3, 0.6, 0.38), v3(-0.3 + a.cos() * 0.62, 0.6 + a.sin() * 0.62, 0.38), 0.03, 0.14);
    }
    // saw blade
    b.c(METAL);
    b.wheel(v3(0.85, 0.42, -0.35), 0.3, 0.02, 14);
    b.c(WOOD);
    b.boxab(v3(0.5, 0.06, -0.5), v3(1.25, 0.3, -0.2));
    // plank stacks
    b.c(WOOD_L);
    for i in 0..4 {
        b.boxab(v3(0.4, 0.06 + i as f32 * 0.06, 0.55), v3(1.3, 0.11 + i as f32 * 0.06, 1.1));
    }
}

fn foundry(b: &mut MeshBuilder) {
    plinth(b, 3.0, 0x6a625a);
    b.c(BRICK);
    b.boxab(v3(-1.2, 0.06, -1.0), v3(0.8, 0.95, 1.0));
    b.ct(0x4a4a4e, 0.55);
    b.gable(v3(-0.2, 0.95, 0.0), 2.1, 2.1, 0.45);
    // chimneys
    for (x, z, h) in [(-0.8, -0.55, 2.1), (-0.25, -0.55, 1.75)] {
        b.c(BRICK);
        b.cyl(v3(x, 0.95, z), 0.14, h - 0.95, 8);
        b.c(BLACK);
        b.cyl(v3(x, h, z), 0.16, 0.08, 8);
    }
    // furnace mouth glow
    b.c(0x3a3330);
    b.boxab(v3(0.8, 0.06, -0.4), v3(1.1, 0.7, 0.4));
    b.glow(FIRE, 1.0);
    b.boxab(v3(1.1, 0.12, -0.22), v3(1.12, 0.45, 0.22));
    windows_x(b, 0.8, -0.9, -0.5, 0.45, 2, 0.12, 0.22);
    // anvil + ingots
    b.c(IRON);
    b.boxab(v3(1.1, 0.06, 0.6), v3(1.35, 0.25, 0.85));
    b.c(0xc8a050);
    for i in 0..3 {
        b.boxab(v3(0.85, 0.06 + i as f32 * 0.05, -0.95), v3(1.2, 0.1 + i as f32 * 0.05, -0.75));
    }
}

// ----- military ------------------------------------------------------------------------

fn barracks(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    b.c(0x9c8a6a);
    b.boxab(v3(-1.3, 0.06, -1.3), v3(1.3, 0.08, 1.3));
    // long hall
    b.c(0xc8b48c);
    b.boxab(v3(-1.25, 0.08, -1.2), v3(-0.15, 0.85, 1.2));
    b.ct(ROOF, 0.8);
    gable_z(b, v3(-0.7, 0.85, 0.0), 2.55, 1.25, 0.55);
    b.c(WOOD_D);
    b.boxab(v3(-0.16, 0.08, -0.18), v3(-0.14, 0.55, 0.18));
    windows_x(b, -0.16, -1.1, 1.1, 0.4, 4, 0.12, 0.2);
    // yard: dummies and weapon rack
    for z in [-0.7f32, 0.0, 0.7] {
        b.c(WOOD);
        b.block(v3(0.75, 0.08, z), v3(0.06, 0.6, 0.06));
        b.bar(v3(0.75, 0.52, z - 0.18), v3(0.75, 0.52, z + 0.18), 0.05, 0.05);
        b.c(THATCH);
        b.ellipsoid(v3(0.75, 0.48, z), v3(0.1, 0.16, 0.1), 5);
        b.sphere(v3(0.75, 0.7, z), 0.07, 5);
    }
    b.c(WOOD_D);
    b.boxab(v3(1.2, 0.08, -0.5), v3(1.28, 0.5, 0.5));
    b.c(METAL);
    for i in 0..5 {
        b.bar(v3(1.18, 0.1, -0.4 + i as f32 * 0.2), v3(1.18, 0.75, -0.4 + i as f32 * 0.2), 0.015, 0.015);
    }
    fence(b, v3(-0.1, 0.08, 1.35), v3(1.35, 0.08, 1.35));
    fence(b, v3(-0.1, 0.08, -1.35), v3(1.35, 0.08, -1.35));
    banner(b, v3(-0.05, 0.08, 1.15), 1.5, 0.4, 0.28);
}

fn range(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    b.c(0x8fae58);
    b.boxab(v3(-1.35, 0.06, -1.35), v3(1.35, 0.08, 1.35));
    house(b, v3(-0.9, 0.08, -0.6), 0.85, 1.3, 0.6, WOOD_L, WOOD_D, 0.75);
    // targets
    for z in [-0.8f32, 0.0, 0.8] {
        b.c(WOOD_D);
        b.bar(v3(1.0, 0.08, z - 0.12), v3(1.05, 0.55, z), 0.04, 0.04);
        b.bar(v3(1.0, 0.08, z + 0.12), v3(1.05, 0.55, z), 0.04, 0.04);
        b.c(THATCH);
        b.wheel(v3(1.0, 0.5, z), 0.24, 0.08, 12);
        let ring = |b: &mut MeshBuilder, r: f32, hex: u32, dx: f32| {
            b.c(hex);
            b.rod(v3(0.95 - dx, 0.5, z), v3(0.96 - dx, 0.5, z), r, r, 12);
        };
        b.with(glam::Mat4::IDENTITY, |b| {
            ring(b, 0.2, WHITE, 0.0);
            ring(b, 0.14, RED, 0.005);
            ring(b, 0.07, WHITE, 0.01);
            ring(b, 0.03, RED, 0.015);
        });
    }
    // hay bales + arrow barrel
    b.c(THATCH);
    b.boxab(v3(0.0, 0.08, 0.9), v3(0.4, 0.3, 1.2));
    barrel(b, v3(-0.1, 0.08, 0.3));
    b.c(WHITE);
    for i in 0..4 {
        b.bar(v3(-0.1, 0.25, 0.3), v3(-0.12 + (i as f32 - 1.5) * 0.04, 0.45, 0.3), 0.01, 0.01);
    }
    banner(b, v3(-0.4, 0.08, -1.2), 1.3, 0.35, 0.25);
}

fn stable(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    b.c(0x9c8058);
    b.boxab(v3(-1.35, 0.06, -1.35), v3(1.35, 0.08, 1.35));
    // barn
    b.c(0x9a4a2c);
    b.boxab(v3(-1.25, 0.08, -1.2), v3(0.0, 0.9, 0.2));
    b.ct(ROOF, 0.75);
    gable_z(b, v3(-0.625, 0.9, -0.5), 1.5, 1.35, 0.6);
    b.c(WHITE);
    b.boxab(v3(0.0, 0.08, -0.85), v3(0.02, 0.6, -0.3));
    b.c(WOOD_D);
    b.boxab(v3(0.0, 0.1, -0.83), v3(0.025, 0.58, -0.32));
    // paddock with a horse
    fence(b, v3(-1.3, 0.08, 1.3), v3(1.3, 0.08, 1.3));
    fence(b, v3(1.3, 0.08, -1.3), v3(1.3, 0.08, 1.3));
    fence(b, v3(0.15, 0.08, 0.4), v3(1.3, 0.08, 0.4));
    b.with(t(0.6, 0.08, 0.85) * ry(0.4) * glam::Mat4::from_scale(Vec3::splat(0.85)), |b| {
        horse(b, HORSE, HORSE_D);
        saddle(b, 1.0);
    });
    b.c(THATCH);
    b.boxab(v3(0.3, 0.08, -1.2), v3(0.7, 0.32, -0.85));
    b.boxab(v3(0.4, 0.32, -1.15), v3(0.65, 0.5, -0.9));
    b.c(WOOD);
    b.boxab(v3(-0.9, 0.08, 0.6), v3(-0.3, 0.22, 0.8));
}

fn workshop(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE_D);
    b.c(0x8a7a62);
    b.boxab(v3(-1.35, 0.06, -1.35), v3(1.35, 0.08, 1.35));
    // open-sided workshop hall
    b.c(WOOD_D);
    for (x, z) in [(-1.2, -1.1), (-1.2, 0.3), (0.2, -1.1), (0.2, 0.3)] {
        b.block(v3(x, 0.08, z), v3(0.1, 0.95, 0.1));
    }
    b.c(WOOD);
    b.boxab(v3(-1.25, 0.08, -1.15), v3(-1.15, 0.9, 0.35));
    b.ct(WOOD_D, 0.7);
    b.gable(v3(-0.5, 1.0, -0.4), 1.6, 1.7, 0.5);
    // crane
    b.c(WOOD);
    b.bar(v3(0.75, 0.08, 0.75), v3(0.75, 1.6, 0.75), 0.1, 0.1);
    b.bar(v3(0.75, 1.5, 0.75), v3(0.1, 1.3, 0.75), 0.07, 0.07);
    b.bar(v3(0.75, 0.9, 0.75), v3(0.3, 1.33, 0.75), 0.05, 0.05);
    b.c(0x8a8070);
    b.bar(v3(0.15, 1.3, 0.75), v3(0.15, 0.7, 0.75), 0.012, 0.012);
    b.c(STONE_D);
    b.cube(v3(0.15, 0.62, 0.75), Vec3::splat(0.16));
    // giant gear
    b.c(IRON);
    b.wheel(v3(0.85, 0.5, -0.6), 0.38, 0.08, 12);
    for i in 0..10 {
        let a = i as f32 / 10.0 * TAU;
        b.cube(v3(0.85 + a.cos() * 0.42, 0.5 + a.sin() * 0.42, -0.6), v3(0.08, 0.08, 0.08));
    }
    // timber + wheel in progress
    b.c(WOOD_L);
    for i in 0..3 {
        b.rod(v3(-0.9, 0.14 + i as f32 * 0.1, 0.9), v3(0.3, 0.14 + i as f32 * 0.1, 0.9), 0.06, 0.06, 6);
    }
    b.c(WOOD_D);
    b.wheel(v3(-0.4, 0.3, -0.5), 0.24, 0.06, 10);
    pennant(b, v3(-1.2, 1.2, 0.3), 0.5, 0.3, 0.18);
}

fn dock(b: &mut MeshBuilder) {
    // deck over water (+X faces the water)
    b.c(WOOD_D);
    for x in [-1.2f32, -0.4, 0.4, 1.2] {
        for z in [-1.2f32, 0.0, 1.2] {
            b.cyl(v3(x, -1.2, z), 0.07, 1.5, 6);
        }
    }
    b.c(WOOD_L);
    b.boxab(v3(-1.45, 0.18, -1.45), v3(1.45, 0.3, 1.45));
    b.c(WOOD);
    for i in 0..10 {
        let x = -1.4 + i as f32 * 0.3;
        b.boxab(v3(x, 0.3, -1.45), v3(x + 0.02, 0.305, 1.45));
    }
    // warehouse on the landward side
    house(b, v3(-0.8, 0.3, -0.5), 1.1, 1.3, 0.7, 0xc8b48c, ROOF, 0.8);
    // crane over the water
    b.c(WOOD);
    b.bar(v3(0.7, 0.3, 0.8), v3(0.7, 1.7, 0.8), 0.09, 0.09);
    b.bar(v3(0.6, 1.6, 0.8), v3(1.55, 1.45, 0.8), 0.07, 0.07);
    b.c(0x8a8070);
    b.bar(v3(1.5, 1.45, 0.8), v3(1.5, 0.75, 0.8), 0.012, 0.012);
    crate_(b, v3(1.5, 0.6, 0.8), 0.18);
    // mooring posts + barrels
    b.c(WOOD_D);
    for z in [-1.3f32, -0.4, 0.4] {
        b.cyl(v3(1.35, 0.3, z), 0.06, 0.22, 6);
    }
    barrel(b, v3(0.2, 0.3, 1.1));
    barrel(b, v3(0.0, 0.3, 1.2));
    crate_(b, v3(0.3, 0.3, -1.1), 0.22);
    banner(b, v3(-1.35, 0.3, 1.3), 1.4, 0.4, 0.26);
}

fn tower(b: &mut MeshBuilder) {
    plinth(b, 2.0, STONE_D);
    b.c(STONE);
    b.loft(
        &[Vec2::new(-0.7, -0.7), Vec2::new(0.7, -0.7), Vec2::new(0.7, 0.7), Vec2::new(-0.7, 0.7)],
        &[Vec2::new(-0.55, -0.55), Vec2::new(0.55, -0.55), Vec2::new(0.55, 0.55), Vec2::new(-0.55, 0.55)],
        0.06,
        2.0,
    );
    b.c(STONE_D);
    b.boxab(v3(-0.68, 2.0, -0.68), v3(0.68, 2.12, 0.68));
    for i in 0..4 {
        let a = i as f32 * FRAC_PI_2;
        b.with(ry(a), |b| {
            for k in 0..3 {
                let z = -0.5 + k as f32 * 0.5;
                b.boxab(v3(0.5, 2.12, z - 0.1), v3(0.68, 2.32, z + 0.1));
            }
        });
    }
    // arrow slits + door
    b.c(BLACK);
    for y in [0.8f32, 1.45] {
        b.boxab(v3(0.62, y, -0.04), v3(0.64, y + 0.25, 0.04));
        b.boxab(v3(-0.04, y, 0.62), v3(0.04, y + 0.25, 0.64));
    }
    b.c(WOOD_D);
    b.boxab(v3(0.68, 0.06, -0.15), v3(0.71, 0.5, 0.15));
    // team roof on posts
    b.c(WOOD_D);
    for (x, z) in [(0.4, 0.4), (0.4, -0.4), (-0.4, 0.4), (-0.4, -0.4)] {
        b.block(v3(x, 2.12, z), v3(0.06, 0.4, 0.06));
    }
    b.ct(ROOF, 0.85);
    b.pyramid(v3(0.0, 2.5, 0.0), 1.2, 1.2, 0.55);
    pennant(b, v3(0.0, 3.0, 0.0), 0.5, 0.35, 0.2);
}

fn fort(b: &mut MeshBuilder) {
    plinth(b, 4.0, STONE_D);
    b.c(0xa89c86);
    b.boxab(v3(-1.9, 0.06, -1.9), v3(1.9, 0.08, 1.9));
    let r = 1.6;
    let corners = [v3(r, 0.06, r), v3(r, 0.06, -r), v3(-r, 0.06, -r), v3(-r, 0.06, r)];
    for i in 0..4 {
        let (a, c) = (corners[i], corners[(i + 1) % 4]);
        if i == 0 {
            // front wall with a gatehouse gap
            wall(b, a, v3(r, 0.06, 0.35), 0.8, 0.22, STONE);
            wall(b, v3(r, 0.06, -0.35), c, 0.8, 0.22, STONE);
        } else {
            wall(b, a, c, 0.8, 0.22, STONE);
        }
    }
    for c in corners {
        round_tower(b, c, 0.32, 1.15, STONE, Some((ROOF, 0.8)));
    }
    // gatehouse
    b.c(STONE_D);
    b.boxab(v3(r - 0.2, 0.06, -0.55), v3(r + 0.2, 1.1, -0.3));
    b.boxab(v3(r - 0.2, 0.06, 0.3), v3(r + 0.2, 1.1, 0.55));
    b.boxab(v3(r - 0.2, 0.75, -0.55), v3(r + 0.2, 1.1, 0.55));
    b.c(WOOD_D);
    b.boxab(v3(r - 0.05, 0.06, -0.3), v3(r + 0.02, 0.7, 0.3));
    // keep
    b.c(STONE);
    b.boxab(v3(-0.9, 0.08, -0.7), v3(0.3, 1.6, 0.7));
    b.c(STONE_D);
    b.boxab(v3(-0.95, 1.6, -0.75), v3(0.35, 1.7, 0.75));
    b.ct(ROOF, 0.85);
    b.hip(v3(-0.3, 1.7, 0.0), 1.2, 1.4, 0.3, 0.6, 0.5);
    windows_x(b, 0.3, -0.5, 0.5, 1.1, 3, 0.1, 0.2);
    banner(b, v3(-0.3, 2.1, 0.0), 0.9, 0.5, 0.32);
    banner(b, v3(r + 0.1, 1.1, -0.45), 0.6, 0.3, 0.2);
}

fn capitol(b: &mut MeshBuilder) {
    plinth(b, 3.0, STONE);
    b.c(STONE);
    b.boxab(v3(-1.4, 0.06, -1.4), v3(1.4, 0.18, 1.4));
    // stairs
    for i in 0..4 {
        let y = 0.18 + i as f32 * 0.07;
        b.boxab(v3(0.75 + (3 - i) as f32 * 0.1, y, -0.6), v3(1.35, y + 0.07, 0.6));
    }
    b.c(0xf0e8d8);
    b.boxab(v3(-1.2, 0.18, -1.2), v3(0.8, 1.0, 1.2));
    columns(b, 1.0, -0.55, 0.55, 4, 0.46, 0.62, 0.065, WHITE);
    b.c(WHITE);
    b.boxab(v3(0.75, 1.0, -0.7), v3(1.1, 1.12, 0.7));
    gable_z(b, v3(0.925, 1.12, 0.0), 1.4, 0.4, 0.3);
    windows_x(b, 0.8, -1.1, -0.65, 0.45, 2, 0.1, 0.3);
    windows_x(b, 0.8, 0.65, 1.1, 0.45, 2, 0.1, 0.3);
    // drum + dome
    b.c(0xf0e8d8);
    b.cyl(v3(-0.2, 1.0, 0.0), 0.62, 0.35, 14);
    b.ct(GOLD, 0.35);
    b.dome(v3(-0.2, 1.35, 0.0), 0.6, 0.55, 14);
    b.c(WHITE);
    b.cyl(v3(-0.2, 1.88, 0.0), 0.1, 0.18, 6);
    b.c(GOLD);
    b.sphere(v3(-0.2, 2.1, 0.0), 0.07, 6);
    banner(b, v3(1.25, 0.18, 1.2), 1.6, 0.4, 0.3);
    banner(b, v3(1.25, 0.18, -1.2), 1.6, 0.4, 0.3);
}

fn airfield(b: &mut MeshBuilder) {
    plinth(b, 4.0, 0x8a8678);
    b.c(0x6f7a5a);
    b.boxab(v3(-1.95, 0.04, -1.95), v3(1.95, 0.06, 1.95));
    // runway
    b.c(0x4a4a4c);
    b.boxab(v3(-1.95, 0.06, 0.4), v3(1.95, 0.08, 1.4));
    b.c(WHITE);
    for i in 0..6 {
        let x = -1.7 + i as f32 * 0.65;
        b.boxab(v3(x, 0.08, 0.87), v3(x + 0.32, 0.085, 0.93));
    }
    // hangar (half cylinder)
    b.ct(0x8a9098, 0.45);
    b.with(t(-0.7, 0.06, -0.85), |b| {
        let seg = 8;
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * PI;
            let a1 = (i + 1) as f32 / seg as f32 * PI;
            let p = |a: f32, x: f32| v3(x, a.sin() * 0.75, a.cos() * 0.75);
            b.face_out(&[p(a0, -0.9), p(a1, -0.9), p(a1, 0.9), p(a0, 0.9)], v3(0.0, 0.0, 0.0));
        }
        b.c(0x5a5f66);
        let pts: Vec<Vec3> = (0..=8)
            .map(|i| {
                let a = i as f32 / 8.0 * PI;
                v3(0.9, a.sin() * 0.75, a.cos() * 0.75)
            })
            .collect();
        b.face2(&pts);
        b.c(0x2a2c30);
        b.boxab(v3(0.9, 0.0, -0.45), v3(0.92, 0.5, 0.45));
    });
    // control tower
    b.c(CONCRETE);
    b.boxab(v3(1.2, 0.06, -1.6), v3(1.6, 1.4, -1.2));
    b.c(0x29455a);
    b.glow(0x9ad0ff, 0.25);
    b.boxab(v3(1.15, 1.4, -1.65), v3(1.65, 1.65, -1.15));
    b.c(CONCRETE);
    b.boxab(v3(1.12, 1.65, -1.68), v3(1.68, 1.72, -1.12));
    b.glow(RED, 1.0);
    b.sphere(v3(1.4, 1.85, -1.4), 0.05, 5);
    b.c(IRON);
    b.rod(v3(1.4, 1.72, -1.4), v3(1.4, 1.82, -1.4), 0.01, 0.01, 4);
    // windsock
    b.c(METAL);
    b.rod(v3(1.7, 0.06, 1.7), v3(1.7, 0.9, 1.7), 0.015, 0.015, 4);
    b.ct(0xff7a2a, 0.5);
    b.rod(v3(1.7, 0.85, 1.7), v3(1.4, 0.8, 1.7), 0.06, 0.03, 6);
}

fn factory(b: &mut MeshBuilder) {
    plinth(b, 4.0, 0x6a625a);
    b.c(0x8a8478);
    b.boxab(v3(-1.95, 0.04, -1.95), v3(1.95, 0.06, 1.95));
    // main hall with sawtooth roof
    b.c(BRICK);
    b.boxab(v3(-1.7, 0.06, -1.5), v3(0.9, 0.9, 1.0));
    for i in 0..4 {
        let x0 = -1.7 + i as f32 * 0.65;
        b.ct(0x5a5e66, 0.4);
        b.face_out(&[v3(x0, 0.9, -1.5), v3(x0 + 0.65, 0.9, -1.5), v3(x0 + 0.65, 1.3, -1.5)], v3(x0 + 0.4, 0.95, 0.0));
        b.face_out(&[v3(x0, 0.9, 1.0), v3(x0 + 0.65, 0.9, 1.0), v3(x0 + 0.65, 1.3, 1.0)], v3(x0 + 0.4, 0.95, 0.0));
        b.face_out(&[v3(x0, 0.9, -1.5), v3(x0 + 0.65, 1.3, -1.5), v3(x0 + 0.65, 1.3, 1.0), v3(x0, 0.9, 1.0)], v3(x0 + 0.4, 0.6, 0.0));
        b.glow(0xbfe0ff, 0.2);
        b.face_out(&[v3(x0 + 0.65, 0.9, -1.5), v3(x0 + 0.65, 1.3, -1.5), v3(x0 + 0.65, 1.3, 1.0), v3(x0 + 0.65, 0.9, 1.0)], v3(x0 + 0.2, 1.0, 0.0));
    }
    windows_x(b, 0.9, -1.4, 0.9, 0.35, 5, 0.18, 0.3);
    // smokestacks
    for (x, z, h) in [(1.3, -1.3, 2.6), (1.3, -0.6, 2.2), (1.3, 0.1, 1.8)] {
        b.c(BRICK);
        b.frustum(v3(x, 0.06, z), 0.2, 0.15, h, 10);
        b.c(WHITE);
        b.cyl(v3(x, h * 0.75, z), 0.168, 0.1, 10);
        b.c(BLACK);
        b.cyl(v3(x, h, z), 0.17, 0.08, 10);
    }
    // water tower with team band
    b.c(IRON);
    for (dx, dz) in [(0.2, 0.2), (0.2, -0.2), (-0.2, 0.2), (-0.2, -0.2)] {
        b.bar(v3(-1.2 + dx, 0.06, 1.5 + dz), v3(-1.2 + dx * 0.6, 1.2, 1.5 + dz * 0.6), 0.04, 0.04);
    }
    b.c(0x9aa0a6);
    b.cyl(v3(-1.2, 1.2, 1.5), 0.32, 0.45, 10);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(-1.2, 1.38, 1.5), 0.325, 0.1, 10);
    b.c(IRON);
    b.cone(v3(-1.2, 1.65, 1.5), 0.35, 0.18, 10);
    // crates
    crate_(b, v3(0.3, 0.06, 1.5), 0.3);
    crate_(b, v3(0.7, 0.06, 1.55), 0.3);
    crate_(b, v3(0.5, 0.36, 1.52), 0.26);
}

// ----- city center (grows with era) ---------------------------------------------------------

/// City Center for an era (0 = Founding … 7 = Digital).
pub fn city(b: &mut MeshBuilder, era: u8) {
    let tier = era.min(7);
    let pave = match tier {
        0 => 0x9c8058,
        1 => 0xc9ae80,
        2..=3 => 0xb8ac94,
        4..=5 => 0xbab2a2,
        _ => 0xa8a6a0,
    };
    plinth(b, 4.0, if tier == 0 { 0x8a6a44 } else { STONE_D });
    b.c(pave);
    b.boxab(v3(-1.92, 0.04, -1.92), v3(1.92, 0.07, 1.92));
    let g = 0.07;
    match tier {
        0 => {
            // palisade ring
            b.c(WOOD);
            for i in 0..36 {
                let a = i as f32 / 36.0 * TAU;
                if (a - 0.0).abs() < 0.25 || (a - TAU).abs() < 0.25 {
                    continue; // gate
                }
                b.cone(v3(a.cos() * 1.75, g, a.sin() * 1.75), 0.08, 0.6 + (i % 3) as f32 * 0.06, 5);
            }
            // longhouse
            b.c(WOOD);
            b.boxab(v3(-0.9, g, -0.45), v3(0.6, g + 0.45, 0.45));
            b.ct(THATCH, 0.65);
            b.gable(v3(-0.15, g + 0.45, 0.0), 1.7, 1.1, 0.6);
            hut(b, v3(-0.6, g, 1.05), 0.32, 0.35, WOOD_L, THATCH, 0.45);
            hut(b, v3(0.55, g, -1.05), 0.3, 0.33, WOOD_L, THATCH, 0.45);
            hut(b, v3(-0.9, g, -1.05), 0.28, 0.3, WOOD_L, THATCH, 0.45);
            // fire pit
            b.c(STONE_D);
            b.cyl(v3(1.0, g, 0.6), 0.2, 0.06, 8);
            b.glow(FIRE, 1.0);
            b.cone(v3(1.0, g + 0.04, 0.6), 0.14, 0.28, 5);
            banner(b, v3(1.0, g, -0.5), 1.6, 0.45, 0.32);
        }
        1 => {
            // mud-brick town with a stepped great house
            b.c(0xc39a64);
            for (a, c) in [
                ((-1.8, -1.8), (1.8, -1.8)),
                ((1.8, -1.8), (1.8, -0.4)),
                ((1.8, 0.4), (1.8, 1.8)),
                ((1.8, 1.8), (-1.8, 1.8)),
                ((-1.8, 1.8), (-1.8, -1.8)),
            ] {
                wall(b, v3(a.0, g, a.1), v3(c.0, g, c.1), 0.42, 0.16, 0xc39a64);
            }
            b.c(0xd4ad78);
            b.boxab(v3(-0.9, g, -0.8), v3(0.7, g + 0.5, 0.8));
            b.boxab(v3(-0.6, g + 0.5, -0.55), v3(0.4, g + 0.95, 0.55));
            b.ct(0xd4ad78, 0.6);
            b.boxab(v3(-0.4, g + 0.95, -0.35), v3(0.2, g + 1.25, 0.35));
            b.c(BLACK);
            b.boxab(v3(0.7, g, -0.15), v3(0.72, g + 0.35, 0.15));
            for (x, z) in [(1.1, 1.1), (1.15, -1.15), (-1.3, 1.2), (-1.3, -1.2)] {
                b.c(0xd8b483);
                b.block(v3(x, g, z), v3(0.5, 0.42, 0.45));
                b.ct(0xb88d58, 0.5);
                b.block(v3(x, g + 0.42, z), v3(0.54, 0.05, 0.49));
            }
            banner(b, v3(-0.1, g + 1.25, 0.0), 0.9, 0.45, 0.3);
        }
        2 | 3 => {
            let r = 1.75;
            let cs = [v3(r, g, r), v3(r, g, -r), v3(-r, g, -r), v3(-r, g, r)];
            wall(b, cs[0], v3(r, g, 0.45), 0.6, 0.18, STONE);
            wall(b, v3(r, g, -0.45), cs[1], 0.6, 0.18, STONE);
            for i in 1..4 {
                wall(b, cs[i], cs[(i + 1) % 4], 0.6, 0.18, STONE);
            }
            for c in cs {
                round_tower(b, c, 0.24, 0.9, STONE, if tier == 3 { Some((ROOF, 0.8)) } else { None });
            }
            if tier == 2 {
                // town hall
                house(b, v3(-0.2, g, 0.0), 1.5, 1.1, 0.75, 0xe0d4bc, ROOF, 0.8);
                windows_x(b, 0.55, -0.4, 0.4, 0.35, 3, 0.1, 0.2);
            } else {
                // stone keep
                b.c(STONE);
                b.boxab(v3(-0.75, g, -0.6), v3(0.45, g + 1.5, 0.6));
                b.c(STONE_D);
                b.boxab(v3(-0.8, g + 1.5, -0.65), v3(0.5, g + 1.6, 0.65));
                for i in 0..4 {
                    for k in 0..3 {
                        let (x, z) = match i {
                            0 => (0.42, -0.45 + k as f32 * 0.45),
                            1 => (-0.72, -0.45 + k as f32 * 0.45),
                            2 => (-0.5 + k as f32 * 0.45, 0.6),
                            _ => (-0.5 + k as f32 * 0.45, -0.6),
                        };
                        b.block(v3(x, g + 1.6, z), v3(0.12, 0.14, 0.12));
                    }
                }
                b.ct(ROOF, 0.85);
                b.pyramid(v3(-0.15, g + 1.6, 0.0), 0.8, 0.8, 0.6);
                windows_x(b, 0.45, -0.35, 0.35, 0.9, 2, 0.08, 0.22);
            }
            for (x, z) in [(1.05, 1.0), (1.05, -1.0), (-1.25, 1.15), (-1.25, -1.15)] {
                house(b, v3(x, g, z), 0.55, 0.45, 0.35, 0xe8dcc4, ROOF, 0.55);
            }
            banner(b, v3(-0.15, g + if tier == 3 { 2.2 } else { 1.35 }, 0.0), 0.8, 0.45, 0.3);
        }
        4 | 5 => {
            // bastioned walls (renaissance) or iron fence (steam)
            if tier == 4 {
                let r = 1.7;
                let cs = [v3(r, g, r), v3(r, g, -r), v3(-r, g, -r), v3(-r, g, r)];
                wall(b, cs[0], v3(r, g, 0.5), 0.45, 0.25, 0xc8bca4);
                wall(b, v3(r, g, -0.5), cs[1], 0.45, 0.25, 0xc8bca4);
                for i in 1..4 {
                    wall(b, cs[i], cs[(i + 1) % 4], 0.45, 0.25, 0xc8bca4);
                }
                b.c(0xc8bca4);
                for c in cs {
                    b.with(t(c.x, c.y, c.z) * ry(PI / 4.0), |b| b.pyramid(v3(0.0, 0.0, 0.0), 0.6, 0.6, 0.55));
                }
            } else {
                b.c(IRON);
                for i in 0..28 {
                    let a = i as f32 / 28.0 * TAU;
                    b.block(v3(a.cos() * 1.8, g, a.sin() * 1.8), v3(0.03, 0.35, 0.03));
                }
            }
            // town hall with clock tower
            let wallc = if tier == 4 { 0xeee4cc } else { BRICK };
            b.c(wallc);
            b.boxab(v3(-1.0, g, -0.75), v3(0.5, g + 0.9, 0.75));
            b.ct(if tier == 4 { 0x5a8a7a } else { 0x4a4e58 }, 0.6);
            b.hip(v3(-0.25, g + 0.9, 0.0), 1.6, 1.6, 0.9, 0.5, 0.35);
            windows_x(b, 0.5, -0.6, 0.6, 0.35, 4, 0.1, 0.25);
            b.c(wallc);
            b.boxab(v3(-0.45, g + 0.9, -0.25), v3(0.05, g + 1.9, 0.25));
            b.c(WHITE);
            b.rod(v3(0.05, g + 1.6, 0.0), v3(0.07, g + 1.6, 0.0), 0.16, 0.16, 12);
            b.c(BLACK);
            b.bar(v3(0.08, g + 1.6, 0.0), v3(0.08, g + 1.72, 0.0), 0.01, 0.02);
            b.ct(if tier == 4 { 0x5a8a7a } else { 0x4a4e58 }, 0.6);
            if tier == 4 {
                b.dome(v3(-0.2, g + 1.9, 0.0), 0.3, 0.35, 10);
            } else {
                b.pyramid(v3(-0.2, g + 1.9, 0.0), 0.55, 0.55, 0.5);
            }
            // houses (taller), chimneys in the steam era
            for (x, z) in [(1.05, 1.0), (1.05, -1.0), (-1.3, 1.25), (-1.3, -1.25), (0.0, 1.35), (0.0, -1.35)] {
                house(b, v3(x, g, z), 0.5, 0.42, 0.6, if tier == 4 { 0xf0e4c8 } else { 0xa85a3a }, if tier == 4 { ROOF } else { 0x4a4e58 }, 0.5);
                if tier == 5 {
                    b.c(BRICK);
                    b.block(v3(x - 0.12, g + 0.6, z + 0.1), v3(0.08, 0.35, 0.08));
                }
            }
            banner(b, v3(-0.2, g + 2.2, 0.0), 0.8, 0.45, 0.3);
        }
        _ => {
            // modern city: concrete blocks (machine) or glass towers (digital)
            let towers: &[(f32, f32, f32, f32)] = if tier == 6 {
                &[(-0.9, -0.9, 0.7, 1.6), (0.9, -1.0, 0.6, 1.2), (-1.0, 0.95, 0.6, 1.3), (1.0, 1.0, 0.65, 1.0)]
            } else {
                &[(-0.95, -0.95, 0.6, 2.6), (1.0, -1.0, 0.55, 2.0), (-1.0, 1.0, 0.55, 2.2), (1.05, 1.05, 0.5, 1.6)]
            };
            for &(x, z, w, h) in towers {
                if tier == 6 {
                    b.c(CONCRETE);
                    b.block(v3(x, g, z), v3(w, h, w));
                    let n = (h / 0.3) as i32;
                    for k in 0..n {
                        let y = g + 0.15 + k as f32 * 0.3;
                        windows_x(b, x + w * 0.5, z - w * 0.4, z + w * 0.4, y, 3, 0.1, 0.13);
                        windows_z(b, z + w * 0.5, x - w * 0.4, x + w * 0.4, y, 3, 0.1, 0.13);
                    }
                } else {
                    b.c(GLASS);
                    b.block(v3(x, g, z), v3(w, h, w));
                    b.ct(0xe8eef2, 0.35);
                    for k in 0..(h / 0.4) as i32 {
                        b.block(v3(x, g + 0.35 + k as f32 * 0.4, z), v3(w + 0.02, 0.04, w + 0.02));
                    }
                    b.c(METAL);
                    b.rod(v3(x, g + h, z), v3(x, g + h + 0.4, z), 0.02, 0.01, 4);
                }
            }
            // civic hall
            if tier == 6 {
                b.c(0xd8d2c4);
                b.boxab(v3(-0.55, g, -0.5), v3(0.55, g + 0.9, 0.5));
                columns(b, 0.6, -0.4, 0.4, 4, g, 0.8, 0.05, WHITE);
                b.c(0xd8d2c4);
                b.boxab(v3(-0.6, g + 0.88, -0.55), v3(0.7, g + 1.0, 0.55));
                b.c(IRON);
                b.rod(v3(0.0, g + 1.0, 0.0), v3(0.0, g + 2.0, 0.0), 0.03, 0.01, 4);
                b.glow(RED, 1.0);
                b.sphere(v3(0.0, g + 2.0, 0.0), 0.04, 4);
                banner(b, v3(0.75, g, 0.0), 1.4, 0.45, 0.3);
            } else {
                b.ct(0xdde6ec, 0.3);
                b.cyl(v3(0.0, g, 0.0), 0.55, 0.6, 12);
                b.c(GLASS);
                b.dome(v3(0.0, g + 0.6, 0.0), 0.55, 0.45, 12);
                b.ct(CLOTH, 1.0);
                b.cyl(v3(0.0, g + 0.3, 0.0), 0.56, 0.08, 12);
                b.c(METAL);
                b.rod(v3(0.0, g + 1.0, 0.0), v3(0.0, g + 3.1, 0.0), 0.05, 0.01, 6);
                b.glow(0x7fe8ff, 0.8);
                b.sphere(v3(0.0, g + 2.2, 0.0), 0.07, 6);
                banner(b, v3(0.8, g, 0.0), 1.4, 0.45, 0.3);
            }
        }
    }
}
