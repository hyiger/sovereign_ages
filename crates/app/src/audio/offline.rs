//! Offline rendering and checks (`--render-audio DIR`), for development
//! without speakers:
//!
//! * `DIR/sfx/<name>_<variant>.wav` — every effect variation (16-bit),
//! * `DIR/battle_mix.wav` — 30 s of a real simulated battle (two armies from
//!   every era, ships, aircraft, towers and a construction site) mixed through
//!   the real director, mixer, compressor and limiter, music included,
//! * `DIR/report.txt` — per-effect measurements, problems found, and the
//!   mixer's cost per 512-frame callback.
//!
//! `scripts/check_audio.py DIR` re-checks the WAV files independently.

use super::director::{Director, Sink, View};
use super::mixer::{Bus, Cmd, Mixer, CEILING};
use super::music::{MusicPlayer, MusicScene};
use super::sfx::{self, Bank, Sfx, Sound};
use super::{volume_gain, wav};
use crate::camera::Camera;
use glam::{IVec2, Vec2};
use sovereign_sim::prelude::*;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Measurements of one rendered sound.
#[derive(Clone, Copy, Debug)]
pub struct Check {
    pub secs: f32,
    pub peak: f32,
    /// Loudest 50 ms RMS in dBFS.
    pub rms_db: f32,
    pub dc: f32,
    pub first: f32,
    pub last: f32,
    /// Largest |sample| in the last 5 ms.
    pub tail: f32,
    /// Loop seam jump relative to the largest step inside the loop.
    pub seam: f32,
    /// Worst isolated spike in the second difference relative to its 5 ms
    /// neighborhood (a step inside the sound, e.g. a truncated layer), and where.
    pub click: f32,
    pub click_at: f32,
    pub finite: bool,
}

/// Largest isolated spike of the second difference against the RMS of the
/// second difference in the surrounding ±`ms` (excluding the spike itself).
fn interior_click(x: &[f32], rate: u32, ms: f32) -> (f32, usize) {
    let n = x.len();
    if n < 8 {
        return (0.0, 0);
    }
    let dd: Vec<f32> = (0..n).map(|i| if i == 0 || i + 1 >= n { 0.0 } else { x[i + 1] - 2.0 * x[i] + x[i - 1] }).collect();
    let mut pre = vec![0.0f64; n + 1];
    for i in 0..n {
        pre[i + 1] = pre[i] + (dd[i] as f64).powi(2);
    }
    let w = ((rate as f32 * ms / 1000.0) as usize).max(4);
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-9);
    let mut worst = (0.0f32, 0usize);
    for i in 2..n - 2 {
        let s = dd[i].abs();
        if s < peak * 0.01 {
            continue;
        }
        let (a, b) = (i.saturating_sub(w), (i + w).min(n));
        let (c, d) = (i - 2, i + 3);
        let energy = (pre[b] - pre[a]) - (pre[d] - pre[c]);
        let count = ((b - a) - (d - c)).max(1) as f64;
        let local = ((energy.max(0.0) / count).sqrt() as f32).max(peak * 1e-4);
        let r = s / local;
        if r > worst.0 {
            worst = (r, i);
        }
    }
    worst
}

