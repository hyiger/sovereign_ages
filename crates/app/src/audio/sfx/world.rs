//! Economy, progress, fanfare and alert recipes. Short musical cues are built
//! from plain intervals and triads with original rhythms (no quotations);
//! brass is a filtered two-saw voice, drums are modal membranes, bells are
//! additive, gongs are dense plate modes.

use super::super::dsp::*;
use super::{finish_mono, finish_stereo, pan_into, reverb_st, Sound};

/// Stereo layer builder.
pub(super) struct St {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    pub sr: f32,
}

impl St {
    pub fn new(sr: f32, secs: f32) -> St {
        St { l: buf(sr, secs), r: buf(sr, secs), sr }
    }

    /// Render a mono layer starting at `at` seconds and pan it in.
    pub fn layer(&mut self, at: f32, pan: f32, gain: f32, f: impl FnOnce(&mut [f32], f32)) {
        let start = n_of(self.sr, at);
        if start >= self.l.len() {
            return;
        }
        let mut tmp = vec![0.0; self.l.len() - start];
        f(&mut tmp, self.sr);
        pan_into(&mut self.l, &mut self.r, &tmp, start, gain, pan);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn brass(&mut self, rng: &Rng, at: f32, midi: f32, dur: f32, amp: f32, bright: f32, pan: f32) {
        self.layer(at, pan, amp, |b, sr| brass(b, 0, sr, rng, midi_hz(midi), dur, 1.0, bright));
    }

    /// A brass chord swelling in over `swell` seconds.
    #[allow(clippy::too_many_arguments)]
    pub fn swell(&mut self, rng: &Rng, at: f32, notes: &[f32], dur: f32, swell: f32, amp: f32, bright: f32) {
        for (i, m) in notes.iter().enumerate() {
            let pan = if notes.len() > 1 { -0.5 + i as f32 / (notes.len() - 1) as f32 } else { 0.0 };
            self.layer(at, pan, amp, |b, sr| {
                brass(b, 0, sr, rng, midi_hz(*m), dur, 1.0, bright);
                let n = n_of(sr, swell).max(1);
                for (k, x) in b.iter_mut().enumerate().take(n) {
                    let e = k as f32 / n as f32;
                    *x *= e * e;
                }
            });
        }
    }

    pub fn drum(&mut self, rng: &Rng, at: f32, f0: f32, t60: f32, drop: f32, amp: f32, pan: f32) {
        self.layer(at, pan, amp, |b, sr| drum(b, 0, sr, rng, f0, t60, drop, 1.0, 0.25));
    }

    pub fn bell(&mut self, rng: &Rng, at: f32, f0: f32, t60: f32, amp: f32, pan: f32) {
        self.layer(at, pan, amp, |b, sr| bell(b, 0, sr, rng, f0, t60, 1.0));
    }

    pub fn chime(&mut self, at: f32, midi: f32, tau: f32, amp: f32, pan: f32) {
        self.layer(at, pan, amp, |b, sr| chime(b, 0, sr, midi_hz(midi), tau, 1.0));
    }

    /// Timpani roll from `from` to `to` seconds, crescendo, ending with an accent.
    pub fn roll(&mut self, rng: &Rng, from: f32, to: f32, f0: f32, amp: f32) {
        let mut t = from;
        while t < to {
            let x = (t - from) / (to - from).max(1e-3);
            let a = amp * (0.15 + 0.6 * x * x);
            let pan = if ((t * 16.0) as i32) % 2 == 0 { -0.15 } else { 0.15 };
            self.layer(t, pan, a, |b, sr| drum(b, 0, sr, rng, f0, 0.6, 0.05, 1.0, 0.15));
            t += 1.0 / 16.0;
        }
        self.drum(rng, to, f0, 1.4, 0.12, amp * 1.2, 0.0);
    }

    /// Cymbal-like swell (noise) peaking at `peak` seconds.
    pub fn cymbal(&mut self, rng: &Rng, start: f32, peak: f32, decay: f32, amp: f32) {
        let attack = (peak - start).max(0.05);
        for pan in [-0.5, 0.5] {
            self.layer(start, pan, amp, |b, sr| {
                noise_burst(b, 0, sr, rng, NoiseBurst { attack, tau: decay, len: attack + decay * 5.0, filt: Filt::Hp, f0: 5200.0, f1: 4000.0, glide: attack, q: 0.6, ..Default::default() });
            });
        }
    }

    pub fn gong(&mut self, rng: &Rng, at: f32, f0: f32, t60: f32, amp: f32) {
        self.layer(at, 0.0, amp, |b, sr| gong(b, sr, rng, f0, t60));
    }

    pub fn finish(self, v: Verb) -> Sound {
        let (l, r) = reverb_st(&self.l, &self.r, self.sr, v);
        finish_stereo(l, r, self.sr)
    }
}

/// Dense inharmonic plate: a gong.
fn gong(b: &mut [f32], sr: f32, rng: &Rng, f0: f32, t60: f32) {
    const R: [f32; 12] = [1.0, 1.594, 2.136, 2.296, 2.653, 2.918, 3.156, 3.501, 4.06, 4.61, 5.23, 6.02];
    let m = modes(f0, &R, t60, 0.88, 0.86, rng, 0.004);
    let e = exciter(sr, 9.0, 1400.0, rng);
    modal(b, 0, sr, &m, &e, 1.0);
    sweep(b, 0, sr, f0 * 0.9, f0 * 0.7, 0.05, 0.002, 0.15, 0.4);
}

const HALL: Verb = Verb { size: 1.6, t60: 2.2, damp: 5000.0, predelay: 0.02, wet: 0.3, dry: 1.0 };
const ROOM: Verb = Verb { size: 0.9, t60: 1.0, damp: 6000.0, predelay: 0.012, wet: 0.2, dry: 1.0 };

pub fn build_place(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.9);
    let blows = 2 + rng.int(2) as usize;
    let f = rng.range(300.0, 420.0);
    for k in 0..blows {
        let at = n_of(sr, k as f32 * 0.17 + rng.s().abs() * 0.015);
        let fk = f * (1.0 - 0.06 * k as f32);
        noise_burst(&mut b, at, sr, rng, NoiseBurst { tau: 0.002, len: 0.015, filt: Filt::Hp, f0: 2000.0, f1: 2000.0, amp: 0.6, ..Default::default() });
        strike(&mut b, at, sr, rng, fk, &WOOD, 0.07, 0.7, 0.6, 0.8, 5000.0, 0.9);
        sweep(&mut b, at, sr, 100.0, 70.0, 0.02, 0.001, 0.03, 0.5);
    }
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.6, damp: 5000.0, predelay: 0.01, wet: 0.12, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn hammer(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.4);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.0015, len: 0.012, filt: Filt::Hp, f0: 2500.0, f1: 2500.0, amp: 0.5, ..Default::default() });
    strike(&mut b, 0, sr, rng, rng.range(220.0, 480.0), &WOOD, rng.range(0.05, 0.09), 0.7, 0.6, 0.7, 5000.0, 1.0);
    strike(&mut b, 0, sr, rng, rng.range(2600.0, 3400.0), &PLATE, 0.05, 0.7, 0.5, 0.3, 9000.0, 0.15);
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.5, damp: 5000.0, predelay: 0.01, wet: 0.1, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn saw(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.0);
    for stroke in 0..2 {
        let start = n_of(sr, stroke as f32 * 0.42);
        let k = if stroke == 0 { 1.0 } else { 0.85 };
        let fc = rng.range(2600.0, 3400.0) * k;
        let tooth = rng.range(90.0, 130.0) * k;
        let n = n_of(sr, 0.36).min(b.len().saturating_sub(start));
        let mut f = Svf::default();
        let mut lf = Svf::default();
        let mut src = Noise::new(Color::White);
        for i in 0..n {
            let t = i as f32 / sr;
            let x = src.next(rng);
            let (_, bp, _) = f.run(x, fc, 2.5, sr);
            let (lp, _, _) = lf.run(x, 400.0, 0.7, sr);
            let am = (0.5 + 0.5 * (std::f32::consts::TAU * tooth * t).sin()).powi(2);
            b[start + i] += (bp * am + lp * 0.2) * env_ahr(t, 0.06, 0.22, 0.08);
        }
    }
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.5, damp: 5000.0, predelay: 0.01, wet: 0.1, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn rivet(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.8);
    let hits = if var == 2 { 6 } else { 1 };
    let f = rng.range(400.0, 700.0);
    for k in 0..hits {
        let at = n_of(sr, k as f32 * 0.04);
        let a = if k == 0 { 1.0 } else { 0.5 };
        noise_burst(&mut b, at, sr, rng, NoiseBurst { tau: 0.0015, len: 0.01, filt: Filt::Hp, f0: 3000.0, f1: 3000.0, amp: 0.5 * a, ..Default::default() });
        strike(&mut b, at, sr, rng, f * rng.range(0.98, 1.02), &PLATE, rng.range(0.25, 0.35), 0.8, 0.7, 0.4, 9000.0, a);
    }
    let b = reverb_mono(&b, sr, Verb { size: 1.0, t60: 0.8, damp: 5000.0, predelay: 0.012, wet: 0.15, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn build_complete(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut st = St::new(sr, 2.6);
    st.layer(0.0, 0.0, 1.0, |b, sr| {
        strike(b, 0, sr, rng, 180.0, &WOOD, 0.12, 0.7, 0.6, 2.0, 2500.0, 1.0);
        strike(b, n_of(sr, 0.09), sr, rng, 260.0, &WOOD, 0.1, 0.7, 0.6, 1.5, 3000.0, 0.8);
    });
    let (n1, n2) = if var == 0 { (72.0, 79.0) } else { (74.0, 81.0) };
    st.chime(0.16, n1, 0.35, 0.7, -0.3);
    st.chime(0.3, n2, 0.6, 0.7, 0.3);
    st.finish(Verb { size: 1.2, t60: 1.4, damp: 6000.0, predelay: 0.015, wet: 0.25, dry: 1.0 })
}

/// Tuned wooden bar (marimba-like) note.
fn bar_note(b: &mut [f32], sr: f32, rng: &Rng, midi: f32) {
    strike(b, 0, sr, rng, midi_hz(midi), &MARIMBA, 0.8, 0.4, 0.35, 2.0, 2500.0, 1.0);
}

pub fn train_civilian(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut st = St::new(sr, 1.3);
    let (a, b2) = if var == 0 { (72.0, 76.0) } else { (74.0, 78.0) };
    st.layer(0.0, -0.2, 1.0, |b, sr| bar_note(b, sr, rng, a));
    st.layer(0.12, 0.2, 0.9, |b, sr| bar_note(b, sr, rng, b2));
    st.finish(ROOM)
}

pub fn train_infantry(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut st = St::new(sr, 1.4);
    let root = if var == 0 { 50.0 } else { 48.0 };
    st.brass(rng, 0.0, root, 0.12, 0.8, 0.55, 0.0);
    st.brass(rng, 0.16, root + 7.0, 0.38, 0.8, 0.6, 0.0);
    st.drum(rng, 0.0, 140.0, 0.25, 0.2, 0.3, 0.0);
    st.finish(HALL)
}

/// Hoof on hard ground.
fn clop(b: &mut [f32], at: usize, sr: f32, rng: &Rng, f: f32, amp: f32) {
    strike(b, at, sr, rng, f, &[1.0, 2.2, 3.1], 0.05, 0.7, 0.5, 0.8, 4000.0, amp);
    noise_burst(b, at, sr, rng, NoiseBurst { tau: 0.004, len: 0.03, filt: Filt::Lp, f0: 2000.0, f1: 2000.0, amp: amp * 0.5, ..Default::default() });
}

pub fn train_cavalry(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut st = St::new(sr, 1.5);
    let root = if var == 0 { 55.0 } else { 57.0 };
    for (i, iv) in [0.0, 4.0, 7.0].iter().enumerate() {
        st.brass(rng, i as f32 * 0.11, root + iv, 0.09, 0.7, 0.65, 0.0);
    }
    st.brass(rng, 0.33, root + 12.0, 0.35, 0.7, 0.7, 0.0);
    st.layer(0.0, 0.25, 0.5, |b, sr| {
        for k in 0..3 {
            clop(b, n_of(sr, k as f32 * 0.14), sr, rng, rng.range(380.0, 480.0), 1.0);
        }
    });
    st.finish(HALL)
}

pub fn train_siege(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.6);
    st.brass(rng, 0.0, 41.0, 0.6, 1.0, 0.35, 0.0);
    st.layer(0.1, 0.3, 0.5, |b, sr| creak(b, 0, sr, rng, 0.35, 30.0, 70.0, 420.0, 1.0));
    st.finish(HALL)
}

pub fn train_ship(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 2.2);
    st.bell(rng, 0.0, 900.0, 1.6, 1.0, -0.1);
    st.bell(rng, 0.35, 900.0, 1.6, 0.85, 0.1);
    st.finish(ROOM)
}

