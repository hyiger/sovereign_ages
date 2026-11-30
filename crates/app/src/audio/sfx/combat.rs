//! Combat recipes: weapons by era, impacts, deaths, vehicles. All mono (the
//! mixer pans them in the world) with a little baked room or outdoor reverb.

use super::super::dsp::*;
use super::{finish_mono, Sound};
use std::f32::consts::{PI, TAU};

/// Scale so the peak is `p` (before saturation, so the drive means the same thing everywhere).
fn norm_peak(b: &mut [f32], p: f32) {
    let m = peak(b);
    if m > 1e-9 {
        scale(b, p / m);
    }
}

#[allow(clippy::too_many_arguments)]
/// Arrow-shaft / spear quiver: a sine with a slow beat, decaying.
fn quiver(b: &mut [f32], at: usize, sr: f32, f: f32, beat: f32, tau: f32, amp: f32) {
    let n = n_of(sr, tau * 6.0).min(b.len().saturating_sub(at));
    for i in 0..n {
        let t = i as f32 / sr;
        b[at + i] += (TAU * f * t).sin() * (0.55 + 0.45 * (TAU * beat * t).cos()) * (-t / tau).exp() * amp * (t / 0.002).min(1.0);
    }
}

#[allow(clippy::too_many_arguments)]
/// A gunshot without reverb: supersonic crack (N-wave), bright report, powder body and thump.
fn shot(b: &mut [f32], at: usize, sr: f32, rng: &Rng, body: f32, bright: f32, amp: f32) {
    let w = n_of(sr, 0.0004).max(2);
    for i in 0..w {
        let x = (PI * i as f32 / w as f32).sin() * amp * 0.9;
        if at + i < b.len() {
            b[at + i] += x;
        }
        if at + w + i < b.len() {
            b[at + w + i] -= x;
        }
    }
    noise_burst(b, at, sr, rng, NoiseBurst { attack: 0.0002, tau: 0.004, len: 0.04, filt: Filt::Hp, f0: 2500.0 * bright, f1: 2500.0 * bright, amp: amp * 0.8, ..Default::default() });
    noise_burst(
        b,
        at,
        sr,
        rng,
        NoiseBurst { color: Color::Pink, attack: 0.0005, tau: 0.02 + 0.03 * body, len: 0.4, filt: Filt::Lp, f0: 5000.0 * bright, f1: 1000.0, glide: 0.03, amp: amp * (0.5 + 0.4 * body), ..Default::default() },
    );
    sweep(b, at, sr, 90.0, 45.0, 0.03, 0.001, 0.03 + 0.04 * body, amp * 0.6 * body);
}

/// Heavy gun blast without reverb (cannon, artillery, naval guns). `depth` > 1 is bigger and lower.
fn boom(b: &mut [f32], at: usize, sr: f32, rng: &Rng, depth: f32) {
    noise_burst(b, at, sr, rng, NoiseBurst { attack: 0.0003, tau: 0.004, len: 0.03, filt: Filt::Hp, f0: 2000.0, f1: 2000.0, amp: 0.6, ..Default::default() });
    noise_burst(
        b,
        at,
        sr,
        rng,
        NoiseBurst { attack: 0.001, tau: 0.09 * depth, hold: 0.005, len: 1.2 * depth, filt: Filt::Lp, f0: 7000.0, f1: 350.0 / depth, glide: 0.07 * depth, q: 0.6, amp: 1.0, ..Default::default() },
    );
    sweep(b, at, sr, 95.0 / depth, 32.0 / depth.sqrt(), 0.08 * depth, 0.002, 0.22 * depth, 1.2);
    noise_burst(b, at, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.02, tau: 0.6 * depth, len: 2.6 * depth, filt: Filt::Lp, f0: 220.0, f1: 220.0, amp: 0.5, ..Default::default() });
}