pub fn check(s: &Sound, rate: u32) -> Check {
    let ch = s.channels.max(1) as usize;
    let d = &s.data;
    let finite = d.iter().all(|x| x.is_finite());
    let peak = d.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let rms = super::dsp::short_rms(d, ch, rate as f32);
    let dc = (0..ch).map(|c| d.iter().skip(c).step_by(ch).map(|x| *x as f64).sum::<f64>() / s.frames().max(1) as f64).fold(0.0f64, |m, x| m.max(x.abs())) as f32;
    let first = d.iter().take(ch).fold(0.0f32, |m, x| m.max(x.abs()));
    let last = d.iter().rev().take(ch).fold(0.0f32, |m, x| m.max(x.abs()));
    let tail_n = (rate as usize / 200) * ch;
    let tail = d.iter().rev().take(tail_n).fold(0.0f32, |m, x| m.max(x.abs()));
    let frames = s.frames();
    let seam = if frames > 2 {
        let step = (0..ch).map(|c| (1..frames).map(|i| (d[i * ch + c] - d[(i - 1) * ch + c]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max).max(1e-9);
        let jump = (0..ch).map(|c| (d[c] - d[(frames - 1) * ch + c]).abs()).fold(0.0f32, f32::max);
        jump / step
    } else {
        0.0
    };
    let mut click = (0.0f32, 0usize);
    for c in 0..ch {
        let x: Vec<f32> = d.iter().skip(c).step_by(ch).copied().collect();
        let k = interior_click(&x, rate, 5.0);
        if k.0 > click.0 {
            click = k;
        }
    }
    Check { secs: frames as f32 / rate as f32, peak, rms_db: 20.0 * rms.max(1e-9).log10(), dc, first, last, tail, seam, click: click.0, click_at: click.1 as f32 / rate as f32, finite }
}

/// An isolated second-difference spike this many times above its neighborhood is a click.
pub const CLICK_LIMIT: f32 = 25.0;

/// Problems with a bank sound (empty when it passes every check).
pub fn problems(s: Sfx, c: &Check) -> Vec<String> {
    let mut p = Vec::new();
    if !c.finite {
        p.push("non-finite samples".into());
    }
    if c.peak > 0.98 {
        p.push(format!("peak {:.3} > 0.98", c.peak));
    }
    if c.dc > 0.003 {
        p.push(format!("DC offset {:.4}", c.dc));
    }
    if c.rms_db < -45.0 {
        p.push(format!("too quiet ({:.1} dBFS)", c.rms_db));
    }
    let max_len = if s.is_loop() { 13.0 } else { 9.0 };
    if !(0.02..=max_len).contains(&c.secs) {
        p.push(format!("length {:.2} s", c.secs));
    }
    if c.click > CLICK_LIMIT {
        p.push(format!("click inside the sound at {:.3} s (spike {:.0}× its surroundings)", c.click_at, c.click));
    }
    if s.is_loop() {
        if c.seam > 1.0 {
            p.push(format!("loop seam jump {:.2}× the largest step", c.seam));
        }
    } else {
        if c.first > 1e-3 {
            p.push(format!("starts with a step ({:.4})", c.first));
        }
        if c.last > 1e-3 || c.tail > 0.05 {
            p.push(format!("ends abruptly (last {:.4}, last 5 ms peak {:.3})", c.last, c.tail));
        }
    }
    p
}

struct Direct<'a>(&'a mut Mixer);
impl Sink for Direct<'_> {
    fn send(&mut self, c: Cmd) {
        self.0.command(c);
    }
}

/// Result of the simulated battle render.
pub struct Battle {
    pub mix: Vec<f32>,
    pub block_us: Vec<f32>,
    pub events: usize,
    pub stats: super::mixer::Stats,
    pub requested: u64,
    pub admitted: u64,
    pub limited: u64,
    pub max_intensity: f32,
    pub units: usize,
    /// Attack, Hit and Died events seen.
    pub combat: [usize; 3],
}