pub fn train_aircraft(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.3);
    engine(&mut b, 0, sr, rng, 1.2, |t| 15.0 + 60.0 * (t / 0.5).min(1.0), &[(180.0, 0.03), (420.0, 0.02), (900.0, 0.015)], |t| env_ahr(t, 0.05, 0.6, 0.4), 1.0);
    let b = reverb_mono(&b, sr, ROOM);
    finish_mono(b, sr)
}

pub fn train_vehicle(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.3);
    engine(&mut b, 0, sr, rng, 1.2, |t| 10.0 + 18.0 * (t / 0.4).min(1.0), &[(120.0, 0.04), (300.0, 0.03), (700.0, 0.02)], |t| env_ahr(t, 0.04, 0.65, 0.4), 1.0);
    strike(&mut b, n_of(sr, 0.05), sr, rng, 500.0, &PLATE, 0.2, 0.7, 0.6, 0.4, 7000.0, 0.3);
    let b = reverb_mono(&b, sr, ROOM);
    finish_mono(b, sr)
}

pub fn research_complete(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.4);
    st.bell(rng, 0.0, midi_hz(76.0), 2.5, 1.0, -0.1);
    st.chime(0.12, 88.0, 0.4, 0.25, 0.3);
    st.finish(HALL)
}

/// Era fanfare: grows from two natural horns (Founding) to a full brass choir
/// with timpani, cymbals and, in the Digital era, a bell shimmer. The key rises
/// one step per era.
pub fn era_fanfare(sr: f32, rng: &Rng, era: u8) -> Sound {
    let e = era.min(7) as f32;
    let root = 50.0 + e;
    let hold = 1.5 + e * 0.12;
    let call_end = 0.66;
    let mut st = St::new(sr, call_end + hold + 1.2);
    let bright = 0.45 + e * 0.06;
    // the call: short-short-long on the root, a leap to the fifth, the octave held
    for &(t, d, iv) in &[(0.0, 0.1, 0.0), (0.14, 0.1, 0.0), (0.28, 0.32, 7.0), (call_end, hold, 12.0)] {
        st.brass(rng, t, root + iv, d, 0.5, bright, -0.25);
        st.brass(rng, t + 0.004, root + iv - 12.0, d, 0.35, bright * 0.8, 0.25);
    }
    if era >= 2 {
        st.brass(rng, call_end, root - 12.0, hold, 0.35, 0.4, 0.0);
        st.brass(rng, call_end, root - 5.0, hold, 0.3, 0.4, 0.1);
    }
    if era >= 4 {
        st.brass(rng, call_end, root + 16.0, hold, 0.28, 0.8, 0.45);
        st.brass(rng, call_end, root + 19.0, hold, 0.22, 0.8, -0.45);
    }
    if era >= 6 {
        st.brass(rng, call_end, root + 24.0, hold * 0.9, 0.16, 0.9, 0.3);
        st.brass(rng, call_end, root + 4.0, hold, 0.25, 0.6, -0.3);
    }
    // frame drum on the pickups
    for &t in &[0.0, 0.14, 0.28] {
        st.drum(rng, t, 130.0, 0.3, 0.2, 0.35, 0.0);
    }
    if era >= 2 {
        st.roll(rng, call_end - 0.35, call_end, midi_hz(root - 12.0), 0.6);
    } else {
        st.drum(rng, call_end, 95.0, 0.8, 0.2, 0.7, 0.0);
    }
    if era >= 4 {
        st.cymbal(rng, call_end - 0.5, call_end, 0.6, 0.12);
    }
    if era >= 7 {
        for (i, iv) in [24.0, 28.0, 31.0, 36.0, 40.0].iter().enumerate() {
            st.chime(call_end + 0.15 + i as f32 * 0.09, root + iv, 0.5, 0.18, -0.6 + i as f32 * 0.3);
        }
    }
    st.finish(Verb { t60: 2.2 + e * 0.1, ..HALL })
}

