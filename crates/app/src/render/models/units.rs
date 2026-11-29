//! Unit models. Built facing +X, standing on y = 0 (ships: waterline at y = 0).

use super::parts::*;
use crate::render::mesh::{rx, rz, t, v3, MeshBuilder};
use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

pub fn build(key: &str, b: &mut MeshBuilder) -> bool {
    match key {
        "worker" => worker(b),
        "scholar" => scholar(b),
        "caravan" => caravan(b),
        "fishing_boat" => fishing_boat(b),
        "scout" => scout(b),
        "spy" => spy(b),
        "supply" => supply(b),
        "leader" => leader(b),
        "club" => club(b),
        "spear" => spearman(b),
        "sword" => swordsman(b),
        "bow" => archer(b),
        "crossbow" => crossbowman(b),
        "musket" => musketeer(b),
        "rifle" => rifleman(b),
        "mg" => machine_gunner(b),
        "rocket_inf" => rocket_inf(b),
        "cav_light" => cav_light(b),
        "cav_heavy" => cav_heavy(b),
        "cav_ranged" => cav_ranged(b),
        "chariot" => chariot(b),
        "elephant" => elephant(b),
        "ram" => ram(b),
        "catapult" => catapult(b),
        "trebuchet" => trebuchet(b),
        "cannon" => cannon(b),
        "artillery" => artillery(b),
        "rocket_artillery" => rocket_artillery(b),
        "aa_gun" => aa_gun(b),
        "armored_car" => armored_car(b),
        "tank" => tank(b),
        "galley" => galley(b),
        "frigate" => frigate(b),
        "ironclad" => ironclad(b),
        "destroyer" => destroyer(b),
        "battleship" => battleship(b),
        "submarine" => submarine(b),
        "fighter" => fighter(b),
        "jet" => jet(b),
        "bomber" => bomber(b),
        "helicopter" => helicopter(b),
        _ => return false,
    }
    true
}

// ----- civilians & support ----------------------------------------------------

fn worker(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Hold, tunic: CLOTH, team: 0.85, pants: 0x6f5a3c, ..Default::default() });
    straw_hat(b);
    // hammer over the shoulder
    let h = right_hand(Pose::Hold);
    b.c(WOOD);
    b.bar(h + v3(0.0, -0.05, 0.0), h + v3(-0.12, 0.3, 0.0), 0.03, 0.03);
    b.c(METAL_D);
    b.cube(h + v3(-0.13, 0.32, 0.0), v3(0.12, 0.07, 0.07));
    // tool bag
    b.c(LEATHER);
    b.cube(v3(-0.05, 0.4, -0.15), v3(0.08, 0.1, 0.05));
}

fn scholar(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Hold, tunic: 0xe9e2d0, team: 0.75, robe: true, ..Default::default() });
    cap(b, 0x2b2f3a, 0.0);
    // open book
    let h = right_hand(Pose::Hold) + v3(0.0, 0.02, -0.08);
    b.c(0x6b2f22);
    b.cube(h, v3(0.1, 0.02, 0.16));
    b.c(WHITE);
    b.cube(h + v3(0.0, 0.015, 0.0), v3(0.085, 0.015, 0.145));
    // scroll on the back
    b.c(CLOTH);
    b.rod(v3(-0.1, 0.45, -0.12), v3(-0.1, 0.45, 0.12), 0.035, 0.035, 6);
}

fn caravan(b: &mut MeshBuilder) {
    // pack camel with team-coloured bundles
    let coat = 0xc9a36a;
    b.c(coat);
    b.ellipsoid(v3(0.0, 0.62, 0.0), v3(0.36, 0.17, 0.14), 8);
    b.sphere(v3(-0.02, 0.8, 0.0), 0.13, 6);
    b.bar(v3(0.26, 0.62, 0.0), v3(0.4, 0.95, 0.0), 0.09, 0.1);
    b.bar(v3(0.38, 0.98, 0.0), v3(0.55, 0.9, 0.0), 0.08, 0.09);
    for (x, z) in [(0.22, 0.07), (0.22, -0.07), (-0.22, 0.07), (-0.22, -0.07)] {
        b.c(coat);
        b.bar(v3(x, 0.55, z), v3(x, 0.03, z), 0.055, 0.055);
    }
    b.ct(CLOTH, 0.9);
    b.boxab(v3(-0.2, 0.55, 0.13), v3(0.15, 0.78, 0.25));
    b.boxab(v3(-0.2, 0.55, -0.25), v3(0.15, 0.78, -0.13));
    b.c(0xb98546);
    b.rod(v3(-0.05, 0.86, -0.18), v3(-0.05, 0.86, 0.18), 0.06, 0.06, 6);
    // handler walking alongside
    b.with(t(0.35, 0.0, 0.32) * glam::Mat4::from_scale(Vec3::splat(0.85)), |b| {
        figure(b, &Fig { pose: Pose::Hold, tunic: CLOTH, team: 0.6, ..Default::default() });
        hood(b, 0xd8c8a0);
    });
}

fn fishing_boat(b: &mut MeshBuilder) {
    hull(b, 1.2, 0.5, 0.12, 0.14, HULL);
    deck(b, 1.2, 0.5, 0.1, WOOD_L);
    mast_sail(b, 0.08, 0.12, 0.85, 0.5, 1.0);
    // net and floats
    b.c(0x5e7a6a);
    b.boxab(v3(-0.5, 0.12, -0.18), v3(-0.25, 0.2, 0.18));
    b.c(0xe25b3c);
    b.sphere(v3(-0.55, 0.05, 0.25), 0.04, 5);
    b.sphere(v3(-0.6, 0.05, -0.2), 0.04, 5);
    // fisher
    b.with(t(-0.3, 0.1, 0.0) * glam::Mat4::from_scale(Vec3::splat(0.6)), |b| {
        figure(b, &Fig { pose: Pose::Hold, tunic: CLOTH, team: 0.7, ..Default::default() });
        straw_hat(b);
    });
}

fn scout(b: &mut MeshBuilder) {
    horse(b, HORSE_G, HORSE_D);
    saddle(b, 0.9);
    rider(b, &Fig { pose: Pose::Hold, tunic: LEATHER, team: 0.8, pants: 0x6f5a3c, ..Default::default() }, 0.68);
    b.with(t(0.0, 0.68 - 0.38, 0.0), |b| {
        cap(b, 0x3a5a3a, 0.0);
        b.c(0xe8c440);
        b.bar(HEAD + v3(-0.04, 0.06, 0.05), HEAD + v3(-0.2, 0.2, 0.08), 0.02, 0.05);
        // horn
        let h = right_hand(Pose::Hold);
        b.c(GOLD);
        b.rod(h, h + v3(0.12, 0.08, 0.0), 0.015, 0.04, 6);
    });
}

