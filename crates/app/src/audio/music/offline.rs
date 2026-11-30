//! Offline rendering and measurement for development and tests: scripted
//! scenarios rendered to 16-bit WAV files plus objective checks (peak, RMS,
//! DC, discontinuities, spectra, onset strength, loop detection, CPU cost).
//! Used by `sovereign-ages --render-music DIR` and by the unit tests; none of
//! this runs in the game.

use super::{MusicPlayer, MusicScene};
use std::f32::consts::PI;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

pub const SR: u32 = 48_000;

/// A scripted control change.
#[derive(Clone, Copy, Debug)]
pub enum Cue {
    Scene(MusicScene),
    Era(u8),
    Intensity(f32),
}

/// Render `secs` seconds (interleaved stereo) applying `cues` (time in seconds,
/// sorted) and feeding the player `chunk` frames at a time.
pub fn render(seed: u64, secs: f32, cues: &[(f32, Cue)], chunk: usize) -> Vec<f32> {
    let mut p = MusicPlayer::new(SR, seed);
    let frames = (secs * SR as f32) as usize;
    let mut out = vec![0.0f32; frames * 2];
    let mut ci = 0;
    let mut pos = 0;
    while pos < frames {
        while ci < cues.len() && ((cues[ci].0 * SR as f32) as usize) <= pos {
            match cues[ci].1 {
                Cue::Scene(s) => p.set_scene(s),
                Cue::Era(e) => p.set_era(e),
                Cue::Intensity(x) => p.set_intensity(x),
            }
            ci += 1;
        }
        let next = cues.get(ci).map_or(frames, |c| ((c.0 * SR as f32) as usize).max(pos + 1));
        let n = chunk.max(1).min(frames - pos).min(next - pos);
        p.render(&mut out[pos * 2..(pos + n) * 2]);
        pos += n;
    }
    out
}

pub fn game(era: u8, intensity: f32) -> Vec<(f32, Cue)> {
    vec![(0.0, Cue::Scene(MusicScene::Game)), (0.0, Cue::Era(era)), (0.0, Cue::Intensity(intensity))]
}

/// The 3-minute walk through eras and intensity swings.
pub fn sequence_cues() -> Vec<(f32, Cue)> {
    use Cue::*;
    vec![
        (0.0, Scene(MusicScene::Game)),
        (0.0, Era(0)),
        (0.0, Intensity(0.1)),
        (20.0, Intensity(0.85)),
        (25.0, Intensity(0.1)),
        (38.0, Era(1)),
        (52.0, Intensity(0.95)),
        (82.0, Intensity(0.3)),
        (92.0, Era(3)),
        (108.0, Intensity(0.5)),
        (122.0, Era(5)),
        (124.0, Intensity(0.95)),
        (148.0, Era(7)),
        (150.0, Intensity(0.2)),
        (168.0, Scene(MusicScene::Victory)),
    ]
}