fn spawn_army(defs: &Defs, w: &mut World, p: PlayerId, center: Vec2, facing: f32, wave: u32) -> Vec<EntityId> {
    let land = ["heavy_inf", "light_inf", "ranged_inf", "light_cav", "heavy_cav", "ranged_cav", "siege", "armor", "anti_air"];
    let mut ids = Vec::new();
    let mut k = 0u32;
    for line in land {
        let Some(l) = defs.line_id(line) else { continue };
        for &ut in &defs.line_tiers[l.idx()] {
            // the first wave brings two of every tier, reinforcements one of every other
            let copies = if wave == 0 { 2 } else { u32::from((k + wave) % 2 == 0) };
            for _ in 0..copies {
                let a = k as f32 * 2.399;
                let r = 2.0 + (k as f32 * 0.37).fract() * 11.0;
                let pos = center + Vec2::new(a.cos(), a.sin()) * r;
                ids.push(w.spawn_unit(defs, p, ut, pos));
                k += 1;
            }
            k += 1;
        }
    }
    // ships on the lake to the south, aircraft overhead
    for (line, n) in [("light_ship", 2), ("heavy_ship", 2), ("submarine", 1)] {
        let Some(l) = defs.line_id(line) else { continue };
        let tiers = &defs.line_tiers[l.idx()];
        for i in 0..n.min(tiers.len()) {
            let ut = tiers[(tiers.len() - 1 - i * 2).min(tiers.len() - 1)];
            ids.push(w.spawn_unit(defs, p, ut, Vec2::new(center.x + i as f32 * 4.0 - 4.0, 18.0)));
        }
    }
    for line in ["fighter", "bomber"] {
        let Some(l) = defs.line_id(line) else { continue };
        if let Some(&ut) = defs.line_tiers[l.idx()].last() {
            ids.push(w.spawn_unit(defs, p, ut, center + Vec2::new(-facing * 12.0, 3.0)));
        }
    }
    ids
}