pub fn city_founded(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.0);
    for (i, t) in [0.0, 0.25, 0.5].iter().enumerate() {
        st.drum(rng, *t, 70.0, 0.6, 0.25, 0.6 + 0.15 * i as f32, 0.0);
    }
    for (m, p) in [(50.0, -0.3), (57.0, 0.0), (62.0, 0.3)] {
        st.brass(rng, 0.75, m, 0.9, 0.45, 0.55, p);
    }
    st.bell(rng, 0.75, midi_hz(74.0), 2.0, 0.5, 0.0);
    st.finish(HALL)
}

pub fn coins(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.9);
    let n = 3 + rng.int(4) as usize;
    let mut t = 0.0;
    for k in 0..n {
        let a = 1.0 - k as f32 / (n as f32 + 1.0);
        strike(&mut b, n_of(sr, t), sr, rng, rng.range(2500.0, 4200.0), &PLATE, rng.range(0.15, 0.3), 0.8, 0.7, 0.25, 12000.0, a);
        t += rng.range(0.03, 0.09);
    }
    let b = reverb_mono(&b, sr, Verb { size: 0.7, t60: 0.6, damp: 7000.0, predelay: 0.008, wet: 0.12, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn rare_claimed(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.0);
    for (i, iv) in [0.0, 2.0, 4.0, 7.0, 9.0, 12.0].iter().enumerate() {
        st.chime(i as f32 * 0.07, 79.0 + iv, 0.45, 0.6, -0.6 + i as f32 * 0.24);
    }
    st.finish(Verb { size: 1.4, t60: 2.2, damp: 7000.0, predelay: 0.02, wet: 0.35, dry: 1.0 })
}

pub fn wonder_complete(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 6.5);
    st.gong(rng, 0.0, 85.0, 4.5, 0.9);
    st.drum(rng, 0.0, 55.0, 1.5, 0.2, 1.0, 0.0);
    st.swell(rng, 0.3, &[48.0, 55.0, 60.0, 64.0, 67.0], 3.5, 1.0, 0.35, 0.6);
    for (i, m) in [84.0, 81.0, 79.0, 76.0, 72.0, 67.0].iter().enumerate() {
        st.bell(rng, 1.2 + i as f32 * 0.22, midi_hz(*m), 2.2, 0.35, if i % 2 == 0 { -0.4 } else { 0.4 });
    }
    st.roll(rng, 3.0, 3.8, midi_hz(36.0), 0.5);
    st.finish(Verb { size: 2.0, t60: 3.5, damp: 4500.0, predelay: 0.03, wet: 0.32, dry: 1.0 })
}