fn spy(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Down, tunic: 0x2d2f36, team: 0.25, pants: 0x202227, robe: true, ..Default::default() });
    // cloak + wide hat
    b.c(0x22242a);
    b.frustum(v3(-0.01, 0.35, 0.0), 0.2, 0.16, 0.32, 7);
    b.frustum(HEAD + v3(0.0, 0.03, 0.0), 0.16, 0.15, 0.015, 8);
    b.cyl(HEAD + v3(0.0, 0.03, 0.0), 0.085, 0.09, 7);
    b.ct(CLOTH, 1.0);
    b.frustum(HEAD + v3(0.0, 0.045, 0.0), 0.088, 0.088, 0.02, 7);
    // dagger
    b.c(METAL);
    b.bar(v3(0.06, 0.4, 0.2), v3(0.12, 0.3, 0.2), 0.01, 0.03);
}

fn supply(b: &mut MeshBuilder) {
    // covered wagon pulled by an ox
    b.c(WOOD);
    b.boxab(v3(-0.5, 0.25, -0.24), v3(0.15, 0.42, 0.24));
    wheels2(b, -0.38, 0.27, 0.2, WOOD_D);
    wheels2(b, 0.02, 0.27, 0.2, WOOD_D);
    b.ct(CLOTH, 0.85);
    b.with(t(-0.17, 0.42, 0.0), |b| {
        let pts: Vec<Vec2> = (0..=6)
            .map(|i| {
                let a = i as f32 / 6.0 * PI;
                Vec2::new(a.cos() * 0.25, a.sin() * 0.3)
            })
            .collect();
        for w in pts.windows(2) {
            b.face_out(
                &[v3(-0.33, w[0].y, w[0].x), v3(0.33, w[0].y, w[0].x), v3(0.33, w[1].y, w[1].x), v3(-0.33, w[1].y, w[1].x)],
                v3(0.0, 0.0, 0.0),
            );
        }
    });
    b.c(0xa0703c);
    b.rod(v3(0.22, 0.32, -0.12), v3(0.22, 0.32, 0.12), 0.09, 0.09, 7);
    b.cube(v3(0.22, 0.48, 0.0), v3(0.14, 0.14, 0.14));
    // ox
    b.with(t(0.62, 0.0, 0.0) * glam::Mat4::from_scale(Vec3::splat(0.75)), |b| {
        horse(b, 0x6e4a30, 0x2f2116);
        b.c(WHITE);
        b.cone(v3(0.45, 0.92, 0.06), 0.02, 0.1, 4);
        b.cone(v3(0.45, 0.92, -0.06), 0.02, 0.1, 4);
    });
    b.c(WOOD_D);
    b.bar(v3(0.15, 0.35, 0.0), v3(0.62, 0.45, 0.0), 0.04, 0.04);
}

fn leader(b: &mut MeshBuilder) {
    b.with(glam::Mat4::from_scale(Vec3::splat(1.12)), |b| {
        figure(b, &Fig { pose: Pose::Raise, tunic: 0xf0e2b0, team: 0.7, pants: 0x4a3a2a, ..Default::default() });
        crown(b);
        // cape
        b.ct(RED, 1.0);
        b.face2(&[v3(-0.08, 0.64, -0.14), v3(-0.08, 0.64, 0.14), v3(-0.18, 0.1, 0.2), v3(-0.18, 0.1, -0.2)]);
        b.c(GOLD);
        b.cube(v3(0.0, 0.64, 0.0), v3(0.17, 0.04, 0.3));
        // standard
        banner(b, right_hand(Pose::Raise) + v3(0.0, -0.5, 0.02), 1.15, 0.36, 0.26);
    });
}

// ----- infantry -----------------------------------------------------------------

fn club(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Raise, tunic: 0x8a6a48, team: 0.75, pants: 0x5d4630, skin: 0xd9a27a, ..Default::default() });
    // fur hat
    b.c(0x6b4a2e);
    b.sphere(HEAD + v3(-0.01, 0.05, 0.0), 0.095, 6);
    // club raised
    let h = right_hand(Pose::Raise);
    b.c(WOOD);
    b.rod(h + v3(-0.04, -0.06, 0.0), h + v3(0.08, 0.34, 0.0), 0.022, 0.06, 6);
    b.c(WOOD_D);
    b.sphere(h + v3(0.08, 0.34, 0.0), 0.06, 5);
    round_shield(b, 0.7, 0.11);
}

fn spearman(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Raise, tunic: CLOTH, team: 1.0, pants: 0x5a4a38, ..Default::default() });
    helmet(b, BRONZE);
    spear(b, 1.35);
    round_shield(b, 1.0, 0.16);
}

fn swordsman(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Hold, tunic: CLOTH, team: 1.0, pants: 0x4e4438, sleeves: Some(METAL_D), ..Default::default() });
    // mail shirt
    b.c(METAL_D);
    b.boxab(v3(-0.085, 0.36, -0.13), v3(0.085, 0.47, 0.13));
    helmet(b, METAL);
    crest(b, 0.6);
    sword(b);
    tower_shield(b, 1.0);
}

fn archer(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Aim, tunic: 0x6d8a4a, team: 0.9, pants: 0x5a4a38, ..Default::default() });
    hood(b, 0x5b6e3c);
    bow(b);
    quiver(b);
}

fn crossbowman(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Aim, tunic: CLOTH, team: 1.0, pants: 0x4a4038, ..Default::default() });
    // kettle hat
    b.c(METAL);
    b.frustum(HEAD + v3(0.0, 0.035, 0.0), 0.16, 0.14, 0.02, 8);
    b.dome(HEAD + v3(0.0, 0.05, 0.0), 0.09, 0.08, 8);
    // crossbow
    let r = right_hand(Pose::Aim) + v3(-0.1, 0.02, 0.0);
    b.c(WOOD);
    b.bar(r, r + v3(0.36, 0.0, -0.06), 0.04, 0.05);
    b.c(METAL_D);
    let f = r + v3(0.34, 0.01, -0.06);
    b.bar(f + v3(0.0, 0.0, -0.17), f + v3(-0.04, 0.0, 0.0), 0.02, 0.02);
    b.bar(f + v3(-0.04, 0.0, 0.0), f + v3(0.0, 0.0, 0.17), 0.02, 0.02);
    // pavise on the back
    b.ct(WOOD, 0.8);
    b.boxab(v3(-0.16, 0.28, -0.13), v3(-0.12, 0.72, 0.13));
}

