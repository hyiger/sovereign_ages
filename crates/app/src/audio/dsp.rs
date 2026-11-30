//! DSP building blocks for the procedural sound synthesizer.
//!
//! Everything here runs offline (on the background bank-building thread), so it
//! may allocate freely. Layers are *added* into mono `f32` buffers at a sample
//! offset; `finish_*` turns a buffer into a playable, normalized `Sound`.
//!
//! Techniques: filtered/shaped noise bursts with sweeping state-variable
//! filters, modal synthesis (banks of two-pole resonators excited by short
//! noise impulses: wood, metal, membranes), additive bells, FM, Karplus-Strong
//! plucked strings, band-limited oscillators for brass, pulse-train engines and
//! stick-slip creaks, granular debris, and an 8-line feedback delay network reverb.

use std::f32::consts::{PI, TAU};

// ---------------------------------------------------------------------------
// Random numbers
// ---------------------------------------------------------------------------

/// SplitMix64: tiny, fast, good enough for audio, deterministic per seed.
/// Interior mutability lets recipes draw numbers while passing the generator
/// along in the same call (`strike(.., rng, rng.range(..), ..)`).
#[derive(Clone)]
pub struct Rng(std::cell::Cell<u64>);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(std::cell::Cell::new(seed ^ 0x5DEE_CE66_D1B5_4A32))
    }
    pub fn next_u64(&self) -> u64 {
        let s = self.0.get().wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.0.set(s);
        let mut z = s;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn f(&self) -> f32 {
        (self.next_u64() >> 40) as f32 * (1.0 / 16_777_216.0)
    }
    /// Uniform in [-1, 1).
    pub fn s(&self) -> f32 {
        self.f() * 2.0 - 1.0
    }
    pub fn range(&self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn int(&self, n: u32) -> u32 {
        (self.next_u64() % n.max(1) as u64) as u32
    }
    pub fn chance(&self, p: f32) -> bool {
        self.f() < p
    }
    /// Exponentially distributed interval with the given mean.
    pub fn exp(&self, mean: f32) -> f32 {
        -mean * (1.0 - self.f()).max(1e-6).ln()
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

#[inline]
pub fn n_of(sr: f32, secs: f32) -> usize {
    (secs.max(0.0) * sr) as usize
}

#[inline]
pub fn midi_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

#[inline]
pub fn db(d: f32) -> f32 {
    10f32.powf(d / 20.0)
}

/// Mono buffer of `secs` seconds of silence.
pub fn buf(sr: f32, secs: f32) -> Vec<f32> {
    vec![0.0; n_of(sr, secs)]
}

/// Add `src × gain` into `dst` starting at sample `at` (clipped to `dst`).
pub fn mix_into(dst: &mut [f32], src: &[f32], at: usize, gain: f32) {
    if at >= dst.len() {
        return;
    }
    for (d, s) in dst[at..].iter_mut().zip(src) {
        *d += s * gain;
    }
}

/// Smooth attack/decay envelope: raised-sine attack then exponential decay (time constant `tau`).
#[inline]
pub fn env_ad(t: f32, attack: f32, tau: f32) -> f32 {
    if t < attack {
        let x = t / attack.max(1e-6);
        (x * PI * 0.5).sin().powi(2)
    } else {
        (-(t - attack) / tau.max(1e-6)).exp()
    }
}

/// Attack, hold, release envelope (linear-ish edges with raised-sine shaping).
#[inline]
pub fn env_ahr(t: f32, attack: f32, hold: f32, release: f32) -> f32 {
    if t < attack {
        let x = t / attack.max(1e-6);
        (x * PI * 0.5).sin().powi(2)
    } else if t < attack + hold {
        1.0
    } else {
        let x = ((t - attack - hold) / release.max(1e-6)).min(1.0);
        ((1.0 - x) * PI * 0.5).sin().powi(2)
    }
}

/// Bell-shaped (Hann) envelope peaking at `peak` (0..1 of `len`).
#[inline]
pub fn env_bell(t: f32, len: f32, peak: f32) -> f32 {
    let x = (t / len).clamp(0.0, 1.0);
    let p = peak.clamp(0.05, 0.95);
    let y = if x < p { x / p * 0.5 } else { 0.5 + (x - p) / (1.0 - p) * 0.5 };
    (y * TAU).cos() * -0.5 + 0.5
}

#[inline]
pub fn sat(x: f32, drive: f32) -> f32 {
    (x * drive).tanh() / drive.tanh()
}

pub fn saturate(b: &mut [f32], drive: f32) {
    for x in b {
        *x = sat(*x, drive);
    }
}

pub fn scale(b: &mut [f32], g: f32) {
    for x in b {
        *x *= g;
    }
}

pub fn peak(b: &[f32]) -> f32 {
    b.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

// ---------------------------------------------------------------------------
// Noise and filters
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    White,
    Pink,
    Brown,
}

/// Colored noise source.
pub struct Noise {
    pub color: Color,
    b: [f32; 3],
}

impl Noise {
    pub fn new(color: Color) -> Noise {
        Noise { color, b: [0.0; 3] }
    }
    #[inline]
    pub fn next(&mut self, rng: &Rng) -> f32 {
        let w = rng.s();
        match self.color {
            Color::White => w,
            Color::Pink => {
                // Paul Kellet's economy pink filter
                self.b[0] = 0.99765 * self.b[0] + w * 0.099_046;
                self.b[1] = 0.963 * self.b[1] + w * 0.296_516_4;
                self.b[2] = 0.57 * self.b[2] + w * 1.052_691_3;
                (self.b[0] + self.b[1] + self.b[2] + w * 0.1848) * 0.3
            }
            Color::Brown => {
                self.b[0] = (self.b[0] + 0.02 * w) / 1.02;
                self.b[0] * 3.5
            }
        }
    }
}

/// Topology-preserving state-variable filter (Simper); stable under fast cutoff modulation.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// Returns (low-pass, band-pass, high-pass).
    #[inline]
    pub fn run(&mut self, x: f32, fc: f32, q: f32, sr: f32) -> (f32, f32, f32) {
        let g = (PI * (fc / sr).clamp(1e-5, 0.49)).tan();
        let k = 1.0 / q.max(0.05);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1, x - k * v1 - v2)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Filt {
    Lp,
    Bp,
    Hp,
}

/// One-pole smoothing coefficient for a cutoff.
#[inline]
pub fn onepole_a(fc: f32, sr: f32) -> f32 {
    1.0 - (-TAU * fc / sr).exp()
}

/// In-place one-pole low-pass.
pub fn lowpass1(b: &mut [f32], fc: f32, sr: f32) {
    let a = onepole_a(fc, sr);
    let mut y = 0.0;
    for x in b {
        y += a * (*x - y);
        *x = y;
    }
}

/// In-place one-pole high-pass.
pub fn highpass1(b: &mut [f32], fc: f32, sr: f32) {
    let a = onepole_a(fc, sr);
    let mut y = 0.0;
    for x in b {
        y += a * (*x - y);
        *x -= y;
    }
}

/// In-place SVF filter with a fixed cutoff.
pub fn svf_filter(b: &mut [f32], kind: Filt, fc: f32, q: f32, sr: f32) {
    let mut f = Svf::default();
    for x in b {
        let (lp, bp, hp) = f.run(*x, fc, q, sr);
        *x = match kind {
            Filt::Lp => lp,
            Filt::Bp => bp,
            Filt::Hp => hp,
        };
    }
}

/// A shaped, filtered noise burst.
#[derive(Clone, Copy, Debug)]
pub struct NoiseBurst {
    pub color: Color,
    pub attack: f32,
    /// Decay time constant (s).
    pub tau: f32,
    /// Seconds of full level after the attack.
    pub hold: f32,
    pub len: f32,
    pub filt: Filt,
    /// Cutoff at the start and the value it glides toward (time constant `glide`).
    pub f0: f32,
    pub f1: f32,
    pub glide: f32,
    pub q: f32,
    pub amp: f32,
}

impl Default for NoiseBurst {
    fn default() -> Self {
        NoiseBurst { color: Color::White, attack: 0.001, tau: 0.05, hold: 0.0, len: 0.3, filt: Filt::Lp, f0: 4000.0, f1: 4000.0, glide: 0.1, q: 0.7, amp: 1.0 }
    }
}

pub fn noise_burst(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, s: NoiseBurst) {
    let n = n_of(sr, s.len).min(dst.len().saturating_sub(at));
    let mut src = Noise::new(s.color);
    let mut f = Svf::default();
    for i in 0..n {
        let t = i as f32 / sr;
        let e = if t < s.attack + s.hold { env_ad(t.min(s.attack), s.attack, 1.0) } else { (-(t - s.attack - s.hold) / s.tau.max(1e-5)).exp() };
        // whatever is left at the end of the window fades out over 10 ms
        let e = e * ((s.len - t) / 0.01).clamp(0.0, 1.0);
        let fc = s.f1 + (s.f0 - s.f1) * (-t / s.glide.max(1e-5)).exp();
        let x = src.next(rng);
        let (lp, bp, hp) = f.run(x, fc, s.q, sr);
        let y = match s.filt {
            Filt::Lp => lp,
            Filt::Bp => bp,
            Filt::Hp => hp,
        };
        dst[at + i] += y * e * s.amp;
    }
}

/// Sine whose frequency glides exponentially from `f0` to `f1`; attack + exponential decay.
#[allow(clippy::too_many_arguments)]
pub fn sweep(dst: &mut [f32], at: usize, sr: f32, f0: f32, f1: f32, glide: f32, attack: f32, tau: f32, amp: f32) {
    let n = n_of(sr, attack + tau * 7.0).min(dst.len().saturating_sub(at));
    let mut ph = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        let f = f1 + (f0 - f1) * (-t / glide.max(1e-5)).exp();
        ph = (ph + f / sr).fract();
        dst[at + i] += (ph * TAU).sin() * env_ad(t, attack, tau) * amp;
    }
}

/// A single exponentially decaying sine partial.
pub fn ping(dst: &mut [f32], at: usize, sr: f32, f: f32, t60: f32, amp: f32, phase: f32) {
    if f >= sr * 0.45 {
        return;
    }
    let n = n_of(sr, t60).min(dst.len().saturating_sub(at));
    let k = -6.9078 / (t60.max(1e-4) * sr);
    let w = TAU * f / sr;
    // short raised attack so no partial starts with a step
    let att = (sr * 0.0004).max(1.0);
    for i in 0..n {
        let a = (i as f32 / att).min(1.0);
        dst[at + i] += (w * i as f32 + phase).sin() * (k * i as f32).exp() * amp * a;
    }
}

// ---------------------------------------------------------------------------
// Modal synthesis
// ---------------------------------------------------------------------------

/// Two-pole resonator: decaying sinusoid at `f` reaching -60 dB after `t60` s.
#[derive(Clone, Copy)]
pub struct Reso {
    a1: f32,
    a2: f32,
    b0: f32,
    y1: f32,
    y2: f32,
}

impl Reso {
    pub fn new(f: f32, t60: f32, amp: f32, sr: f32) -> Reso {
        let w = TAU * (f / sr).clamp(1e-5, 0.49);
        let r = (-6.9078 / (t60.max(1e-4) * sr)).exp();
        Reso { a1: 2.0 * r * w.cos(), a2: -r * r, b0: amp * w.sin(), y1: 0.0, y2: 0.0 }
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.a1 * self.y1 + self.a2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub f: f32,
    pub t60: f32,
    pub amp: f32,
}

/// Modes from frequency ratios with per-mode decay and amplitude scaling.
pub fn modes(f0: f32, ratios: &[f32], t60: f32, t60_falloff: f32, amp_falloff: f32, rng: &Rng, detune: f32) -> Vec<Mode> {
    ratios
        .iter()
        .enumerate()
        .map(|(i, r)| Mode {
            f: f0 * r * (1.0 + rng.s() * detune),
            t60: t60 * t60_falloff.powi(i as i32) * rng.range(0.85, 1.15),
            amp: amp_falloff.powi(i as i32) * rng.range(0.7, 1.0),
        })
        .collect()
}

/// Exciter: a Hann-windowed noise impulse of `ms` milliseconds, low-passed at
/// `bright` Hz (mallet hardness), normalized to unit energy.
pub fn exciter(sr: f32, ms: f32, bright: f32, rng: &Rng) -> Vec<f32> {
    let n = n_of(sr, ms / 1000.0).max(1);
    let mut v: Vec<f32> = (0..n).map(|i| rng.s() * (PI * (i as f32 + 0.5) / n as f32).sin().powi(2)).collect();
    if n == 1 {
        v[0] = 1.0;
    }
    lowpass1(&mut v, bright, sr);
    let e: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    scale(&mut v, 1.0 / e);
    v
}

/// Run an exciter through a bank of resonators and add the result into `dst`.
pub fn modal(dst: &mut [f32], at: usize, sr: f32, ms: &[Mode], exc: &[f32], gain: f32) {
    let mut res: Vec<Reso> = ms.iter().filter(|m| m.f > 15.0 && m.f < sr * 0.45).map(|m| Reso::new(m.f, m.t60, m.amp, sr)).collect();
    if res.is_empty() {
        return;
    }
    let longest = ms.iter().fold(0.0f32, |a, m| a.max(m.t60));
    let n = (n_of(sr, longest) + exc.len()).min(dst.len().saturating_sub(at));
    for i in 0..n {
        let x = exc.get(i).copied().unwrap_or(0.0);
        let mut y = 0.0;
        for r in res.iter_mut() {
            y += r.tick(x);
        }
        dst[at + i] += y * gain;
    }
}

/// Free-free bar (blade, beam) mode ratios.
pub const BAR: [f32; 6] = [1.0, 2.756, 5.404, 8.933, 13.344, 18.64];
/// Circular plate / disk mode ratios.
pub const PLATE: [f32; 8] = [1.0, 1.594, 2.136, 2.296, 2.653, 2.918, 3.156, 3.501];
/// Ideal membrane (drum head) mode ratios.
pub const MEMBRANE: [f32; 7] = [1.0, 1.594, 2.136, 2.296, 2.653, 2.918, 3.156];
/// A generic inharmonic wooden body.
pub const WOOD: [f32; 5] = [1.0, 2.31, 3.83, 5.17, 6.94];
/// Tuned wooden bar (marimba-like).
pub const MARIMBA: [f32; 3] = [1.0, 3.93, 9.54];

/// Struck object: an exciter of `ms` / hardness `bright` through modes built from `ratios`.
#[allow(clippy::too_many_arguments)]
pub fn strike(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, f0: f32, ratios: &[f32], t60: f32, t60_falloff: f32, amp_falloff: f32, ms: f32, bright: f32, gain: f32) {
    let m = modes(f0, ratios, t60, t60_falloff, amp_falloff, rng, 0.01);
    let e = exciter(sr, ms, bright, rng);
    modal(dst, at, sr, &m, &e, gain);
}

// ---------------------------------------------------------------------------
// Bells, FM, drums, strings
// ---------------------------------------------------------------------------

/// Additive church/ship bell after Risset's classic partial recipe (a synthesis
/// technique, not a melody): `f0` is the strike tone, `t60` the hum decay.
pub fn bell(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, f0: f32, t60: f32, amp: f32) {
    const P: [(f32, f32, f32); 11] = [
        (0.56, 1.0, 1.0),
        (0.563, 0.67, 0.9),
        (0.92, 1.0, 0.65),
        (0.923, 1.8, 0.55),
        (1.19, 2.67, 0.325),
        (1.7, 1.67, 0.35),
        (2.0, 1.46, 0.25),
        (2.74, 1.33, 0.2),
        (3.0, 1.33, 0.15),
        (3.76, 1.0, 0.1),
        (4.07, 1.33, 0.075),
    ];
    for (r, a, d) in P {
        ping(dst, at, sr, f0 * r / 0.92 * (1.0 + rng.s() * 0.002), t60 * d, amp * a / 14.0, rng.f() * TAU);
    }
    noise_burst(dst, at, sr, rng, NoiseBurst { tau: 0.004, len: 0.03, filt: Filt::Hp, f0: 3000.0, f1: 3000.0, amp: amp * 0.15, ..Default::default() });
}

/// Two-operator FM tone (bell/chime when `ratio` is inharmonic). The index decays with `index_tau`.
#[allow(clippy::too_many_arguments)]
pub fn fm(dst: &mut [f32], at: usize, sr: f32, fc: f32, ratio: f32, index: f32, index_tau: f32, attack: f32, tau: f32, amp: f32) {
    let n = n_of(sr, attack + tau * 6.0).min(dst.len().saturating_sub(at));
    let (mut pc, mut pm) = (0.0f32, 0.0f32);
    for i in 0..n {
        let t = i as f32 / sr;
        pc = (pc + fc / sr).fract();
        pm = (pm + fc * ratio / sr).fract();
        let idx = index * (-t / index_tau.max(1e-4)).exp();
        dst[at + i] += (pc * TAU + idx * (pm * TAU).sin()).sin() * env_ad(t, attack, tau) * amp;
    }
}

/// Soft chime used by interface and notification sounds.
pub fn chime(dst: &mut [f32], at: usize, sr: f32, f: f32, tau: f32, amp: f32) {
    fm(dst, at, sr, f, 3.5, 1.6, 0.08, 0.002, tau, amp);
    fm(dst, at, sr, f * 2.0, 1.0, 0.4, 0.05, 0.002, tau * 0.5, amp * 0.25);
}

/// Membrane drum with a pitch drop at the strike, skin noise and a beater thump.
#[allow(clippy::too_many_arguments)]
pub fn drum(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, f0: f32, t60: f32, drop: f32, amp: f32, skin: f32) {
    let n = n_of(sr, t60).min(dst.len().saturating_sub(at));
    let mut ph = [0.0f32; 7];
    let amps = [1.0, 0.55, 0.38, 0.3, 0.22, 0.16, 0.12];
    let decays: Vec<f32> = (0..7).map(|i| t60 * 0.75f32.powi(i as i32) * rng.range(0.9, 1.1)).collect();
    for i in 0..n {
        let t = i as f32 / sr;
        let bend = 1.0 + drop * (-t / 0.025).exp();
        let mut y = 0.0;
        for k in 0..7 {
            ph[k] = (ph[k] + f0 * MEMBRANE[k] * bend / sr).fract();
            y += (ph[k] * TAU).sin() * amps[k] * (-6.9078 * t / decays[k]).exp();
        }
        let a = (t / 0.0008).min(1.0);
        dst[at + i] += y * amp * a * 0.45;
    }
    noise_burst(dst, at, sr, rng, NoiseBurst { tau: 0.02, len: 0.12, filt: Filt::Bp, f0: 1800.0, f1: 900.0, glide: 0.03, q: 0.8, amp: amp * skin, ..Default::default() });
    noise_burst(dst, at, sr, rng, NoiseBurst { tau: 0.012, len: 0.08, filt: Filt::Lp, f0: 500.0, f1: 200.0, glide: 0.02, q: 0.7, amp: amp * 0.6, ..Default::default() });
}

/// Karplus-Strong plucked string.
#[allow(clippy::too_many_arguments)]
pub fn pluck(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, f: f32, t60: f32, bright: f32, amp: f32) {
    let period = (sr / f.max(20.0)).max(2.0);
    let len = period.ceil() as usize + 2;
    let mut line = vec![0.0f32; len];
    // excitation: one period of filtered noise
    let mut lp = 0.0;
    let a = bright.clamp(0.05, 1.0);
    for x in line.iter_mut().take(period as usize) {
        lp += a * (rng.s() - lp);
        *x = lp;
    }
    let g = 10f32.powf(-3.0 * period / (t60.max(0.01) * sr));
    let n = n_of(sr, t60).min(dst.len().saturating_sub(at));
    let mut w = 0usize; // write index
    let mut prev = 0.0f32;
    for i in 0..n {
        // fractional read `period` samples behind the write head
        let rp = w as f32 + len as f32 - period;
        let i0 = rp.floor() as usize % len;
        let i1 = (i0 + 1) % len;
        let fr = rp.fract();
        let y = line[i0] * (1.0 - fr) + line[i1] * fr;
        let s = 0.5 + 0.5 * (1.0 - a);
        let next = g * (y * (1.0 - s * 0.5) + prev * s * 0.5);
        prev = y;
        line[w] = next;
        w = (w + 1) % len;
        let fade = (i as f32 / (sr * 0.0005)).min(1.0);
        dst[at + i] += y * amp * fade;
    }
}

// ---------------------------------------------------------------------------
// Oscillators: brass, engines, creaks
// ---------------------------------------------------------------------------

#[inline]
fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// Band-limited sawtooth oscillator.
#[derive(Default, Clone, Copy)]
pub struct Saw {
    ph: f32,
}

impl Saw {
    #[inline]
    pub fn next(&mut self, f: f32, sr: f32) -> f32 {
        let dt = (f / sr).clamp(1e-6, 0.45);
        self.ph += dt;
        if self.ph >= 1.0 {
            self.ph -= 1.0;
        }
        2.0 * self.ph - 1.0 - blep(self.ph, dt)
    }
}

/// A brass-like note: two detuned band-limited saws through a low-pass whose cutoff
/// follows the amplitude envelope (brighter when louder), a pitch scoop on the
/// attack, delayed vibrato and a breath-noise layer.
#[allow(clippy::too_many_arguments)]
pub fn brass(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, f: f32, dur: f32, amp: f32, bright: f32) {
    let attack = 0.045;
    let release = 0.16;
    // the release decays by ~70 dB within the rendered window, so nothing is cut short
    let n = n_of(sr, dur + release * 3.0).min(dst.len().saturating_sub(at));
    let (mut s1, mut s2) = (Saw::default(), Saw::default());
    let mut filt = Svf::default();
    let mut breath = Noise::new(Color::White);
    let mut bf = Svf::default();
    let vib_rate = rng.range(4.8, 5.6);
    let det = rng.range(0.002, 0.004);
    for i in 0..n {
        let t = i as f32 / sr;
        // attack with a slight overshoot, gently falling sustain, and a release
        // that starts exactly where the held part ends (no step)
        let held = |t: f32| {
            if t < attack {
                let x = t / attack;
                (x * PI * 0.5).sin() * (1.0 + 0.15 * (1.0 - x))
            } else {
                1.0 - 0.12 * ((t - attack) / dur.max(0.1)).min(1.0)
            }
        };
        let env = if t < dur { held(t) } else { held(dur) * (-(t - dur) / (release * 0.35)).exp() };
        let scoop = 1.0 - 0.03 * (-t / 0.03).exp();
        let vib = 1.0 + 0.004 * ((t - 0.18).max(0.0) * 4.0).min(1.0) * (TAU * vib_rate * t).sin();
        let ff = f * scoop * vib;
        let x = 0.5 * (s1.next(ff * (1.0 + det), sr) + s2.next(ff * (1.0 - det), sr));
        let fc = (ff * (1.2 + 7.0 * bright * env)).min(sr * 0.45);
        let (lp, _, _) = filt.run(x, fc, 0.8, sr);
        let (_, bp, _) = bf.run(breath.next(rng), ff * 2.5, 2.0, sr);
        dst[at + i] += (lp + bp * 0.05 * env) * env * amp;
    }
}

/// Pulse-train engine: firing rate `rate(t)` Hz, body formants as resonators, envelope `env(t)`.
pub fn engine(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, len: f32, rate: impl Fn(f32) -> f32, formants: &[(f32, f32)], env: impl Fn(f32) -> f32, amp: f32) {
    let n = n_of(sr, len).min(dst.len().saturating_sub(at));
    let mut res: Vec<Reso> = formants.iter().map(|&(f, t60)| Reso::new(f, t60, 1.0, sr)).collect();
    let mut ph = 0.0f32;
    let mut lp = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        ph += rate(t) / sr;
        let mut x = rng.s() * 0.05;
        if ph >= 1.0 {
            ph -= 1.0;
            x += rng.range(0.6, 1.0);
        }
        lp += 0.5 * (x - lp);
        let mut y = 0.0;
        for r in res.iter_mut() {
            y += r.tick(lp);
        }
        dst[at + i] += y * env(t) * amp;
    }
}

/// Stick-slip friction creak (wood under strain): an irregular pulse train
/// gliding from `r0` to `r1` Hz, coloured by wooden body resonances.
#[allow(clippy::too_many_arguments)]
pub fn creak(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, len: f32, r0: f32, r1: f32, body: f32, amp: f32) {
    let formants = [(body, 0.03), (body * 2.3, 0.02), (body * 4.1, 0.012)];
    let jitter: Vec<f32> = (0..64).map(|_| rng.range(0.85, 1.15)).collect();
    engine(
        dst,
        at,
        sr,
        rng,
        len,
        |t| {
            let x = (t / len).clamp(0.0, 1.0);
            (r0 + (r1 - r0) * x) * jitter[((t * 40.0) as usize) % 64]
        },
        &formants,
        |t| env_bell(t, len, 0.4),
        amp,
    );
}

// ---------------------------------------------------------------------------
// Granular textures
// ---------------------------------------------------------------------------

/// Debris/patter: grains (tiny struck objects) at a Poisson rate that changes
/// linearly from `rate0` to `rate1` grains/s over `len`; grain pitch in
/// `[f_lo, f_hi]`, each grain decays in `t60`; amplitude fades with time.
#[allow(clippy::too_many_arguments)]
pub fn grains(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, len: f32, rate0: f32, rate1: f32, f_lo: f32, f_hi: f32, t60: f32, amp: f32) {
    let mut t = rng.exp(1.0 / rate0.max(0.1));
    while t < len {
        let x = t / len;
        let rate = (rate0 + (rate1 - rate0) * x).max(0.1);
        let a = amp * (1.0 - x * 0.7) * rng.range(0.3, 1.0);
        let f = f_lo * (f_hi / f_lo).powf(rng.f());
        let pos = at + n_of(sr, t);
        ping(dst, pos, sr, f, t60 * rng.range(0.6, 1.3), a, rng.f() * TAU);
        if rng.chance(0.5) {
            ping(dst, pos, sr, f * rng.range(1.4, 2.6), t60 * 0.6, a * 0.5, rng.f() * TAU);
        }
        t += rng.exp(1.0 / rate);
    }
}

/// Clicks: sparse impulses through a band-pass (powder crackle, gravel).
#[allow(clippy::too_many_arguments)]
pub fn crackle(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, len: f32, rate0: f32, rate1: f32, fc: f32, amp: f32) {
    let n = n_of(sr, len).min(dst.len().saturating_sub(at));
    let mut tmp = vec![0.0f32; n];
    let mut t = rng.exp(1.0 / rate0.max(0.1));
    // each crackle is a 0.25 ms raised-cosine blip rather than a one-sample impulse
    let w = n_of(sr, 0.00025).max(2);
    while t < len {
        let i = n_of(sr, t);
        let a = rng.s().signum() * rng.range(0.3, 1.0) * (1.0 - t / len * 0.8);
        for k in 0..w {
            if i + k < n {
                tmp[i + k] += a * (PI * (k as f32 + 0.5) / w as f32).sin().powi(2) * (2.0 / w as f32);
            }
        }
        let x = t / len;
        t += rng.exp(1.0 / (rate0 + (rate1 - rate0) * x).max(0.1));
    }
    svf_filter(&mut tmp, Filt::Bp, fc, 1.2, sr);
    mix_into(dst, &tmp, at, amp);
}

/// Bubbles: rising-pitch sine blips (water).
pub fn bubbles(dst: &mut [f32], at: usize, sr: f32, rng: &Rng, len: f32, count: usize, f_lo: f32, f_hi: f32, amp: f32) {
    for _ in 0..count {
        let t0 = rng.f().powf(1.6) * len;
        let f0 = rng.range(f_lo, f_hi);
        let tau = rng.range(0.012, 0.04);
        let a = amp * rng.range(0.3, 1.0) * (1.0 - t0 / len * 0.6);
        let start = at + n_of(sr, t0);
        let n = n_of(sr, tau * 6.0).min(dst.len().saturating_sub(start));
        let mut ph = 0.0f32;
        for i in 0..n {
            let t = i as f32 / sr;
            let f = f0 * (1.0 + 2.5 * t / (tau * 6.0));
            ph = (ph + f / sr).fract();
            dst[start + i] += (ph * TAU).sin() * env_ad(t, 0.002, tau) * a;
        }
    }
}

// ---------------------------------------------------------------------------
// Reverb
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Verb {
    /// Room size multiplier for the delay lengths (1.0 ≈ medium hall).
    pub size: f32,
    /// Decay time to -60 dB (s).
    pub t60: f32,
    /// High-frequency damping cutoff inside the loop (Hz).
    pub damp: f32,
    pub predelay: f32,
    pub wet: f32,
    pub dry: f32,
}

impl Default for Verb {
    fn default() -> Self {
        Verb { size: 1.0, t60: 1.5, damp: 5000.0, predelay: 0.01, wet: 0.25, dry: 1.0 }
    }
}

/// Raised-cosine fade over the last `secs` of a mono buffer, so a layer cut
/// off by its buffer's end never leaves a step for a reverb tail to expose.
pub fn fade_end(b: &mut [f32], sr: f32, secs: f32) {
    let n = n_of(sr, secs).min(b.len()).max(1);
    let len = b.len();
    for k in 0..n {
        let g = (PI * 0.5 * k as f32 / n as f32).sin().powi(2);
        b[len - 1 - k] *= g;
    }
}

/// 8-line feedback delay network with a Hadamard mixing matrix and damped loops.
/// Returns a stereo pair `input.len() + tail` long (dry signal included). The
/// input's last 15 ms are faded out first.
pub fn reverb(input: &[f32], sr: f32, v: Verb) -> (Vec<f32>, Vec<f32>) {
    let mut faded = input.to_vec();
    fade_end(&mut faded, sr, 0.015);
    let input = &faded[..];
    const BASE_MS: [f32; 8] = [29.7, 37.1, 41.1, 43.7, 53.0, 59.3, 67.9, 73.3];
    let lens: Vec<usize> = BASE_MS.iter().map(|ms| (n_of(sr, ms * v.size / 1000.0).max(8)) | 1).collect();
    let gains: Vec<f32> = lens.iter().map(|&l| 10f32.powf(-3.0 * l as f32 / (v.t60.max(0.05) * sr))).collect();
    let mut lines: Vec<Vec<f32>> = lens.iter().map(|&l| vec![0.0; l]).collect();
    let mut idx = [0usize; 8];
    let mut lp = [0.0f32; 8];
    let da = onepole_a(v.damp, sr);
    let pre = n_of(sr, v.predelay);
    let tail = n_of(sr, v.t60 * 1.1) + pre;
    let n = input.len() + tail;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut x = [0.0f32; 8];
    let norm = 1.0 / 8f32.sqrt();
    for i in 0..n {
        let dry = input.get(i).copied().unwrap_or(0.0);
        let inp = if i >= pre { input.get(i - pre).copied().unwrap_or(0.0) } else { 0.0 };
        for k in 0..8 {
            x[k] = lines[k][idx[k]];
        }
        // fast Walsh-Hadamard transform (orthogonal mixing)
        let mut h = 1;
        while h < 8 {
            for blk in (0..8).step_by(h * 2) {
                for j in blk..blk + h {
                    let (a, b) = (x[j], x[j + h]);
                    x[j] = a + b;
                    x[j + h] = a - b;
                }
            }
            h *= 2;
        }
        let (mut ol, mut or) = (0.0, 0.0);
        for k in 0..8 {
            let y = lines[k][idx[k]];
            if k % 2 == 0 {
                ol += y;
            } else {
                or += y;
            }
            let fb = x[k] * norm * gains[k];
            lp[k] += da * (fb - lp[k]);
            let sign = if k % 3 == 0 { -1.0 } else { 1.0 };
            lines[k][idx[k]] = lp[k] + inp * sign * 0.5;
            idx[k] = (idx[k] + 1) % lens[k];
        }
        l[i] = dry * v.dry + ol * v.wet * 0.5;
        r[i] = dry * v.dry + or * v.wet * 0.5;
    }
    (l, r)
}

/// Mono reverb (left channel of the FDN) for positional sounds the mixer pans.
pub fn reverb_mono(input: &[f32], sr: f32, v: Verb) -> Vec<f32> {
    let (l, r) = reverb(input, sr, v);
    // mix a little of the right channel for density without collapsing the decorrelation
    l.iter().zip(&r).map(|(a, b)| a * 0.8 + b * 0.2).collect()
}

// ---------------------------------------------------------------------------
// Finishing
// ---------------------------------------------------------------------------

/// Remove DC with a gentle high-pass (mono).
pub fn dc_block(b: &mut [f32], sr: f32) {
    highpass1(b, 18.0, sr);
}

/// Trim trailing near-silence (below -70 dB of the peak), keeping a little room.
pub fn trim_tail(b: &mut Vec<f32>, channels: usize, sr: f32) {
    let p = peak(b);
    if p <= 0.0 {
        return;
    }
    let thr = p * 3e-4;
    let last = b.iter().rposition(|x| x.abs() > thr).unwrap_or(0);
    let keep = ((last / channels + 1) + n_of(sr, 0.01)) * channels;
    if keep < b.len() {
        b.truncate(keep);
    }
}

/// Raised-cosine fade in/out (interleaved buffer).
pub fn fades(b: &mut [f32], channels: usize, sr: f32, fade_in: f32, fade_out: f32) {
    let frames = b.len() / channels;
    let fi = n_of(sr, fade_in).min(frames / 2).max(1);
    let fo = n_of(sr, fade_out).min(frames / 2).max(1);
    for f in 0..fi {
        let g = (PI * 0.5 * f as f32 / fi as f32).sin().powi(2);
        for c in 0..channels {
            b[f * channels + c] *= g;
        }
    }
    for k in 0..fo {
        let f = frames - 1 - k;
        let g = (PI * 0.5 * k as f32 / fo as f32).sin().powi(2);
        for c in 0..channels {
            b[f * channels + c] *= g;
        }
    }
}

/// Remove any remaining DC offset with a Hann-shaped correction, so the
/// buffer's ends (already faded to zero) stay exactly where they are.
pub fn remove_dc(b: &mut [f32], channels: usize) {
    let frames = b.len() / channels.max(1);
    if frames < 4 {
        return;
    }
    let w = |i: usize| (PI * i as f32 / (frames - 1) as f32).sin().powi(2);
    let wsum: f64 = (0..frames).map(|i| w(i) as f64).sum();
    for c in 0..channels {
        let mean: f64 = (0..frames).map(|i| b[i * channels + c] as f64).sum::<f64>();
        let k = (mean / wsum) as f32;
        for i in 0..frames {
            b[i * channels + c] -= k * w(i);
        }
    }
}

/// Short-term loudness proxy: the maximum RMS over 50 ms windows.
pub fn short_rms(b: &[f32], channels: usize, sr: f32) -> f32 {
    let w = (n_of(sr, 0.05) * channels).max(channels);
    let mut best = 0.0f32;
    let mut i = 0;
    while i < b.len() {
        let end = (i + w).min(b.len());
        let s: f32 = b[i..end].iter().map(|x| x * x).sum();
        best = best.max((s / w as f32).sqrt());
        i += w / 2;
    }
    best
}

/// Scale to a short-term RMS target, never exceeding `max_peak`.
pub fn normalize(b: &mut [f32], channels: usize, sr: f32, target_rms: f32, max_peak: f32) {
    let r = short_rms(b, channels, sr);
    let p = peak(b);
    if r <= 1e-9 || p <= 1e-9 {
        return;
    }
    let g = (target_rms / r).min(max_peak / p);
    scale(b, g);
}

/// Interleave two channels.
pub fn interleave(l: &[f32], r: &[f32]) -> Vec<f32> {
    let n = l.len().max(r.len());
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        out.push(l.get(i).copied().unwrap_or(0.0));
        out.push(r.get(i).copied().unwrap_or(0.0));
    }
    out
}

/// Make a seamless loop of `len` samples from a buffer at least `len + xf` long
/// by crossfading its overhang onto the start (equal power).
pub fn make_loop(src: &[f32], len: usize, xf: usize) -> Vec<f32> {
    let mut out = src[..len].to_vec();
    for i in 0..xf.min(len).min(src.len().saturating_sub(len)) {
        let x = i as f32 / xf as f32;
        let (a, b) = ((x * PI * 0.5).sin(), (x * PI * 0.5).cos());
        out[i] = src[i] * a + src[len + i] * b;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resonator_amplitude_matches_mode_amp() {
        let sr = 48000.0;
        let mut d = vec![0.0; 4800];
        modal(&mut d, 0, sr, &[Mode { f: 440.0, t60: 2.0, amp: 0.5 }], &[1.0], 1.0);
        let p = peak(&d);
        assert!((p - 0.5).abs() < 0.02, "peak {p}");
    }

    #[test]
    fn loop_is_seamless() {
        let sr = 48000.0;
        let mut rng = Rng::new(3);
        let mut src = buf(sr, 1.2);
        noise_burst(&mut src, 0, sr, &mut rng, NoiseBurst { tau: 100.0, hold: 10.0, len: 1.2, filt: Filt::Lp, f0: 800.0, f1: 800.0, ..Default::default() });
        let len = n_of(sr, 1.0);
        let l = make_loop(&src, len, n_of(sr, 0.1));
        // the wrap from the last sample to the first is a normal neighbor step
        let jump = (l[len - 1] - l[0]).abs();
        let typical = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(jump <= typical * 1.01 + 1e-6, "jump {jump} vs max step {typical}");
    }

    #[test]
    fn reverb_is_stable() {
        let sr = 48000.0;
        let mut impulse = vec![0.0; 4800];
        impulse[0] = 1.0;
        let (l, r) = reverb(&impulse, sr, Verb { t60: 3.0, ..Default::default() });
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 2.0));
        // decays: the last 50 ms are far quieter than the first 200 ms
        let head = short_rms(&l[..n_of(sr, 0.2)], 1, sr);
        let tail = short_rms(&l[l.len() - n_of(sr, 0.05)..], 1, sr);
        assert!(tail < head * 0.01, "head {head} tail {tail}");
    }
}
