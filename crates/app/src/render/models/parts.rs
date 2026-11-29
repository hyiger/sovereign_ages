//! Reusable model parts: palette, humanoid figures, horses, hulls, wheels.
//!
//! Model conventions: +X is the front, +Y is up, the right-hand side is +Z.
//! Infantry stand ~0.9 units tall, riders on horseback ~1.2.

use crate::render::mesh::{ry, t, v3, MeshBuilder};
use glam::{Vec2, Vec3};

pub const SKIN: u32 = 0xe3b48b;
pub const WOOD: u32 = 0x8b5a2b;
pub const WOOD_D: u32 = 0x5a381b;
pub const WOOD_L: u32 = 0xc0925a;
pub const METAL: u32 = 0xb4bcc6;
pub const METAL_D: u32 = 0x5a616b;
pub const IRON: u32 = 0x34383e;
pub const BRONZE: u32 = 0xb98c3c;
pub const GOLD: u32 = 0xf0c23a;
pub const LEATHER: u32 = 0x7a4c27;
pub const CLOTH: u32 = 0xe4dac2;
pub const CLOTH_D: u32 = 0x8f846d;
pub const STONE: u32 = 0xcfc6b3;
pub const STONE_D: u32 = 0x928a7b;
pub const BRICK: u32 = 0xb0603f;
pub const THATCH: u32 = 0xd2ab5d;
pub const ROOF: u32 = 0xb2472c;
pub const OLIVE: u32 = 0x5f6c3a;
pub const OLIVE_D: u32 = 0x434d29;
pub const KHAKI: u32 = 0xae9f6b;
pub const NAVY: u32 = 0x828d97;
pub const NAVY_D: u32 = 0x5a646d;
pub const HULL: u32 = 0x7a4a22;
pub const BLACK: u32 = 0x25272b;
pub const WHITE: u32 = 0xf2eee6;
pub const HORSE: u32 = 0x8a5a36;
pub const HORSE_D: u32 = 0x3b281a;
pub const HORSE_G: u32 = 0xc5bdb0;
pub const GLASS: u32 = 0x86c3e3;
pub const CONCRETE: u32 = 0xc2beb4;
pub const RED: u32 = 0xc8382c;
pub const FIRE: u32 = 0xffa23a;

/// Arm poses for `figure`.
#[derive(Clone, Copy, PartialEq)]
pub enum Pose {
    /// Arms hanging at the sides.
    Down,
    /// Right hand forward at chest height (holding a weapon), left at the side.
    Hold,
    /// Both hands forward (aiming a long gun / carrying).
    Aim,
    /// Right hand raised high (spear / banner), left forward (shield).
    Raise,
}

pub struct Fig {
    /// Tunic colour where the team mask is partial.
    pub tunic: u32,
    pub team: f32,
    pub pants: u32,
    pub skin: u32,
    pub pose: Pose,
    /// Long robe instead of legs.
    pub robe: bool,
    /// Sleeve colour (None = tunic).
    pub sleeves: Option<u32>,
    pub belt: u32,
}

impl Default for Fig {
    fn default() -> Self {
        Fig { tunic: CLOTH, team: 1.0, pants: CLOTH_D, skin: SKIN, pose: Pose::Down, robe: false, sleeves: None, belt: LEATHER }
    }
}

/// Head centre of a standing figure.
pub const HEAD: Vec3 = Vec3::new(0.0, 0.765, 0.0);
pub const HEAD_R: f32 = 0.09;

/// Right hand position for a pose.
pub fn right_hand(p: Pose) -> Vec3 {
    match p {
        Pose::Down => v3(0.02, 0.40, 0.18),
        Pose::Hold => v3(0.17, 0.50, 0.15),
        Pose::Aim => v3(0.22, 0.58, 0.07),
        Pose::Raise => v3(0.08, 0.62, 0.19),
    }
}

