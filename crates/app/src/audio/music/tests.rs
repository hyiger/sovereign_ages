//! Automated checks for the music system. Measurements live in offline.rs;
//! `sovereign-ages --render-music DIR` renders longer versions to WAV files.
//! Run with `cargo test -p sovereign-app --release music` (debug builds work
//! but are slow; the render-cost check only asserts in release builds).

use super::offline::*;
use super::voice::{Inst, NoteOn, Voice, BLOCK};
use super::MusicScene;

const SEED: u64 = 7;

fn check_sane(name: &str, x: &[f32]) -> Stats {
    let s = analyze(x);
    assert!(s.finite, "{name}: non-finite samples");
    assert!(s.peak < 0.8, "{name}: peak {:.3} >= 0.8", s.peak);
    assert!(s.dc[0].abs() < 0.004 && s.dc[1].abs() < 0.004, "{name}: DC offset {:?}", s.dc);
    assert!(s.rms_db > -42.0, "{name}: nearly silent ({:.1} dBFS)", s.rms_db);
    assert!(s.max_jump < 0.3, "{name}: sample-to-sample jump {:.3}", s.max_jump);
    s
}

#[test]
fn music_is_deterministic_and_independent_of_buffer_size() {
    let cues = game(3, 0.6);
    let a = render(SEED, 12.0, &cues, 512);
    let b = render(SEED, 12.0, &cues, 333);
    let c = render(SEED, 12.0, &cues, 4096);
    assert!(a == b && a == c, "same seed must render identical samples for any buffer size");
    let d = render(SEED + 1, 12.0, &cues, 512);
    assert!(a != d, "a different seed must give different music");
}

#[test]
fn music_every_scene_is_clean_and_audible() {
    let mut cases: Vec<(String, f32, Vec<(f32, Cue)>)> = vec![
        ("menu".into(), 24.0, vec![]),
        ("campaign".into(), 24.0, vec![(0.0, Cue::Scene(MusicScene::Campaign))]),
        ("victory".into(), 24.0, vec![(0.0, Cue::Scene(MusicScene::Game)), (0.0, Cue::Intensity(0.6)), (4.0, Cue::Scene(MusicScene::Victory))]),
        ("defeat".into(), 24.0, vec![(0.0, Cue::Scene(MusicScene::Game)), (0.0, Cue::Era(6)), (4.0, Cue::Scene(MusicScene::Defeat))]),
    ];
    for era in 0..8 {
        cases.push((format!("era{era} calm"), 20.0, game(era, 0.0)));
        cases.push((format!("era{era} battle"), 20.0, game(era, 1.0)));
    }
    for (name, secs, cues) in cases {
        check_sane(&name, &render(SEED, secs, &cues, 512));
    }
}

#[test]
fn music_works_at_other_sample_rates() {
    for sr in [22_050u32, 44_100, 96_000] {
        let mut p = super::MusicPlayer::new(sr, SEED);
        p.set_scene(MusicScene::Game);
        p.set_era(7);
        p.set_intensity(1.0);
        let mut buf = vec![0.0f32; 1000];
        let mut peak: f32 = 0.0;
        let mut sum = 0.0f64;
        let blocks = sr as usize * 12 / 500;
        for _ in 0..blocks {
            buf.fill(0.0);
            p.render(&mut buf);
            for &v in &buf {
                assert!(v.is_finite(), "{sr} Hz: non-finite sample");
                peak = peak.max(v.abs());
                sum += (v * v) as f64;
            }
        }
        let rms_db = 10.0 * (sum / (blocks * 1000) as f64).log10();
        assert!(peak < 0.8 && rms_db > -40.0, "{sr} Hz: peak {peak:.3}, rms {rms_db:.1} dBFS");
    }
}

#[test]
fn music_transitions_have_no_clicks() {
    use Cue::*;
    let cues = vec![
        (0.0, Scene(MusicScene::Game)),
        (0.0, Era(2)),
        (3.0, Intensity(1.0)),
        (9.0, Era(6)),
        (14.0, Intensity(0.0)),
        (17.0, Scene(MusicScene::Menu)),
        (19.0, Scene(MusicScene::Campaign)),
        (21.0, Scene(MusicScene::Game)),
        (24.0, Scene(MusicScene::Defeat)),
        (24.5, Scene(MusicScene::Victory)),
        (30.0, Scene(MusicScene::Menu)),
    ];
    let x = render(SEED, 36.0, &cues, 256);
    let s = check_sane("transitions", &x);
    let times: Vec<f32> = cues.iter().map(|c| c.0).filter(|&t| t > 0.0).collect();
    let j = jump_near(&x, &times, 0.3);
    assert!(j < 0.25, "jump near a transition {j:.3} (whole render {:.3})", s.max_jump);
    // no loudness spike right after a cue
    let env = envelope(&x, 0.1, 0.05);
    let mut sorted = env.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    for &t in &times {
        let k = (t / 0.05) as usize;
        for e in env.iter().skip(k).take(10) {
            assert!(*e < median + 14.0, "loudness spike after cue at {t} s: {e:.1} dB vs median {median:.1}");
        }
    }
}