fn musketeer(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Aim, tunic: CLOTH, team: 1.0, pants: WHITE, belt: WHITE, ..Default::default() });
    // cross belts
    b.c(WHITE);
    b.bar(v3(0.082, 0.64, 0.13), v3(0.082, 0.4, -0.12), 0.012, 0.04);
    b.bar(v3(0.082, 0.64, -0.13), v3(0.082, 0.4, 0.12), 0.012, 0.04);
    tricorne(b);
    long_gun(b, 0.85, WOOD, METAL_D, true);
}

fn rifleman(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Aim, tunic: KHAKI, team: 0.8, pants: 0x6b6450, ..Default::default() });
    brodie(b, OLIVE);
    // pack
    b.c(OLIVE_D);
    b.cube(v3(-0.12, 0.52, 0.0), v3(0.08, 0.18, 0.18));
    long_gun(b, 0.75, WOOD, IRON, true);
}

fn machine_gunner(b: &mut MeshBuilder) {
    // kneeling gunner behind a tripod gun
    b.with(t(-0.12, -0.17, 0.0), |b| {
        figure(b, &Fig { pose: Pose::Aim, tunic: OLIVE, team: 0.75, pants: OLIVE_D, ..Default::default() });
        modern_helmet(b, OLIVE_D);
    });
    b.c(IRON);
    for a in [0.0f32, 2.1, 4.2] {
        b.bar(v3(0.28, 0.3, 0.0), v3(0.28 + a.cos() * 0.2, 0.0, a.sin() * 0.2), 0.025, 0.025);
    }
    b.c(METAL_D);
    b.boxab(v3(0.12, 0.3, -0.05), v3(0.36, 0.4, 0.05));
    b.rod(v3(0.36, 0.35, 0.0), v3(0.7, 0.36, 0.0), 0.04, 0.035, 7);
    b.c(IRON);
    b.rod(v3(0.7, 0.36, 0.0), v3(0.78, 0.36, 0.0), 0.015, 0.015, 5);
    // ammo box
    b.c(OLIVE_D);
    b.cube(v3(0.2, 0.06, 0.2), v3(0.14, 0.1, 0.1));
}

fn rocket_inf(b: &mut MeshBuilder) {
    figure(b, &Fig { pose: Pose::Aim, tunic: 0x6a7448, team: 0.75, pants: OLIVE_D, ..Default::default() });
    modern_helmet(b, OLIVE);
    b.c(OLIVE_D);
    b.rod(v3(-0.32, 0.7, 0.12), v3(0.42, 0.72, 0.12), 0.05, 0.05, 8);
    b.c(IRON);
    b.rod(v3(0.42, 0.72, 0.12), v3(0.48, 0.72, 0.12), 0.06, 0.06, 8);
    b.c(OLIVE_D);
    b.cube(v3(-0.12, 0.5, 0.0), v3(0.08, 0.2, 0.18));
}

// ----- cavalry ----------------------------------------------------------------------

fn cav_light(b: &mut MeshBuilder) {
    horse(b, HORSE, HORSE_D);
    saddle(b, 1.0);
    rider(b, &Fig { pose: Pose::Hold, tunic: CLOTH, team: 1.0, pants: 0x5a4a38, ..Default::default() }, 0.68);
    b.with(t(0.0, 0.68 - 0.38, 0.0), |b| {
        helmet(b, METAL);
        // sabre raised
        let h = right_hand(Pose::Hold);
        b.c(METAL);
        b.bar(h, h + v3(0.05, 0.36, 0.02), 0.02, 0.05);
    });
}

fn cav_heavy(b: &mut MeshBuilder) {
    horse(b, HORSE_D, BLACK);
    barding(b, 1.0);
    rider(b, &Fig { pose: Pose::Hold, tunic: METAL, team: 0.0, pants: METAL_D, sleeves: Some(METAL), ..Default::default() }, 0.72);
    b.with(t(0.0, 0.72 - 0.38, 0.0), |b| {
        // tabard
        b.ct(CLOTH, 1.0);
        b.boxab(v3(0.07, 0.4, -0.1), v3(0.085, 0.64, 0.1));
        helmet(b, METAL);
        b.c(METAL);
        b.cyl(HEAD + v3(0.0, -0.06, 0.0), HEAD_R * 1.1, 0.14, 8);
        b.ct(RED, 0.5);
        b.cone(HEAD + v3(0.0, 0.1, 0.0), 0.04, 0.14, 5);
        // couched lance
        let h = right_hand(Pose::Hold);
        b.c(WOOD_L);
        b.rod(h + v3(-0.35, 0.02, 0.0), h + v3(0.75, 0.12, 0.0), 0.022, 0.012, 5);
        b.ct(CLOTH, 1.0);
        b.face2(&[h + v3(0.45, 0.1, 0.0), h + v3(0.6, 0.11, 0.0), h + v3(0.5, 0.0, 0.0)]);
    });
}

fn cav_ranged(b: &mut MeshBuilder) {
    horse(b, 0xa47548, HORSE_D);
    saddle(b, 1.0);
    rider(b, &Fig { pose: Pose::Aim, tunic: CLOTH, team: 1.0, pants: 0x5a4a38, ..Default::default() }, 0.68);
    b.with(t(0.0, 0.68 - 0.38, 0.0), |b| {
        cap(b, 0x6b4a2e, 0.0);
        bow(b);
        quiver(b);
    });
}

fn chariot(b: &mut MeshBuilder) {
    // car
    b.ct(WOOD, 0.6);
    b.boxab(v3(-0.45, 0.25, -0.24), v3(-0.1, 0.32, 0.24));
    b.ct(WOOD, 1.0);
    b.boxab(v3(-0.13, 0.32, -0.24), v3(-0.08, 0.55, 0.24));
    b.boxab(v3(-0.45, 0.32, -0.25), v3(-0.1, 0.45, -0.21));
    b.boxab(v3(-0.45, 0.32, 0.21), v3(-0.1, 0.45, 0.25));
    b.c(WOOD_D);
    for z in [0.29f32, -0.29] {
        b.wheel(v3(-0.28, 0.25, z), 0.25, 0.04, 10);
    }
    b.c(GOLD);
    for z in [0.32f32, -0.32] {
        b.rod(v3(-0.28, 0.25, z), v3(-0.28, 0.25, z * 1.25), 0.03, 0.01, 5);
    }
    b.c(WOOD_D);
    b.bar(v3(-0.1, 0.3, 0.0), v3(0.3, 0.42, 0.0), 0.04, 0.04);
    // two horses
    for z in [0.14f32, -0.14] {
        b.with(t(0.48, 0.0, z) * glam::Mat4::from_scale(Vec3::splat(0.82)), |b| horse(b, if z > 0.0 { HORSE } else { HORSE_G }, HORSE_D));
    }
    // driver/archer
    b.with(t(-0.28, 0.32, 0.0) * glam::Mat4::from_scale(Vec3::splat(0.85)), |b| {
        figure(b, &Fig { pose: Pose::Aim, tunic: CLOTH, team: 1.0, ..Default::default() });
        helmet(b, BRONZE);
        bow(b);
    });
}

