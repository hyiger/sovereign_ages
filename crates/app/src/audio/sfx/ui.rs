//! Unit acknowledgments (non-verbal: wood, leather, hooves, engines, bells)
//! and interface sounds (clicks, menus, notifications).

use super::super::dsp::*;
use super::world::St;
use super::{finish_mono, Sound};

const SMALL: Verb = Verb { size: 0.5, t60: 0.35, damp: 7000.0, predelay: 0.004, wet: 0.08, dry: 1.0 };
const SOFT: Verb = Verb { size: 0.9, t60: 0.9, damp: 7000.0, predelay: 0.01, wet: 0.18, dry: 1.0 };

fn mono_small(b: Vec<f32>, sr: f32) -> Sound {
    let b = reverb_mono(&b, sr, SMALL);
    finish_mono(b, sr)
}

/// Tiny metal clicks: buckles, mail, harness.
fn jingle(b: &mut [f32], at: usize, sr: f32, rng: &Rng, count: u32, spread: f32, amp: f32) {
    for _ in 0..count {
        let t = n_of(sr, rng.range(0.0, spread));
        strike(b, at + t, sr, rng, rng.range(3000.0, 6500.0), &PLATE, rng.range(0.03, 0.06), 0.6, 0.5, 0.2, 12000.0, amp * rng.range(0.4, 1.0));
    }
}

pub fn ack_civilian(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.3);
    let f = rng.range(750.0, 1100.0);
    strike(&mut b, 0, sr, rng, f, &[1.0, 2.7], 0.05, 0.6, 0.4, 0.6, 5000.0, 1.0);
    strike(&mut b, n_of(sr, 0.07), sr, rng, f * 1.12, &[1.0, 2.7], 0.05, 0.6, 0.4, 0.6, 5000.0, 0.8);
    mono_small(b, sr)
}

pub fn ack_infantry(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.35);
    jingle(&mut b, 0, sr, rng, 6 + rng.int(5), 0.12, 0.5);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.01, tau: 0.04, len: 0.15, filt: Filt::Bp, f0: 450.0, f1: 450.0, q: 1.5, amp: 0.4, ..Default::default() });
    crackle(&mut b, 0, sr, rng, 0.12, 300.0, 100.0, 600.0, 0.2);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.025, len: 0.1, filt: Filt::Lp, f0: 200.0, f1: 200.0, amp: 0.5, ..Default::default() });
    mono_small(b, sr)
}

pub fn ack_cavalry(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.35);
    let f = rng.range(380.0, 480.0);
    for (k, t) in [0.0, rng.range(0.09, 0.12)].iter().enumerate() {
        let at = n_of(sr, *t);
        strike(&mut b, at, sr, rng, f * (1.0 - 0.05 * k as f32), &[1.0, 2.2, 3.1], 0.05, 0.7, 0.5, 0.8, 4000.0, 1.0);
        noise_burst(&mut b, at, sr, rng, NoiseBurst { tau: 0.004, len: 0.03, filt: Filt::Lp, f0: 2000.0, f1: 2000.0, amp: 0.5, ..Default::default() });
    }
    jingle(&mut b, n_of(sr, 0.04), sr, rng, 3, 0.08, 0.35);
    mono_small(b, sr)
}

pub fn ack_siege(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.45);
    creak(&mut b, 0, sr, rng, 0.25, 40.0, 90.0, rng.range(350.0, 450.0), 1.0);
    strike(&mut b, n_of(sr, 0.2), sr, rng, rng.range(130.0, 170.0), &WOOD, 0.08, 0.7, 0.5, 1.5, 2500.0, 0.8);
    mono_small(b, sr)
}

pub fn ack_ship(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.9);
    bell(&mut b, 0, sr, rng, rng.range(1200.0, 1400.0), 0.7, 0.6);
    creak(&mut b, n_of(sr, 0.05), sr, rng, 0.3, 25.0, 40.0, 300.0, 0.3);
    mono_small(b, sr)
}

