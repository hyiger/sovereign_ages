//! Ambience: seamless stereo loops (wind, insects, surf, distant industry,
//! battle din) and one-shot calls (birds, shore birds, a factory whistle).

use super::super::dsp::*;
use super::world::St;
use super::{finish_loop, finish_mono, pan_into, Sound, LOOP_SECS, LOOP_XF};
use std::f32::consts::TAU;

/// Smooth random control signal in about [-1, 1]: a few slow incommensurate sines.
struct Lfo {
    parts: [(f32, f32, f32); 4],
}

impl Lfo {
    fn new(rng: &Rng, lo: f32, hi: f32) -> Lfo {
        let mut parts = [(0.0, 0.0, 0.0); 4];
        for (i, p) in parts.iter_mut().enumerate() {
            *p = (rng.range(lo, hi) * (1.0 + i as f32 * 0.37), rng.f() * TAU, 1.0 / (1.0 + i as f32));
        }
        Lfo { parts }
    }
    fn at(&self, t: f32) -> f32 {
        let s: f32 = self.parts.iter().map(|(f, p, a)| (TAU * f * t + p).sin() * a).sum();
        s / 2.08
    }
}

fn loop_len() -> f32 {
    LOOP_SECS + LOOP_XF
}

pub fn wind(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let n = n_of(sr, len);
    let gust = Lfo::new(rng, 0.05, 0.16);
    let mut out = [vec![0.0f32; n], vec![0.0f32; n]];
    for (c, ch) in out.iter_mut().enumerate() {
        let body = Lfo::new(rng, 0.04, 0.2);
        let whistle = Lfo::new(rng, 0.03, 0.1);
        let mut src = Noise::new(Color::Pink);
        let (mut f1, mut f2, mut f3) = (Svf::default(), Svf::default(), Svf::default());
        let wf = rng.range(650.0, 1000.0);
        let lag = c as f32 * 0.4;
        for (i, x) in ch.iter_mut().enumerate() {
            let t = i as f32 / sr;
            let g = (0.55 + 0.45 * gust.at(t - lag)).max(0.05);
            let nz = src.next(rng);
            let (_, b1, _) = f1.run(nz, 330.0 * 2f32.powf(1.1 * body.at(t) + 0.6 * g), 0.8, sr);
            let (_, b2, _) = f2.run(nz, 900.0 * 2f32.powf(body.at(t * 1.3)), 1.8, sr);
            let (_, b3, _) = f3.run(nz, wf * 2f32.powf(0.3 * whistle.at(t)), 14.0, sr);
            *x = (b1 * 0.8 + b2 * 0.3) * g + b3 * 0.5 * g.powi(3);
        }
    }
    let [l, r] = out;
    finish_loop(l, r, sr)
}

pub fn insects(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let mut st = St::new(sr, len);
    // a faint high bed
    st.layer(0.0, 0.0, 0.04, |b, sr| {
        noise_burst(b, 0, sr, rng, NoiseBurst { attack: 0.5, hold: len, tau: 1.0, len, filt: Filt::Bp, f0: 6500.0, f1: 6500.0, q: 1.0, amp: 1.0, ..Default::default() });
    });
    // crickets: each voice repeats a chirp of a few pulses on its own rhythm
    for _ in 0..(4 + rng.int(3)) {
        let f = rng.range(4000.0, 5300.0);
        let pan = rng.range(-0.9, 0.9);
        let amp = rng.range(0.2, 0.6);
        let period = rng.range(0.55, 1.1);
        let pulses = 3 + rng.int(2) as usize;
        let prate = rng.range(30.0, 40.0);
        let mut v = buf(sr, len);
        let mut t = rng.range(0.0, period);
        while t < len - 0.2 {
            if rng.chance(0.85) {
                for p in 0..pulses {
                    let start = n_of(sr, t + p as f32 / prate);
                    let plen = n_of(sr, 0.017);
                    for i in 0..plen.min(v.len().saturating_sub(start)) {
                        let x = i as f32 / plen as f32;
                        let e = (x * std::f32::consts::PI).sin().powi(2);
                        v[start + i] += (TAU * f * (i as f32 / sr)).sin() * e;
                    }
                }
            }
            t += period * rng.range(0.9, 1.1);
        }
        pan_into(&mut st.l, &mut st.r, &v, 0, amp, pan);
    }
    finish_loop(st.l, st.r, sr)
}