fn elephant(b: &mut MeshBuilder) {
    let grey = 0x8c8a88;
    b.c(grey);
    b.ellipsoid(v3(0.0, 0.85, 0.0), v3(0.52, 0.38, 0.33), 9);
    for (x, z) in [(0.3, 0.17), (0.3, -0.17), (-0.3, 0.17), (-0.3, -0.17)] {
        b.cyl(v3(x, 0.0, z), 0.11, 0.62, 7);
    }
    b.sphere(v3(0.55, 1.05, 0.0), 0.24, 8);
    // ears
    b.c(0x7a7876);
    b.face2(&[v3(0.5, 1.2, 0.15), v3(0.42, 1.2, 0.38), v3(0.4, 0.85, 0.36), v3(0.5, 0.88, 0.17)]);
    b.face2(&[v3(0.5, 1.2, -0.15), v3(0.42, 1.2, -0.38), v3(0.4, 0.85, -0.36), v3(0.5, 0.88, -0.17)]);
    // trunk
    b.c(grey);
    b.rod(v3(0.72, 1.0, 0.0), v3(0.86, 0.6, 0.0), 0.08, 0.06, 6);
    b.rod(v3(0.86, 0.6, 0.0), v3(0.88, 0.25, 0.0), 0.06, 0.045, 6);
    b.c(WHITE);
    for z in [0.1f32, -0.1] {
        b.rod(v3(0.7, 0.85, z), v3(0.95, 0.75, z * 1.2), 0.03, 0.01, 5);
    }
    b.bar(v3(-0.5, 0.95, 0.0), v3(-0.62, 0.5, 0.0), 0.03, 0.03);
    // howdah
    b.ct(RED, 0.9);
    b.boxab(v3(-0.32, 1.1, -0.36), v3(0.3, 1.22, 0.36));
    b.c(WOOD);
    b.boxab(v3(-0.28, 1.2, -0.25), v3(0.22, 1.45, 0.25));
    b.ct(CLOTH, 1.0);
    b.hip(v3(-0.03, 1.62, 0.0), 0.56, 0.56, 0.0, 0.0, 0.26);
    b.c(WOOD_D);
    for (x, z) in [(0.2, 0.22), (0.2, -0.22), (-0.26, 0.22), (-0.26, -0.22)] {
        b.rod(v3(x, 1.45, z), v3(x, 1.62, z), 0.015, 0.015, 4);
    }
    b.with(t(-0.02, 1.2, 0.0) * glam::Mat4::from_scale(Vec3::splat(0.7)), |b| {
        b.with(t(0.0, -0.3, 0.0), |b| {
            figure(b, &Fig { pose: Pose::Raise, tunic: CLOTH, team: 1.0, ..Default::default() });
            spear(b, 1.0);
        });
    });
}

// ----- siege ---------------------------------------------------------------------------

fn ram(b: &mut MeshBuilder) {
    b.c(WOOD);
    b.boxab(v3(-0.55, 0.2, -0.3), v3(0.45, 0.28, 0.3));
    wheels4(b, 0.32, 0.33, 0.17, WOOD_D);
    // shed
    for (x, z) in [(0.4, 0.27), (0.4, -0.27), (-0.5, 0.27), (-0.5, -0.27)] {
        b.c(WOOD_D);
        b.bar(v3(x, 0.28, z), v3(x, 0.72, z), 0.05, 0.05);
    }
    b.ct(0x6e5a3e, 0.45);
    b.gable(v3(-0.05, 0.72, 0.0), 1.1, 0.7, 0.32);
    // ram log with iron head
    b.c(0x6a4524);
    b.rod(v3(-0.45, 0.5, 0.0), v3(0.72, 0.5, 0.0), 0.08, 0.08, 7);
    b.c(IRON);
    b.rod(v3(0.72, 0.5, 0.0), v3(0.84, 0.5, 0.0), 0.11, 0.07, 7);
    b.c(WOOD_D);
    b.bar(v3(0.0, 0.72, 0.0), v3(0.0, 0.5, 0.0), 0.02, 0.02);
    b.bar(v3(0.35, 0.72, 0.0), v3(0.35, 0.5, 0.0), 0.02, 0.02);
}

fn catapult(b: &mut MeshBuilder) {
    b.c(WOOD);
    b.boxab(v3(-0.5, 0.2, -0.28), v3(0.45, 0.28, -0.2));
    b.boxab(v3(-0.5, 0.2, 0.2), v3(0.45, 0.28, 0.28));
    b.boxab(v3(-0.5, 0.2, -0.28), v3(-0.4, 0.28, 0.28));
    b.boxab(v3(0.35, 0.2, -0.28), v3(0.45, 0.28, 0.28));
    wheels4(b, 0.32, 0.32, 0.18, WOOD_D);
    // uprights + crossbar
    b.c(WOOD_D);
    for z in [0.22f32, -0.22] {
        b.bar(v3(0.1, 0.28, z), v3(0.15, 0.7, z), 0.06, 0.06);
        b.bar(v3(-0.15, 0.28, z), v3(0.13, 0.66, z), 0.05, 0.05);
    }
    b.bar(v3(0.15, 0.7, -0.26), v3(0.15, 0.7, 0.26), 0.06, 0.06);
    // throwing arm (cocked back) with bucket
    b.c(WOOD);
    b.bar(v3(0.1, 0.32, 0.0), v3(-0.5, 0.48, 0.0), 0.06, 0.06);
    b.c(WOOD_D);
    b.frustum(v3(-0.52, 0.48, 0.0), 0.07, 0.11, 0.08, 7);
    b.c(STONE_D);
    b.sphere(v3(-0.52, 0.58, 0.0), 0.07, 6);
    // team rope
    b.ct(CLOTH, 1.0);
    b.rod(v3(0.15, 0.4, 0.0), v3(0.15, 0.4, 0.0) + v3(0.0, 0.0, 0.18), 0.04, 0.04, 6);
}

