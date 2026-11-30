//! Small DSP building blocks for the music synthesizer: a seeded random
//! generator, cheap oscillators, a state-variable filter and helpers.
//! Everything here is allocation-free and cheap enough to run per sample.

use std::f32::consts::PI;

/// Deterministic PCG32 generator: the score must be reproducible from its seed.
#[derive(Clone, Copy, Debug)]
pub struct Rng {
    state: u64,
    inc: u64,
}

impl Rng {
    pub fn new(seed: u64, stream: u64) -> Rng {
        let mut r = Rng { state: 0, inc: (stream.wrapping_mul(0x9E37_79B9_7F4A_7C15) << 1) | 1 };
        r.next_u32();
        r.state = r.state.wrapping_add(seed ^ 0xD1B5_4A32_D192_ED03);
        r.next_u32();
        r
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    /// Uniform in [0, 1).
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }

    /// Uniform in [-1, 1).
    pub fn bipolar(&mut self) -> f32 {
        self.f32() * 2.0 - 1.0
    }

    /// Uniform integer in [0, n).
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            ((self.next_u32() as u64 * n as u64) >> 32) as u32
        }
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }

    /// Index chosen with the given (non-negative) weights.
    pub fn weighted(&mut self, w: &[f32]) -> usize {
        let total: f32 = w.iter().sum();
        let mut x = self.f32() * total;
        for (i, &wi) in w.iter().enumerate() {
            if x < wi {
                return i;
            }
            x -= wi;
        }
        w.len().saturating_sub(1)
    }
}

/// Per-voice white noise (xorshift32), uniform in [-1, 1).
#[inline]
pub fn noise(state: &mut u32) -> f32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x as i32) as f32 * (1.0 / 2_147_483_648.0)
}

/// sin(2*pi*ph) for ph in [0, 1); parabolic approximation, error below 0.1 %.
#[inline]
pub fn fast_sin(ph: f32) -> f32 {
    let x = ph - 0.5;
    let y = 8.0 * x - 16.0 * x * x.abs();
    -(0.225 * (y * y.abs() - y) + y)
}

/// Wrap a phase into [0, 1) (truncation instead of `floor`, which is a
/// library call on baseline x86-64).
#[inline]
pub fn wrap(ph: f32) -> f32 {
    let t = ph - (ph as i32) as f32;
    if t < 0.0 {
        t + 1.0
    } else {
        t
    }
}

/// Advance a phase in [0, 1) by `inc` (< 1).
#[inline]
pub fn step(ph: f32, inc: f32) -> f32 {
    let p = ph + inc;
    if p >= 1.0 {
        p - 1.0
    } else {
        p
    }
}

/// Rational tanh approximation, accurate to ~2 % and exactly bounded to [-1, 1].
#[inline]
pub fn soft_sat(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// Band-limited (PolyBLEP) sawtooth for phase `ph` advancing by `dt` per sample.
#[inline]
pub fn saw(ph: f32, dt: f32) -> f32 {
    2.0 * ph - 1.0 - poly_blep(ph, dt)
}

/// Band-limited pulse with width `pw` (0..1).
#[inline]
pub fn pulse(ph: f32, dt: f32, pw: f32) -> f32 {
    let p2 = step(ph, 1.0 - pw);
    saw(ph, dt) - saw(p2, dt) + (2.0 * pw - 1.0)
}

/// Topology-preserving state-variable filter (Andrew Simper's form).
/// Coefficients are set at control rate; `tick` runs per sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Svf {
    pub fn set(&mut self, fc: f32, q: f32, inv_sr: f32) {
        let g = (PI * (fc * inv_sr).clamp(1.0e-5, 0.46)).tan();
        let k = 1.0 / q.max(0.05);
        self.k = k;
        self.a1 = 1.0 / (1.0 + g * (g + k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// One sample; returns (lowpass, bandpass).
    #[inline]
    pub fn tick(&mut self, v0: f32) -> (f32, f32) {
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1)
    }

    #[inline]
    pub fn low(&mut self, v0: f32) -> f32 {
        self.tick(v0).0
    }

    #[inline]
    pub fn band(&mut self, v0: f32) -> f32 {
        self.tick(v0).1
    }

    #[inline]
    pub fn high(&mut self, v0: f32) -> f32 {
        let (lp, bp) = self.tick(v0);
        v0 - self.k * bp - lp
    }
}

/// Coefficient of a one-pole smoother/decay with time constant `secs`.
pub fn pole(secs: f32, sr: f32) -> f32 {
    if secs <= 0.0 {
        0.0
    } else {
        (-1.0 / (secs * sr)).exp()
    }
}

/// Per-sample multiplier that decays by 60 dB in `t60` seconds.
pub fn t60_coef(t60: f32, sr: f32) -> f32 {
    if t60 <= 0.0 {
        0.0
    } else {
        (-6.907_755 / (t60 * sr)).exp()
    }
}

pub fn midi_hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

/// Equal-power pan gains for `pan` in [-1, 1].
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * PI;
    (a.cos(), a.sin())
}