/// Run a battle through the real simulation and mix it for `secs` seconds.
pub fn battle(defs: &Arc<Defs>, bank: &Arc<Bank>, rate: u32, secs: f32) -> Battle {
    let setup = MatchSetup { seed: 5, reveal_map: true, ..Default::default() };
    let mut game = Game::new(defs.clone(), setup);
    let n = 160;
    let mut w = World::new_flat(defs, n, n, 2);
    for y in 0..26 {
        for x in 0..n as i32 {
            let t = w.map.tile_mut(x, y);
            t.terrain = Terrain::DeepWater;
            t.height = -0.6;
        }
    }
    for y in 120..160 {
        for x in 0..n as i32 {
            w.map.tile_mut(x, y).forest = 2;
        }
    }
    for p in 0..2usize {
        w.players[p].era = 5;
        w.players[p].mods_dirty = true;
    }
    let mid = Vec2::new(80.0, 62.0);
    // a city behind each line (a player without cities is eliminated), towers on
    // both sides, and a foundation the first player is building
    if let Some(city) = defs.city_building() {
        w.spawn_building(defs, 0, city, IVec2::new(24, 98), true);
        w.spawn_building(defs, 1, city, IVec2::new(132, 98), true);
    }
    if let Some(tower) = defs.building_id("tower") {
        w.spawn_building(defs, 0, tower, IVec2::new(60, 66), true);
        w.spawn_building(defs, 1, tower, IVec2::new(98, 56), true);
    }
    let mut builders = Vec::new();
    let mut site = None;
    if let (Some(bar), Some(worker)) = (defs.building_id("barracks"), defs.unit_id("worker")) {
        let id = w.spawn_building(defs, 0, bar, IVec2::new(66, 46), false);
        site = Some(id);
        for i in 0..3 {
            builders.push(w.spawn_unit(defs, 0, worker, Vec2::new(65.0 + i as f32, 45.0)));
        }
    }
    game.world = w;
    game.ai = vec![None, None];
    let a = spawn_army(defs, &mut game.world, 0, mid - Vec2::new(16.0, 0.0), -1.0, 0);
    let b = spawn_army(defs, &mut game.world, 1, mid + Vec2::new(16.0, 0.0), 1.0, 0);
    game.world.refresh_mods(defs);
    game.world.rebuild_spatial(defs);
    let units = a.len() + b.len();
    game.command(0, Command::Move { units: a, target: mid + Vec2::new(16.0, 0.0), queue: false, attack_move: true });
    game.command(1, Command::Move { units: b, target: mid - Vec2::new(16.0, 0.0), queue: false, attack_move: true });
    if let Some(s) = site {
        game.command(0, Command::Repair { units: builders, target: s, queue: false });
    }

    let mut camera = Camera::default();
    camera.target = mid;
    camera.distance = 46.0;
    camera.zoom_target = 46.0;
    let screen = Vec2::new(1600.0, 900.0);

    let mut mixer = Mixer::new(rate, None, None);
    mixer.command(Cmd::Bank(bank.clone()));
    let mut music = Box::new(MusicPlayer::new(rate, 11));
    music.set_scene(MusicScene::Game);
    music.set_era(5);
    mixer.command(Cmd::Music(music));
    for (bus, v) in [(Bus::Music, 0.6), (Bus::Effects, 0.8), (Bus::Interface, 0.7), (Bus::Ambience, 0.6)] {
        mixer.command(Cmd::Bus(bus, volume_gain(v)));
    }
    mixer.command(Cmd::Master(volume_gain(0.8)));
    let mut director = Director::new(3);
    director.set_bank(bank.clone());

    let fps = 60.0f32;
    let frames_per_video = rate as f32 / fps;
    let total_frames = (secs * rate as f32) as usize;
    let mut mix = Vec::with_capacity(total_frames * 2 + 1024);
    let mut block = vec![0.0f32; 512 * 2];
    let mut block_us = Vec::new();
    let mut due = 0.0f32;
    let mut sim_acc = 0.0f32;
    let mut t = 0.0f64;
    let mut events = 0;
    let mut max_intensity = 0.0f32;
    let mut wave = 1;
    let mut combat = [0usize; 3];
    while mix.len() < total_frames * 2 {
        sim_acc += 1.0 / fps;
        while sim_acc >= game.dt() {
            game.step();
            sim_acc -= game.dt();
        }
        // reinforcements keep the fight going
        if t > wave as f64 * 9.0 && wave < 3 {
            let a = spawn_army(defs, &mut game.world, 0, mid - Vec2::new(26.0, 0.0), -1.0, wave);
            let b = spawn_army(defs, &mut game.world, 1, mid + Vec2::new(26.0, 0.0), 1.0, wave);
            game.command(0, Command::Move { units: a, target: mid + Vec2::new(16.0, 0.0), queue: false, attack_move: true });
            game.command(1, Command::Move { units: b, target: mid - Vec2::new(16.0, 0.0), queue: false, attack_move: true });
            wave += 1;
        }
        let evs = game.world.drain_events();
        events += evs.len();
        for e in &evs {
            match e {
                GameEvent::Attack { .. } => combat[0] += 1,
                GameEvent::Hit { .. } => combat[1] += 1,
                GameEvent::Died { .. } => combat[2] += 1,
                _ => {}
            }
        }
        {
            let view = View { defs, world: &game.world, viewer: 0, camera: &camera, screen };
            director.world_frame(&view, &evs, 1.0 / fps, t, &mut Direct(&mut mixer));
        }
        max_intensity = max_intensity.max(director.intensity());
        mixer.command(Cmd::MusicIntensity(director.intensity()));
        // drift the camera slowly across the battle line
        camera.target = mid + Vec2::new((t as f32 * 0.21).sin() * 10.0, (t as f32 * 0.13).cos() * 4.0);
        due += frames_per_video;
        while due >= 512.0 {
            let t0 = Instant::now();
            mixer.render(&mut block, 2);
            block_us.push(t0.elapsed().as_secs_f32() * 1e6);
            mix.extend_from_slice(&block);
            due -= 512.0;
        }
        t += 1.0 / fps as f64;
    }
    mix.truncate(total_frames * 2);
    super::dsp::fades(&mut mix, 2, rate as f32, 0.002, 0.3);
    Battle { mix, block_us, events, stats: mixer.stats, requested: director.requested, admitted: director.admitted, limited: director.limited, max_intensity, units, combat }
}