pub fn ack_aircraft(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.5);
    if var == 0 {
        engine(&mut b, 0, sr, rng, 0.35, |t| 60.0 + 50.0 * (t / 0.3).min(1.0), &[(250.0, 0.02), (600.0, 0.015), (1400.0, 0.01)], |t| env_ahr(t, 0.03, 0.15, 0.12), 1.0);
    } else {
        noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.05, tau: 0.08, len: 0.35, filt: Filt::Bp, f0: 1200.0, f1: 2500.0, glide: 0.12, q: 1.0, amp: 1.0, ..Default::default() });
        sweep(&mut b, 0, sr, 2200.0, 2600.0, 0.1, 0.05, 0.08, 0.08);
    }
    mono_small(b, sr)
}

pub fn ack_vehicle(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.5);
    engine(&mut b, 0, sr, rng, 0.35, |t| 22.0 + 13.0 * (t / 0.25).min(1.0), &[(110.0, 0.04), (260.0, 0.03), (650.0, 0.02)], |t| env_ahr(t, 0.03, 0.2, 0.12), 1.0);
    strike(&mut b, n_of(sr, 0.02), sr, rng, rng.range(450.0, 600.0), &PLATE, 0.12, 0.7, 0.6, 0.4, 7000.0, 0.2);
    mono_small(b, sr)
}

pub fn ack_spy(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.25);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.01, tau: 0.03, len: 0.1, filt: Filt::Bp, f0: 2500.0, f1: 2500.0, q: 1.0, amp: 0.3, ..Default::default() });
    strike(&mut b, n_of(sr, 0.03), sr, rng, rng.range(3200.0, 3800.0), &[1.0, 2.3], 0.012, 0.6, 0.5, 0.2, 10000.0, 0.5);
    mono_small(b, sr)
}

pub fn ack_building(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.4);
    strike(&mut b, 0, sr, rng, rng.range(260.0, 320.0), &WOOD, 0.1, 0.7, 0.5, 2.0, 2500.0, 1.0);
    sweep(&mut b, 0, sr, 130.0, 125.0, 0.05, 0.004, 0.08, 0.2);
    mono_small(b, sr)
}

// ---- interface --------------------------------------------------------------

pub fn click(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.1);
    let f = [1800.0, 2100.0, 2400.0][var as usize % 3];
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { tau: 0.0008, len: 0.006, filt: Filt::Hp, f0: 3500.0, f1: 3500.0, amp: 0.5, ..Default::default() });
    strike(&mut b, 0, sr, rng, f, &[1.0, 2.6], 0.018, 0.6, 0.4, 0.3, 9000.0, 0.9);
    ping(&mut b, 0, sr, 420.0, 0.02, 0.25, 0.0);
    finish_mono(b, sr)
}

pub fn hover(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.06);
    strike(&mut b, 0, sr, rng, 3200.0 + var as f32 * 300.0, &[1.0], 0.01, 1.0, 1.0, 0.3, 8000.0, 0.6);
    finish_mono(b, sr)
}

pub fn toggle(sr: f32, rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.14);
    let (a, c) = if var == 0 { (1700.0, 2300.0) } else { (2300.0, 1700.0) };
    strike(&mut b, 0, sr, rng, a, &[1.0, 2.6], 0.015, 0.6, 0.4, 0.3, 9000.0, 0.8);
    strike(&mut b, n_of(sr, 0.035), sr, rng, c, &[1.0, 2.6], 0.018, 0.6, 0.4, 0.3, 9000.0, 0.9);
    finish_mono(b, sr)
}

pub fn slider_tick(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.04);
    strike(&mut b, 0, sr, rng, 2600.0, &[1.0], 0.008, 1.0, 1.0, 0.2, 9000.0, 0.7);
    finish_mono(b, sr)
}