pub fn government_chosen(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 4.2);
    st.gong(rng, 0.0, 120.0, 3.0, 0.7);
    for (m, p) in [(53.0, -0.3), (57.0, 0.0), (60.0, 0.3)] {
        st.brass(rng, 0.25, m, 0.9, 0.4, 0.5, p);
    }
    for (m, p) in [(48.0, -0.4), (55.0, -0.1), (60.0, 0.1), (64.0, 0.4)] {
        st.brass(rng, 1.25, m, 1.8, 0.4, 0.55, p);
    }
    st.finish(HALL)
}

pub fn distant_gong(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.8);
    st.gong(rng, 0.0, 70.0, 3.5, 1.0);
    lowpass1(&mut st.l, 900.0, sr);
    lowpass1(&mut st.r, 900.0, sr);
    st.finish(Verb { size: 2.2, t60: 2.8, damp: 2500.0, predelay: 0.05, wet: 0.5, dry: 0.7 })
}

pub fn under_attack(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut st = St::new(sr, 2.3);
    if var == 1 {
        // ancient: war drums, then a low horn rising a minor third
        for (t, a) in [(0.0, 0.7), (0.17, 0.7), (0.34, 1.0)] {
            st.drum(rng, t, 65.0, 0.5, 0.3, a, 0.0);
        }
        for t in [0.085, 0.255] {
            st.drum(rng, t, 95.0, 0.3, 0.2, 0.4, 0.2);
        }
        st.brass(rng, 0.45, 45.0, 0.45, 0.8, 0.7, -0.1);
        st.brass(rng, 0.45, 40.0, 0.45, 0.4, 0.5, 0.1);
        st.brass(rng, 0.95, 48.0, 0.6, 0.8, 0.75, -0.1);
        st.brass(rng, 0.95, 43.0, 0.6, 0.4, 0.5, 0.1);
    } else {
        // modern: snare figure, then a high-low bugle alarm
        for (k, t) in [0.0, 0.12, 0.24, 0.36].iter().enumerate() {
            let a = 0.5 + 0.15 * k as f32;
            st.layer(*t, 0.0, a, |b, sr| {
                drum(b, 0, sr, rng, 180.0, 0.2, 0.1, 0.6, 0.2);
                noise_burst(b, 0, sr, rng, NoiseBurst { tau: 0.05, len: 0.25, filt: Filt::Bp, f0: 1800.0, f1: 1800.0, q: 0.8, amp: 0.8, ..Default::default() });
            });
        }
        for (i, m) in [64.0, 59.0, 64.0, 59.0].iter().enumerate() {
            let d = if i == 3 { 0.35 } else { 0.2 };
            st.brass(rng, 0.45 + i as f32 * 0.25, *m, d, 0.8, 0.9, 0.0);
        }
    }
    st.finish(Verb { t60: 1.8, ..HALL })
}