pub fn left_hand(p: Pose) -> Vec3 {
    match p {
        Pose::Down | Pose::Hold => v3(0.02, 0.40, -0.18),
        Pose::Aim => v3(0.34, 0.56, -0.02),
        Pose::Raise => v3(0.16, 0.48, -0.16),
    }
}

fn team_or(b: &mut MeshBuilder, hex: u32, mask: f32) {
    if mask > 0.0 {
        b.ct(hex, mask);
    } else {
        b.c(hex);
    }
}

/// Standing humanoid (no headgear, no weapon) facing +X.
pub fn figure(b: &mut MeshBuilder, f: &Fig) {
    if f.robe {
        team_or(b, f.tunic, f.team * 0.8);
        b.frustum(v3(0.0, 0.0, 0.0), 0.17, 0.11, 0.42, 7);
    } else {
        b.c(f.pants);
        b.boxab(v3(-0.045, 0.05, 0.015), v3(0.045, 0.38, 0.105));
        b.boxab(v3(-0.045, 0.05, -0.105), v3(0.045, 0.38, -0.015));
        b.c(BLACK);
        b.boxab(v3(-0.05, 0.0, 0.01), v3(0.07, 0.06, 0.11));
        b.boxab(v3(-0.05, 0.0, -0.11), v3(0.07, 0.06, -0.01));
    }
    // torso (slightly tapered)
    team_or(b, f.tunic, f.team);
    b.loft(
        &[Vec2::new(-0.075, -0.11), Vec2::new(0.075, -0.11), Vec2::new(0.075, 0.11), Vec2::new(-0.075, 0.11)],
        &[Vec2::new(-0.08, -0.14), Vec2::new(0.08, -0.14), Vec2::new(0.08, 0.14), Vec2::new(-0.08, 0.14)],
        0.36,
        0.66,
    );
    b.c(f.belt);
    b.boxab(v3(-0.082, 0.37, -0.118), v3(0.082, 0.42, 0.118));
    // head
    b.c(f.skin);
    b.cyl(v3(0.0, 0.65, 0.0), 0.04, 0.05, 5);
    b.sphere(HEAD, HEAD_R, 8);
    // arms
    let sleeve = f.sleeves.unwrap_or(f.tunic);
    for (side, hand) in [(1.0f32, right_hand(f.pose)), (-1.0, left_hand(f.pose))] {
        let sh = v3(0.0, 0.62, 0.155 * side);
        let elbow = sh.lerp(hand, 0.5) + v3(-0.02, -0.02, 0.02 * side);
        if f.sleeves.is_some() {
            b.c(sleeve);
        } else {
            team_or(b, sleeve, f.team);
        }
        b.bar(sh, elbow, 0.075, 0.075);
        b.bar(elbow, hand, 0.068, 0.068);
        b.c(f.skin);
        b.cube(hand, Vec3::splat(0.06));
    }
}