pub fn write_wav(path: &Path, x: &[f32]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let data_len = (x.len() * 2) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&SR.to_le_bytes())?;
    f.write_all(&(SR * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for &s in x {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        f.write_all(&v.to_le_bytes())?;
    }
    f.flush()
}

pub const BAND_EDGES: [f32; 9] = [20.0, 80.0, 160.0, 320.0, 640.0, 1280.0, 2560.0, 5120.0, 20000.0];

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub secs: f32,
    pub peak: f32,
    pub rms_db: f32,
    pub dc: [f32; 2],
    pub max_jump: f32,
    pub finite: bool,
    /// Spectral centroid in Hz.
    pub centroid: f32,
    /// Energy per band (dB, relative to full scale power).
    pub bands: [f32; 8],
    /// Mean energy below 200 Hz (linear power per frame).
    pub low_energy: f32,
    /// Fraction of energy below 200 Hz.
    pub low_frac: f32,
    /// Mean positive spectral flux divided by mean magnitude (onset / percussiveness).
    pub onset: f32,
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Magnitude spectra of the mono mix (Hann window).
pub fn spectra(x: &[f32], n: usize, hop: usize) -> Vec<Vec<f32>> {
    let frames = x.len() / 2;
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect();
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + n <= frames {
        let mut re: Vec<f32> = (0..n).map(|i| 0.5 * (x[(pos + i) * 2] + x[(pos + i) * 2 + 1]) * win[i]).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        out.push((0..n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect());
        pos += hop;
    }
    out
}

pub fn analyze(x: &[f32]) -> Stats {
    let frames = x.len() / 2;
    let mut st = Stats { secs: frames as f32 / SR as f32, finite: true, ..Default::default() };
    let mut sum2 = 0.0f64;
    let mut dc = [0.0f64; 2];
    for i in 0..frames {
        for ch in 0..2 {
            let v = x[i * 2 + ch];
            if !v.is_finite() {
                st.finite = false;
                continue;
            }
            st.peak = st.peak.max(v.abs());
            sum2 += (v * v) as f64;
            dc[ch] += v as f64;
            if i > 0 {
                st.max_jump = st.max_jump.max((v - x[(i - 1) * 2 + ch]).abs());
            }
        }
    }
    st.rms_db = 10.0 * ((sum2 / (frames * 2).max(1) as f64).max(1e-20)).log10() as f32;
    st.dc = [(dc[0] / frames.max(1) as f64) as f32, (dc[1] / frames.max(1) as f64) as f32];
    let n = 2048;
    let spec = spectra(x, n, 1024);
    let bin_hz = SR as f32 / n as f32;
    let mut band = [0.0f64; 8];
    let mut cen_num = 0.0f64;
    let mut cen_den = 0.0f64;
    let mut low = 0.0f64;
    let mut flux = 0.0f64;
    let mut mag_sum = 0.0f64;
    for (fi, s) in spec.iter().enumerate() {
        for (k, &m) in s.iter().enumerate().skip(1) {
            let f = k as f32 * bin_hz;
            let p = (m * m) as f64;
            cen_num += f as f64 * p;
            cen_den += p;
            if f < 200.0 {
                low += p;
            }
            if let Some(b) = (0..8).find(|&b| f >= BAND_EDGES[b] && f < BAND_EDGES[b + 1]) {
                band[b] += p;
            }
            mag_sum += m as f64;
            if fi > 0 {
                flux += (m - spec[fi - 1][k]).max(0.0) as f64;
            }
        }
    }
    let nf = spec.len().max(1) as f64;
    // normalize to dBFS-ish power: a full-scale sine with a Hann window has peak bin ~ n/4
    let norm = (n as f64 / 4.0).powi(2);
    for b in 0..8 {
        st.bands[b] = (10.0 * (band[b] / nf / norm).max(1e-20).log10()) as f32;
    }
    st.centroid = (cen_num / cen_den.max(1e-20)) as f32;
    st.low_energy = (low / nf / norm) as f32;
    st.low_frac = (low / cen_den.max(1e-20)) as f32;
    st.onset = (flux / mag_sum.max(1e-20)) as f32;
    st
}

/// RMS envelope in dB: `win` second windows every `hop` seconds.
pub fn envelope(x: &[f32], win: f32, hop: f32) -> Vec<f32> {
    let frames = x.len() / 2;
    let w = (win * SR as f32) as usize;
    let h = (hop * SR as f32) as usize;
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + w <= frames {
        let mut s = 0.0f64;
        for i in pos..pos + w {
            let m = 0.5 * (x[i * 2] + x[i * 2 + 1]);
            s += (m * m) as f64;
        }
        out.push((10.0 * (s / w as f64).max(1e-12).log10()) as f32);
        pos += h;
    }
    out
}

/// Normalized autocorrelation of `e` at `lag` (mean removed).
pub fn autocorr(e: &[f32], lag: usize) -> f32 {
    if lag >= e.len() {
        return 0.0;
    }
    let mean = e.iter().sum::<f32>() / e.len() as f32;
    let var: f32 = e.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / e.len() as f32;
    let n = e.len() - lag;
    let c: f32 = (0..n).map(|i| (e[i] - mean) * (e[i + lag] - mean)).sum::<f32>() / n as f32;
    c / var.max(1e-12)
}

/// Max envelope autocorrelation over lags from `lo` to `hi` seconds (0.25 s hop).
/// Returns (max correlation, lag in seconds).
pub fn loop_score(x: &[f32], lo: f32, hi: f32) -> (f32, f32) {
    let env = envelope(x, 0.5, 0.25);
    let mut best = (f32::MIN, 0.0);
    let mut lag = (lo / 0.25) as usize;
    while lag as f32 * 0.25 <= hi {
        let r = autocorr(&env, lag);
        if r > best.0 {
            best = (r, lag as f32 * 0.25);
        }
        lag += 1;
    }
    best
}

/// Pitch-class profile (chroma) per 0.5 s frame, for melodic repetition checks.
pub fn chroma(x: &[f32]) -> Vec<[f32; 12]> {
    let n = 8192;
    let spec = spectra(x, n, SR as usize / 2);
    let bin_hz = SR as f32 / n as f32;
    spec.iter()
        .map(|s| {
            let mut c = [0.0f32; 12];
            for (k, &m) in s.iter().enumerate() {
                let f = k as f32 * bin_hz;
                if !(90.0..2500.0).contains(&f) {
                    continue;
                }
                let midi = 69.0 + 12.0 * (f / 440.0).log2();
                c[(midi.round() as i32).rem_euclid(12) as usize] += m * m;
            }
            let sum: f32 = c.iter().sum::<f32>().max(1e-12);
            c.map(|v| v / sum)
        })
        .collect()
}

/// Max correlation of the chroma sequence with itself over lags `lo..hi` seconds.
pub fn chroma_loop_score(x: &[f32], lo: f32, hi: f32) -> (f32, f32) {
    let c = chroma(x);
    let mut mean = [0.0f32; 12];
    for f in &c {
        for k in 0..12 {
            mean[k] += f[k] / c.len() as f32;
        }
    }
    let d: Vec<[f32; 12]> = c.iter().map(|f| std::array::from_fn(|k| f[k] - mean[k])).collect();
    let mut best = (f32::MIN, 0.0);
    let mut lag = (lo * 2.0) as usize;
    while (lag as f32) * 0.5 <= hi && lag < d.len() {
        let (mut num, mut da, mut db) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..d.len() - lag {
            for k in 0..12 {
                num += d[i][k] * d[i + lag][k];
                da += d[i][k] * d[i][k];
                db += d[i + lag][k] * d[i + lag][k];
            }
        }
        let r = num / (da.sqrt() * db.sqrt()).max(1e-12);
        if r > best.0 {
            best = (r, lag as f32 * 0.5);
        }
        lag += 1;
    }
    best
}

/// Distance between two spectral shapes: RMS dB difference of the band
/// energies after removing overall level.
pub fn band_distance(a: &Stats, b: &Stats) -> f32 {
    let ma = a.bands.iter().sum::<f32>() / 8.0;
    let mb = b.bands.iter().sum::<f32>() / 8.0;
    let s: f32 = (0..8).map(|i| ((a.bands[i] - ma) - (b.bands[i] - mb)).powi(2)).sum();
    (s / 8.0).sqrt()
}

/// Largest sample-to-sample jump within +-`win` seconds of each cue time.
pub fn jump_near(x: &[f32], times: &[f32], win: f32) -> f32 {
    let frames = x.len() / 2;
    let mut m: f32 = 0.0;
    for &t in times {
        let a = (((t - win) * SR as f32).max(1.0)) as usize;
        let b = (((t + win) * SR as f32) as usize).min(frames);
        for i in a..b {
            for ch in 0..2 {
                m = m.max((x[i * 2 + ch] - x[(i - 1) * 2 + ch]).abs());
            }
        }
    }
    m
}

/// Note events (time s, part, instrument, MIDI note, velocity) produced while rendering.
pub fn trace(seed: u64, cues: &[(f32, Cue)], secs: f32) -> Vec<(f32, u8, String, f32, f32)> {
    let mut p = MusicPlayer::new(SR, seed);
    let mut buf = vec![0.0f32; super::voice::BLOCK * 2];
    let mut out = Vec::new();
    let blocks = (secs * SR as f32) as usize / super::voice::BLOCK;
    let mut ci = 0;
    for b in 0..blocks {
        let now = (b * super::voice::BLOCK) as f32 / SR as f32;
        while ci < cues.len() && cues[ci].0 <= now {
            match cues[ci].1 {
                Cue::Scene(s) => p.set_scene(s),
                Cue::Era(e) => p.set_era(e),
                Cue::Intensity(x) => p.set_intensity(x),
            }
            ci += 1;
        }
        p.render(&mut buf);
        for e in &p.events.buf[..p.events.n] {
            let t = (b * super::voice::BLOCK) as f32 / SR as f32 + e.delay as f32 / SR as f32;
            out.push((t, e.part, format!("{:?}", e.inst), e.midi, e.vel));
        }
    }
    out
}

/// Voice pool usage while rendering: (mean active voices, max, top instruments by mean count).
pub fn voice_usage(seed: u64, cues: &[(f32, Cue)], secs: f32) -> (f32, usize, String) {
    let mut p = MusicPlayer::new(SR, seed);
    for (_, c) in cues {
        match *c {
            Cue::Scene(s) => p.set_scene(s),
            Cue::Era(e) => p.set_era(e),
            Cue::Intensity(x) => p.set_intensity(x),
        }
    }
    let mut buf = vec![0.0f32; 1024];
    let n = (secs * SR as f32) as usize / 512;
    let mut total = 0usize;
    let mut max = 0;
    let mut per: Vec<(String, usize)> = Vec::new();
    for _ in 0..n {
        p.render(&mut buf);
        let act: Vec<_> = p.voices.iter().filter(|v| v.active).collect();
        total += act.len();
        max = max.max(act.len());
        for v in act {
            let k = format!("{:?}", v.inst);
            match per.iter_mut().find(|e| e.0 == k) {
                Some(e) => e.1 += 1,
                None => per.push((k, 1)),
            }
        }
    }
    per.sort_by(|a, b| b.1.cmp(&a.1));
    let top = per.iter().take(8).map(|(k, c)| format!("{k} {:.1}", *c as f32 / n as f32)).collect::<Vec<_>>().join(", ");
    (total as f32 / n.max(1) as f32, max, top)
}

/// Render cost per 512-frame buffer as fractions of the buffer duration.
#[derive(Clone, Copy, Debug)]
pub struct Cost {
    pub mean: f32,
    pub p99: f32,
    pub p999: f32,
    pub max: f32,
}

/// Measure the render cost of 512-frame buffers after `warm_secs` of warm-up.
pub fn render_cost(seed: u64, cues: &[(f32, Cue)], warm_secs: f32, secs: f32) -> Cost {
    let mut p = MusicPlayer::new(SR, seed);
    for (_, c) in cues {
        match *c {
            Cue::Scene(s) => p.set_scene(s),
            Cue::Era(e) => p.set_era(e),
            Cue::Intensity(x) => p.set_intensity(x),
        }
    }
    let mut buf = vec![0.0f32; 1024];
    for _ in 0..((warm_secs * SR as f32) as usize / 512) {
        buf.fill(0.0);
        p.render(&mut buf);
    }
    let n = (secs * SR as f32) as usize / 512;
    let budget = 512.0 / SR as f64;
    let mut times = Vec::with_capacity(n);
    for _ in 0..n {
        buf.fill(0.0);
        let t = Instant::now();
        p.render(&mut buf);
        times.push(t.elapsed().as_secs_f64() / budget);
    }
    let mean = times.iter().sum::<f64>() / n.max(1) as f64;
    times.sort_by(|a, b| a.total_cmp(b));
    let at = |q: f64| times[((n as f64 * q) as usize).min(n.saturating_sub(1))] as f32;
    Cost { mean: mean as f32, p99: at(0.99), p999: at(0.999), max: times.last().copied().unwrap_or(0.0) as f32 }
}

fn line(name: &str, s: &Stats) -> String {
    format!(
        "{name:<18} {:>5.1}s peak {:.3}  rms {:>6.1} dBFS  dc {:>8.5} {:>8.5}  jump {:.3}  centroid {:>6.0} Hz  low<200 {:>5.1}%  onset {:.3}  bands {}",
        s.secs,
        s.peak,
        s.rms_db,
        s.dc[0],
        s.dc[1],
        s.max_jump,
        s.centroid,
        s.low_frac * 100.0,
        s.onset,
        s.bands.iter().map(|b| format!("{b:.0}")).collect::<Vec<_>>().join(" ")
    )
}

/// Render the development suite into `dir` and print measurements.
pub fn render_suite(dir: &Path, seed: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut report = String::new();
    let mut log = |s: String| {
        println!("{s}");
        report.push_str(&s);
        report.push('\n');
    };
    let mut calm = Vec::new();
    let mut battle = Vec::new();
    for era in 0..8u8 {
        for (label, x, store) in [("calm", 0.0f32, &mut calm), ("battle", 1.0, &mut battle)] {
            let a = render(seed, 60.0, &game(era, x), 512);
            write_wav(&dir.join(format!("era{era}_{label}.wav")), &a)?;
            let st = analyze(&a);
            log(line(&format!("era{era}_{label}"), &st) + &format!("  [{}]", super::palette::ERAS[era as usize].name));
            store.push(st);
        }
    }
    let others: [(&str, f32, Vec<(f32, Cue)>); 5] = [
        ("menu", 60.0, vec![]),
        ("campaign", 60.0, vec![(0.0, Cue::Scene(MusicScene::Campaign))]),
        ("victory", 45.0, vec![(0.0, Cue::Scene(MusicScene::Game)), (0.0, Cue::Era(3)), (0.0, Cue::Intensity(0.5)), (5.0, Cue::Scene(MusicScene::Victory))]),
        ("defeat", 45.0, vec![(0.0, Cue::Scene(MusicScene::Game)), (0.0, Cue::Era(5)), (0.0, Cue::Intensity(0.7)), (5.0, Cue::Scene(MusicScene::Defeat))]),
        ("sequence_3min", 180.0, sequence_cues()),
    ];
    for (name, secs, cues) in &others {
        let a = render(seed, *secs, cues, 512);
        write_wav(&dir.join(format!("{name}.wav")), &a)?;
        let st = analyze(&a);
        log(line(name, &st));
        if *name == "sequence_3min" {
            let times: Vec<f32> = cues.iter().map(|c| c.0).filter(|&t| t > 0.0).collect();
            log(format!("  max jump within 0.5 s of each of {} cues: {:.3}", times.len(), jump_near(&a, &times, 0.5)));
            // the score as text: one line per note (time, part, instrument, MIDI note, velocity)
            let notes: String = trace(seed, cues, *secs).iter().map(|(t, p, i, m, v)| format!("{t:8.3} part{p:<2} {i:<11} {m:5.1} {v:.2}\n")).collect();
            std::fs::write(dir.join("sequence_3min_notes.txt"), notes)?;
        }
    }
    // era distinctness
    let mut min_d = (f32::MAX, 0, 0);
    for i in 0..8 {
        for j in i + 1..8 {
            let d = band_distance(&calm[i], &calm[j]).min(band_distance(&battle[i], &battle[j]));
            if d < min_d.0 {
                min_d = (d, i, j);
            }
        }
    }
    log(format!("era spectral shape: min pairwise band distance {:.2} dB (eras {} and {})", min_d.0, min_d.1, min_d.2));
    log(format!("era centroids (calm): {}", calm.iter().map(|s| format!("{:.0}", s.centroid)).collect::<Vec<_>>().join(" ")));
    for era in 0..8 {
        let (c, b) = (&calm[era], &battle[era]);
        log(format!(
            "era{era} battle/calm: low energy x{:.2}, low fraction {:.1}% -> {:.1}%, onset {:.3} -> {:.3}, rms {:.1} -> {:.1} dBFS",
            b.low_energy / c.low_energy.max(1e-12),
            c.low_frac * 100.0,
            b.low_frac * 100.0,
            c.onset,
            b.onset,
            c.rms_db,
            b.rms_db
        ));
    }
    // determinism
    let a = render(seed, 20.0, &game(4, 0.6), 512);
    let b = render(seed, 20.0, &game(4, 0.6), 333);
    let c = render(seed + 1, 20.0, &game(4, 0.6), 512);
    log(format!("determinism: same seed, different buffer sizes identical = {}; other seed differs = {}", a == b, a != c));
    // loops
    for (name, cues, secs) in [("era4 calm", game(4, 0.0), 600.0), ("era7 battle", game(7, 1.0), 600.0), ("era0 calm", game(0, 0.0), 600.0)] {
        let x = render(seed, secs, &cues, 512);
        let (r, lag) = loop_score(&x, 10.0, 60.0);
        let (rc, lagc) = chroma_loop_score(&x, 10.0, 60.0);
        log(format!("{name} {secs:.0} s: envelope autocorrelation max {r:.3} at {lag:.2} s; chroma autocorrelation max {rc:.3} at {lagc:.1} s"));
    }
    let seg = render(seed, 16.0, &game(4, 0.0), 512);
    let tiled: Vec<f32> = seg.iter().copied().cycle().take(seg.len() * 12).collect();
    let (r, lag) = loop_score(&tiled, 10.0, 60.0);
    log(format!("reference: a 16 s excerpt tiled 12x scores {r:.3} at {lag:.2} s"));
    // cost
    for (name, cues) in [("era7 battle", game(7, 1.0)), ("era4 battle", game(4, 1.0)), ("menu", vec![])] {
        let (v_mean, v_max, _) = voice_usage(seed, &cues, 40.0);
        let c = render_cost(seed, &cues, 20.0, 40.0);
        log(format!(
            "render cost {name}: mean {:.2}% of a 512-frame buffer (p99 {:.2}%, p99.9 {:.2}%, max {:.2}%); voices mean {v_mean:.1}, max {v_max}",
            c.mean * 100.0,
            c.p99 * 100.0,
            c.p999 * 100.0,
            c.max * 100.0
        ));
    }
    std::fs::write(dir.join("report.txt"), report)?;
    Ok(())
}