pub fn melee_metal(sr: f32, rng: &Rng, steel: bool) -> Sound {
    let mut b = buf(sr, 0.9);
    let (f0, t60, fall, ampf, bright) = if steel { (rng.range(780.0, 1150.0), rng.range(0.55, 0.8), 0.72, 0.7, 9000.0) } else { (rng.range(480.0, 720.0), rng.range(0.25, 0.4), 0.6, 0.55, 5000.0) };
    // the two weapons meeting
    strike(&mut b, 0, sr, rng, f0, &BAR, t60, fall, ampf, 0.6, bright, 1.0);
    let f1 = f0 * rng.range(1.13, 1.42);
    strike(&mut b, n_of(sr, rng.range(0.0, 0.004)), sr, rng, f1, &BAR, t60 * 0.8, fall, ampf, 0.5, bright, 0.6);
    // contact transient and body weight
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.002, len: 0.02, filt: Filt::Hp, f0: 2500.0, f1: 2500.0, amp: 0.9, ..Default::default() });
    sweep(&mut b, 0, sr, 140.0, 90.0, 0.02, 0.001, 0.025, 0.35);
    if steel && rng.chance(0.7) {
        // a blade sliding off the other: "shing"
        noise_burst(
            &mut b,
            n_of(sr, 0.004),
            sr,
            rng,
            NoiseBurst { attack: 0.006, tau: 0.05, len: 0.25, filt: Filt::Bp, f0: 6500.0, f1: 3800.0, glide: 0.08, q: 3.0, amp: 0.35, ..Default::default() },
        );
    }
    if !steel {
        // shield thud
        strike(&mut b, 0, sr, rng, rng.range(110.0, 170.0), &WOOD, 0.12, 0.7, 0.6, 2.0, 1200.0, 0.8);
    }
    let b = reverb_mono(&b, sr, Verb { size: 0.6, t60: 0.6, damp: 6000.0, predelay: 0.008, wet: 0.12, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn melee_wood(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.5);
    strike(&mut b, 0, sr, rng, rng.range(180.0, 260.0), &WOOD, 0.09, 0.7, 0.6, 1.5, 4000.0, 1.0);
    strike(&mut b, n_of(sr, 0.002), sr, rng, rng.range(95.0, 140.0), &WOOD, 0.16, 0.7, 0.5, 3.0, 1500.0, 0.9);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.008, len: 0.05, filt: Filt::Lp, f0: 3000.0, f1: 1200.0, glide: 0.01, amp: 0.6, ..Default::default() });
    sweep(&mut b, 0, sr, 120.0, 70.0, 0.02, 0.001, 0.03, 0.4);
    let b = reverb_mono(&b, sr, Verb { size: 0.6, t60: 0.5, damp: 5000.0, predelay: 0.008, wet: 0.1, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn ram_impact(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.6);
    // the beam on the gate, the gate's planks, the shock in the ground
    strike(&mut b, 0, sr, rng, rng.range(55.0, 75.0), &WOOD, 0.45, 0.75, 0.6, 6.0, 900.0, 1.2);
    strike(&mut b, 0, sr, rng, rng.range(140.0, 200.0), &WOOD, 0.2, 0.7, 0.6, 3.0, 2000.0, 0.6);
    sweep(&mut b, 0, sr, 90.0, 38.0, 0.06, 0.002, 0.12, 0.8);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.05, len: 0.4, filt: Filt::Lp, f0: 2500.0, f1: 500.0, glide: 0.06, amp: 0.7, ..Default::default() });
    grains(&mut b, n_of(sr, 0.02), sr, rng, 0.6, 60.0, 5.0, 900.0, 3500.0, 0.03, 0.15);
    let b = reverb_mono(&b, sr, Verb { size: 1.0, t60: 1.2, damp: 3500.0, predelay: 0.012, wet: 0.22, dry: 1.0 });
    finish_mono(b, sr)
}

/// Arrow leaving the string: a short high whoosh.
#[allow(clippy::too_many_arguments)]
fn whoosh(b: &mut [f32], at: usize, sr: f32, rng: &Rng, hi: f32, lo: f32, tau: f32, amp: f32) {
    noise_burst(b, at, sr, rng, NoiseBurst { attack: 0.004, tau, len: tau * 5.0, filt: Filt::Bp, f0: hi, f1: lo, glide: tau * 1.4, q: 2.5, amp, ..Default::default() });
}