/// Seated rider torso + head + arms; `y0` is the saddle height. Legs straddle a mount.
pub fn rider(b: &mut MeshBuilder, f: &Fig, y0: f32) {
    b.with(t(0.0, y0 - 0.38, 0.0), |b| {
        // torso/head/arms from the standing figure, without legs
        let mut ff = Fig { pose: f.pose, ..Fig::default() };
        ff.tunic = f.tunic;
        ff.team = f.team;
        ff.skin = f.skin;
        ff.sleeves = f.sleeves;
        ff.belt = f.belt;
        ff.pants = f.pants;
        team_or(b, ff.tunic, ff.team);
        b.loft(
            &[Vec2::new(-0.075, -0.11), Vec2::new(0.075, -0.11), Vec2::new(0.075, 0.11), Vec2::new(-0.075, 0.11)],
            &[Vec2::new(-0.08, -0.14), Vec2::new(0.08, -0.14), Vec2::new(0.08, 0.14), Vec2::new(-0.08, 0.14)],
            0.36,
            0.66,
        );
        b.c(ff.belt);
        b.boxab(v3(-0.082, 0.37, -0.118), v3(0.082, 0.42, 0.118));
        b.c(ff.skin);
        b.cyl(v3(0.0, 0.65, 0.0), 0.04, 0.05, 5);
        b.sphere(HEAD, HEAD_R, 8);
        let sleeve = ff.sleeves.unwrap_or(ff.tunic);
        for (side, hand) in [(1.0f32, right_hand(ff.pose)), (-1.0, left_hand(ff.pose))] {
            let sh = v3(0.0, 0.62, 0.155 * side);
            let elbow = sh.lerp(hand, 0.5) + v3(-0.02, -0.02, 0.02 * side);
            team_or(b, sleeve, if ff.sleeves.is_some() { 0.0 } else { ff.team });
            b.bar(sh, elbow, 0.075, 0.075);
            b.bar(elbow, hand, 0.068, 0.068);
            b.c(ff.skin);
            b.cube(hand, Vec3::splat(0.06));
        }
        // legs straddling
        b.c(ff.pants);
        for side in [1.0f32, -1.0] {
            let hip = v3(0.0, 0.40, 0.08 * side);
            let knee = v3(0.13, 0.30, 0.2 * side);
            let foot = v3(0.06, 0.08, 0.19 * side);
            b.bar(hip, knee, 0.085, 0.085);
            b.bar(knee, foot, 0.075, 0.075);
            b.c(BLACK);
            b.cube(foot, v3(0.11, 0.06, 0.07));
            b.c(ff.pants);
        }
    });
}

// ----- headgear ------------------------------------------------------------

pub fn helmet(b: &mut MeshBuilder, col: u32) {
    b.c(col);
    b.dome(HEAD + v3(0.0, 0.0, 0.0), HEAD_R * 1.12, HEAD_R * 1.15, 8);
    b.frustum(HEAD + v3(0.0, -0.01, 0.0), HEAD_R * 1.18, HEAD_R * 1.12, 0.02, 8);
}

pub fn crest(b: &mut MeshBuilder, mask: f32) {
    b.ct(RED, mask);
    b.boxab(HEAD + v3(-0.09, 0.08, -0.018), HEAD + v3(0.06, 0.16, 0.018));
}

pub fn straw_hat(b: &mut MeshBuilder) {
    b.c(THATCH);
    b.frustum(HEAD + v3(0.0, 0.035, 0.0), 0.17, 0.05, 0.08, 8);
}

pub fn hood(b: &mut MeshBuilder, col: u32) {
    b.c(col);
    b.cone(HEAD + v3(-0.01, -0.03, 0.0), 0.115, 0.2, 7);
}

pub fn cap(b: &mut MeshBuilder, col: u32, mask: f32) {
    b.ct(col, mask);
    b.frustum(HEAD + v3(0.0, 0.03, 0.0), HEAD_R * 1.05, HEAD_R * 0.8, 0.07, 7);
}

pub fn tricorne(b: &mut MeshBuilder) {
    b.c(BLACK);
    b.frustum_ex(HEAD + v3(0.0, 0.04, 0.0), 0.15, 0.1, 0.06, 3, 0.0, true, true);
    b.cyl(HEAD + v3(0.0, 0.04, 0.0), 0.08, 0.09, 7);
}

pub fn brodie(b: &mut MeshBuilder, col: u32) {
    b.c(col);
    b.frustum(HEAD + v3(0.0, 0.04, 0.0), 0.15, 0.07, 0.06, 8);
}

pub fn modern_helmet(b: &mut MeshBuilder, col: u32) {
    b.c(col);
    b.dome(HEAD + v3(-0.005, 0.0, 0.0), HEAD_R * 1.22, HEAD_R * 1.25, 8);
}

