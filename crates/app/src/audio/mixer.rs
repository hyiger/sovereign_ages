//! Real-time mixer: runs inside the audio callback.
//!
//! * a preallocated pool of `MAX_VOICES` one-shot voices (linear-interpolated
//!   playback with per-voice rate, constant-power pan, gain and a one-pole
//!   distance low-pass); when the pool is full the least important voice is
//!   released over `RELEASE` frames and the new sound takes its place;
//! * `N_LOOPS` loop slots for ambience beds and battle din, with smoothed gains;
//! * the `MusicPlayer`, rendered into the music bus;
//! * buses Music, Effects, Interface, Ambience with smoothed gains, summed and
//!   passed through a soft-knee compressor and a look-ahead peak limiter whose
//!   output never exceeds `CEILING`, then the master gain.
//!
//! Nothing here allocates, locks or does I/O once constructed: control arrives
//! as `Cmd`s from a lock-free ring drained at the top of every callback, and
//! replaced objects (banks, music players) leave through a second ring so the
//! game thread frees them.

use super::music::{MusicPlayer, MusicScene};
use super::ring::{Consumer, Producer};
use super::sfx::{Bank, Sfx, LOOPS, N_LOOPS};
use std::f32::consts::{FRAC_PI_4, SQRT_2, TAU};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bus {
    Music,
    Effects,
    Interface,
    Ambience,
}

pub const N_BUS: usize = 4;

impl Bus {
    pub const ALL: [Bus; N_BUS] = [Bus::Music, Bus::Effects, Bus::Interface, Bus::Ambience];
    pub fn idx(self) -> usize {
        self as usize
    }
}

/// One-shot voices. 96 keeps the tails of a 200-unit battle ringing (64 were
/// saturated and stole ~650 sounds in the offline battle) for ~1.5 µs per voice
/// per 512-frame callback.
pub const MAX_VOICES: usize = 96;
/// Frames processed per internal block.
pub const BLOCK: usize = 256;
/// Output ceiling of the limiter (-0.5 dBFS).
pub const CEILING: f32 = 0.944;
/// Fade-out length of a stolen voice (frames).
pub const RELEASE: u32 = 96;
/// Look-ahead of the limiter (frames).
const LOOKAHEAD: usize = 64;
/// Most commands applied per callback (bounds the callback's work; the rest wait).
const MAX_CMDS_PER_RENDER: usize = 1024;

/// One sound to start.
#[derive(Clone, Copy, Debug)]
pub struct Play {
    pub sfx: Sfx,
    pub var: u16,
    pub bus: Bus,
    pub gain: f32,
    /// -1 (left) .. 1 (right).
    pub pan: f32,
    /// Playback-rate multiplier (pitch).
    pub rate: f32,
    pub priority: f32,
    /// Distance low-pass cutoff in Hz; 18 kHz or more bypasses it.
    pub lowpass: f32,
    /// Start delay in frames at the bank rate (the mixer converts it to output frames).
    pub delay: u32,
}

impl Play {
    pub fn new(sfx: Sfx, var: u16) -> Play {
        let inf = sfx.info();
        Play { sfx, var, bus: inf.bus, gain: 1.0, pan: 0.0, rate: 1.0, priority: inf.priority, lowpass: 20000.0, delay: 0 }
    }
}

pub enum Cmd {
    Play(Play),
    Bus(Bus, f32),
    Master(f32),
    Loop(u8, f32),
    MusicScene(MusicScene),
    MusicEra(u8),
    MusicIntensity(f32),
    Bank(Arc<Bank>),
    Music(Box<MusicPlayer>),
    /// Release every effect/ambience voice and fade the loops out.
    Hush,
}

/// Objects the audio thread hands back to be freed elsewhere.
pub enum Garbage {
    Bank(#[allow(dead_code)] Arc<Bank>),
    Music(#[allow(dead_code)] Box<MusicPlayer>),
}

/// Per-effect voice counters (diagnostics for the offline render).
#[derive(Clone, Copy, Default, Debug)]
pub struct KindStats {
    /// Got a voice (a free one, or one taken from a quieter sound).
    pub started: u32,
    /// Lost its voice to a more important sound.
    pub stolen: u32,
    /// Refused: the pool was full of more important sounds.
    pub dropped: u32,
}

pub const N_SFX: usize = Sfx::ALL.len();

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub played: u64,
    pub stolen: u64,
    pub dropped: u64,
    pub max_active: usize,
    /// Largest absolute output sample since the last reset.
    pub peak: f32,
    /// Lowest gain the limiter applied since the last reset.
    pub limiter_min: f32,
}

/// Pan matrix [l→L, r→L, l→R, r→R] with a constant-power law (unity at center).
/// Stereo sources are narrowed as they move to a side so both channels stay audible.
pub fn pan_matrix(pan: f32, gain: f32, stereo: bool) -> [f32; 4] {
    let p = pan.clamp(-1.0, 1.0);
    let a = (p + 1.0) * FRAC_PI_4;
    let (gl, gr) = (a.cos() * SQRT_2 * gain, a.sin() * SQRT_2 * gain);
    if !stereo {
        return [gl, 0.0, gr, 0.0];
    }
    let w = 1.0 - p.abs() * 0.6;
    [gl * (1.0 + w) * 0.5, gl * (1.0 - w) * 0.5, gr * (1.0 - w) * 0.5, gr * (1.0 + w) * 0.5]
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    sfx: Sfx,
    var: u16,
    bus: u8,
    pos: f64,
    step: f64,
    g: [f32; 4],
    lp_a: f32,
    lp: [f32; 2],
    delay: u32,
    priority: f32,
    gain: f32,
    /// Frames left in a release fade (0 = not releasing) and the fade's length.
    release: u32,
    release_len: u32,
    releasing: bool,
    next: Option<Play>,
}

impl Voice {
    const IDLE: Voice = Voice {
        active: false,
        sfx: Sfx::Click,
        var: 0,
        bus: 0,
        pos: 0.0,
        step: 1.0,
        g: [0.0; 4],
        lp_a: 1.0,
        lp: [0.0; 2],
        delay: 0,
        priority: 0.0,
        gain: 0.0,
        release: 0,
        release_len: RELEASE,
        releasing: false,
        next: None,
    };

