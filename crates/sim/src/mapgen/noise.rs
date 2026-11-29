//! Deterministic coherent noise for the map generator: integer hashing,
//! 2D gradient noise, fBm, ridged fBm and domain warping, plus a few float
//! helpers. Only `+ - * /`, `floor` and `sqrt` are used (no platform libm
//! transcendental functions), so a seed produces bit-identical maps on every
//! machine and regardless of how rows are split across threads.

use glam::Vec2;

/// 32-bit integer hash of a lattice point.
#[inline]
pub fn hash2(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = seed ^ 0x9e37_79b9;
    h = h.wrapping_add((x as u32).wrapping_mul(0x85eb_ca6b));
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = h.wrapping_add((y as u32).wrapping_mul(0xc2b2_ae35));
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    h
}

/// Sixteen unit gradients at 22.5° steps.
const GRAD: [(f32, f32); 16] = [
    (1.0, 0.0),
    (0.923_879_5, 0.382_683_43),
    (0.707_106_77, 0.707_106_77),
    (0.382_683_43, 0.923_879_5),
    (0.0, 1.0),
    (-0.382_683_43, 0.923_879_5),
    (-0.707_106_77, 0.707_106_77),
    (-0.923_879_5, 0.382_683_43),
    (-1.0, 0.0),
    (-0.923_879_5, -0.382_683_43),
    (-0.707_106_77, -0.707_106_77),
    (-0.382_683_43, -0.923_879_5),
    (0.0, -1.0),
    (0.382_683_43, -0.923_879_5),
    (0.707_106_77, -0.707_106_77),
    (0.923_879_5, -0.382_683_43),
];

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn corner(ix: i32, iy: i32, dx: f32, dy: f32, seed: u32) -> f32 {
    let g = GRAD[(hash2(ix, iy, seed) >> 28) as usize];
    g.0 * dx + g.1 * dy
}

/// Single-octave 2D gradient noise, roughly in [-1, 1].
#[inline]
pub fn gradient(x: f32, y: f32, seed: u32) -> f32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let ix = x0 as i32;
    let iy = y0 as i32;
    let fx = x - x0;
    let fy = y - y0;
    let u = fade(fx);
    let v = fade(fy);
    let n00 = corner(ix, iy, fx, fy, seed);
    let n10 = corner(ix.wrapping_add(1), iy, fx - 1.0, fy, seed);
    let n01 = corner(ix, iy.wrapping_add(1), fx, fy - 1.0, seed);
    let n11 = corner(ix.wrapping_add(1), iy.wrapping_add(1), fx - 1.0, fy - 1.0, seed);
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * 1.414
}

/// A seeded noise source.
#[derive(Clone, Copy, Debug)]
pub struct Noise {
    seed: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Noise {
        Noise { seed }
    }

    #[inline]
    fn octave_seed(&self, o: u32) -> u32 {
        self.seed.wrapping_add(o.wrapping_mul(0x632b_e5ab))
    }

    /// Fractal Brownian motion, normalised to roughly [-1, 1] (mostly within ±0.7).
    pub fn fbm(&self, p: Vec2, scale: f32, octaves: u32) -> f32 {
        let mut x = p.x / scale;
        let mut y = p.y / scale;
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        for o in 0..octaves {
            sum += amp * gradient(x, y, self.octave_seed(o));
            norm += amp;
            amp *= 0.5;
            // scale ×2 and rotate ~36.9° per octave to hide lattice artifacts
            let nx = x * 1.6 - y * 1.2 + 17.31;
            let ny = x * 1.2 + y * 1.6 - 9.17;
            x = nx;
            y = ny;
        }
        (sum / norm * 1.35).clamp(-1.0, 1.0)
    }

    /// fBm remapped to [0, 1].
    #[inline]
    pub fn fbm01(&self, p: Vec2, scale: f32, octaves: u32) -> f32 {
        self.fbm(p, scale, octaves) * 0.5 + 0.5
    }

    /// Ridged multifractal in [0, 1]: thin high ridges where the base noise crosses zero.
    pub fn ridged(&self, p: Vec2, scale: f32, octaves: u32) -> f32 {
        let mut x = p.x / scale;
        let mut y = p.y / scale;
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        let mut weight = 1.0f32;
        for o in 0..octaves {
            let n = gradient(x, y, self.octave_seed(o));
            let mut s = 1.0 - n.abs();
            s *= s;
            s *= weight;
            weight = (s * 1.8).clamp(0.0, 1.0);
            sum += s * amp;
            norm += amp;
            amp *= 0.5;
            let nx = x * 1.6 - y * 1.2 + 5.73;
            let ny = x * 1.2 + y * 1.6 + 21.9;
            x = nx;
            y = ny;
        }
        (sum / norm).clamp(0.0, 1.0)
    }

    /// Domain warp: offset `p` by a smooth vector field of magnitude ~`strength` tiles.
    pub fn warp(&self, p: Vec2, scale: f32, strength: f32) -> Vec2 {
        let a = Noise::new(self.seed ^ 0x51ed_270b).fbm(p, scale, 3);
        let b = Noise::new(self.seed ^ 0xa3c5_9ac3).fbm(p + Vec2::new(91.7, -37.3), scale, 3);
        p + Vec2::new(a, b) * strength
    }
}

#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

const PI: f32 = std::f32::consts::PI;
const HALF_PI: f32 = std::f32::consts::FRAC_PI_2;
const TAU: f32 = std::f32::consts::TAU;

#[inline]
fn sin_reduced(x: f32) -> f32 {
    let x2 = x * x;
    x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0)))))
}

/// Deterministic sine (|error| < 1e-5), independent of the platform libm.
pub fn sin(a: f32) -> f32 {
    let x = a - TAU * ((a + PI) / TAU).floor();
    let x = if x > HALF_PI {
        PI - x
    } else if x < -HALF_PI {
        -PI - x
    } else {
        x
    };
    sin_reduced(x)
}

/// Deterministic cosine.
pub fn cos(a: f32) -> f32 {
    sin(a + HALF_PI)
}

/// Unit vector at angle `a` (radians).
pub fn dir(a: f32) -> Vec2 {
    Vec2::new(cos(a), sin(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trig_matches_std() {
        let mut a = -20.0f32;
        while a < 20.0 {
            assert!((sin(a) - a.sin()).abs() < 2e-5, "sin {a}");
            assert!((cos(a) - a.cos()).abs() < 2e-5, "cos {a}");
            a += 0.0137;
        }
    }

    #[test]
    fn noise_ranges() {
        let n = Noise::new(1234);
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        let mut rlo = f32::MAX;
        let mut rhi = f32::MIN;
        for y in 0..200 {
            for x in 0..200 {
                let p = Vec2::new(x as f32, y as f32);
                let v = n.fbm(p, 20.0, 4);
                lo = lo.min(v);
                hi = hi.max(v);
                let r = n.ridged(p, 30.0, 4);
                rlo = rlo.min(r);
                rhi = rhi.max(r);
                assert_eq!(v, n.fbm(p, 20.0, 4));
            }
        }
        assert!(lo >= -1.0 && hi <= 1.0 && hi - lo > 0.8, "fbm range {lo}..{hi}");
        assert!(rlo >= 0.0 && rhi <= 1.0 && rhi - rlo > 0.5, "ridged range {rlo}..{rhi}");
    }
}