pub fn city_siege(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.8);
    for (i, t) in [0.0, 0.5, 1.0, 1.5].iter().enumerate() {
        st.bell(rng, *t, 520.0, 2.2, 1.0 - 0.06 * i as f32, if i % 2 == 0 { -0.15 } else { 0.15 });
    }
    let mut t = 0.0;
    while t < 2.0 {
        let a = 0.1 + 0.3 * t / 2.0;
        st.drum(rng, t, 60.0, 0.4, 0.05, a, 0.0);
        t += 1.0 / 12.0;
    }
    st.finish(HALL)
}

pub fn city_captured(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 2.6);
    for (i, m) in [55.0, 59.0, 62.0].iter().enumerate() {
        st.brass(rng, i as f32 * 0.1, *m, 0.09, 0.7, 0.7, 0.0);
    }
    for (m, p) in [(67.0, 0.0), (55.0, -0.3), (59.0, 0.3)] {
        st.brass(rng, 0.3, m, 0.8, 0.6, 0.7, p);
    }
    st.drum(rng, 0.0, 90.0, 0.6, 0.2, 0.6, 0.0);
    st.drum(rng, 0.3, 75.0, 1.0, 0.2, 0.9, 0.0);
    st.cymbal(rng, 0.1, 0.3, 0.5, 0.1);
    st.finish(HALL)
}