    fn start(&mut self, p: &Play, bank: &Bank, out_rate: f32) {
        let stereo = bank.get(p.sfx, p.var as usize).is_some_and(|s| s.channels == 2);
        *self = Voice {
            active: true,
            sfx: p.sfx,
            var: p.var,
            bus: p.bus.idx() as u8,
            pos: 0.0,
            step: (p.rate.clamp(0.25, 4.0) as f64) * bank.rate as f64 / out_rate as f64,
            g: pan_matrix(p.pan, p.gain.max(0.0), stereo),
            lp_a: if p.lowpass >= 18_000.0 { 1.0 } else { 1.0 - (-TAU * p.lowpass.max(50.0) / out_rate).exp() },
            lp: [0.0; 2],
            delay: (p.delay as f64 * out_rate as f64 / bank.rate.max(1) as f64) as u32,
            priority: p.priority,
            gain: p.gain,
            release: 0,
            release_len: RELEASE,
            releasing: false,
            next: None,
        };
    }

    /// Voice reached its end (or its release finished): start the queued sound or go idle.
    fn finish(&mut self, bank: &Bank, out_rate: f32) {
        match self.next.take() {
            Some(p) => self.start(&p, bank, out_rate),
            None => self.active = false,
        }
    }

    /// Steal score: low = steal first (quiet, unimportant, nearly finished).
    /// Interface feedback is short and must not be lost, so it scores far higher.
    fn score(&self, bank: &Bank) -> f32 {
        let frames = bank.get(self.sfx, self.var as usize).map_or(1, |s| s.frames()).max(1);
        let progress = (self.pos / frames as f64).clamp(0.0, 1.0) as f32;
        let ui = if self.bus as usize == Bus::Interface.idx() { 1000.0 } else { 1.0 };
        self.priority.max(0.01) * self.gain.max(1e-4) * (1.0 - 0.7 * progress) * ui
    }

    /// Mix up to `n` frames into the stereo accumulator `acc`.
    fn mix(&mut self, bank: &Bank, acc: &mut [f32], n: usize, out_rate: f32) {
        let mut i = 0;
        while i < n && self.active {
            if self.delay > 0 {
                let skip = (self.delay as usize).min(n - i);
                self.delay -= skip as u32;
                i += skip;
                continue;
            }
            let Some(snd) = bank.get(self.sfx, self.var as usize) else {
                self.active = false;
                return;
            };
            let frames = snd.frames();
            // frames we can render before the interpolator would read past the end
            let last = frames.saturating_sub(1) as f64;
            let avail = if self.pos < last { ((last - self.pos) / self.step).ceil() as usize } else { 0 };
            let mut run = (n - i).min(avail);
            if self.release > 0 {
                run = run.min(self.release as usize);
            }
            if run > 0 {
                let out = &mut acc[i * 2..(i + run) * 2];
                match (snd.channels == 2, self.release > 0, self.lp_a < 1.0) {
                    (false, false, false) => self.run::<false, false, false>(&snd.data, out),
                    (false, false, true) => self.run::<false, false, true>(&snd.data, out),
                    (false, true, false) => self.run::<false, true, false>(&snd.data, out),
                    (false, true, true) => self.run::<false, true, true>(&snd.data, out),
                    (true, false, false) => self.run::<true, false, false>(&snd.data, out),
                    (true, false, true) => self.run::<true, false, true>(&snd.data, out),
                    (true, true, false) => self.run::<true, true, false>(&snd.data, out),
                    (true, true, true) => self.run::<true, true, true>(&snd.data, out),
                }
                i += run;
            }
            let ended = self.pos >= last;
            let released = self.releasing && self.release == 0;
            if ended || released {
                // end of the sound, or a steal/hush fade finished: start the queued sound or go idle
                self.releasing = false;
                self.finish(bank, out_rate);
            } else if i >= n {
                break;
            }
        }
    }