fn trebuchet(b: &mut MeshBuilder) {
    b.c(WOOD);
    b.boxab(v3(-0.6, 0.0, -0.32), v3(0.6, 0.1, -0.24));
    b.boxab(v3(-0.6, 0.0, 0.24), v3(0.6, 0.1, 0.32));
    b.boxab(v3(-0.6, 0.0, -0.32), v3(-0.5, 0.1, 0.32));
    b.boxab(v3(0.5, 0.0, -0.32), v3(0.6, 0.1, 0.32));
    // A-frames
    b.c(WOOD_D);
    for z in [0.28f32, -0.28] {
        b.bar(v3(-0.45, 0.1, z), v3(0.0, 1.25, z * 0.7), 0.07, 0.07);
        b.bar(v3(0.45, 0.1, z), v3(0.0, 1.25, z * 0.7), 0.07, 0.07);
    }
    b.rod(v3(0.0, 1.25, -0.24), v3(0.0, 1.25, 0.24), 0.04, 0.04, 6);
    // arm: short end with counterweight up front, long end trailing
    b.c(WOOD);
    b.bar(v3(0.42, 1.55, 0.0), v3(-1.0, 0.35, 0.0), 0.07, 0.07);
    b.ct(WOOD_D, 0.6);
    b.boxab(v3(0.26, 1.05, -0.17), v3(0.6, 1.45, 0.17));
    b.c(0x6f6352);
    b.bar(v3(-1.0, 0.35, 0.0), v3(-0.6, 0.12, 0.0), 0.015, 0.015);
    b.c(STONE_D);
    b.sphere(v3(-0.6, 0.15, 0.0), 0.08, 6);
    // pennant
    pennant(b, v3(0.0, 1.25, 0.0), 0.45, 0.3, 0.18);
}

fn cannon(b: &mut MeshBuilder) {
    b.c(WOOD);
    b.bar(v3(-0.5, 0.04, 0.0), v3(0.1, 0.28, 0.0), 0.16, 0.08);
    b.boxab(v3(0.0, 0.2, -0.15), v3(0.25, 0.32, 0.15));
    wheels2(b, 0.12, 0.25, 0.25, WOOD_D);
    b.c(IRON);
    b.wheel(v3(0.12, 0.25, 0.0), 0.04, 0.6, 6);
    b.c(BRONZE);
    b.rod(v3(-0.1, 0.36, 0.0), v3(0.62, 0.42, 0.0), 0.085, 0.06, 9);
    b.sphere(v3(-0.12, 0.36, 0.0), 0.08, 6);
    b.rod(v3(0.6, 0.42, 0.0), v3(0.66, 0.42, 0.0), 0.075, 0.075, 9);
    // team-coloured crate of powder
    b.ct(WOOD, 0.7);
    b.cube(v3(-0.45, 0.08, 0.22), v3(0.16, 0.16, 0.16));
}

fn artillery(b: &mut MeshBuilder) {
    b.c(OLIVE_D);
    b.bar(v3(-0.7, 0.04, 0.22), v3(0.05, 0.25, 0.08), 0.06, 0.06);
    b.bar(v3(-0.7, 0.04, -0.22), v3(0.05, 0.25, -0.08), 0.06, 0.06);
    wheels2(b, 0.05, 0.28, 0.23, BLACK);
    b.ct(OLIVE, 0.35);
    b.boxab(v3(0.05, 0.12, -0.3), v3(0.09, 0.6, 0.3));
    b.c(OLIVE);
    b.boxab(v3(-0.25, 0.25, -0.1), v3(0.15, 0.42, 0.1));
    b.c(OLIVE_D);
    b.rod(v3(-0.1, 0.38, 0.0), v3(0.95, 0.62, 0.0), 0.055, 0.04, 8);
    b.c(IRON);
    b.rod(v3(0.95, 0.62, 0.0), v3(1.03, 0.64, 0.0), 0.06, 0.06, 8);
}

fn truck_cab(b: &mut MeshBuilder, col: u32) {
    b.c(col);
    b.boxab(v3(0.35, 0.18, -0.24), v3(0.7, 0.62, 0.24));
    b.c(0x29455a);
    b.boxab(v3(0.6, 0.42, -0.2), v3(0.705, 0.58, 0.2));
    b.c(IRON);
    b.boxab(v3(-0.7, 0.14, -0.25), v3(0.7, 0.22, 0.25));
    b.c(BLACK);
    for x in [0.5f32, -0.2, -0.5] {
        for z in [0.25f32, -0.25] {
            b.wheel(v3(x, 0.15, z), 0.15, 0.09, 9);
        }
    }
}

fn rocket_artillery(b: &mut MeshBuilder) {
    truck_cab(b, OLIVE);
    b.ct(OLIVE, 0.3);
    b.boxab(v3(-0.7, 0.22, -0.26), v3(0.3, 0.32, 0.26));
    // launcher rack tilted up
    b.with(t(-0.2, 0.36, 0.0) * rz(0.42), |b| {
        b.c(OLIVE_D);
        b.boxab(v3(-0.4, 0.0, -0.24), v3(0.45, 0.2, 0.24));
        b.c(IRON);
        for i in 0..4 {
            for j in 0..2 {
                b.rod(
                    v3(0.45, 0.05 + j as f32 * 0.1, -0.18 + i as f32 * 0.12),
                    v3(0.47, 0.05 + j as f32 * 0.1, -0.18 + i as f32 * 0.12),
                    0.04,
                    0.04,
                    6,
                );
            }
        }
    });
}

fn aa_gun(b: &mut MeshBuilder) {
    // cruciform platform
    b.c(OLIVE_D);
    b.boxab(v3(-0.55, 0.05, -0.08), v3(0.55, 0.13, 0.08));
    b.boxab(v3(-0.08, 0.05, -0.55), v3(0.08, 0.13, 0.55));
    for (x, z) in [(0.55, 0.0), (-0.55, 0.0), (0.0, 0.55), (0.0, -0.55)] {
        b.c(IRON);
        b.cyl(v3(x, 0.0, z), 0.07, 0.06, 6);
    }
    b.ct(OLIVE, 0.3);
    b.cyl(v3(0.0, 0.13, 0.0), 0.25, 0.18, 8);
    b.c(OLIVE);
    b.boxab(v3(-0.15, 0.3, -0.18), v3(0.15, 0.5, 0.18));
    // twin barrels pointing up-forward
    b.c(IRON);
    for z in [0.08f32, -0.08] {
        b.rod(v3(0.0, 0.42, z), v3(0.5, 1.15, z), 0.03, 0.025, 6);
    }
    b.c(OLIVE_D);
    b.boxab(v3(-0.2, 0.3, 0.2), v3(-0.05, 0.55, 0.24));
}