pub fn crown(b: &mut MeshBuilder) {
    b.c(GOLD);
    b.frustum_ex(HEAD + v3(0.0, 0.06, 0.0), 0.075, 0.085, 0.05, 8, 0.0, true, false);
    for i in 0..5 {
        let a = i as f32 / 5.0 * std::f32::consts::TAU;
        b.cone(HEAD + v3(a.cos() * 0.075, 0.11, a.sin() * 0.075), 0.022, 0.05, 4);
    }
}

// ----- weapons ---------------------------------------------------------------

/// Round shield on the left arm facing forward.
pub fn round_shield(b: &mut MeshBuilder, mask: f32, r: f32) {
    let c = left_hand(Pose::Raise) + v3(0.03, 0.0, -0.02);
    b.ct(WOOD, mask);
    b.rod(c, c + v3(0.035, 0.0, 0.0), r, r, 10);
    b.c(METAL);
    b.sphere(c + v3(0.04, 0.0, 0.0), r * 0.25, 6);
}

/// Tall rectangular shield on the left arm.
pub fn tower_shield(b: &mut MeshBuilder, mask: f32) {
    let c = left_hand(Pose::Raise) + v3(0.04, 0.0, -0.02);
    b.ct(WOOD, mask);
    b.boxab(c + v3(0.0, -0.2, -0.12), c + v3(0.035, 0.18, 0.12));
    b.c(GOLD);
    b.boxab(c + v3(0.035, -0.03, -0.12), c + v3(0.045, 0.01, 0.12));
}

pub fn spear(b: &mut MeshBuilder, len: f32) {
    let h = right_hand(Pose::Raise);
    let base = h + v3(-0.05, -0.55, 0.0);
    let top = h + v3(0.08, len - 0.55, 0.0);
    b.c(WOOD);
    b.rod(base, top, 0.016, 0.016, 5);
    b.c(METAL);
    b.cone(top, 0.035, 0.12, 4);
}

pub fn sword(b: &mut MeshBuilder) {
    let h = right_hand(Pose::Hold);
    b.c(GOLD);
    b.cube(h + v3(0.0, 0.03, 0.0), v3(0.03, 0.03, 0.1));
    b.c(METAL);
    b.bar(h + v3(0.0, 0.04, 0.0), h + v3(0.12, 0.33, 0.0), 0.022, 0.06);
}

pub fn bow(b: &mut MeshBuilder) {
    let c = left_hand(Pose::Aim) + v3(0.02, 0.0, 0.0);
    b.c(WOOD_D);
    let pts: Vec<Vec3> = (0..=6)
        .map(|i| {
            let a = (i as f32 / 6.0 - 0.5) * 2.2;
            c + v3(a.cos() * 0.08 - 0.08, a.sin() * 0.3, 0.0)
        })
        .collect();
    for w in pts.windows(2) {
        b.bar(w[0], w[1], 0.025, 0.025);
    }
    b.c(CLOTH);
    b.bar(pts[0] + v3(-0.01, 0.0, 0.0), pts[6] + v3(-0.01, 0.0, 0.0), 0.008, 0.008);
}

pub fn quiver(b: &mut MeshBuilder) {
    b.c(LEATHER);
    b.rod(v3(-0.11, 0.38, 0.06), v3(-0.13, 0.72, -0.04), 0.045, 0.05, 6);
    b.c(WHITE);
    b.rod(v3(-0.13, 0.72, -0.04), v3(-0.135, 0.78, -0.06), 0.04, 0.03, 5);
}

/// Long gun held in the aiming pose.
pub fn long_gun(b: &mut MeshBuilder, len: f32, stock: u32, barrel: u32, bayonet: bool) {
    let rear = right_hand(Pose::Aim) + v3(-0.18, 0.02, 0.0);
    let dir = v3(1.0, 0.04, -0.08).normalize();
    b.c(stock);
    b.bar(rear, rear + dir * (len * 0.55), 0.045, 0.06);
    b.c(barrel);
    b.bar(rear + dir * (len * 0.45), rear + dir * len, 0.025, 0.025);
    if bayonet {
        b.c(METAL);
        b.bar(rear + dir * len, rear + dir * (len + 0.14), 0.01, 0.02);
    }
}