    /// Render `out.len() / 2` frames; the caller guarantees the read stays in bounds
    /// and, when RELEASE, that the fade does not run past its end.
    #[inline(always)]
    fn run<const STEREO: bool, const RELEASE: bool, const LP: bool>(&mut self, data: &[f32], out: &mut [f32]) {
        let (g0, g1, g2, g3) = (self.g[0], self.g[1], self.g[2], self.g[3]);
        let (mut l0, mut l1) = (self.lp[0], self.lp[1]);
        let a = self.lp_a;
        let mut pos = self.pos;
        let step = self.step;
        let mut rel = self.release;
        let inv = 1.0 / self.release_len.max(1) as f32;
        for o in out.chunks_exact_mut(2) {
            let i0 = pos as usize;
            let fr = (pos - i0 as f64) as f32;
            let (sl, sr) = if STEREO {
                let k = i0 * 2;
                (data[k] + (data[k + 2] - data[k]) * fr, data[k + 1] + (data[k + 3] - data[k + 1]) * fr)
            } else {
                let s = data[i0] + (data[i0 + 1] - data[i0]) * fr;
                (s, s)
            };
            let (x, y) = if LP {
                l0 += a * (sl - l0);
                l1 += a * (sr - l1);
                (l0, l1)
            } else {
                (sl, sr)
            };
            let k = if RELEASE {
                let k = rel as f32 * inv;
                rel = rel.saturating_sub(1);
                k
            } else {
                1.0
            };
            o[0] += (x * g0 + y * g1) * k;
            o[1] += (x * g2 + y * g3) * k;
            pos += step;
        }
        self.pos = pos;
        self.lp = [l0, l1];
        if RELEASE {
            self.release = rel;
        }
    }
}

/// Exponentially smoothed gain, stepped once per block (linear ramp inside the block).
#[derive(Clone, Copy)]
struct Smooth {
    cur: f32,
    target: f32,
    tau: f32,
}

impl Smooth {
    fn new(v: f32, tau: f32) -> Smooth {
        Smooth { cur: v, target: v, tau }
    }
    fn step(&mut self, frames: usize, rate: f32) -> (f32, f32) {
        let a = self.cur;
        let k = 1.0 - (-(frames as f32) / (self.tau * rate)).exp();
        self.cur += (self.target - self.cur) * k;
        if (self.cur - self.target).abs() < 1e-5 {
            self.cur = self.target;
        }
        (a, self.cur)
    }
}

#[derive(Clone, Copy)]
struct LoopVoice {
    pos: usize,
    gain: Smooth,
}

/// Feed-forward soft-knee peak compressor (stereo linked).
struct Compressor {
    env: f32,
    att: f32,
    rel: f32,
    thr_db: f32,
    ratio: f32,
    knee_db: f32,
    /// Linear level below which the compressor is transparent (skips the log math).
    floor: f32,
}

impl Compressor {
    fn new(rate: f32) -> Compressor {
        let c = |s: f32| 1.0 - (-1.0 / (s * rate)).exp();
        let (thr_db, knee_db) = (-10.0f32, 8.0f32);
        Compressor { env: 0.0, att: c(0.003), rel: c(0.15), thr_db, ratio: 3.0, knee_db, floor: 10f32.powf((thr_db - knee_db * 0.5) / 20.0) }
    }
    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let x = l.abs().max(r.abs());
        let c = if x > self.env { self.att } else { self.rel };
        self.env += c * (x - self.env);
        if self.env <= self.floor {
            if self.env < 1e-9 {
                self.env = 0.0;
            }
            return (l, r);
        }
        let over = 20.0 * self.env.log10() - self.thr_db;
        let h = self.knee_db * 0.5;
        let slope = 1.0 / self.ratio - 1.0;
        let gr_db = if over <= -h {
            return (l, r);
        } else if over >= h {
            over * slope
        } else {
            slope * (over + h) * (over + h) / (2.0 * self.knee_db)
        };
        let g = 10f32.powf(gr_db / 20.0);
        (l * g, r * g)
    }
}

const LIM_RING: usize = 128;
const LIM_W: usize = LOOKAHEAD + 1;

/// Look-ahead peak limiter. The gain applied to the sample leaving the delay
/// line is a box average of a sliding minimum of the required gains over the
/// look-ahead window, so it is never above what that sample needs: the output
/// cannot exceed the ceiling, and gain changes are smooth (no clicks).
struct Limiter {
    dl: [f32; LIM_RING],
    dr: [f32; LIM_RING],
    dq_i: [u64; LIM_RING],
    dq_v: [f32; LIM_RING],
    dq_head: usize,
    dq_len: usize,
    boxbuf: [f32; LIM_W],
    box_sum: f64,
    n: u64,
    rel: f32,
    rel_coef: f32,
    ceiling: f32,
}