pub fn bow_release(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.5);
    pluck(&mut b, 0, sr, rng, rng.range(95.0, 140.0), 0.18, 0.35, 0.8);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.002, len: 0.01, filt: Filt::Bp, f0: 3500.0, f1: 3500.0, q: 1.5, amp: 0.3, ..Default::default() });
    whoosh(&mut b, n_of(sr, 0.006), sr, rng, 7000.0, 1800.0, 0.035, 0.5);
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.6, damp: 6000.0, predelay: 0.01, wet: 0.08, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn crossbow_release(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.45);
    strike(&mut b, 0, sr, rng, rng.range(1900.0, 2600.0), &PLATE, 0.04, 0.7, 0.6, 0.4, 9000.0, 0.6);
    strike(&mut b, 0, sr, rng, rng.range(350.0, 450.0), &WOOD, 0.06, 0.7, 0.5, 1.0, 3000.0, 0.7);
    pluck(&mut b, n_of(sr, 0.002), sr, rng, rng.range(65.0, 85.0), 0.12, 0.3, 0.8);
    whoosh(&mut b, n_of(sr, 0.008), sr, rng, 6000.0, 2000.0, 0.025, 0.45);
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.6, damp: 6000.0, predelay: 0.01, wet: 0.08, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn sling_release(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.7);
    // the pouch whirling: amplitude-modulated band-passed noise, speeding up
    let whirl = rng.range(0.32, 0.42);
    let n = n_of(sr, whirl);
    let mut f = Svf::default();
    let mut src = Noise::new(Color::Pink);
    let mut ph = 0.0f32;
    let fc = rng.range(500.0, 700.0);
    for i in 0..n {
        let t = i as f32 / sr;
        let x = t / whirl;
        ph += (5.0 + 5.0 * x) / sr;
        let am = (0.5 + 0.5 * (ph * TAU).sin()).powi(2);
        let (_, bp, _) = f.run(src.next(rng), fc * (1.0 + 0.4 * am), 3.0, sr);
        b[i] += bp * am * (0.3 + 0.7 * x) * 1.5;
    }
    noise_burst(&mut b, n, sr, rng, NoiseBurst { attack: 0.0003, tau: 0.003, len: 0.02, filt: Filt::Hp, f0: 3000.0, f1: 3000.0, amp: 0.8, ..Default::default() });
    whoosh(&mut b, n, sr, rng, 2500.0, 900.0, 0.04, 0.4);
    let b = reverb_mono(&b, sr, Verb { size: 0.8, t60: 0.5, damp: 6000.0, predelay: 0.01, wet: 0.07, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn arrow_impact(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.4);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.02, len: 0.12, filt: Filt::Lp, f0: 1200.0, f1: 500.0, glide: 0.02, amp: 0.8, ..Default::default() });
    sweep(&mut b, 0, sr, 170.0, 110.0, 0.02, 0.001, 0.03, 0.6);
    quiver(&mut b, n_of(sr, 0.003), sr, rng.range(200.0, 260.0), rng.range(28.0, 35.0), 0.06, 0.15);
    let b = reverb_mono(&b, sr, Verb { size: 0.6, t60: 0.4, damp: 5000.0, predelay: 0.006, wet: 0.06, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn arrow_wood(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.6);
    strike(&mut b, 0, sr, rng, rng.range(600.0, 900.0), &WOOD, 0.05, 0.7, 0.55, 0.6, 6000.0, 0.9);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.006, len: 0.04, filt: Filt::Lp, f0: 3000.0, f1: 3000.0, amp: 0.5, ..Default::default() });
    quiver(&mut b, n_of(sr, 0.002), sr, rng.range(180.0, 260.0), rng.range(22.0, 30.0), 0.15, 0.3);
    let b = reverb_mono(&b, sr, Verb { size: 0.6, t60: 0.4, damp: 5000.0, predelay: 0.006, wet: 0.06, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn musket_shot(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.0);
    let at = n_of(sr, 0.012);
    // flint and frizzen, then the charge
    strike(&mut b, 0, sr, rng, rng.range(2500.0, 3300.0), &PLATE, 0.02, 0.7, 0.6, 0.3, 9000.0, 0.06);
    noise_burst(&mut b, at, sr, rng, NoiseBurst { attack: 0.0004, tau: 0.035, hold: 0.002, len: 0.5, filt: Filt::Lp, f0: 9000.0, f1: 900.0, glide: 0.06, q: 0.6, amp: 1.0, ..Default::default() });
    noise_burst(&mut b, at, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.002, tau: 0.12, len: 0.8, filt: Filt::Lp, f0: 1500.0, f1: 300.0, glide: 0.1, amp: 0.7, ..Default::default() });
    sweep(&mut b, at, sr, rng.range(100.0, 120.0), 45.0, 0.05, 0.002, 0.09, 0.8);
    crackle(&mut b, at + n_of(sr, 0.01), sr, rng, 0.25, 400.0, 40.0, 3000.0, 0.25);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 2.5);
    let b = reverb_mono(&b, sr, Verb { size: 1.8, t60: 1.4, damp: 2500.0, predelay: 0.025, wet: 0.35, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn rifle_shot(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.6);
    let body = rng.range(0.6, 0.9);
    shot(&mut b, 0, sr, rng, body, rng.range(0.9, 1.2), 1.0);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 2.0);
    let b = reverb_mono(&b, sr, Verb { size: 2.2, t60: 1.6, damp: 3000.0, predelay: 0.035, wet: 0.4, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn mg_burst(sr: f32, rng: &Rng) -> Sound {
    let rounds = 6 + rng.int(3) as usize;
    let rate = rng.range(9.0, 12.0);
    let mut b = buf(sr, rounds as f32 / rate + 0.5);
    for k in 0..rounds {
        let t = k as f32 / rate + rng.s() * 0.004;
        shot(&mut b, n_of(sr, t.max(0.0)), sr, rng, rng.range(0.4, 0.6), 1.0, rng.range(0.75, 1.0));
    }
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 2.0);
    let b = reverb_mono(&b, sr, Verb { size: 2.0, t60: 1.2, damp: 3000.0, predelay: 0.03, wet: 0.3, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn flak_burst(sr: f32, rng: &Rng) -> Sound {
    let rounds = 3 + rng.int(2) as usize;
    let mut b = buf(sr, rounds as f32 * 0.4 + 0.8);
    for k in 0..rounds {
        let at = n_of(sr, k as f32 * 0.4 + rng.s().abs() * 0.02);
        sweep(&mut b, at, sr, 90.0, 40.0, 0.04, 0.001, 0.08, 0.8);
        noise_burst(&mut b, at, sr, rng, NoiseBurst { attack: 0.0005, tau: 0.04, len: 0.3, filt: Filt::Lp, f0: 3000.0, f1: 500.0, glide: 0.04, amp: 0.8, ..Default::default() });
        // the breech clanking for the next round
        strike(&mut b, at + n_of(sr, 0.2), sr, rng, rng.range(650.0, 800.0), &PLATE, 0.12, 0.7, 0.6, 0.5, 6000.0, 0.3);
    }
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 2.5);
    let b = reverb_mono(&b, sr, Verb { size: 2.0, t60: 1.5, damp: 2500.0, predelay: 0.03, wet: 0.3, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn aircraft_gun(sr: f32, rng: &Rng) -> Sound {
    let rounds = 11 + rng.int(4) as usize;
    let rate = rng.range(16.0, 20.0);
    let mut b = buf(sr, rounds as f32 / rate + 0.4);
    for k in 0..rounds {
        let t = k as f32 / rate + rng.s() * 0.002;
        shot(&mut b, n_of(sr, t.max(0.0)), sr, rng, 0.25, 1.3, rng.range(0.7, 1.0));
    }
    highpass1(&mut b, 250.0, sr);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 1.8);
    let b = reverb_mono(&b, sr, Verb { size: 2.4, t60: 1.0, damp: 3500.0, predelay: 0.04, wet: 0.25, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn cannon_boom(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 2.6);
    boom(&mut b, 0, sr, rng, rng.range(0.9, 1.1));
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    let b = reverb_mono(&b, sr, Verb { size: 2.5, t60: 2.2, damp: 1800.0, predelay: 0.04, wet: 0.35, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn artillery_boom(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 3.4);
    boom(&mut b, 0, sr, rng, rng.range(1.25, 1.45));
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    // rolling echoes off distant hills
    let mut echo = b.clone();
    lowpass1(&mut echo, 400.0, sr);
    let d1 = n_of(sr, rng.range(0.3, 0.42));
    let d2 = n_of(sr, rng.range(0.65, 0.85));
    mix_into(&mut b, &echo, d1, 0.3);
    mix_into(&mut b, &echo, d2, 0.15);
    let b = reverb_mono(&b, sr, Verb { size: 2.8, t60: 3.0, damp: 1500.0, predelay: 0.05, wet: 0.35, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn tank_cannon(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 2.2);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.0002, tau: 0.006, len: 0.04, filt: Filt::Hp, f0: 1800.0, f1: 1800.0, amp: 1.0, ..Default::default() });
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.0008, tau: 0.06, len: 0.8, filt: Filt::Lp, f0: 8000.0, f1: 500.0, glide: 0.05, amp: 0.9, ..Default::default() });
    sweep(&mut b, 0, sr, 110.0, 40.0, 0.06, 0.002, 0.18, 1.1);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    // the breech and the turret ringing
    let at = n_of(sr, rng.range(0.28, 0.34));
    strike(&mut b, at, sr, rng, rng.range(520.0, 680.0), &BAR, 0.3, 0.7, 0.7, 0.6, 6000.0, 0.35);
    noise_burst(&mut b, at + n_of(sr, 0.02), sr, rng, NoiseBurst { attack: 0.01, tau: 0.08, len: 0.3, filt: Filt::Hp, f0: 3000.0, f1: 3000.0, amp: 0.1, ..Default::default() });
    let b = reverb_mono(&b, sr, Verb { size: 2.2, t60: 1.8, damp: 2000.0, predelay: 0.04, wet: 0.3, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn catapult_release(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.6);
    creak(&mut b, 0, sr, rng, 0.22, 35.0, 90.0, rng.range(450.0, 600.0), 0.6);
    let at = n_of(sr, 0.2);
    // the arm slamming into its crossbar, the rope, the payload flying off
    strike(&mut b, at, sr, rng, rng.range(70.0, 95.0), &WOOD, 0.3, 0.7, 0.6, 5.0, 900.0, 1.2);
    noise_burst(&mut b, at, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.05, len: 0.3, filt: Filt::Lp, f0: 1200.0, f1: 300.0, glide: 0.04, amp: 0.6, ..Default::default() });
    pluck(&mut b, at, sr, rng, rng.range(55.0, 70.0), 0.35, 0.25, 0.6);
    noise_burst(
        &mut b,
        at + n_of(sr, 0.03),
        sr,
        rng,
        NoiseBurst { color: Color::Pink, attack: 0.08, tau: 0.15, len: 0.6, filt: Filt::Bp, f0: 300.0, f1: 1100.0, glide: 0.2, q: 1.5, amp: 0.3, ..Default::default() },
    );
    let b = reverb_mono(&b, sr, Verb { size: 1.2, t60: 1.0, damp: 3000.0, predelay: 0.012, wet: 0.18, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn ship_cannon(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 2.8);
    boom(&mut b, 0, sr, rng, rng.range(1.05, 1.2));
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    // the hull answering and the water slapping back
    strike(&mut b, n_of(sr, 0.01), sr, rng, rng.range(60.0, 80.0), &WOOD, 0.4, 0.7, 0.6, 6.0, 800.0, 0.4);
    noise_burst(&mut b, n_of(sr, 0.05), sr, rng, NoiseBurst { color: Color::Pink, tau: 0.08, len: 0.4, filt: Filt::Lp, f0: 900.0, f1: 900.0, amp: 0.3, ..Default::default() });
    let b = reverb_mono(&b, sr, Verb { size: 2.8, t60: 2.8, damp: 1500.0, predelay: 0.05, wet: 0.38, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn naval_gun(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 3.6);
    boom(&mut b, 0, sr, rng, rng.range(1.5, 1.7));
    sweep(&mut b, 0, sr, 50.0, 20.0, 0.2, 0.004, 0.4, 1.0);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    let b = reverb_mono(&b, sr, Verb { size: 3.0, t60: 3.8, damp: 1300.0, predelay: 0.06, wet: 0.35, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn rocket_launch(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.8);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.006, len: 0.04, filt: Filt::Hp, f0: 1500.0, f1: 1500.0, amp: 0.6, ..Default::default() });
    noise_burst(
        &mut b,
        0,
        sr,
        rng,
        NoiseBurst { color: Color::Pink, attack: 0.03, hold: rng.range(0.28, 0.4), tau: 0.25, len: 1.4, filt: Filt::Bp, f0: 350.0, f1: rng.range(2200.0, 3000.0), glide: 0.35, q: 1.2, amp: 1.0, ..Default::default() },
    );
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.02, hold: 0.3, tau: 0.2, len: 1.0, filt: Filt::Hp, f0: 4000.0, f1: 6000.0, glide: 0.3, amp: 0.25, ..Default::default() });
    crackle(&mut b, n_of(sr, 0.02), sr, rng, 0.7, 300.0, 120.0, 2500.0, 0.35);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 1.8);
    let b = reverb_mono(&b, sr, Verb { size: 1.6, t60: 1.2, damp: 3000.0, predelay: 0.02, wet: 0.25, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn torpedo_launch(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.5);
    sweep(&mut b, 0, sr, 80.0, 60.0, 0.05, 0.002, 0.06, 0.8);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.05, len: 0.3, filt: Filt::Lp, f0: 500.0, f1: 500.0, amp: 0.6, ..Default::default() });
    noise_burst(&mut b, n_of(sr, 0.02), sr, rng, NoiseBurst { attack: 0.01, tau: 0.12, len: 0.45, filt: Filt::Hp, f0: 2000.0, f1: 2000.0, amp: 0.25, ..Default::default() });
    bubbles(&mut b, n_of(sr, 0.05), sr, rng, 0.9, 40, 250.0, 900.0, 0.25);
    lowpass1(&mut b, 3500.0, sr);
    let b = reverb_mono(&b, sr, Verb { size: 1.0, t60: 0.8, damp: 3000.0, predelay: 0.01, wet: 0.15, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn explosion(sr: f32, rng: &Rng, size: f32) -> Sound {
    let mut b = buf(sr, 2.2 * size + 0.4);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.0003, tau: 0.005, len: 0.04, filt: Filt::Hp, f0: 1800.0, f1: 1800.0, amp: 0.7, ..Default::default() });
    noise_burst(
        &mut b,
        0,
        sr,
        rng,
        NoiseBurst { attack: 0.002, tau: 0.12 * size, hold: 0.01, len: 1.2 * size, filt: Filt::Lp, f0: 5000.0, f1: 300.0, glide: 0.12 * size, q: 0.6, amp: 1.0, ..Default::default() },
    );
    sweep(&mut b, 0, sr, 70.0 / size.sqrt(), 28.0, 0.1, 0.003, 0.3 * size, 1.1);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.03, tau: 0.7 * size, len: 2.2 * size, filt: Filt::Lp, f0: 250.0, f1: 250.0, amp: 0.55, ..Default::default() });
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 3.0);
    // dirt and stones raining back down
    grains(&mut b, n_of(sr, 0.08), sr, rng, 1.2 * size, 80.0, 6.0, 700.0, 4000.0, 0.025, 0.12);
    let b = reverb_mono(&b, sr, Verb { size: 2.2, t60: 2.0 * size, damp: 2000.0, predelay: 0.03, wet: 0.3, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn stone_impact(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.4);
    sweep(&mut b, 0, sr, rng.range(75.0, 95.0), 55.0, 0.03, 0.002, 0.08, 1.0);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.06, len: 0.4, filt: Filt::Lp, f0: 900.0, f1: 400.0, glide: 0.05, amp: 0.8, ..Default::default() });
    crackle(&mut b, 0, sr, rng, 0.12, 900.0, 400.0, 2500.0, 0.6);
    grains(&mut b, n_of(sr, 0.05), sr, rng, 0.9, 50.0, 5.0, 500.0, 2500.0, 0.03, 0.15);
    let b = reverb_mono(&b, sr, Verb { size: 1.2, t60: 0.9, damp: 3000.0, predelay: 0.012, wet: 0.15, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn siege_impact(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.8);
    strike(&mut b, 0, sr, rng, rng.range(90.0, 140.0), &WOOD, 0.3, 0.72, 0.6, 4.0, 1200.0, 1.0);
    crackle(&mut b, 0, sr, rng, 0.18, 1500.0, 300.0, 1600.0, 0.8);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.08, len: 0.6, filt: Filt::Lp, f0: 2500.0, f1: 400.0, glide: 0.08, amp: 0.6, ..Default::default() });
    sweep(&mut b, 0, sr, 75.0, 40.0, 0.05, 0.002, 0.12, 0.7);
    grains(&mut b, n_of(sr, 0.08), sr, rng, 1.4, 40.0, 3.0, 400.0, 2500.0, 0.04, 0.2);
    let b = reverb_mono(&b, sr, Verb { size: 1.4, t60: 1.4, damp: 3000.0, predelay: 0.015, wet: 0.24, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn bullet_impact(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.45);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.004, len: 0.03, filt: Filt::Bp, f0: rng.range(2200.0, 3000.0), f1: 2600.0, q: 1.2, amp: 0.7, ..Default::default() });
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.01, len: 0.05, filt: Filt::Lp, f0: 500.0, f1: 500.0, amp: 0.5, ..Default::default() });
    if var % 2 == 1 {
        // a ricochet whining away
        sweep(&mut b, n_of(sr, 0.004), sr, rng.range(3200.0, 3700.0), rng.range(1400.0, 1700.0), 0.12, 0.004, 0.08, 0.35);
    }
    let b = reverb_mono(&b, sr, Verb { size: 1.0, t60: 0.5, damp: 5000.0, predelay: 0.01, wet: 0.1, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn splash(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 1.4);
    sweep(&mut b, 0, sr, 95.0, 60.0, 0.03, 0.002, 0.05, 0.6);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.003, tau: 0.12, len: 0.6, filt: Filt::Bp, f0: 1600.0, f1: 450.0, glide: 0.12, q: 0.9, amp: 1.0, ..Default::default() });
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.01, tau: 0.2, len: 0.8, filt: Filt::Hp, f0: 3000.0, f1: 3000.0, amp: 0.15, ..Default::default() });
    bubbles(&mut b, n_of(sr, 0.05), sr, rng, 1.0, 30, 400.0, 1600.0, 0.2);
    grains(&mut b, n_of(sr, 0.1), sr, rng, 0.7, 40.0, 3.0, 1500.0, 4000.0, 0.015, 0.08);
    let b = reverb_mono(&b, sr, Verb { size: 1.2, t60: 0.9, damp: 4000.0, predelay: 0.012, wet: 0.15, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn building_collapse(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 3.6);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.05, hold: 0.3, tau: 0.8, len: 3.2, filt: Filt::Lp, f0: 500.0, f1: 180.0, glide: 0.8, amp: 1.0, ..Default::default() });
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.02, hold: 0.2, tau: 0.5, len: 2.5, filt: Filt::Bp, f0: 1200.0, f1: 500.0, glide: 0.6, q: 0.8, amp: 0.4, ..Default::default() });
    // timbers giving way
    for _ in 0..(5 + rng.int(5)) {
        let t = rng.f().powf(1.5) * 1.6;
        let at = n_of(sr, t);
        strike(&mut b, at, sr, rng, rng.range(140.0, 520.0), &WOOD, 0.12, 0.7, 0.6, 1.5, 3500.0, rng.range(0.3, 0.8));
        crackle(&mut b, at, sr, rng, 0.08, 600.0, 200.0, 2200.0, 0.3);
    }
    grains(&mut b, n_of(sr, 0.1), sr, rng, 2.8, 120.0, 6.0, 300.0, 2500.0, 0.04, 0.22);
    sweep(&mut b, 0, sr, 60.0, 30.0, 0.2, 0.01, 0.5, 0.6);
    let b = reverb_mono(&b, sr, Verb { size: 2.0, t60: 2.4, damp: 2200.0, predelay: 0.03, wet: 0.3, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn unit_death(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.7);
    // a body and its gear meeting the ground: soft thuds and a little rattle
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.002, tau: 0.035, len: 0.2, filt: Filt::Lp, f0: 600.0, f1: 250.0, glide: 0.03, amp: 0.8, ..Default::default() });
    sweep(&mut b, 0, sr, 115.0, 70.0, 0.03, 0.002, 0.05, 0.5);
    let t2 = n_of(sr, rng.range(0.08, 0.14));
    noise_burst(&mut b, t2, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.002, tau: 0.03, len: 0.15, filt: Filt::Lp, f0: 500.0, f1: 250.0, glide: 0.03, amp: 0.35, ..Default::default() });
    sweep(&mut b, t2, sr, 90.0, 60.0, 0.03, 0.002, 0.04, 0.25);
    for _ in 0..(3 + rng.int(4)) {
        let at = n_of(sr, rng.range(0.0, 0.18));
        strike(&mut b, at, sr, rng, rng.range(1400.0, 3200.0), &PLATE, 0.04, 0.6, 0.5, 0.3, 8000.0, 0.06);
    }
    let b = reverb_mono(&b, sr, Verb { size: 0.7, t60: 0.5, damp: 5000.0, predelay: 0.008, wet: 0.08, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn vehicle_death(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 2.6);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { attack: 0.0005, tau: 0.08, len: 0.9, filt: Filt::Lp, f0: 6000.0, f1: 400.0, glide: 0.08, amp: 1.0, ..Default::default() });
    sweep(&mut b, 0, sr, 70.0, 30.0, 0.1, 0.003, 0.25, 1.0);
    norm_peak(&mut b, 1.0);
    saturate(&mut b, 2.5);
    // metal buckling, then fire
    strike(&mut b, n_of(sr, 0.01), sr, rng, rng.range(160.0, 240.0), &BAR, 0.7, 0.7, 0.7, 3.0, 4000.0, 0.6);
    crackle(&mut b, n_of(sr, 0.2), sr, rng, 1.6, 40.0, 8.0, 2500.0, 0.2);
    let b = reverb_mono(&b, sr, Verb { size: 2.0, t60: 1.8, damp: 2200.0, predelay: 0.03, wet: 0.28, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn ship_sink(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 3.4);
    creak(&mut b, 0, sr, rng, 1.6, 18.0, 45.0, rng.range(220.0, 320.0), 0.7);
    noise_burst(&mut b, n_of(sr, 0.3), sr, rng, NoiseBurst { color: Color::Pink, attack: 0.01, tau: 0.25, len: 1.0, filt: Filt::Bp, f0: 1200.0, f1: 400.0, glide: 0.3, q: 0.8, amp: 0.7, ..Default::default() });
    bubbles(&mut b, n_of(sr, 0.4), sr, rng, 2.6, 90, 200.0, 800.0, 0.25);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Brown, attack: 0.2, tau: 0.8, len: 2.5, filt: Filt::Lp, f0: 300.0, f1: 300.0, amp: 0.5, ..Default::default() });
    let b = reverb_mono(&b, sr, Verb { size: 1.6, t60: 1.8, damp: 2500.0, predelay: 0.02, wet: 0.25, dry: 1.0 });
    finish_mono(b, sr)
}

/// Doppler pitch factor for a pass peaking at `peak` (fraction of `len`).
fn doppler(t: f32, len: f32, peak: f32, depth: f32) -> f32 {
    1.0 - depth * (((t / len) - peak) * 6.0).tanh()
}

pub fn prop_flyby(sr: f32, rng: &Rng) -> Sound {
    let len = 3.2;
    let mut b = buf(sr, len + 0.2);
    let peak_t = rng.range(0.42, 0.55);
    let base = rng.range(85.0, 110.0);
    engine(&mut b, 0, sr, rng, len, |t| base * doppler(t, len, peak_t, 0.1), &[(260.0, 0.02), (640.0, 0.015), (1500.0, 0.008)], |t| env_bell(t, len, peak_t), 1.0);
    engine(&mut b, 0, sr, rng, len, |t| base * 3.0 * doppler(t, len, peak_t, 0.1), &[(1200.0, 0.006), (2600.0, 0.004)], |t| env_bell(t, len, peak_t) * 0.6, 0.4);
    // rushing air
    let n = n_of(sr, len).min(b.len());
    let mut f = Svf::default();
    let mut src = Noise::new(Color::Pink);
    for (i, x) in b.iter_mut().enumerate().take(n) {
        let t = i as f32 / sr;
        let (_, bp, _) = f.run(src.next(rng), 900.0 * doppler(t, len, peak_t, 0.1), 0.8, sr);
        *x += bp * env_bell(t, len, peak_t).powi(2) * 0.3;
    }
    let b = reverb_mono(&b, sr, Verb { size: 2.5, t60: 1.2, damp: 3000.0, predelay: 0.04, wet: 0.2, dry: 1.0 });
    finish_mono(b, sr)
}

pub fn jet_flyby(sr: f32, rng: &Rng) -> Sound {
    let len = 3.0;
    let mut b = buf(sr, len + 0.2);
    let peak_t = rng.range(0.4, 0.5);
    let n = n_of(sr, len).min(b.len());
    let (mut f1, mut f2) = (Svf::default(), Svf::default());
    let (mut s1, mut s2) = (Noise::new(Color::Pink), Noise::new(Color::Brown));
    let mut ph = 0.0f32;
    let whine = rng.range(2300.0, 2800.0);
    for (i, x) in b.iter_mut().enumerate().take(n) {
        let t = i as f32 / sr;
        let d = doppler(t, len, peak_t, 0.18);
        let e = env_bell(t, len, peak_t);
        let (_, roar, _) = f1.run(s1.next(rng), 1400.0 * d * (0.6 + 0.4 * e), 0.7, sr);
        let (rumble, _, _) = f2.run(s2.next(rng), 260.0, 0.7, sr);
        ph = (ph + whine * d / sr).fract();
        *x += (roar * 1.0 + rumble * 0.6) * e * e + (ph * TAU).sin() * 0.06 * e.powi(3);
    }
    let b = reverb_mono(&b, sr, Verb { size: 2.5, t60: 1.4, damp: 3000.0, predelay: 0.05, wet: 0.2, dry: 1.0 });
    finish_mono(b, sr)
}