fn armored_car(b: &mut MeshBuilder) {
    b.ct(OLIVE, 0.25);
    b.loft(
        &[Vec2::new(-0.55, -0.24), Vec2::new(0.55, -0.24), Vec2::new(0.62, 0.0), Vec2::new(0.55, 0.24), Vec2::new(-0.55, 0.24)],
        &[Vec2::new(-0.5, -0.2), Vec2::new(0.4, -0.2), Vec2::new(0.48, 0.0), Vec2::new(0.4, 0.2), Vec2::new(-0.5, 0.2)],
        0.16,
        0.48,
    );
    b.c(BLACK);
    for x in [0.35f32, -0.35] {
        for z in [0.25f32, -0.25] {
            b.wheel(v3(x, 0.17, z), 0.17, 0.1, 9);
        }
    }
    b.ct(OLIVE, 0.6);
    b.frustum(v3(-0.05, 0.48, 0.0), 0.18, 0.15, 0.14, 8);
    b.c(IRON);
    b.rod(v3(0.08, 0.56, 0.0), v3(0.45, 0.56, 0.0), 0.025, 0.025, 5);
    b.c(0x29455a);
    b.boxab(v3(0.4, 0.36, -0.12), v3(0.46, 0.42, 0.12));
}

fn tank(b: &mut MeshBuilder) {
    track(b, 0.27, 1.25, 0.26, 0.16);
    track(b, -0.27, 1.25, 0.26, 0.16);
    b.ct(OLIVE, 0.2);
    b.loft(
        &[Vec2::new(-0.6, -0.25), Vec2::new(0.58, -0.25), Vec2::new(0.66, 0.0), Vec2::new(0.58, 0.25), Vec2::new(-0.6, 0.25)],
        &[Vec2::new(-0.56, -0.22), Vec2::new(0.4, -0.22), Vec2::new(0.48, 0.0), Vec2::new(0.4, 0.22), Vec2::new(-0.56, 0.22)],
        0.18,
        0.42,
    );
    // turret
    b.ct(OLIVE, 0.55);
    b.loft(
        &[Vec2::new(-0.32, -0.2), Vec2::new(0.12, -0.2), Vec2::new(0.22, -0.1), Vec2::new(0.22, 0.1), Vec2::new(0.12, 0.2), Vec2::new(-0.32, 0.2)],
        &[
            Vec2::new(-0.3, -0.16),
            Vec2::new(0.08, -0.16),
            Vec2::new(0.16, -0.08),
            Vec2::new(0.16, 0.08),
            Vec2::new(0.08, 0.16),
            Vec2::new(-0.3, 0.16),
        ],
        0.42,
        0.6,
    );
    b.c(OLIVE_D);
    b.rod(v3(0.2, 0.51, 0.0), v3(1.0, 0.53, 0.0), 0.04, 0.035, 7);
    b.rod(v3(0.88, 0.53, 0.0), v3(0.98, 0.53, 0.0), 0.055, 0.055, 7);
    b.c(IRON);
    b.cyl(v3(-0.12, 0.6, 0.08), 0.06, 0.04, 6);
    b.c(WHITE);
    b.boxab(v3(-0.1, 0.48, 0.161), v3(0.02, 0.54, 0.166));
}

// ----- ships ------------------------------------------------------------------------------

fn galley(b: &mut MeshBuilder) {
    hull(b, 2.0, 0.55, 0.15, 0.2, HULL);
    deck(b, 2.0, 0.55, 0.17, WOOD_L);
    // ram prow and raised stern
    b.c(BRONZE);
    b.rod(v3(0.95, 0.02, 0.0), v3(1.15, 0.02, 0.0), 0.06, 0.01, 5);
    b.c(HULL);
    b.bar(v3(-0.95, 0.15, 0.0), v3(-1.08, 0.5, 0.0), 0.12, 0.12);
    // oars
    b.c(WOOD_L);
    for i in 0..6 {
        let x = -0.55 + i as f32 * 0.22;
        for s in [1.0f32, -1.0] {
            b.bar(v3(x, 0.15, 0.25 * s), v3(x - 0.08, -0.05, 0.62 * s), 0.025, 0.025);
        }
    }
    // shields along the rail
    for i in 0..6 {
        let x = -0.6 + i as f32 * 0.24;
        for s in [1.0f32, -1.0] {
            b.ct(WOOD, 1.0);
            b.rod(v3(x, 0.24, 0.27 * s), v3(x, 0.24, 0.29 * s), 0.07, 0.07, 6);
        }
    }
    mast_sail(b, 0.05, 0.19, 1.05, 0.75, 1.0);
}

fn frigate(b: &mut MeshBuilder) {
    hull(b, 2.2, 0.7, 0.2, 0.32, 0x5f3a1c);
    b.c(0x2a2420);
    b.boxab(v3(-0.8, 0.12, -0.33), v3(0.7, 0.2, 0.33));
    deck(b, 2.2, 0.7, 0.3, WOOD_L);
    // gun ports
    b.c(BLACK);
    for i in 0..6 {
        let x = -0.7 + i as f32 * 0.25;
        b.cube(v3(x, 0.17, 0.0), v3(0.07, 0.06, 0.7));
    }
    // stern castle
    b.c(0x5f3a1c);
    b.boxab(v3(-1.05, 0.3, -0.25), v3(-0.6, 0.5, 0.25));
    b.c(GOLD);
    b.boxab(v3(-1.07, 0.42, -0.25), v3(-1.05, 0.48, 0.25));
    // bowsprit
    b.c(WOOD_D);
    b.rod(v3(0.95, 0.35, 0.0), v3(1.45, 0.62, 0.0), 0.025, 0.015, 5);
    // three masts
    mast_sail(b, 0.55, 0.3, 1.2, 0.6, 0.0);
    mast_sail(b, 0.0, 0.3, 1.55, 0.75, 0.0);
    mast_sail(b, -0.5, 0.3, 1.2, 0.6, 0.0);
    // team topsails
    for (x, h, w) in [(0.55f32, 1.2f32, 0.6f32), (0.0, 1.55, 0.75), (-0.5, 1.2, 0.6)] {
        b.ct(CLOTH, 1.0);
        let top = 0.3 + h * 1.0;
        b.face2(&[v3(x + 0.03, top, -w * 0.3), v3(x + 0.03, top, w * 0.3), v3(x + 0.05, top - 0.22, w * 0.38), v3(x + 0.05, top - 0.22, -w * 0.38)]);
        b.c(WOOD_D);
        b.rod(v3(x, 0.3 + h, 0.0), v3(x, 0.3 + h + 0.05, 0.0), 0.012, 0.01, 4);
    }
}