impl Limiter {
    fn new(rate: f32, ceiling: f32) -> Limiter {
        Limiter {
            dl: [0.0; LIM_RING],
            dr: [0.0; LIM_RING],
            dq_i: [0; LIM_RING],
            dq_v: [1.0; LIM_RING],
            dq_head: 0,
            dq_len: 0,
            boxbuf: [1.0; LIM_W],
            box_sum: LIM_W as f64,
            n: 0,
            rel: 1.0,
            rel_coef: 1.0 - (-1.0 / (0.08 * rate)).exp(),
            ceiling,
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32, f32) {
        let p = l.abs().max(r.abs());
        let req = if p > self.ceiling { self.ceiling / p } else { 1.0 };
        self.rel = req.min(self.rel + (1.0 - self.rel) * self.rel_coef);
        let v = self.rel;
        // sliding minimum over the last LIM_W values (monotonic deque)
        while self.dq_len > 0 {
            let back = (self.dq_head + self.dq_len - 1) % LIM_RING;
            if self.dq_v[back] >= v {
                self.dq_len -= 1;
            } else {
                break;
            }
        }
        let slot = (self.dq_head + self.dq_len) % LIM_RING;
        self.dq_i[slot] = self.n;
        self.dq_v[slot] = v;
        self.dq_len += 1;
        while self.dq_i[self.dq_head] + (LIM_W as u64) <= self.n {
            self.dq_head = (self.dq_head + 1) % LIM_RING;
            self.dq_len -= 1;
        }
        let h = self.dq_v[self.dq_head];
        // box average of the held minimum over the same window length
        let bi = (self.n % LIM_W as u64) as usize;
        self.box_sum += h as f64 - self.boxbuf[bi] as f64;
        self.boxbuf[bi] = h;
        let g = ((self.box_sum / LIM_W as f64) as f32).min(1.0);
        // delayed signal
        let wi = (self.n % LIM_RING as u64) as usize;
        self.dl[wi] = l;
        self.dr[wi] = r;
        let ri = ((self.n + (LIM_RING - LOOKAHEAD) as u64) % LIM_RING as u64) as usize;
        let out = (self.dl[ri] * g, self.dr[ri] * g, g);
        self.n += 1;
        out
    }
}

pub struct Mixer {
    rate: f32,
    cmds: Option<Consumer<Cmd>>,
    garbage: Option<Producer<Garbage>>,
    bank: Option<Arc<Bank>>,
    music: Option<Box<MusicPlayer>>,
    voices: [Voice; MAX_VOICES],
    loops: [LoopVoice; N_LOOPS],
    bus: [Smooth; N_BUS],
    master: Smooth,
    acc: [[f32; BLOCK * 2]; N_BUS],
    mix: [f32; BLOCK * 2],
    comp: Compressor,
    limiter: Limiter,
    pub stats: Stats,
    pub kinds: [KindStats; N_SFX],
}

impl Mixer {
    /// A mixer for `rate` Hz output. With `cmds` it drains that ring at the top of
    /// every `render`; replaced objects go to `garbage` (or are dropped when None,
    /// which is only acceptable off the audio thread, e.g. offline rendering).
    pub fn new(rate: u32, cmds: Option<Consumer<Cmd>>, garbage: Option<Producer<Garbage>>) -> Box<Mixer> {
        let rate = rate.max(8000) as f32;
        let bus = [Smooth::new(1.0, 0.3), Smooth::new(1.0, 0.03), Smooth::new(1.0, 0.03), Smooth::new(1.0, 0.25)];
        Box::new(Mixer {
            rate,
            cmds,
            garbage,
            bank: None,
            music: None,
            voices: [Voice::IDLE; MAX_VOICES],
            loops: [LoopVoice { pos: 0, gain: Smooth::new(0.0, 0.6) }; N_LOOPS],
            bus,
            master: Smooth::new(0.0, 0.05),
            acc: [[0.0; BLOCK * 2]; N_BUS],
            mix: [0.0; BLOCK * 2],
            comp: Compressor::new(rate),
            limiter: Limiter::new(rate, CEILING),
            stats: Stats { limiter_min: 1.0, ..Default::default() },
            kinds: [KindStats::default(); N_SFX],
        })
    }

    /// Change the output rate (only while no stream is running): resets dynamics.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn set_rate(&mut self, rate: u32) {
        let rate = rate.max(8000) as f32;
        if (rate - self.rate).abs() > 0.5 {
            self.rate = rate;
            self.comp = Compressor::new(rate);
            self.limiter = Limiter::new(rate, CEILING);
            for v in self.voices.iter_mut() {
                v.active = false;
            }
        }
    }