// ----- mounts ---------------------------------------------------------------

/// Horse standing facing +X; back (saddle) at y ≈ 0.66.
pub fn horse(b: &mut MeshBuilder, coat: u32, dark: u32) {
    b.c(coat);
    b.ellipsoid(v3(0.0, 0.56, 0.0), v3(0.36, 0.16, 0.135), 8);
    // neck + head
    b.bar(v3(0.24, 0.58, 0.0), v3(0.42, 0.86, 0.0), 0.11, 0.14);
    b.bar(v3(0.38, 0.9, 0.0), v3(0.6, 0.74, 0.0), 0.095, 0.12);
    // legs
    for (x, z) in [(0.24, 0.075), (0.24, -0.075), (-0.24, 0.075), (-0.24, -0.075)] {
        b.c(coat);
        b.bar(v3(x, 0.5, z), v3(x + 0.02, 0.06, z), 0.065, 0.065);
        b.c(dark);
        b.cube(v3(x + 0.02, 0.03, z), v3(0.08, 0.06, 0.07));
    }
    // mane, ears, tail
    b.c(dark);
    b.bar(v3(0.26, 0.68, 0.0), v3(0.41, 0.95, 0.0), 0.04, 0.05);
    b.cone(v3(0.41, 0.95, 0.03), 0.02, 0.06, 4);
    b.cone(v3(0.41, 0.95, -0.03), 0.02, 0.06, 4);
    b.bar(v3(-0.34, 0.6, 0.0), v3(-0.46, 0.3, 0.0), 0.05, 0.06);
}

/// Saddle blanket (team coloured).
pub fn saddle(b: &mut MeshBuilder, mask: f32) {
    b.ct(CLOTH, mask);
    b.boxab(v3(-0.16, 0.6, -0.15), v3(0.12, 0.7, 0.15));
}

/// Full barding draped over a horse (heavy cavalry).
pub fn barding(b: &mut MeshBuilder, mask: f32) {
    b.ct(CLOTH, mask);
    b.boxab(v3(-0.33, 0.42, -0.155), v3(0.3, 0.71, 0.155));
    b.c(METAL);
    b.bar(v3(0.38, 0.9, 0.0), v3(0.58, 0.76, 0.0), 0.105, 0.13);
}

// ----- vehicles & ships -------------------------------------------------------

pub fn wheels4(b: &mut MeshBuilder, x: f32, z: f32, r: f32, col: u32) {
    b.c(col);
    for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        b.wheel(v3(x * sx, r, z * sz), r, 0.06, 10);
    }
}

pub fn wheels2(b: &mut MeshBuilder, x: f32, z: f32, r: f32, col: u32) {
    b.c(col);
    for sz in [1.0, -1.0] {
        b.wheel(v3(x, r, z * sz), r, 0.06, 10);
    }
}

/// Track assembly along X on side `z` (centre), length `len`.
pub fn track(b: &mut MeshBuilder, z: f32, len: f32, h: f32, w: f32) {
    b.c(IRON);
    b.boxab(v3(-len * 0.5, 0.02, z - w * 0.5), v3(len * 0.5, h, z + w * 0.5));
    b.c(METAL_D);
    let n = 4;
    for i in 0..n {
        let x = -len * 0.5 + 0.12 + i as f32 * (len - 0.24) / (n - 1) as f32;
        b.wheel(v3(x, h * 0.48, z + w * 0.5 + 0.005), h * 0.4, 0.02, 8);
        b.wheel(v3(x, h * 0.48, z - w * 0.5 - 0.005), h * 0.4, 0.02, 8);
    }
}