fn ironclad(b: &mut MeshBuilder) {
    hull(b, 2.0, 0.72, 0.22, 0.12, IRON);
    deck(b, 2.0, 0.72, 0.1, 0x5a4a3a);
    // sloped casemate
    b.c(0x4a4f56);
    b.loft(
        &[Vec2::new(-0.55, -0.28), Vec2::new(0.45, -0.28), Vec2::new(0.45, 0.28), Vec2::new(-0.55, 0.28)],
        &[Vec2::new(-0.42, -0.16), Vec2::new(0.32, -0.16), Vec2::new(0.32, 0.16), Vec2::new(-0.42, 0.16)],
        0.12,
        0.4,
    );
    b.c(BLACK);
    for i in 0..3 {
        let x = -0.35 + i as f32 * 0.3;
        b.cube(v3(x, 0.24, 0.0), v3(0.07, 0.06, 0.5));
    }
    // funnel with team band
    b.c(BLACK);
    b.cyl(v3(-0.05, 0.4, 0.0), 0.085, 0.45, 8);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(-0.05, 0.7, 0.0), 0.088, 0.07, 8);
    b.c(IRON);
    b.rod(v3(0.4, 0.28, 0.0), v3(0.62, 0.28, 0.0), 0.04, 0.035, 6);
    pennant(b, v3(-0.6, 0.4, 0.0), 0.5, 0.25, 0.14);
}

fn gun_turret(b: &mut MeshBuilder, c: Vec3, r: f32, barrels: u32, len: f32, col: u32, facing: f32) {
    b.c(col);
    b.frustum(c, r, r * 0.85, r * 0.6, 8);
    b.c(NAVY_D);
    for i in 0..barrels {
        let z = (i as f32 - (barrels - 1) as f32 * 0.5) * r * 0.45;
        b.rod(c + v3(r * 0.5 * facing, r * 0.32, z), c + v3((r * 0.5 + len) * facing, r * 0.38, z), r * 0.14, r * 0.12, 6);
    }
}

fn destroyer(b: &mut MeshBuilder) {
    hull(b, 2.1, 0.5, 0.2, 0.22, NAVY);
    deck(b, 2.1, 0.5, 0.2, 0x8a7d6a);
    b.c(NAVY);
    b.boxab(v3(-0.25, 0.22, -0.15), v3(0.4, 0.42, 0.15));
    b.boxab(v3(0.1, 0.42, -0.11), v3(0.36, 0.6, 0.11));
    b.c(0x29455a);
    b.boxab(v3(0.355, 0.5, -0.1), v3(0.365, 0.56, 0.1));
    b.c(NAVY_D);
    b.rod(v3(0.2, 0.6, 0.0), v3(0.2, 0.95, 0.0), 0.015, 0.01, 4);
    b.cyl(v3(-0.1, 0.42, 0.0), 0.07, 0.25, 8);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(-0.1, 0.6, 0.0), 0.072, 0.05, 8);
    gun_turret(b, v3(0.65, 0.22, 0.0), 0.12, 1, 0.28, NAVY, 1.0);
    gun_turret(b, v3(-0.6, 0.22, 0.0), 0.12, 1, 0.28, NAVY, -1.0);
}

fn battleship(b: &mut MeshBuilder) {
    hull(b, 2.8, 0.85, 0.28, 0.3, NAVY);
    deck(b, 2.8, 0.85, 0.3, 0x8a7d6a);
    // superstructure
    b.c(NAVY);
    b.boxab(v3(-0.45, 0.3, -0.25), v3(0.35, 0.55, 0.25));
    b.boxab(v3(-0.05, 0.55, -0.18), v3(0.3, 0.85, 0.18));
    b.boxab(v3(0.05, 0.85, -0.12), v3(0.25, 1.05, 0.12));
    b.c(NAVY_D);
    b.rod(v3(0.15, 1.05, 0.0), v3(0.15, 1.45, 0.0), 0.02, 0.012, 4);
    b.cyl(v3(-0.25, 0.55, 0.0), 0.1, 0.35, 8);
    b.ct(CLOTH, 1.0);
    b.cyl(v3(-0.25, 0.8, 0.0), 0.102, 0.06, 8);
    gun_turret(b, v3(0.75, 0.3, 0.0), 0.2, 3, 0.42, NAVY, 1.0);
    gun_turret(b, v3(0.48, 0.42, 0.0), 0.18, 3, 0.38, NAVY, 1.0);
    b.c(NAVY);
    b.cyl(v3(0.48, 0.3, 0.0), 0.15, 0.12, 8);
    gun_turret(b, v3(-0.85, 0.3, 0.0), 0.2, 3, 0.42, NAVY, -1.0);
}

fn submarine(b: &mut MeshBuilder) {
    b.c(0x3a434c);
    b.ellipsoid(v3(0.0, 0.0, 0.0), v3(1.0, 0.16, 0.17), 10);
    b.boxab(v3(-0.15, 0.1, -0.06), v3(0.2, 0.42, 0.06));
    b.ct(CLOTH, 0.8);
    b.boxab(v3(-0.151, 0.32, -0.061), v3(0.201, 0.37, 0.061));
    b.c(0x3a434c);
    b.bar(v3(0.05, 0.3, -0.18), v3(0.05, 0.3, 0.18), 0.08, 0.02);
    b.c(IRON);
    b.rod(v3(0.1, 0.42, 0.0), v3(0.1, 0.62, 0.0), 0.012, 0.012, 4);
    b.bar(v3(-0.95, 0.0, -0.2), v3(-0.95, 0.0, 0.2), 0.08, 0.02);
    b.bar(v3(-0.95, -0.15, 0.0), v3(-0.95, 0.18, 0.0), 0.08, 0.02);
}

// ----- aircraft (model origin is the aircraft centre) ---------------------------------------