pub fn menu_open(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.3);
    st.layer(0.0, 0.0, 1.0, |b, sr| {
        noise_burst(b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.06, tau: 0.06, len: 0.25, filt: Filt::Bp, f0: 400.0, f1: 2600.0, glide: 0.1, q: 1.2, amp: 0.4, ..Default::default() });
    });
    st.chime(0.12, 84.0, 0.25, 0.3, 0.2);
    st.finish(SOFT)
}

pub fn menu_close(sr: f32, rng: &Rng) -> Sound {
    let mut st = St::new(sr, 0.5);
    st.layer(0.0, 0.0, 1.0, |b, sr| {
        noise_burst(b, 0, sr, rng, NoiseBurst { color: Color::Pink, attack: 0.03, tau: 0.06, len: 0.22, filt: Filt::Bp, f0: 2400.0, f1: 450.0, glide: 0.08, q: 1.2, amp: 0.4, ..Default::default() });
        strike(b, n_of(sr, 0.1), sr, rng, 300.0, &WOOD, 0.08, 0.6, 0.5, 2.0, 2500.0, 0.4);
    });
    st.finish(SOFT)
}

pub fn confirm(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.4);
    st.chime(0.0, 79.0, 0.18, 0.8, -0.15);
    st.chime(0.08, 84.0, 0.3, 0.8, 0.15);
    st.finish(SOFT)
}

/// Dull two-tone "no": rounded square-ish tones through a low-pass.
pub fn denied(sr: f32, _rng: &Rng, var: u32) -> Sound {
    let mut b = buf(sr, 0.35);
    let (f1, f2) = if var == 0 { (185.0, 155.0) } else { (175.0, 140.0) };
    for (at, f, dur) in [(0.0, f1, 0.07), (0.1, f2, 0.09)] {
        let start = n_of(sr, at);
        let n = n_of(sr, dur + 0.05).min(b.len() - start);
        for i in 0..n {
            let t = i as f32 / sr;
            let w = std::f32::consts::TAU * f * t;
            b[start + i] += (w.sin() + 0.3 * (3.0 * w).sin() + 0.15 * (5.0 * w).sin()) * env_ahr(t, 0.004, dur, 0.03);
        }
    }
    lowpass1(&mut b, 900.0, sr);
    finish_mono(b, sr)
}

pub fn place_blocked(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.2);
    noise_burst(&mut b, 0, sr, rng, NoiseBurst { color: Color::Pink, tau: 0.02, len: 0.1, filt: Filt::Lp, f0: 500.0, f1: 500.0, amp: 0.6, ..Default::default() });
    sweep(&mut b, 0, sr, 140.0, 100.0, 0.03, 0.002, 0.04, 0.6);
    finish_mono(b, sr)
}

pub fn place_valid(sr: f32, rng: &Rng) -> Sound {
    let mut b = buf(sr, 0.06);
    strike(&mut b, 0, sr, rng, 2900.0, &[1.0, 2.4], 0.02, 0.6, 0.4, 0.3, 9000.0, 0.5);
    finish_mono(b, sr)
}

pub fn note_good(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.9);
    st.chime(0.0, 76.0, 0.3, 0.8, -0.1);
    st.chime(0.09, 80.0, 0.45, 0.8, 0.1);
    st.finish(SOFT)
}

pub fn note_info(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.5);
    st.chime(0.0, 81.0, 0.35, 0.8, 0.0);
    st.finish(SOFT)
}

pub fn note_warn(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.7);
    st.chime(0.0, 77.0, 0.25, 0.8, 0.0);
    st.chime(0.12, 74.0, 0.35, 0.8, 0.0);
    st.finish(SOFT)
}

pub fn note_alert(sr: f32, _rng: &Rng) -> Sound {
    let mut st = St::new(sr, 1.5);
    for (t, m, tau) in [(0.0, 84.0, 0.12), (0.1, 79.0, 0.12), (0.2, 84.0, 0.3)] {
        st.layer(t, 0.0, 0.8, |b, sr| fm(b, 0, sr, midi_hz(m), 3.5, 3.0, 0.06, 0.002, tau, 1.0));
    }
    st.finish(SOFT)
}