pub fn city_lost(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 3.6);
    for (i, (m, d)) in [(50.0, 0.5), (46.0, 0.5), (43.0, 1.0)].iter().enumerate() {
        st.brass(rng, i as f32 * 0.55, *m, *d, 0.8, 0.4, 0.0);
        st.drum(rng, i as f32 * 0.55, 55.0, 0.8, 0.15, 0.6, 0.0);
    }
    st.gong(rng, 1.1, 75.0, 2.5, 0.35);
    st.finish(HALL)
}

pub fn victory(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 4.8);
    for (i, (m, d)) in [(55.0, 0.15), (60.0, 0.15), (64.0, 0.15), (67.0, 0.55)].iter().enumerate() {
        st.brass(rng, i as f32 * 0.19, *m, *d, 0.7, 0.75, -0.2);
        st.brass(rng, i as f32 * 0.19 + 0.004, *m - 12.0, *d, 0.4, 0.6, 0.2);
    }
    st.roll(rng, 0.7, 1.15, midi_hz(43.0), 0.6);
    for (m, p) in [(48.0, 0.0), (60.0, -0.4), (64.0, -0.15), (67.0, 0.15), (72.0, 0.4)] {
        st.brass(rng, 1.15, m, 1.9, 0.45, 0.75, p);
    }
    st.cymbal(rng, 0.7, 1.15, 0.8, 0.14);
    for (i, m) in [72.0, 76.0, 79.0, 84.0].iter().enumerate() {
        st.bell(rng, 1.25 + i as f32 * 0.12, midi_hz(*m), 1.8, 0.25, -0.5 + i as f32 * 0.33);
    }
    st.finish(Verb { t60: 2.8, ..HALL })
}

pub fn defeat(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 5.0);
    for (i, (m, d)) in [(45.0, 0.75), (44.0, 0.75), (40.0, 1.6)].iter().enumerate() {
        st.brass(rng, i as f32 * 0.8, *m, *d, 0.8, 0.35, 0.0);
        st.drum(rng, i as f32 * 0.8, 50.0, 1.0, 0.1, 0.6, 0.0);
    }
    for (m, p) in [(40.0, 0.0), (43.0, -0.35), (47.0, 0.35)] {
        st.brass(rng, 1.6, m, 1.8, 0.35, 0.3, p);
    }
    st.gong(rng, 1.6, 65.0, 3.0, 0.5);
    st.finish(Verb { t60: 2.8, ..HALL })
}