fn fighter(b: &mut MeshBuilder) {
    let body = 0x6f7f5a;
    b.ct(body, 0.25);
    b.rod(v3(-0.55, 0.0, 0.0), v3(0.35, 0.0, 0.0), 0.07, 0.1, 8);
    b.rod(v3(0.35, 0.0, 0.0), v3(0.48, 0.0, 0.0), 0.1, 0.07, 8);
    wings(b, 0.12, -0.03, 1.15, 0.24, body);
    b.ct(body, 1.0);
    b.boxab(v3(0.0, -0.045, 0.45), v3(0.24, -0.01, 0.575));
    b.boxab(v3(0.0, -0.045, -0.575), v3(0.24, -0.01, -0.45));
    b.c(body);
    b.boxab(v3(-0.58, -0.01, -0.22), v3(-0.45, 0.01, 0.22));
    b.face2(&[v3(-0.58, 0.0, 0.0), v3(-0.42, 0.0, 0.0), v3(-0.55, 0.2, 0.0)]);
    b.c(0x29455a);
    b.ellipsoid(v3(0.05, 0.08, 0.0), v3(0.12, 0.06, 0.05), 6);
    b.c(IRON);
    b.boxab(v3(0.49, -0.24, -0.02), v3(0.51, 0.24, 0.02));
    b.boxab(v3(0.49, -0.02, -0.24), v3(0.51, 0.02, 0.24));
}

fn jet(b: &mut MeshBuilder) {
    let body = 0x9aa3aa;
    b.c(body);
    b.rod(v3(-0.6, 0.0, 0.0), v3(0.35, 0.0, 0.0), 0.085, 0.08, 8);
    b.rod(v3(0.35, 0.0, 0.0), v3(0.72, 0.0, 0.0), 0.08, 0.005, 8);
    // delta wings
    b.ct(body, 0.4);
    b.face2(&[v3(0.25, -0.02, 0.0), v3(-0.5, -0.02, 0.62), v3(-0.55, -0.02, 0.0)]);
    b.face2(&[v3(0.25, -0.02, 0.0), v3(-0.5, -0.02, -0.62), v3(-0.55, -0.02, 0.0)]);
    b.ct(body, 1.0);
    b.face2(&[v3(-0.3, 0.0, 0.0), v3(-0.6, 0.0, 0.0), v3(-0.62, 0.3, 0.0), v3(-0.5, 0.3, 0.0)]);
    b.c(0x29455a);
    b.ellipsoid(v3(0.3, 0.07, 0.0), v3(0.15, 0.055, 0.05), 6);
    b.c(IRON);
    b.rod(v3(-0.66, 0.0, 0.0), v3(-0.6, 0.0, 0.0), 0.06, 0.075, 8);
}

fn bomber(b: &mut MeshBuilder) {
    let body = 0x7d8c74;
    b.ct(body, 0.2);
    b.rod(v3(-0.9, 0.0, 0.0), v3(0.6, 0.0, 0.0), 0.08, 0.13, 8);
    b.rod(v3(0.6, 0.0, 0.0), v3(0.78, 0.0, 0.0), 0.13, 0.06, 8);
    wings(b, 0.1, 0.02, 2.0, 0.32, body);
    b.ct(body, 1.0);
    b.boxab(v3(-0.06, 0.035, 0.75), v3(0.26, 0.045, 0.95));
    b.boxab(v3(-0.06, 0.035, -0.95), v3(0.26, 0.045, -0.75));
    b.c(body);
    b.boxab(v3(-0.92, -0.01, -0.35), v3(-0.72, 0.01, 0.35));
    b.face2(&[v3(-0.92, 0.0, 0.0), v3(-0.66, 0.0, 0.0), v3(-0.88, 0.32, 0.0)]);
    // four engines
    for z in [0.35f32, 0.7, -0.35, -0.7] {
        b.c(body);
        b.rod(v3(0.0, -0.02, z), v3(0.32, -0.02, z), 0.06, 0.055, 7);
        b.c(IRON);
        b.rod(v3(0.32, -0.02, z), v3(0.36, -0.02, z), 0.03, 0.02, 6);
        b.c(0x4a4e54);
        b.rod(v3(0.355, -0.02, z), v3(0.365, -0.02, z), 0.12, 0.12, 10);
    }
    b.c(0x29455a);
    b.ellipsoid(v3(0.6, 0.06, 0.0), v3(0.15, 0.07, 0.07), 6);
}

fn helicopter(b: &mut MeshBuilder) {
    let body = 0x5f6c3a;
    b.ct(body, 0.3);
    b.ellipsoid(v3(0.1, 0.0, 0.0), v3(0.38, 0.2, 0.18), 8);
    b.c(body);
    b.bar(v3(-0.2, 0.05, 0.0), v3(-0.95, 0.12, 0.0), 0.08, 0.08);
    b.face2(&[v3(-0.85, 0.12, 0.0), v3(-1.0, 0.12, 0.0), v3(-1.02, 0.35, 0.0), v3(-0.92, 0.35, 0.0)]);
    b.c(0x29455a);
    b.ellipsoid(v3(0.3, 0.05, 0.0), v3(0.18, 0.13, 0.14), 6);
    b.c(IRON);
    for z in [0.16f32, -0.16] {
        b.bar(v3(-0.25, -0.28, z), v3(0.35, -0.28, z), 0.03, 0.03);
        b.bar(v3(0.15, -0.28, z), v3(0.1, -0.14, z * 0.8), 0.02, 0.02);
        b.bar(v3(-0.15, -0.28, z), v3(-0.1, -0.14, z * 0.8), 0.02, 0.02);
    }
    b.cyl(v3(0.05, 0.18, 0.0), 0.04, 0.12, 6);
    // main rotor (two crossed blades) and tail rotor
    b.c(BLACK);
    for a in [0.4f32, 0.4 + FRAC_PI_2] {
        b.with(t(0.05, 0.3, 0.0) * glam::Mat4::from_rotation_y(a), |b| {
            b.boxab(v3(-0.85, 0.0, -0.035), v3(0.85, 0.015, 0.035));
        });
    }
    b.with(t(-0.98, 0.25, 0.05) * rx(FRAC_PI_2), |b| {
        b.boxab(v3(-0.03, -0.18, -0.005), v3(0.03, 0.18, 0.005));
    });
    // stub wings with rockets
    b.c(body);
    b.boxab(v3(0.0, -0.06, -0.32), v3(0.12, -0.03, 0.32));
    b.c(IRON);
    for z in [0.28f32, -0.28] {
        b.rod(v3(-0.05, -0.09, z), v3(0.2, -0.09, z), 0.035, 0.035, 6);
    }
}