    /// Apply the commands queued while no stream was running (only call when no
    /// stream exists): settings, music and bank changes take effect, sounds that
    /// were requested meanwhile are stale and are dropped.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn drain_stale(&mut self) {
        while let Some(c) = self.cmds.as_mut().and_then(|q| q.pop()) {
            if !matches!(c, Cmd::Play(_)) {
                self.command(c);
            }
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn dispose(&mut self, g: Garbage) {
        if let Some(p) = self.garbage.as_mut() {
            if let Err(g) = p.push(g) {
                // never free on the audio thread: leaking a replaced bank is the lesser evil
                std::mem::forget(g);
            }
        }
    }

    pub fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Play(p) => self.play(p),
            Cmd::Bus(b, g) => self.bus[b.idx()].target = if g.is_finite() { g.clamp(0.0, 4.0) } else { 0.0 },
            Cmd::Master(g) => self.master.target = if g.is_finite() { g.clamp(0.0, 1.0) } else { 0.0 },
            Cmd::Loop(slot, g) => {
                if let Some(l) = self.loops.get_mut(slot as usize) {
                    l.gain.target = if g.is_finite() { g.clamp(0.0, 4.0) } else { 0.0 };
                }
            }
            Cmd::MusicScene(s) => {
                if let Some(m) = self.music.as_mut() {
                    m.set_scene(s);
                }
            }
            Cmd::MusicEra(e) => {
                if let Some(m) = self.music.as_mut() {
                    m.set_era(e);
                }
            }
            Cmd::MusicIntensity(i) => {
                if let Some(m) = self.music.as_mut() {
                    m.set_intensity(i);
                }
            }
            Cmd::Bank(b) => {
                for v in self.voices.iter_mut() {
                    v.active = false;
                }
                if let Some(old) = self.bank.replace(b) {
                    self.dispose(Garbage::Bank(old));
                }
            }
            Cmd::Music(m) => {
                if let Some(old) = self.music.replace(m) {
                    self.dispose(Garbage::Music(old));
                }
            }
            Cmd::Hush => {
                for v in self.voices.iter_mut().filter(|v| v.active) {
                    if v.bus as usize != Bus::Interface.idx() && !v.releasing {
                        v.release = RELEASE * 8;
                        v.release_len = RELEASE * 8;
                        v.releasing = true;
                        v.next = None;
                    }
                }
                for l in self.loops.iter_mut() {
                    l.gain.target = 0.0;
                }
            }
        }
    }

    fn play(&mut self, p: Play) {
        self.stats.played += 1;
        let Some(bank) = self.bank.as_deref() else {
            self.stats.dropped += 1;
            return;
        };
        if bank.get(p.sfx, p.var as usize).is_none() || !(p.gain > 1e-5) {
            self.stats.dropped += 1;
            self.kinds[p.sfx.index()].dropped += 1;
            return;
        }
        let rate = self.rate;
        if let Some(v) = self.voices.iter_mut().find(|v| !v.active) {
            v.start(&p, bank, rate);
            self.kinds[p.sfx.index()].started += 1;
        } else {
            let mut best: Option<usize> = None;
            let mut best_score = f32::MAX;
            for (i, v) in self.voices.iter().enumerate() {
                if v.releasing {
                    continue;
                }
                let s = v.score(bank);
                if s < best_score {
                    best_score = s;
                    best = Some(i);
                }
            }
            let new_score = if p.bus == Bus::Interface { f32::MAX } else { p.priority.max(0.01) * p.gain };
            match best {
                Some(i) if best_score < new_score => {
                    self.stats.stolen += 1;
                    self.kinds[self.voices[i].sfx.index()].stolen += 1;
                    self.kinds[p.sfx.index()].started += 1;
                    let v = &mut self.voices[i];
                    if v.delay > 0 && v.pos == 0.0 {
                        // the victim has not started yet (staggered start): nothing to fade
                        v.start(&p, bank, rate);
                    } else {
                        v.release = RELEASE;
                        v.release_len = RELEASE;
                        v.releasing = true;
                        v.next = Some(p);
                    }
                }
                _ => {
                    self.stats.dropped += 1;
                    self.kinds[p.sfx.index()].dropped += 1;
                }
            }
        }
        let active = self.active_voices();
        self.stats.max_active = self.stats.max_active.max(active);
    }

    /// Fill an interleaved device buffer with `channels` channels.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        for _ in 0..MAX_CMDS_PER_RENDER {
            let Some(c) = self.cmds.as_mut().and_then(|q| q.pop()) else { break };
            self.command(c);
        }
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(BLOCK);
            self.render_block(n);
            for i in 0..n {
                let (l, r) = (self.mix[i * 2], self.mix[i * 2 + 1]);
                let o = &mut out[(done + i) * channels..(done + i + 1) * channels];
                if channels == 1 {
                    o[0] = (l + r) * 0.5;
                } else {
                    o[0] = l;
                    o[1] = r;
                    for x in o[2..].iter_mut() {
                        *x = 0.0;
                    }
                }
            }
            done += n;
        }
        for x in out[frames * channels..].iter_mut() {
            *x = 0.0;
        }
    }

    fn render_block(&mut self, n: usize) {
        for a in self.acc.iter_mut() {
            a[..n * 2].fill(0.0);
        }
        let rate = self.rate;
        if let Some(bank) = self.bank.as_deref() {
            for v in self.voices.iter_mut() {
                if v.active {
                    let b = (v.bus as usize).min(N_BUS - 1);
                    v.mix(bank, &mut self.acc[b][..n * 2], n, rate);
                }
            }
            for (slot, lv) in self.loops.iter_mut().enumerate() {
                let (g0, g1) = lv.gain.step(n, rate);
                if g0 <= 0.0 && g1 <= 0.0 {
                    continue;
                }
                let sfx = LOOPS[slot];
                let Some(snd) = bank.get(sfx, 0) else { continue };
                let frames = snd.frames();
                if frames < 2 || snd.channels != 2 {
                    continue;
                }
                let acc = &mut self.acc[sfx.info().bus.idx()];
                let gk = (g1 - g0) / n as f32;
                let mut p = lv.pos.min(frames - 1);
                for i in 0..n {
                    let g = g0 + gk * i as f32;
                    acc[i * 2] += snd.data[p * 2] * g;
                    acc[i * 2 + 1] += snd.data[p * 2 + 1] * g;
                    p += 1;
                    if p == frames {
                        p = 0;
                    }
                }
                lv.pos = p;
            }
        }
        if let Some(m) = self.music.as_mut() {
            m.render(&mut self.acc[Bus::Music.idx()][..n * 2]);
        }
        let mix = &mut self.mix[..n * 2];
        mix.fill(0.0);
        for b in 0..N_BUS {
            let (g0, g1) = self.bus[b].step(n, rate);
            if g0 <= 0.0 && g1 <= 0.0 {
                continue;
            }
            let gk = (g1 - g0) / n as f32;
            let a = &self.acc[b];
            for i in 0..n {
                let g = g0 + gk * i as f32;
                mix[i * 2] += a[i * 2] * g;
                mix[i * 2 + 1] += a[i * 2 + 1] * g;
            }
        }
        let (m0, m1) = self.master.step(n, rate);
        let mk = (m1 - m0) / n as f32;
        let mut peak = self.stats.peak;
        let mut gmin = self.stats.limiter_min;
        for i in 0..n {
            let (l, r) = self.comp.process(mix[i * 2], mix[i * 2 + 1]);
            let (l, r, g) = self.limiter.process(l, r);
            gmin = gmin.min(g);
            let m = m0 + mk * i as f32;
            let l = if l.is_finite() { (l * m).clamp(-CEILING, CEILING) } else { 0.0 };
            let r = if r.is_finite() { (r * m).clamp(-CEILING, CEILING) } else { 0.0 };
            peak = peak.max(l.abs()).max(r.abs());
            mix[i * 2] = l;
            mix[i * 2 + 1] = r;
        }
        self.stats.peak = peak;
        self.stats.limiter_min = gmin;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::sfx::Sound;

    /// A bank where every effect is a 1-second constant-amplitude tone (mono).
    fn test_bank(rate: u32, amp: f32) -> Arc<Bank> {
        let n = rate as usize;
        let sets = Sfx::ALL
            .iter()
            .map(|s| {
                let ch = if s.is_loop() { 2 } else { 1 };
                let data: Vec<f32> = (0..n * ch).map(|i| amp * ((i / ch) as f32 * 0.05).sin()).collect();
                vec![Sound { data, channels: ch as u8 }]
            })
            .collect();
        Arc::new(Bank { rate, sets })
    }

    fn mixer(amp: f32) -> Box<Mixer> {
        let mut m = Mixer::new(48000, None, None);
        m.command(Cmd::Bank(test_bank(48000, amp)));
        m.command(Cmd::Master(1.0));
        m.master.cur = 1.0;
        m
    }

    fn rms(b: &[f32]) -> f32 {
        (b.iter().map(|x| x * x).sum::<f32>() / b.len().max(1) as f32).sqrt()
    }

    #[test]
    fn pan_law_is_constant_power() {
        for k in 0..=20 {
            let p = -1.0 + k as f32 * 0.1;
            let g = pan_matrix(p, 1.0, false);
            let power = g[0] * g[0] + g[2] * g[2];
            assert!((power - 2.0).abs() < 1e-4, "pan {p}: power {power}");
        }
        let c = pan_matrix(0.0, 1.0, false);
        assert!((c[0] - 1.0).abs() < 1e-5 && (c[2] - 1.0).abs() < 1e-5, "unity at center");
        let left = pan_matrix(-1.0, 1.0, false);
        assert!(left[2].abs() < 1e-5 && left[0] > 1.4);
        // stereo sources at center pass straight through
        let s = pan_matrix(0.0, 1.0, true);
        assert!((s[0] - 1.0).abs() < 1e-5 && s[1].abs() < 1e-5 && s[2].abs() < 1e-5 && (s[3] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn voice_stealing_prefers_quiet_low_priority_voices() {
        let mut m = mixer(0.01);
        for _ in 0..MAX_VOICES {
            m.command(Cmd::Play(Play { gain: 0.1, priority: 0.2, ..Play::new(Sfx::Hammer, 0) }));
        }
        assert_eq!(m.active_voices(), MAX_VOICES);
        assert_eq!(m.stats.stolen, 0);
        // a quieter, less important sound is dropped
        m.command(Cmd::Play(Play { gain: 0.05, priority: 0.1, ..Play::new(Sfx::BulletImpact, 0) }));
        assert_eq!(m.stats.dropped, 1);
        // interface feedback always gets a voice, however quiet
        m.command(Cmd::Play(Play { gain: 0.01, ..Play::new(Sfx::Click, 0) }));
        assert_eq!(m.stats.stolen, 1, "a click steals");
        // an important one steals a voice: the victim fades out, then the new sound plays
        m.command(Cmd::Play(Play { gain: 1.0, priority: 1.0, bus: Bus::Effects, ..Play::new(Sfx::UnderAttack, 0) }));
        assert_eq!(m.stats.stolen, 2);
        assert!(!m.voices.iter().any(|v| v.active && v.sfx == Sfx::UnderAttack), "starts after the release fade");
        let mut out = vec![0.0; 512 * 2];
        m.render(&mut out, 2);
        assert!(m.voices.iter().any(|v| v.active && v.sfx == Sfx::UnderAttack), "took over the stolen voice");
        assert_eq!(m.active_voices(), MAX_VOICES);
        // the release fade is click-free: no sample-to-sample jump beyond the signal's own slope
        let max_step = (1..512).map(|i| (out[i * 2] - out[i * 2 - 2]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 1.0, "step {max_step}");
    }

    #[test]
    fn limiter_holds_the_ceiling_in_a_200_voice_pileup() {
        let mut m = mixer(0.95);
        m.command(Cmd::Bus(Bus::Effects, 4.0));
        m.bus[Bus::Effects.idx()].cur = 4.0;
        let mut out = vec![0.0; 1024 * 2];
        let mut peak = 0.0f32;
        for k in 0..200 {
            m.command(Cmd::Play(Play { gain: 2.0, pan: (k as f32 * 0.37).sin(), ..Play::new(Sfx::CannonBoom, 0) }));
            if k % 8 == 0 {
                m.render(&mut out, 2);
                peak = peak.max(out.iter().fold(0.0f32, |a, x| a.max(x.abs())));
                assert!(out.iter().all(|x| x.is_finite()));
            }
        }
        for _ in 0..20 {
            m.render(&mut out, 2);
            peak = peak.max(out.iter().fold(0.0f32, |a, x| a.max(x.abs())));
        }
        assert!(peak <= CEILING + 1e-6, "peak {peak}");
        assert!(peak > 0.5, "still loud: {peak}");
        assert!(m.stats.limiter_min < 0.5, "limiter engaged: {}", m.stats.limiter_min);
    }

    #[test]
    fn limiter_alone_never_overshoots_on_impulses() {
        let mut lim = Limiter::new(48000.0, CEILING);
        let rng = crate::audio::dsp::Rng::new(9);
        let mut peak = 0.0f32;
        for i in 0..200_000 {
            let burst = if i % 977 < 3 { 8.0 } else { 0.3 };
            let (l, r, _) = lim.process(rng.s() * burst, rng.s() * burst);
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak <= CEILING + 1e-5, "peak {peak}");
    }

    #[test]
    fn bus_gains_scale_their_bus_only() {
        let render_rms = |effects: f32, interface: f32, sfx: Sfx| {
            let mut m = mixer(0.05);
            for (b, g) in [(Bus::Effects, effects), (Bus::Interface, interface)] {
                m.command(Cmd::Bus(b, g));
                m.bus[b.idx()].cur = g;
            }
            m.command(Cmd::Play(Play::new(sfx, 0)));
            let mut out = vec![0.0; 4096 * 2];
            m.render(&mut out, 2);
            rms(&out[2048..])
        };
        let full = render_rms(1.0, 1.0, Sfx::Hammer);
        let half = render_rms(0.5, 1.0, Sfx::Hammer);
        let muted = render_rms(0.0, 1.0, Sfx::Hammer);
        assert!(full > 0.01);
        assert!((half / full - 0.5).abs() < 0.02, "half {half} full {full}");
        assert!(muted < 1e-6);
        // the interface bus is unaffected by the effects gain
        let ui = render_rms(0.0, 1.0, Sfx::Click);
        assert!(ui > 0.01);
    }

    #[test]
    fn master_and_loops_fade_smoothly() {
        let mut m = Mixer::new(48000, None, None);
        m.command(Cmd::Bank(test_bank(48000, 0.2)));
        m.command(Cmd::Master(1.0));
        m.command(Cmd::Loop(0, 1.0));
        let mut out = vec![0.0; 256 * 2];
        m.render(&mut out, 2);
        // fades in from silence, no step at the start
        assert!(out[0].abs() < 1e-3 && out[1].abs() < 1e-3);
        for _ in 0..400 {
            m.render(&mut out, 2);
        }
        assert!(rms(&out) > 0.05, "loop audible after the fade");
        m.command(Cmd::Hush);
        for _ in 0..800 {
            m.render(&mut out, 2);
        }
        assert!(rms(&out) < 1e-3, "hushed");
    }

    #[test]
    fn hushed_voices_fade_out_and_stay_silent() {
        let mut m = mixer(0.3);
        m.command(Cmd::Play(Play::new(Sfx::CannonBoom, 0)));
        m.command(Cmd::Play(Play::new(Sfx::Click, 0)));
        let mut out = vec![0.0; 512 * 2];
        m.render(&mut out, 2);
        assert_eq!(m.active_voices(), 2);
        m.command(Cmd::Hush);
        let mut prev = out[1022];
        let mut max_step = 0.0f32;
        for _ in 0..4 {
            m.render(&mut out, 2);
            for f in 0..512 {
                max_step = max_step.max((out[f * 2] - prev).abs());
                prev = out[f * 2];
            }
        }
        // the effect faded out (interface sounds are left to finish) and did not come back
        assert!(!m.voices.iter().any(|v| v.active && v.sfx == Sfx::CannonBoom));
        assert!(max_step < 0.05, "fade step {max_step}");
    }

    /// A bank whose every effect is a 1 kHz sine (0.5 s) at `rate`.
    fn sine_bank(rate: u32) -> Arc<Bank> {
        let n = rate as usize / 2;
        let sets = Sfx::ALL
            .iter()
            .map(|s| {
                let ch = if s.is_loop() { 2 } else { 1 };
                let data = (0..n * ch).map(|i| 0.5 * (TAU * 1000.0 * (i / ch) as f32 / rate as f32).sin()).collect();
                vec![Sound { data, channels: ch as u8 }]
            })
            .collect();
        Arc::new(Bank { rate, sets })
    }

    /// Device rates 44.1/48/96 kHz (the bank is capped at 48 kHz and resampled),
    /// mono/stereo/5.1 layouts and buffer sizes 64..4096: no panic, nothing
    /// non-finite or above the ceiling, the right pitch, and start delays that
    /// mean the same time at every rate.
    #[test]
    fn any_device_rate_layout_and_buffer_size() {
        for rate in [44_100u32, 48_000, 96_000] {
            let bank_rate = rate.min(48_000);
            let bank = sine_bank(bank_rate);
            for channels in [1usize, 2, 6] {
                for frames in [64usize, 100, 512, 4096] {
                    let mut m = Mixer::new(rate, None, None);
                    m.command(Cmd::Bank(bank.clone()));
                    m.command(Cmd::Master(1.0));
                    m.master.cur = 1.0;
                    // starts 0.1 s in (the delay is given in bank frames)
                    m.command(Cmd::Play(Play { delay: bank_rate / 10, ..Play::new(Sfx::Hammer, 0) }));
                    let total = rate as usize * 4 / 10;
                    let mut out = vec![0.0f32; frames * channels];
                    let mut left = Vec::with_capacity(total + frames);
                    while left.len() < total {
                        m.render(&mut out, channels);
                        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= CEILING), "{rate} Hz {channels} ch {frames}");
                        left.extend(out.chunks(channels).map(|f| f[0]));
                    }
                    // the limiter's look-ahead delays everything by LOOKAHEAD frames
                    let start = left.iter().position(|x| x.abs() > 1e-4).expect("the sound played");
                    let want = rate as usize / 10 + LOOKAHEAD;
                    assert!(start.abs_diff(want) <= rate as usize / 1000, "{rate} Hz: starts at frame {start}, want {want}");
                    // pitch: count rising zero crossings over 0.2 s of steady tone
                    let seg = &left[want + rate as usize / 20..want + rate as usize / 4];
                    let ups = seg.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
                    let hz = ups as f32 / (seg.len() as f32 / rate as f32);
                    assert!((hz - 1000.0).abs() < 10.0, "{rate} Hz {channels} ch {frames}: {hz} Hz");
                }
            }
            // with the music running too, at this rate
            let mut m = Mixer::new(rate, None, None);
            m.command(Cmd::Bank(bank.clone()));
            m.command(Cmd::Master(1.0));
            let mut music = Box::new(MusicPlayer::new(rate, 5));
            music.set_scene(MusicScene::Game);
            music.set_intensity(1.0);
            m.command(Cmd::Music(music));
            let mut out = vec![0.0f32; 333 * 2];
            for _ in 0..(rate as usize * 3 / 333) {
                m.command(Cmd::Play(Play::new(Sfx::CannonBoom, 0)));
                m.render(&mut out, 2);
                assert!(out.iter().all(|x| x.is_finite() && x.abs() <= CEILING));
            }
        }
    }

    #[test]
    fn stealing_a_voice_that_has_not_started_replaces_it_at_once() {
        let mut m = mixer(0.1);
        for _ in 0..MAX_VOICES {
            m.command(Cmd::Play(Play { gain: 0.1, priority: 0.2, delay: 4800, ..Play::new(Sfx::Hammer, 0) }));
        }
        m.command(Cmd::Play(Play { gain: 1.0, priority: 1.0, ..Play::new(Sfx::CannonBoom, 0) }));
        assert!(m.voices.iter().any(|v| v.active && v.sfx == Sfx::CannonBoom && !v.releasing), "took the silent voice right away");
        assert_eq!(m.kinds[Sfx::Hammer.index()].stolen, 1);
        assert_eq!(m.kinds[Sfx::CannonBoom.index()].started, 1);
    }

    #[test]
    fn mono_device_and_wide_device_layouts() {
        let mut m = mixer(0.1);
        m.command(Cmd::Play(Play::new(Sfx::Click, 0)));
        let mut mono = vec![1.0; 300];
        m.render(&mut mono, 1);
        assert!(mono.iter().all(|x| x.abs() <= CEILING));
        let mut six = vec![1.0; 300 * 6];
        m.render(&mut six, 6);
        assert!(six.chunks(6).all(|f| f[2..].iter().all(|x| *x == 0.0)));
    }
}