/// Ship hull: deck outline with a pointed bow, tapering to a narrower keel.
/// Waterline is y = 0; the hull spans `-draft`..`freeboard`.
pub fn hull(b: &mut MeshBuilder, len: f32, beam: f32, draft: f32, freeboard: f32, col: u32) {
    let l = len * 0.5;
    let bw = beam * 0.5;
    let deck = [
        Vec2::new(-l, -bw * 0.75),
        Vec2::new(-l * 0.8, -bw),
        Vec2::new(l * 0.45, -bw),
        Vec2::new(l, 0.0),
        Vec2::new(l * 0.45, bw),
        Vec2::new(-l * 0.8, bw),
        Vec2::new(-l, bw * 0.75),
    ];
    let keel: Vec<Vec2> = deck.iter().map(|p| Vec2::new(p.x * 0.88, p.y * 0.35)).collect();
    b.c(col);
    b.loft(&keel, &deck, -draft, freeboard);
}

/// Flat deck inset on top of a hull.
pub fn deck(b: &mut MeshBuilder, len: f32, beam: f32, y: f32, col: u32) {
    let l = len * 0.5 * 0.92;
    let bw = beam * 0.5 * 0.85;
    let poly = [
        Vec2::new(-l, -bw * 0.75),
        Vec2::new(-l * 0.8, -bw),
        Vec2::new(l * 0.42, -bw),
        Vec2::new(l, 0.0),
        Vec2::new(l * 0.42, bw),
        Vec2::new(-l * 0.8, bw),
        Vec2::new(-l, bw * 0.75),
    ];
    b.c(col);
    b.extrude(&poly, y, y + 0.02);
}

/// Square sail on a mast at `x`, team coloured.
pub fn mast_sail(b: &mut MeshBuilder, x: f32, y0: f32, h: f32, sail_w: f32, mask: f32) {
    b.c(WOOD_D);
    b.rod(v3(x, y0, 0.0), v3(x, y0 + h, 0.0), 0.025, 0.02, 5);
    b.bar(v3(x, y0 + h * 0.88, -sail_w * 0.55), v3(x, y0 + h * 0.88, sail_w * 0.55), 0.03, 0.03);
    b.ct(CLOTH, mask);
    // slightly billowed sail made of two panels
    let top = y0 + h * 0.86;
    let bot = y0 + h * 0.3;
    let s = sail_w * 0.5;
    b.face2(&[v3(x + 0.02, top, -s), v3(x + 0.02, top, s), v3(x + 0.08, (top + bot) * 0.5, s), v3(x + 0.08, (top + bot) * 0.5, -s)]);
    b.face2(&[v3(x + 0.08, (top + bot) * 0.5, -s), v3(x + 0.08, (top + bot) * 0.5, s), v3(x + 0.03, bot, s), v3(x + 0.03, bot, -s)]);
}

/// Pennant flag on a pole: pole base at `base`, flag at the top pointing -X.
pub fn pennant(b: &mut MeshBuilder, base: Vec3, h: f32, w: f32, fh: f32) {
    b.c(WOOD_D);
    b.rod(base, base + v3(0.0, h, 0.0), 0.02, 0.016, 5);
    b.ct(CLOTH, 1.0);
    let top = base + v3(0.0, h - 0.02, 0.0);
    b.face2(&[top, top + v3(-w, -fh * 0.25, 0.0), top + v3(-w * 0.9, -fh * 0.6, 0.0), top + v3(0.0, -fh, 0.0)]);
}

/// Rectangular banner flag on a pole (flag extends toward -X).
pub fn banner(b: &mut MeshBuilder, base: Vec3, h: f32, w: f32, fh: f32) {
    b.c(WOOD_D);
    b.rod(base, base + v3(0.0, h, 0.0), 0.025, 0.02, 5);
    b.c(GOLD);
    b.sphere(base + v3(0.0, h + 0.02, 0.0), 0.035, 5);
    b.ct(CLOTH, 1.0);
    let top = base + v3(0.0, h - 0.03, 0.0);
    b.face2(&[top, top + v3(-w, -0.03, 0.0), top + v3(-w, -fh - 0.03, 0.0), top + v3(0.0, -fh, 0.0)]);
}