/// Mean cost (µs) of one 512-frame callback for a mixer set up by `prep`,
/// optionally re-triggering `voices` long sounds so the pool stays full.
fn bench(rate: u32, bank: &Arc<Bank>, music: bool, voices: usize) -> f32 {
    let mut m = Mixer::new(rate, None, None);
    m.command(Cmd::Bank(bank.clone()));
    m.command(Cmd::Master(1.0));
    if music {
        m.command(Cmd::Music(Box::new(MusicPlayer::new(rate, 1))));
    }
    let mut buf = vec![0.0f32; 1024];
    let mut total = 0.0f32;
    let blocks = 1500;
    for b in 0..blocks {
        while m.active_voices() < voices {
            let k = m.active_voices();
            m.command(Cmd::Play(super::mixer::Play { gain: 0.05, pan: (k as f32 * 0.7).sin(), lowpass: if k % 2 == 0 { 20_000.0 } else { 4000.0 }, ..super::mixer::Play::new(Sfx::BuildingCollapse, (k % 3) as u16) }));
        }
        let t = Instant::now();
        m.render(&mut buf, 2);
        if b >= 100 {
            total += t.elapsed().as_secs_f32() * 1e6;
        }
    }
    total / (blocks - 100) as f32
}

fn pct(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f32 * p) as usize]
}