#[test]
fn music_eras_sound_different() {
    let stats: Vec<Stats> = (0..8).map(|e| analyze(&render(SEED, 30.0, &game(e, 0.45), 512))).collect();
    let mut min_d = f32::MAX;
    for i in 0..8 {
        for j in i + 1..8 {
            let d = band_distance(&stats[i], &stats[j]);
            min_d = min_d.min(d);
            assert!(d > 0.9, "eras {i} and {j} have nearly the same spectrum ({d:.2} dB)");
        }
    }
    eprintln!("min pairwise era band distance {min_d:.2} dB");
}

#[test]
fn music_battle_has_more_low_and_percussive_energy_than_calm() {
    for era in 0..8 {
        let c = render(SEED, 30.0, &game(era, 0.0), 512);
        let b = render(SEED, 30.0, &game(era, 1.0), 512);
        // skip the build-up
        let (c, b) = (analyze(&c[48_000 * 2 * 10..]), analyze(&b[48_000 * 2 * 10..]));
        assert!(b.low_energy > c.low_energy * 1.2, "era {era}: battle low energy {:.2e} vs calm {:.2e}", b.low_energy, c.low_energy);
        assert!(b.onset > c.onset * 1.05, "era {era}: battle onset {:.3} vs calm {:.3}", b.onset, c.onset);
    }
}

#[test]
fn music_long_render_is_not_a_short_loop() {
    let x = render(SEED, 240.0, &game(4, 0.0), 512);
    let (r, lag) = loop_score(&x, 10.0, 60.0);
    let seg = &x[..16 * 48_000 * 2];
    let tiled: Vec<f32> = seg.iter().copied().cycle().take(seg.len() * 15).collect();
    let (rt, _) = loop_score(&tiled, 10.0, 60.0);
    assert!(rt > 0.9, "the loop detector must catch a tiled loop ({rt:.3})");
    assert!(r < 0.6, "envelope repeats at lag {lag:.2} s (r = {r:.3})");
    let (rc, lagc) = chroma_loop_score(&x, 10.0, 60.0);
    assert!(rc < 0.75, "pitch content repeats at lag {lagc:.1} s (r = {rc:.3})");
}

#[test]
fn music_render_cost_is_small() {
    let c = render_cost(SEED, &game(7, 1.0), 10.0, 20.0);
    eprintln!("era 7 battle render cost per 512-frame buffer: mean {:.2}%, p99 {:.2}%, max {:.2}%", c.mean * 100.0, c.p99 * 100.0, c.max * 100.0);
    if !cfg!(debug_assertions) {
        assert!(c.mean < 0.05, "mean render cost {:.2}% of the buffer", c.mean * 100.0);
    }
}

/// Prints the level of every instrument (calibration aid; run with --ignored --nocapture).
#[test]
#[ignore]
fn music_instrument_levels() {
    use Inst::*;
    let all = [
        Lyre, Harp, Harpsichord, ReedFlute, Flute, Fiddle, Gurdy, Drone, Strings, LowStrings, Spiccato, Brass, Horn, Bell, Clank, SynthPad, SynthLead, Arp, SynthBass, SubBass, FrameDrum, FrameTek, Tabor, Snare, Timpani, Kick, Hat, Clap, Shaker, Swell, Thud,
    ];
    for inst in all {
        let mut v = Voice::new(SR);
        let midi = if inst.is_drum() { 45.0 } else { inst.center() as f32 };
        v.start(&NoteOn { inst, midi, vel: 0.8, dur: 1.0, delay: 0, pan: 0.0, send: 0.0, deck: 0, part: 0, rate: 4.0, bright: 1.0, seed: 99 });
        let mut l = vec![0.0f32; SR as usize * 2];
        let mut r = vec![0.0f32; SR as usize * 2];
        let mut s = vec![0.0f32; SR as usize * 2];
        let mut i = 0;
        while i + BLOCK <= l.len() {
            v.render(BLOCK, 1.0, 1.0, &mut l[i..i + BLOCK], &mut r[i..i + BLOCK], &mut s[i..i + BLOCK]);
            i += BLOCK;
        }
        let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs())) * std::f32::consts::SQRT_2;
        let rms = (l.iter().take(SR as usize).map(|x| x * x * 2.0).sum::<f32>() / SR as f32).sqrt();
        let jump = l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs())) * std::f32::consts::SQRT_2;
        eprintln!("{inst:?}: peak {peak:.3} rms(1 s) {:.1} dB jump {jump:.3} active {}", 20.0 * rms.max(1e-9).log10(), v.active);
    }
}