pub fn waves(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let mut st = St::new(sr, len);
    // steady low surf, decorrelated per side
    for pan in [-0.8, 0.8] {
        st.layer(0.0, pan, 0.25, |b, sr| {
            noise_burst(b, 0, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.5, hold: len, tau: 1.0, len, filt: Filt::Lp, f0: 400.0, f1: 400.0, amp: 1.0, ..Default::default() });
        });
    }
    let mut t = rng.range(0.0, 1.5);
    while t < len {
        let rise = rng.range(1.0, 1.8);
        let pan = rng.range(-0.6, 0.6);
        let amp = rng.range(0.6, 1.0);
        st.layer(t, pan, amp, |b, sr| {
            // the swell building (and dying away under the crash), the crash, the wash running back
            let n = n_of(sr, rise).min(b.len());
            let fall = n_of(sr, 1.0);
            let mut f = Svf::default();
            let mut src = Noise::new(Color::Pink);
            for (i, x) in b.iter_mut().enumerate().take(n + fall) {
                let k = (i as f32 / n as f32).min(1.0);
                let e = if i < n { (k * std::f32::consts::FRAC_PI_2).sin().powi(2) } else { (-((i - n) as f32 / sr) / 0.15).exp() };
                let (lp, _, _) = f.run(src.next(rng), 250.0 + 1250.0 * k * k, 0.7, sr);
                *x += lp * e * 0.8;
            }
            noise_burst(b, n, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.05, tau: 0.5, len: 2.5, filt: Filt::Lp, f0: 3000.0, f1: 800.0, glide: 0.6, amp: 1.0, ..Default::default() });
            noise_burst(b, n + n_of(sr, 0.1), sr, rng, NoiseBurst { attack: 0.2, tau: 1.2, len: 4.0, filt: Filt::Bp, f0: 4000.0, f1: 3000.0, glide: 1.0, q: 0.7, amp: 0.3, ..Default::default() });
        });
        t += rng.range(4.5, 7.5);
    }
    finish_loop(st.l, st.r, sr)
}

pub fn industry(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let mut st = St::new(sr, len);
    // machinery drone
    st.layer(0.0, 0.0, 0.15, |b, sr| {
        let (mut s1, mut s2) = (Saw::default(), Saw::default());
        let mut f = Svf::default();
        let am = Lfo::new(rng, 0.1, 0.3);
        for (i, x) in b.iter_mut().enumerate() {
            let t = i as f32 / sr;
            let y = s1.next(41.0, sr) + 0.6 * s2.next(82.3, sr);
            let (lp, _, _) = f.run(y, 160.0, 0.7, sr);
            *x += lp * (0.7 + 0.3 * am.at(t));
        }
    });
    // a steam hammer, regular but not mechanical
    let period = rng.range(1.1, 1.4);
    let mut t = rng.range(0.0, period);
    while t < len {
        let pan = rng.range(-0.3, 0.3);
        st.layer(t, pan, 0.4, |b, sr| {
            sweep(b, 0, sr, 60.0, 40.0, 0.03, 0.002, 0.08, 1.0);
            noise_burst(b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.05, len: 0.3, filt: Filt::Lp, f0: 400.0, f1: 400.0, amp: 0.8, ..Default::default() });
        });
        t += period * rng.range(0.95, 1.05);
    }
    // clanks and distant traffic
    let mut t = rng.exp(3.0);
    while t < len {
        let pan = rng.range(-0.8, 0.8);
        st.layer(t, pan, 0.2, |b, sr| strike(b, 0, sr, rng, rng.range(300.0, 700.0), &PLATE, 0.4, 0.8, 0.7, 0.5, 5000.0, 1.0));
        t += rng.exp(3.0);
    }
    for pan in [-0.7, 0.7] {
        st.layer(0.0, pan, 0.3, |b, sr| {
            let am = Lfo::new(rng, 0.05, 0.2);
            let mut src = Noise::new(Color::Brown);
            let mut f = Svf::default();
            for (i, x) in b.iter_mut().enumerate() {
                let (lp, _, _) = f.run(src.next(rng), 350.0, 0.7, sr);
                *x += lp * (0.6 + 0.4 * am.at(i as f32 / sr));
            }
        });
    }
    lowpass1(&mut st.l, 1500.0, sr);
    lowpass1(&mut st.r, 1500.0, sr);
    let (l, r) = super::reverb_st(&st.l, &st.r, sr, Verb { size: 2.4, t60: 2.0, damp: 2000.0, predelay: 0.05, wet: 0.6, dry: 0.5 });
    finish_loop(l, r, sr)
}