/// Simple propeller-plane-style wings (two thin slabs) at height y.
pub fn wings(b: &mut MeshBuilder, x: f32, y: f32, span: f32, chord: f32, col: u32) {
    b.c(col);
    b.boxab(v3(x - chord * 0.5, y - 0.015, -span * 0.5), v3(x + chord * 0.5, y + 0.015, span * 0.5));
}

/// Gabled house block of size w×d with wall height h, roof colour `roof` (team mask `mask`).
#[allow(clippy::too_many_arguments)]
pub fn house(b: &mut MeshBuilder, c: Vec3, w: f32, d: f32, h: f32, wall: u32, roof: u32, mask: f32) {
    b.c(wall);
    b.block(c, v3(w, h, d));
    b.ct(roof, mask);
    b.gable(c + v3(0.0, h, 0.0), w + 0.08, d + 0.08, d * 0.55);
    b.c(WOOD_D);
    b.boxab(c + v3(w * 0.5 - 0.005, 0.0, -0.06), c + v3(w * 0.5 + 0.02, h * 0.55, 0.06));
}

/// Gable roof whose ridge runs along Z, centred at `c` (base of the roof).
pub fn gable_z(b: &mut MeshBuilder, c: Vec3, len_z: f32, w_x: f32, h: f32) {
    b.with(t(c.x, c.y, c.z) * ry(std::f32::consts::FRAC_PI_2), |b| b.gable(Vec3::ZERO, len_z, w_x, h));
}

/// Hut with a conical roof.
pub fn hut(b: &mut MeshBuilder, c: Vec3, r: f32, h: f32, wall: u32, roof: u32, mask: f32) {
    b.c(wall);
    b.cyl(c, r, h, 8);
    b.ct(roof, mask);
    b.cone(c + v3(0.0, h, 0.0), r * 1.25, r * 1.2, 8);
}

/// Crenellated wall segment from `a` to `b` (ground y = a.y).
pub fn wall(b: &mut MeshBuilder, a: Vec3, c: Vec3, h: f32, th: f32, col: u32) {
    b.c(col);
    let d = c - a;
    let len = d.length();
    let yaw = -d.z.atan2(d.x);
    b.with(t(a.x, a.y, a.z) * ry(yaw), |b| {
        b.boxab(v3(0.0, 0.0, -th * 0.5), v3(len, h, th * 0.5));
        let n = (len / 0.22).floor().max(1.0) as i32;
        for i in 0..n {
            if i % 2 == 0 {
                let x0 = i as f32 * len / n as f32;
                b.boxab(v3(x0, h, -th * 0.5), v3(x0 + len / n as f32, h + 0.08, th * 0.5));
            }
        }
    });
}

/// Round tower with crenellations and a conical (team) roof.
pub fn round_tower(b: &mut MeshBuilder, c: Vec3, r: f32, h: f32, col: u32, roof: Option<(u32, f32)>) {
    b.c(col);
    b.cyl(c, r, h, 8);
    b.frustum(c + v3(0.0, h, 0.0), r * 1.12, r * 1.12, 0.06, 8);
    match roof {
        Some((rc, mask)) => {
            b.ct(rc, mask);
            b.cone(c + v3(0.0, h + 0.06, 0.0), r * 1.2, r * 1.6, 8);
        }
        None => {
            b.c(col);
            for i in 0..6 {
                let a = i as f32 / 6.0 * std::f32::consts::TAU;
                b.cube(c + v3(a.cos() * r, h + 0.1, a.sin() * r), Vec3::splat(r * 0.35));
            }
        }
    }
}

/// Square stone foundation under a building of footprint `f`.
pub fn plinth(b: &mut MeshBuilder, f: f32, col: u32) {
    b.c(col);
    b.boxab(v3(-f * 0.48, -0.6, -f * 0.48), v3(f * 0.48, 0.06, f * 0.48));
}