/// `--render-audio DIR`: write every effect, the battle mix and a report.
pub fn run(dir: &Path, defs: Arc<Defs>) -> Result<(), String> {
    let rate = 48000;
    let sfx_dir = dir.join("sfx");
    std::fs::create_dir_all(&sfx_dir).map_err(|e| format!("{}: {e}", sfx_dir.display()))?;
    let t0 = Instant::now();
    let bank = Arc::new(sfx::build(rate));
    let build_s = t0.elapsed().as_secs_f32();
    let mut report = String::new();
    let count: usize = bank.sets.iter().map(|s| s.len()).sum();
    let _ = writeln!(report, "Sovereign Ages audio render — {count} effect buffers at {rate} Hz, synthesized in {build_s:.2} s on {} threads, {:.1} MB", rayon::current_num_threads(), bank.total_bytes() as f32 / 1e6);
    let _ = writeln!(report, "\n{:<22} {:>3} {:>2} {:>6} {:>6} {:>7} {:>7} {:>6}  status", "effect", "var", "ch", "secs", "peak", "rms dB", "dc", "click");
    let mut failures = 0;
    for &s in Sfx::ALL {
        for (v, snd) in bank.sets[s.index()].iter().enumerate() {
            let c = check(snd, rate);
            let probs = problems(s, &c);
            failures += usize::from(!probs.is_empty());
            let status = if probs.is_empty() { "ok".to_string() } else { probs.join("; ") };
            let _ = writeln!(report, "{:<22} {:>3} {:>2} {:>6.2} {:>6.3} {:>7.1} {:>7.4} {:>6.1}  {status}", s.info().name, v, snd.channels, c.secs, c.peak, c.rms_db, c.dc, c.click);
            let path = sfx_dir.join(format!("{}_{v}.wav", s.info().name));
            wav::write(&path, rate, snd.channels as u16, &snd.data).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    let t1 = Instant::now();
    let mut b = battle(&defs, &bank, rate, 30.0);
    let wall = t1.elapsed().as_secs_f32();
    let path = dir.join("battle_mix.wav");
    wav::write(&path, rate, 2, &b.mix).map_err(|e| format!("{}: {e}", path.display()))?;
    let peak = b.mix.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let rms = (b.mix.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / b.mix.len().max(1) as f64).sqrt() as f32;
    let budget_us = 512.0 / rate as f32 * 1e6;
    let mean = b.block_us.iter().sum::<f32>() / b.block_us.len().max(1) as f32;
    let p99 = pct(&mut b.block_us, 0.99);
    let max = pct(&mut b.block_us, 1.0);
    let battle_ok = peak <= CEILING + 1e-4 && b.mix.iter().all(|x| x.is_finite()) && rms > 1e-3;
    let _ = writeln!(
        report,
        "\nBattle mix: 30 s, {} units, {} simulation events ({} attacks, {} hits, {} deaths), {} sounds requested, {} played, {} held back by voice limits",
        b.units, b.events, b.combat[0], b.combat[1], b.combat[2], b.requested, b.admitted, b.limited
    );
    let _ = writeln!(report, "  mixer: {} starts, {} voices stolen, {} dropped, at most {} voices at once", b.stats.played, b.stats.stolen, b.stats.dropped, b.stats.max_active);
    let _ = writeln!(report, "  output peak {peak:.3} (ceiling {CEILING}), RMS {:.1} dBFS, limiter min gain {:.2}, peak music intensity {:.2}", 20.0 * rms.max(1e-9).log10(), b.stats.limiter_min, b.max_intensity);
    let _ = writeln!(
        report,
        "  callback cost per 512 frames ({budget_us:.0} µs of audio): mean {mean:.1} µs ({:.2} %), p99 {p99:.1} µs, max {max:.1} µs  [{} build]",
        mean / budget_us * 100.0,
        if cfg!(debug_assertions) { "debug" } else { "release" }
    );
    let _ = writeln!(report, "  battle wall time {wall:.1} s (simulation + director + mixer)");
    let (empty, music, voices) = (bench(rate, &bank, false, 0), bench(rate, &bank, true, 0), bench(rate, &bank, false, super::mixer::MAX_VOICES));
    let _ = writeln!(
        report,
        "  breakdown per 512 frames: buses + compressor + limiter {empty:.1} µs, music placeholder {:.1} µs, {} voices {:.1} µs ({:.2} µs per voice)",
        music - empty,
        super::mixer::MAX_VOICES,
        voices - empty,
        (voices - empty) / super::mixer::MAX_VOICES as f32
    );
    let _ = writeln!(report, "\n{} of {count} effect buffers have problems; battle mix {}", failures, if battle_ok { "ok" } else { "FAILED" });
    std::fs::write(dir.join("report.txt"), &report).map_err(|e| e.to_string())?;
    print!("{report}");
    if failures > 0 || !battle_ok {
        return Err(format!("{failures} effect buffers failed the checks (see report.txt)"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every synthesized buffer is finite, below 0.98, without DC, audible,
    /// sensibly long, and starts/ends without a click (loops: seamless).
    #[test]
    fn every_effect_buffer_passes_the_checks() {
        // a lower rate keeps the debug-build test quick; the recipes are rate independent
        let rate = if cfg!(debug_assertions) { 24000 } else { 48000 };
        let bank = sfx::build(rate);
        let mut bad = Vec::new();
        for &s in Sfx::ALL {
            assert_eq!(bank.variants(s), s.info().variants as usize, "{}", s.info().name);
            for (v, snd) in bank.sets[s.index()].iter().enumerate() {
                let c = check(snd, rate);
                let p = problems(s, &c);
                if !p.is_empty() {
                    bad.push(format!("{}_{v}: {}", s.info().name, p.join("; ")));
                }
                if s.is_loop() {
                    assert_eq!(snd.channels, 2, "loops are stereo");
                }
            }
        }
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn variations_differ() {
        let rate = 16000;
        let bank = sfx::build_only(rate, &[Sfx::MeleeSteel, Sfx::RifleShot, Sfx::Hammer]);
        for s in [Sfx::MeleeSteel, Sfx::RifleShot, Sfx::Hammer] {
            let a = &bank.sets[s.index()][0].data;
            let b = &bank.sets[s.index()][1].data;
            let n = a.len().min(b.len());
            let diff: f32 = a[..n].iter().zip(&b[..n]).map(|(x, y)| (x - y).abs()).sum::<f32>() / n as f32;
            assert!(diff > 1e-3, "{:?} variations are identical", s);
        }
    }

    #[test]
    fn short_battle_stays_under_the_ceiling() {
        let defs = Arc::new(sovereign_sim::data::load_embedded());
        let rate = 16000;
        let bank = Arc::new(sfx::build_only(rate, &[Sfx::MeleeBronze, Sfx::MeleeSteel, Sfx::BowRelease, Sfx::MusketShot, Sfx::RifleShot, Sfx::CannonBoom, Sfx::Explosion, Sfx::UnitDeath, Sfx::ArrowImpact]));
        let b = battle(&defs, &bank, rate, 4.0);
        let peak = b.mix.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(b.mix.iter().all(|x| x.is_finite()));
        assert!(peak <= CEILING + 1e-4, "peak {peak}");
        assert!(b.events > 0, "the armies fought");
    }
}