/// Distant melee: many small clashes and knocks, muffled and reverberant.
pub fn bed_melee(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let mut st = St::new(sr, len);
    let mut t = rng.exp(1.0 / 18.0);
    while t < len {
        let pan = rng.range(-0.9, 0.9);
        let a = rng.range(0.05, 0.2);
        if rng.chance(0.72) {
            st.layer(t, pan, a, |b, sr| strike(b, 0, sr, rng, rng.range(600.0, 1400.0), &BAR, 0.25, 0.7, 0.6, 0.5, 8000.0, 1.0));
        } else {
            st.layer(t, pan, a * 1.4, |b, sr| strike(b, 0, sr, rng, rng.range(150.0, 300.0), &WOOD, 0.1, 0.7, 0.6, 1.5, 3000.0, 1.0));
        }
        t += rng.exp(1.0 / 24.0);
    }
    for pan in [-0.6, 0.6] {
        st.layer(0.0, pan, 0.25, |b, sr| {
            let am = Lfo::new(rng, 0.3, 0.9);
            let mut src = Noise::new(Color::Pink);
            let mut f = Svf::default();
            for (i, x) in b.iter_mut().enumerate() {
                let (_, bp, _) = f.run(src.next(rng), 400.0, 0.8, sr);
                *x += bp * (0.6 + 0.4 * am.at(i as f32 / sr));
            }
        });
    }
    lowpass1(&mut st.l, 3500.0, sr);
    lowpass1(&mut st.r, 3500.0, sr);
    let (l, r) = super::reverb_st(&st.l, &st.r, sr, Verb { size: 2.0, t60: 1.6, damp: 3000.0, predelay: 0.03, wet: 0.5, dry: 0.7 });
    finish_loop(l, r, sr)
}

/// Distant gunfire: scattered shots, short bursts and the odd far boom.
pub fn bed_gunfire(sr: f32, rng: &Rng) -> Sound {
    let len = loop_len();
    let mut st = St::new(sr, len);
    let mut t = rng.exp(1.0 / 9.0);
    while t < len {
        let pan = rng.range(-0.9, 0.9);
        let burst = if rng.chance(0.12) { 3 + rng.int(4) } else { 1 };
        let a = rng.range(0.1, 0.4);
        st.layer(t, pan, a, |b, sr| {
            for k in 0..burst {
                let at = n_of(sr, k as f32 * 0.09);
                noise_burst(b, at, sr, rng, NoiseBurst { attack: 0.0005, tau: 0.02, len: 0.2, filt: Filt::Lp, f0: 3000.0, f1: 900.0, glide: 0.03, amp: 1.0, ..Default::default() });
                sweep(b, at, sr, 80.0, 45.0, 0.03, 0.001, 0.04, 0.5);
            }
        });
        t += rng.exp(1.0 / 10.0);
    }
    let mut t = rng.exp(3.0);
    while t < len {
        let pan = rng.range(-0.7, 0.7);
        st.layer(t, pan, 0.35, |b, sr| {
            sweep(b, 0, sr, 60.0, 28.0, 0.1, 0.004, 0.3, 1.0);
            noise_burst(b, 0, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.01, tau: 0.5, len: 2.0, filt: Filt::Lp, f0: 300.0, f1: 300.0, amp: 0.8, ..Default::default() });
        });
        t += rng.exp(3.0);
    }
    lowpass1(&mut st.l, 2500.0, sr);
    lowpass1(&mut st.r, 2500.0, sr);
    let (l, r) = super::reverb_st(&st.l, &st.r, sr, Verb { size: 2.6, t60: 2.2, damp: 2500.0, predelay: 0.05, wet: 0.6, dry: 0.6 });
    finish_loop(l, r, sr)
}

/// A whistled note gliding from `f0` to `f1` (log-linear), with a soft harmonic.
fn whistle(b: &mut [f32], at: usize, sr: f32, f0: f32, f1: f32, dur: f32, amp: f32) {
    let n = n_of(sr, dur).min(b.len().saturating_sub(at));
    let mut ph = 0.0f32;
    for i in 0..n {
        let x = i as f32 / n.max(1) as f32;
        let f = f0 * (f1 / f0).powf(x);
        ph = (ph + f / sr).fract();
        let e = (x * std::f32::consts::PI).sin().powf(1.5);
        b[at + i] += ((ph * TAU).sin() + 0.1 * (ph * 2.0 * TAU).sin()) * e * amp;
    }
}

/// Bird calls: six different species-like patterns, all synthetic.
pub fn bird(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 1.0);
    let k = rng.range(0.92, 1.08);
    match var % 6 {
        0 => {
            whistle(&mut b, 0, sr, 2900.0 * k, 3300.0 * k, 0.12, 1.0);
            whistle(&mut b, n_of(sr, 0.18), sr, 2600.0 * k, 2550.0 * k, 0.15, 0.9);
        }
        1 => {
            // trill
            let n = n_of(sr, 0.45);
            let mut ph = 0.0f32;
            for i in 0..n {
                let t = i as f32 / sr;
                let f = 4200.0 * k * (1.0 - 0.1 * t / 0.45);
                ph = (ph + f / sr).fract();
                let am = (0.5 + 0.5 * (TAU * 26.0 * t).sin()).powi(2);
                b[i] += (ph * TAU).sin() * am * env_bell(t, 0.45, 0.3);
            }
        }
        2 => {
            for j in 0..(4 + rng.int(3)) {
                whistle(&mut b, n_of(sr, j as f32 * 0.09), sr, 2400.0 * k, 4400.0 * k, 0.04, 0.8);
            }
        }
        3 => {
            // warble
            let n = n_of(sr, 0.55);
            let mut ph = 0.0f32;
            for i in 0..n {
                let t = i as f32 / sr;
                let f = 3100.0 * k + 350.0 * (TAU * 13.0 * t).sin();
                ph = (ph + f / sr).fract();
                b[i] += (ph * TAU).sin() * env_bell(t, 0.55, 0.4);
            }
        }
        4 => {
            let mut f = 3800.0 * k;
            for j in 0..5 {
                whistle(&mut b, n_of(sr, j as f32 * 0.09), sr, f, f * 0.97, 0.07, 0.8);
                f *= 0.93;
            }
        }
        _ => {
            whistle(&mut b, 0, sr, 6200.0 * k, 5600.0 * k, 0.03, 0.7);
            whistle(&mut b, n_of(sr, 0.12), sr, 6200.0 * k, 5600.0 * k, 0.03, 0.7);
        }
    }
    let b = reverb_mono(&b, sr, Verb { size: 1.4, t60: 0.9, damp: 7000.0, predelay: 0.015, wet: 0.15, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn shore_bird(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 1.0);
    let base = if var == 0 { 2400.0 } else { 2800.0 } * rng.range(0.95, 1.05);
    for j in 0..3 {
        whistle(&mut b, n_of(sr, j as f32 * 0.18), sr, base, base * 0.87, 0.12, 0.9);
    }
    let b = reverb_mono(&b, sr, Verb { size: 1.8, t60: 1.2, damp: 6000.0, predelay: 0.02, wet: 0.2, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn factory_whistle(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 2.0);
    let n = n_of(sr, 1.6);
    let fs = [410.0, 517.0, 615.0].map(|f| f * rng.range(0.98, 1.02));
    let mut ph = [0.0f32; 3];
    let mut src = Noise::new(Color::White);
    let mut f = Svf::default();
    for (i, x) in b.iter_mut().enumerate().take(n) {
        let t = i as f32 / sr;
        let e = env_ahr(t, 0.15, 1.0, 0.4);
        let bend = 1.0 - 0.02 * (-t / 0.1).exp();
        let mut y = 0.0;
        for k in 0..3 {
            ph[k] = (ph[k] + fs[k] * bend / sr).fract();
            y += (ph[k] * TAU).sin();
        }
        let (_, bp, _) = f.run(src.next(rng), 1500.0, 1.0, sr);
        *x = (y * 0.3 + bp * 0.15) * e;
    }
    lowpass1(&mut b, 2500.0, sr);
    let b = reverb_mono(&b, sr, Verb { size: 2.6, t60: 2.0, damp: 2500.0, predelay: 0.06, wet: 0.5, dry: 0.6 });
    finish_mono(b, sr)
}
