//! The composer. A `Deck` is one running score for one scene: a 16th-note
//! clock, the current section (key, mode, meter, progression, motifs,
//! accompaniment and percussion patterns), the current phrase (which motif
//! variant each part plays in each bar) and the notes planned for the current
//! bar. The player runs two decks so scene changes can crossfade.
//!
//! Structure: section (30-90 s, or a short interlude) > phrase (4 bars,
//! antecedent/consequent cadences) > bar (chord, planned notes) > tick (16th).
//! Everything here is fixed-size: planning a bar or a section never allocates.

use super::dsp::Rng;
use super::palette::{self, AccStyle, BassStyle, Bed, Harmony, Palette, PercStyle, CAMPAIGN, ERAS, MENU};
use super::theory::*;
use super::voice::{Inst, NoteOn, BLOCK};
use super::MusicScene;

pub const NPARTS: usize = 11;
pub const P_BED: usize = 0;
pub const P_LEAD: usize = 1;
pub const P_RESP: usize = 2;
pub const P_CTR: usize = 3;
pub const P_ACC: usize = 4;
pub const P_BASS: usize = 5;
pub const P_OST: usize = 6;
pub const P_PLOW: usize = 7;
pub const P_PMID: usize = 8;
pub const P_PHIGH: usize = 9;
pub const P_BRASS: usize = 10;

/// Stereo placement per part.
const PART_PAN: [f32; NPARTS] = [0.0, 0.1, -0.34, 0.3, -0.42, 0.0, 0.36, 0.0, -0.2, 0.42, -0.24];
/// Reverb send per part (scaled by the palette).
const PART_SEND: [f32; NPARTS] = [0.42, 0.34, 0.36, 0.3, 0.3, 0.06, 0.16, 0.16, 0.16, 0.3, 0.34];
/// Base delay added to every note so humanization can push notes earlier.
const LATENCY_MS: f32 = 16.0;
const MAXPLAN: usize = 112;
pub const MAX_EVENTS: usize = 128;
const REST: i8 = -128;

/// Note-on requests produced during one block.
pub struct Events {
    pub buf: [NoteOn; MAX_EVENTS],
    pub n: usize,
}

impl Events {
    pub fn new() -> Events {
        let blank = NoteOn { inst: Inst::Lyre, midi: 60.0, vel: 0.0, dur: 0.0, delay: 0, pan: 0.0, send: 0.0, deck: 0, part: 0, rate: 0.0, bright: 1.0, seed: 0 };
        Events { buf: [blank; MAX_EVENTS], n: 0 }
    }

    fn push(&mut self, e: NoteOn) {
        if self.n < MAX_EVENTS {
            self.buf[self.n] = e;
            self.n += 1;
        }
    }
}

#[derive(Clone, Copy)]
struct PlanNote {
    tick: u8,
    part: u8,
    inst: Inst,
    midi: f32,
    vel: f32,
    /// Duration in ticks.
    dur: f32,
    /// Offset in ticks (swing, rolls).
    micro: f32,
    /// Humanization in milliseconds.
    jitter: f32,
    pan: f32,
}

const NO_NOTE: PlanNote = PlanNote { tick: 0, part: 0, inst: Inst::Lyre, midi: 60.0, vel: 0.0, dur: 1.0, micro: 0.0, jitter: 0.0, pan: 0.0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Motif development (call and response, sentence or period forms).
    Normal,
    /// Statement of the main theme (instruments trade it between phrases).
    Theme,
    /// Thin texture with long gaps in the melody.
    Sparse,
    /// Near silence: the bed, a few notes, room to breathe.
    Interlude,
    /// Victory or defeat stinger.
    Stinger,
}

#[derive(Clone, Copy)]
struct Section {
    kind: Kind,
    phrases: u32,
    phrase_bars: u32,
    tpb: u32,
    beat: u32,
    pc: i32,
    mode: Mode,
    prog: [i8; 8],
    prog_len: usize,
    /// Bars per chord.
    harm: u32,
    /// Chord color: 0 triad, 6 seventh, 8 added ninth, 1 suspended second.
    extra: i32,
    lead: Inst,
    resp: Inst,
    a: Motif,
    b: Motif,
    form: u32,
    density: f32,
    acc_pat: [i8; 16],
    ost_pat: [i8; 16],
    perc: [[[u8; 16]; 3]; 3],
    tempo_mul: f32,
}

impl Section {
    fn blank() -> Section {
        Section {
            kind: Kind::Normal,
            phrases: 1,
            phrase_bars: 4,
            tpb: 16,
            beat: 4,
            pc: 2,
            mode: Mode::Dorian,
            prog: [0; 8],
            prog_len: 4,
            harm: 1,
            extra: 0,
            lead: Inst::Flute,
            resp: Inst::Harp,
            a: Motif::EMPTY,
            b: Motif::EMPTY,
            form: 0,
            density: 0.4,
            acc_pat: [0; 16],
            ost_pat: [0; 16],
            perc: [[[0; 16]; 3]; 3],
            tempo_mul: 1.0,
        }
    }
}

pub fn palette_for(scene: MusicScene, era: u8) -> &'static Palette {
    match scene {
        MusicScene::Menu => &MENU,
        MusicScene::Campaign => &CAMPAIGN,
        _ => &ERAS[era.min(7) as usize],
    }
}

/// Tempo factor per intensity level (calm, tension, battle).
const LEVEL_TEMPO: [f32; 3] = [0.95, 1.0, 1.09];

pub fn level_for(intensity: f32) -> u8 {
    if intensity > 0.62 {
        2
    } else if intensity > 0.33 {
        1
    } else {
        0
    }
}

fn approach(v: &mut f32, target: f32, step: f32) {
    if *v < target {
        *v = (*v + step).min(target);
    } else {
        *v = (*v - step).max(target);
    }
}

pub struct Deck {
    pub id: u8,
    pub scene: MusicScene,
    /// The clock runs; false once the deck has faded out.
    pub live: bool,
    pub gain: f32,
    gain_target: f32,
    gain_step: f32,
    pub part_gain: [f32; NPARTS],
    part_target: [f32; NPARTS],
    part_step: [f32; NPARTS],
    pal: &'static Palette,
    era: u8,
    pending_era: u8,
    rng: Rng,
    theme: Theme,
    home_pc: i32,
    sr: f32,
    starts: u64,
    bpm: f32,
    bpm_target: f32,
    /// Samples from the start of the current block to the next tick.
    to_tick: f64,
    tick: u32,
    bar: u32,
    phrase: u32,
    intro_left: u32,
    in_intro: bool,
    fresh: bool,
    sec: Section,
    sec_count: u32,
    lead_bars: [Motif; 4],
    resp_bars: [Motif; 4],
    theme_roots: [i8; 4],
    cad_half: bool,
    voicing: Voicing,
    root: i32,
    plan: [PlanNote; MAXPLAN],
    nplan: usize,
    level: u8,
    level_bars: u32,
    /// Smoothed game intensity (set by the player every block).
    pub intensity: f32,
}

impl Deck {
    pub fn new(id: u8, sr: f32, theme: Theme, home_pc: i32) -> Deck {
        Deck {
            id,
            scene: MusicScene::Menu,
            live: false,
            gain: 0.0,
            gain_target: 0.0,
            gain_step: 0.0,
            part_gain: [0.0; NPARTS],
            part_target: [0.0; NPARTS],
            part_step: [0.0; NPARTS],
            pal: &MENU,
            era: 0,
            pending_era: 0,
            rng: Rng::new(0, id as u64),
            theme,
            home_pc,
            sr,
            starts: 0,
            bpm: 80.0,
            bpm_target: 80.0,
            to_tick: 0.0,
            tick: 0,
            bar: 0,
            phrase: 0,
            intro_left: 0,
            in_intro: false,
            fresh: true,
            sec: Section::blank(),
            sec_count: 0,
            lead_bars: [Motif::EMPTY; 4],
            resp_bars: [Motif::EMPTY; 4],
            theme_roots: [0; 4],
            cad_half: false,
            voicing: Voicing::default(),
            root: 0,
            plan: [NO_NOTE; MAXPLAN],
            nplan: 0,
            level: 0,
            level_bars: 0,
            intensity: 0.0,
        }
    }

    fn blocks_per_sec(&self) -> f32 {
        self.sr / BLOCK as f32
    }

    /// Begin a fresh score for `scene`, fading the deck in over `fade_in` seconds.
    pub fn start(&mut self, scene: MusicScene, era: u8, seed: u64, intensity: f32, fade_in: f32) {
        self.scene = scene;
        self.era = era.min(7);
        self.pending_era = self.era;
        self.pal = palette_for(scene, self.era);
        self.starts += 1;
        self.rng = Rng::new(seed, 0x51 + self.id as u64 * 7919 + self.starts * 104_729 + scene as u64 * 31);
        self.live = true;
        self.fresh = true;
        self.tick = 0;
        self.bar = 0;
        self.phrase = 0;
        self.sec_count = 0;
        self.intensity = intensity;
        self.level = if scene == MusicScene::Game { level_for(intensity) } else { 0 };
        self.level_bars = 0;
        self.bpm = self.pal.bpm * LEVEL_TEMPO[self.level as usize];
        self.bpm_target = self.bpm;
        self.to_tick = (0.03 * self.sr) as f64;
        let stinger = matches!(scene, MusicScene::Victory | MusicScene::Defeat);
        self.intro_left = if stinger { 0 } else { 1 };
        self.in_intro = false;
        self.voicing = Voicing::default();
        self.root = 0;
        self.nplan = 0;
        self.part_gain = [0.0; NPARTS];
        self.part_target = [0.0; NPARTS];
        self.part_step = [0.0; NPARTS];
        // per-scene level so quiet scores do not sink below the game's effects
        self.gain_target = match scene {
            MusicScene::Campaign | MusicScene::Defeat => 1.25,
            MusicScene::Victory => 1.1,
            _ => 1.0,
        };
        self.gain_step = (self.gain_target - self.gain).abs() / (fade_in.max(0.001) * self.blocks_per_sec());
    }

    pub fn fade_out(&mut self, secs: f32) {
        self.gain_target = 0.0;
        self.gain_step = self.gain.max(0.0) / (secs.max(0.001) * self.blocks_per_sec());
        if self.gain <= 0.0 {
            self.live = false;
        }
    }

    pub fn fading_out(&self) -> bool {
        self.gain_target <= 0.0
    }

    /// Era changes take effect at the next phrase boundary (or right away
    /// before the first bar has been planned).
    pub fn set_era(&mut self, era: u8) {
        let era = era.min(7);
        if self.fresh {
            self.era = era;
            self.pal = palette_for(self.scene, era);
        }
        self.pending_era = era;
    }

    /// Move gains one block toward their targets.
    pub fn advance_gains(&mut self) {
        approach(&mut self.gain, self.gain_target, self.gain_step);
        for p in 0..NPARTS {
            approach(&mut self.part_gain[p], self.part_target[p], self.part_step[p]);
        }
        if self.gain_target <= 0.0 && self.gain <= 0.0 {
            self.live = false;
        }
    }

    /// Advance the clock by `n` frames, emitting the notes that start in this block.
    pub fn process(&mut self, n: usize, ev: &mut Events) {
        if !self.live {
            return;
        }
        let glide = 1.0 - (-1.0 / (2.5 * self.blocks_per_sec())).exp();
        self.bpm += (self.bpm_target - self.bpm) * glide;
        let spt = self.sr as f64 * 15.0 / self.bpm.max(20.0) as f64;
        while self.to_tick < n as f64 {
            let off = self.to_tick.max(0.0) as f32;
            self.on_tick(off, spt as f32, ev);
            self.to_tick += spt;
        }
        self.to_tick -= n as f64;
    }

    fn on_tick(&mut self, off: f32, spt: f32, ev: &mut Events) {
        if self.tick == 0 {
            self.begin_bar(spt);
        }
        let tick = self.tick as u8;
        for i in 0..self.nplan {
            if self.plan[i].tick == tick {
                let p = self.plan[i];
                self.emit(&p, off, spt, ev);
            }
        }
        self.tick += 1;
        if self.tick >= self.sec.tpb {
            self.tick = 0;
            if !self.in_intro {
                self.bar += 1;
            }
        }
    }

    fn emit(&mut self, p: &PlanNote, off: f32, spt: f32, ev: &mut Events) {
        let delay = off + p.micro * spt + (LATENCY_MS + p.jitter) * self.sr * 0.001;
        let part = p.part as usize;
        ev.push(NoteOn {
            inst: p.inst,
            midi: p.midi,
            vel: p.vel,
            dur: p.dur * spt / self.sr,
            delay: delay.max(0.0) as u32,
            pan: p.pan,
            send: PART_SEND[part] * self.pal.send,
            deck: self.id,
            part: p.part,
            rate: self.bpm / 60.0 * 2.0,
            bright: self.pal.bright,
            seed: self.rng.next_u32(),
        });
    }

    fn begin_bar(&mut self, spt: f32) {
        self.nplan = 0;
        self.in_intro = false;
        if self.fresh {
            self.fresh = false;
            self.new_section(false);
            self.plan_phrase();
            if self.intro_left > 0 {
                self.intro_left -= 1;
                self.in_intro = true;
            }
        } else if self.intro_left > 0 {
            self.intro_left -= 1;
            self.in_intro = true;
        } else if self.bar >= self.sec.phrase_bars {
            self.bar = 0;
            self.phrase += 1;
            let era_change = self.scene == MusicScene::Game && self.pending_era != self.era;
            if self.phrase >= self.sec.phrases || era_change {
                self.new_section(era_change);
            }
            self.plan_phrase();
        }
        self.update_level();
        self.update_layers(spt);
        self.plan_bar();
    }

    // ---------------------------------------------------------------- sections

    fn pick_kind(&mut self, first: bool) -> Kind {
        use Kind::*;
        let r = &mut self.rng;
        let choose = |r: &mut Rng, k: &[Kind], w: &[f32]| k[r.weighted(w)];
        match self.scene {
            MusicScene::Menu => {
                if first {
                    Theme
                } else {
                    choose(r, &[Theme, Normal, Sparse], &[0.3, 0.45, 0.25])
                }
            }
            MusicScene::Campaign => {
                if first {
                    Sparse
                } else {
                    choose(r, &[Normal, Sparse, Interlude, Theme], &[0.35, 0.35, 0.15, 0.15])
                }
            }
            MusicScene::Game => {
                if first {
                    Theme
                } else {
                    match self.level {
                        0 => choose(r, &[Normal, Sparse, Interlude, Theme], &[0.42, 0.22, 0.14, 0.22]),
                        1 => choose(r, &[Normal, Theme, Sparse], &[0.7, 0.2, 0.1]),
                        _ => choose(r, &[Normal, Theme], &[0.72, 0.28]),
                    }
                }
            }
            MusicScene::Victory | MusicScene::Defeat => {
                if first {
                    Stinger
                } else {
                    choose(r, &[Sparse, Interlude, Theme], &[0.45, 0.35, 0.2])
                }
            }
        }
    }

    fn new_section(&mut self, era_change: bool) {
        if era_change {
            self.era = self.pending_era;
            self.pal = palette_for(self.scene, self.era);
        }
        let first = self.sec_count == 0;
        self.sec_count += 1;
        self.phrase = 0;
        self.bar = 0;
        let kind = self.pick_kind(first || era_change);
        let pal = self.pal;
        let scene = self.scene;
        let era = self.era;
        let level = self.level;
        let r = &mut self.rng;
        let mut s = Section::blank();
        s.kind = kind;
        // mode and key
        s.mode = match (scene, kind) {
            (MusicScene::Victory, Kind::Stinger) => Mode::Ionian,
            (MusicScene::Victory, _) => r.pick(&[Mode::Ionian, Mode::Mixolydian, Mode::Lydian]),
            (MusicScene::Defeat, Kind::Stinger) => {
                if era <= 3 {
                    Mode::Phrygian
                } else {
                    Mode::Aeolian
                }
            }
            (MusicScene::Defeat, _) => r.pick(&[Mode::Aeolian, Mode::Dorian]),
            _ => {
                if first || r.chance(0.45) {
                    pal.modes[0]
                } else {
                    r.pick(pal.modes)
                }
            }
        };
        let home = matches!(kind, Kind::Theme | Kind::Stinger) || first || r.chance(0.55);
        s.pc = if home { self.home_pc } else { (self.home_pc + r.pick(&[7, 5, 7, 2, -2])).rem_euclid(12) };
        // meter
        let (tpb, beat) = if kind == Kind::Stinger || pal.meters.len() == 1 || r.chance(0.55) { pal.meters[0] } else { r.pick(pal.meters) };
        let (tpb, beat) = if kind == Kind::Stinger { (16, 4) } else { (tpb as u32, beat as u32) };
        s.tpb = tpb;
        s.beat = beat;
        // harmony
        let progs = palette::progressions(pal.harmony, s.mode);
        let p1 = r.pick(progs);
        let p2 = if r.chance(0.5) { r.pick(progs) } else { p1 };
        s.prog[..4].copy_from_slice(&p1);
        s.prog[4..].copy_from_slice(&p2);
        s.prog_len = 8;
        let slow = pal.bpm < 70.0 || matches!(kind, Kind::Interlude | Kind::Sparse);
        s.harm = if slow && r.chance(0.5) { 2 } else { 1 };
        s.extra = match pal.harmony {
            Harmony::Synth => r.pick(&[8, 6, 0, 1, 8]),
            Harmony::Industrial => r.pick(&[0, 6, 0]),
            Harmony::Functional => {
                if r.chance(0.22) {
                    6
                } else {
                    0
                }
            }
            _ => 0,
        };
        if kind == Kind::Stinger {
            s.prog = if scene == MusicScene::Victory { [4, 0, 0, 0, 0, 0, 0, 0] } else if s.mode == Mode::Phrygian { [0, 1, 0, 0, 0, 0, 0, 0] } else { [0, 3, 0, 0, 0, 0, 0, 0] };
            s.prog_len = 4;
            s.harm = 1;
            s.extra = 0;
        }
        // instruments
        s.lead = if kind == Kind::Theme || first { pal.leads[0] } else { r.pick(pal.leads) };
        s.resp = r.pick(pal.resp);
        if s.resp == s.lead && pal.resp.len() > 1 {
            s.resp = pal.resp.iter().copied().find(|&i| i != s.lead).unwrap_or(s.resp);
        }
        if kind == Kind::Stinger && scene == MusicScene::Victory {
            s.resp = pal.brass.unwrap_or(pal.resp[0]);
        }
        // density and motifs
        let base = match scene {
            MusicScene::Game => [0.3, 0.5, 0.75][level as usize],
            MusicScene::Menu => 0.45,
            _ => 0.28,
        };
        s.density = match kind {
            Kind::Sparse => base * 0.65,
            Kind::Interlude => 0.12,
            _ => base,
        };
        let from_theme = kind == Kind::Theme || r.chance(0.45);
        s.a = if from_theme {
            let bar = self.theme.bars[r.pick(&[0usize, 0, 2, 1])];
            vary(&bar.fit(16, tpb), r, tpb)
        } else {
            let start = r.pick(&[0, 2, 4, -1, 4]);
            let contour = r.pick(&[0, 1, -1, 0]);
            gen_motif(r, tpb, s.density, start, contour, None, false)
        };
        let bstart = s.a.last_deg() + r.pick(&[-2, 2, 1, -1, -3]);
        let bcontour = r.pick(&[-1, 0, -1]);
        s.b = gen_motif(r, tpb, s.density * 0.9, bstart, bcontour, None, false);
        s.form = r.below(3);
        s.acc_pat = gen_acc(r, pal.acc_style);
        s.ost_pat = gen_ost(r, pal.perc_style);
        s.perc = gen_perc(r, pal.perc_style, tpb, pal.perc[2] == Inst::Bell);
        s.tempo_mul = match (scene, kind) {
            (MusicScene::Victory, Kind::Stinger) => 1.0,
            (MusicScene::Victory, _) => 0.86,
            (MusicScene::Defeat, Kind::Stinger) => 0.78,
            (MusicScene::Defeat, _) => 0.8,
            _ => r.range(0.96, 1.04),
        };
        // length: 30-90 s, interludes shorter
        s.phrase_bars = if kind == Kind::Stinger { 3 } else { 4 };
        let bar_secs = tpb as f32 * 15.0 / (pal.bpm * s.tempo_mul);
        let phrase_secs = bar_secs * s.phrase_bars as f32;
        s.phrases = match kind {
            Kind::Stinger => 1,
            Kind::Interlude => ((r.range(14.0, 28.0) / phrase_secs).round() as u32).clamp(1, 3),
            Kind::Theme => ((r.range(30.0, 70.0) / phrase_secs).round() as u32).clamp(2, 8),
            _ => ((r.range(30.0, 90.0) / phrase_secs).round() as u32).clamp(2, 12),
        };
        self.sec = s;
        self.bpm_target = pal.bpm * s.tempo_mul * LEVEL_TEMPO[self.level as usize];
        if kind == Kind::Stinger {
            self.bpm = self.bpm_target;
        }
    }

    // ----------------------------------------------------------------- phrases

    fn adapt(&mut self, m: &Motif) -> Motif {
        let s = self.sec;
        match self.level {
            0 if self.scene == MusicScene::Game && self.rng.chance(0.5) => m.thinned(s.beat, s.tpb),
            2 if self.rng.chance(0.7) => m.diminished(&mut self.rng, s.tpb),
            _ => *m,
        }
    }

    fn cadence(&mut self, from: i32, target: i32) -> Motif {
        let s = self.sec;
        let start = from + self.rng.pick(&[-1, 1, 2]);
        gen_motif(&mut self.rng, s.tpb, s.density * 0.8, start, -1, Some(target), true)
    }

    fn plan_phrase(&mut self) {
        let s = self.sec;
        let tpb = s.tpb;
        let e = Motif::EMPTY;
        self.cad_half = s.phrases > 1 && self.phrase % 2 == 0 && self.phrase + 1 < s.phrases;
        let target = if self.cad_half { self.rng.pick(&[4, 4, 1]) } else { self.rng.pick(&[0, 0, 7]) };
        let mut lead = [e; 4];
        let mut resp = [e; 4];
        match s.kind {
            Kind::Theme => {
                let t = [0, 1, 2, 3].map(|i| self.theme.bars[i].fit(16, tpb));
                if self.phrase % 2 == 0 {
                    lead = t;
                    if self.rng.chance(0.5) {
                        resp[3] = t[1].thinned(s.beat, tpb).transposed(-2);
                    }
                } else {
                    // the response instrument takes the theme; the lead adds a sparse descant
                    resp = t;
                    for (i, l) in lead.iter_mut().enumerate() {
                        if i % 2 == 1 || self.rng.chance(0.4) {
                            let mut m = Motif::EMPTY;
                            m.push(t[i].last_deg() + 2, 0, tpb);
                            *l = m;
                        }
                    }
                }
                let cands: &[i32] = match self.pal.harmony {
                    Harmony::Modal | Harmony::Medieval => &[0, 6, 3, 2, 4],
                    _ => &[0, 3, 4, 5, 1],
                };
                for i in 0..4 {
                    self.theme_roots[i] = harmonize(&t[i], s.beat, cands, i) as i8;
                }
            }
            Kind::Normal => {
                let a = self.adapt(&s.a);
                let b = self.adapt(&s.b);
                let form = if self.rng.chance(0.3) { self.rng.below(3) } else { s.form };
                match form {
                    0 => {
                        // call and response
                        let a2 = if self.rng.chance(0.5) { vary(&a, &mut self.rng, tpb) } else { a.transposed(self.rng.pick(&[1, -1, 2])) };
                        lead = [a, e, a2, self.cadence(a2.last_deg(), target)];
                        resp = [e, b, e, e];
                        if self.rng.chance(0.4) {
                            resp[3] = b.thinned(s.beat, tpb).transposed(-2);
                        }
                    }
                    1 => {
                        // sentence: idea, its sequence, fragmentation, cadence
                        let seq = a.transposed(self.rng.pick(&[1, -1, 2, -2]));
                        let frag = fragment(&a, tpb, self.rng.pick(&[-1, 1, 2]));
                        lead = [a, seq, frag, self.cadence(frag.last_deg(), target)];
                        if self.rng.chance(0.5) {
                            resp[1] = b.thinned(s.beat, tpb);
                        }
                    }
                    _ => {
                        // period: a b a cadence
                        lead = [a, b, a, self.cadence(b.last_deg(), target)];
                        if self.rng.chance(0.5) {
                            resp[2] = b.transposed(-2).thinned(s.beat, tpb);
                        }
                    }
                }
                // calm passages sometimes let the melody rest for a whole phrase
                if self.level == 0 && self.scene == MusicScene::Game && self.rng.chance(0.14) {
                    lead = [e; 4];
                    resp = [e, b, e, e];
                }
            }
            Kind::Sparse => {
                let a = s.a.thinned(s.beat, tpb);
                let b = s.b.thinned(s.beat, tpb);
                if self.rng.chance(0.5) {
                    lead = [a, e, e, e];
                    resp = [e, e, b, e];
                } else {
                    lead = [e, a, e, self.cadence(a.last_deg(), target).thinned(s.beat, tpb)];
                    resp = [b, e, e, e];
                }
            }
            Kind::Interlude => {
                if self.rng.chance(0.6) {
                    let mut m = Motif::EMPTY;
                    m.push(self.rng.pick(&[0, 2, 4, 7]), self.rng.pick(&[0, s.beat]), tpb);
                    lead[1] = m;
                }
                if self.rng.chance(0.5) {
                    resp[3] = s.b.thinned(s.beat, tpb);
                }
            }
            Kind::Stinger => {
                let t0 = self.theme.bars[0];
                if self.scene == MusicScene::Victory {
                    let mut pickup = Motif::EMPTY;
                    pickup.push(-3, 8, 4);
                    pickup.push(-1, 12, 4);
                    let head = t0.with_ending(4);
                    let mut fin = Motif::EMPTY;
                    fin.push(7, 0, 16);
                    lead = [pickup, head, fin, e];
                    let mut low = Motif::EMPTY;
                    low.push(0, 0, 16);
                    resp = [e, head.transposed(-7), low, e];
                } else {
                    let inv = t0.inverted();
                    let inv = inv.transposed(4 - inv.first_deg());
                    let (x, y) = inv.augmented(16);
                    let y = if y.is_empty() { x.transposed(-2) } else { y };
                    let mut fin = Motif::EMPTY;
                    fin.push(0, 0, 16);
                    lead = [x, y.with_ending(1), fin, e];
                }
            }
        }
        self.lead_bars = lead;
        self.resp_bars = resp;
    }

    // ------------------------------------------------------------------ levels

    fn update_level(&mut self) {
        if self.scene != MusicScene::Game {
            self.level = 0;
            return;
        }
        let x = self.intensity;
        let up = level_for(x);
        let old = self.level;
        let new = if up > old {
            up
        } else if self.level_bars >= 6 && ((old == 2 && x < 0.46) || (old == 1 && x < 0.2)) {
            old - 1
        } else {
            old
        };
        if new != old {
            self.level = new;
            self.level_bars = 0;
            self.bpm_target = self.pal.bpm * self.sec.tempo_mul * LEVEL_TEMPO[new as usize];
        } else {
            self.level_bars += 1;
        }
    }

    fn layer_targets(&self) -> [f32; NPARTS] {
        let p = self.pal;
        let mut t = match self.scene {
            MusicScene::Menu => [1.0, 1.0, 0.85, 0.0, 0.8, p.calm_bass, 0.0, p.calm_perc, 0.0, 0.4, 0.0],
            MusicScene::Campaign => [0.9, 0.8, 0.8, 0.0, 0.85, p.calm_bass, 0.0, p.calm_perc, 0.0, 0.4, 0.0],
            MusicScene::Victory | MusicScene::Defeat => {
                if self.sec.kind == Kind::Stinger {
                    [1.0, 1.0, 0.9, 0.0, 0.7, 0.9, 0.0, 1.0, 0.6, 0.8, 0.0]
                } else {
                    [0.9, 0.85, 0.75, 0.0, 0.6, 0.6, 0.0, 0.0, 0.0, 0.3, 0.0]
                }
            }
            MusicScene::Game => match self.level {
                0 => [1.0, 0.95, 0.85, 0.0, 0.65, p.calm_bass, 0.0, p.calm_perc, 0.0, 0.35, 0.0],
                1 => [0.9, 0.95, 0.85, 0.0, 0.8, 0.85, 0.75, 0.8, 0.5, 0.55, if p.harmony == Harmony::Industrial { 0.45 } else { 0.0 }],
                _ => [0.8, 0.95, 0.85, 0.7, 0.85, 0.9, 0.85, 0.85, 0.8, 0.75, 0.75],
            },
        };
        if p.bass.is_none() {
            t[P_BASS] = 0.0;
        }
        if p.brass.is_none() {
            t[P_BRASS] = 0.0;
        }
        match self.sec.kind {
            Kind::Sparse => {
                t[P_ACC] *= 0.6;
                t[P_OST] *= 0.6;
                t[P_PLOW] *= 0.6;
                t[P_PMID] *= 0.5;
            }
            Kind::Interlude => {
                t[P_BED] *= 0.65;
                t[P_ACC] *= 0.4;
                t[P_BASS] *= 0.6;
                t[P_OST] = 0.0;
                t[P_CTR] = 0.0;
                t[P_PLOW] = 0.0;
                t[P_PMID] = 0.0;
                t[P_BRASS] = 0.0;
            }
            Kind::Theme if self.scene == MusicScene::Menu => {
                t[P_CTR] = 0.55;
                t[P_BRASS] = 0.45;
            }
            _ => {}
        }
        t
    }

    fn update_layers(&mut self, spt: f32) {
        let t = self.layer_targets();
        let bar_blocks = (self.sec.tpb as f32 * spt / BLOCK as f32).max(1.0);
        let instant = self.sec.kind == Kind::Stinger && self.bar == 0;
        for p in 0..NPARTS {
            if instant {
                self.part_gain[p] = t[p];
            }
            if t[p] != self.part_target[p] {
                let bars = if t[p] > self.part_gain[p] { 1.0 } else { 2.0 };
                self.part_target[p] = t[p];
                self.part_step[p] = (t[p] - self.part_gain[p]).abs() / (bar_blocks * bars);
            }
        }
    }

    fn on(&self, part: usize) -> bool {
        self.part_gain[part].max(self.part_target[part]) > 0.004
    }

    // -------------------------------------------------------------------- bars

    /// Chord root for bar `b` of the current phrase.
    fn chord_at(&self, b: u32) -> i32 {
        let s = &self.sec;
        if self.in_intro {
            return 0;
        }
        if s.kind == Kind::Theme {
            return self.theme_roots[(b as usize).min(3)] as i32;
        }
        if s.kind != Kind::Stinger && b + 1 == s.phrase_bars {
            return if self.cad_half { self.half_cadence_root() } else { 0 };
        }
        let step = (self.phrase * s.phrase_bars + b) / s.harm.max(1);
        s.prog[step as usize % s.prog_len] as i32
    }

    fn half_cadence_root(&self) -> i32 {
        match (self.pal.harmony, self.sec.mode) {
            (_, Mode::Mixolydian) | (Harmony::Synth, _) => 6,
            (Harmony::Modal | Harmony::Medieval, Mode::Phrygian) => 6,
            _ => 4,
        }
    }

    fn dynamics(&self) -> f32 {
        match self.scene {
            MusicScene::Game => [0.62, 0.74, 0.86][self.level as usize] * (0.9 + 0.2 * self.intensity),
            MusicScene::Victory => 0.8,
            MusicScene::Defeat => 0.7,
            _ => 0.68,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, tick: u32, part: usize, inst: Inst, midi: i32, vel: f32, dur: f32, micro: f32, pan_off: f32) {
        if self.nplan >= MAXPLAN || tick >= self.sec.tpb {
            return;
        }
        let h = self.pal.humanize_ms * if inst.is_drum() { 0.6 } else { 1.0 };
        let jitter = self.rng.bipolar() * h;
        let vel = (vel * (1.0 + 0.07 * self.rng.bipolar())).clamp(0.02, 1.1);
        let swing = if tick % 4 == 2 { self.pal.swing } else { 0.0 };
        let pan = (PART_PAN[part] + pan_off + 0.05 * self.rng.bipolar()).clamp(-0.9, 0.9);
        self.plan[self.nplan] = PlanNote { tick: tick as u8, part: part as u8, inst, midi: midi as f32, vel, dur, micro: micro + swing, jitter, pan };
        self.nplan += 1;
    }

    fn plan_bar(&mut self) {
        let b = if self.in_intro { 0 } else { self.bar };
        let root = self.chord_at(b);
        let changed = root != self.root || b == 0 || self.in_intro || self.voicing.n == 0;
        self.root = root;
        let dynv = self.dynamics();
        self.plan_bed(b, changed, dynv);
        if self.on(P_ACC) {
            self.plan_acc(dynv);
        }
        if self.on(P_BASS) && self.pal.bass.is_some() {
            self.plan_bass(b, dynv);
        }
        if self.in_intro {
            return;
        }
        let s = self.sec;
        let lead = self.lead_bars[(b as usize).min(3)];
        let resp = self.resp_bars[(b as usize).min(3)];
        let snap = !matches!(s.kind, Kind::Theme | Kind::Stinger);
        if self.on(P_LEAD) && !lead.is_empty() {
            self.plan_melody(P_LEAD, s.lead, &lead, dynv * 1.05, 0.92, snap, 0);
        }
        if self.on(P_RESP) && !resp.is_empty() {
            let shift = if s.kind == Kind::Stinger { 0 } else { -12 * (s.resp.center() > 66 && s.lead.center() > 66) as i32 };
            self.plan_melody(P_RESP, s.resp, &resp, dynv * 0.9, 0.9, snap, shift);
        }
        if self.on(P_CTR) && !lead.is_empty() && s.kind != Kind::Stinger {
            self.plan_counter(&lead, dynv * 0.72);
        }
        if self.on(P_OST) {
            self.plan_ost(dynv);
        }
        self.plan_perc(b, dynv);
        if self.on(P_BRASS) {
            self.plan_brass(b, changed, dynv);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn plan_melody(&mut self, part: usize, inst: Inst, m: &Motif, vel: f32, legato: f32, snap: bool, shift: i32) {
        let s = self.sec;
        let tonic = tonic_for(s.pc, inst.center() + self.pal.register) + shift;
        let tones: &[i32] = if s.extra == 6 { &[0, 2, 4, 6] } else { &[0, 2, 4] };
        let mut prev: Option<i32> = None;
        for i in 0..m.n {
            let at = m.at[i] as u32;
            let mut deg = m.deg[i] as i32;
            if snap && at % s.beat == 0 && m.dur[i] >= 2 {
                deg = snap_chord(deg, self.root, tones);
            }
            // no melodic tritone leaps: move the note one step toward the previous one
            if let Some(p) = prev {
                let iv = deg_pitch(tonic, s.mode, deg) - p;
                if iv.abs() == 6 {
                    deg -= iv.signum();
                }
            }
            prev = Some(deg_pitch(tonic, s.mode, deg));
            let accent = if at == 0 {
                1.0
            } else if at % s.beat == 0 {
                0.92
            } else {
                0.8
            };
            let dur = m.dur[i] as f32 * legato;
            self.add(at, part, inst, deg_pitch(tonic, s.mode, deg), vel * accent, dur, 0.0, 0.0);
        }
    }

    fn plan_counter(&mut self, lead: &Motif, vel: f32) {
        let s = self.sec;
        let inst = self.pal.counter;
        let step = self.pal.counter_step;
        let tonic = tonic_for(s.pc, s.lead.center() + self.pal.register);
        let parallel = step <= -3;
        for i in 0..lead.n {
            if lead.dur[i] < 2 {
                continue;
            }
            let at = lead.at[i] as u32;
            let top = deg_pitch(tonic, s.mode, lead.deg[i] as i32);
            let mut deg = lead.deg[i] as i32 + step;
            if !parallel && at % s.beat == 0 {
                deg = snap_chord(deg, self.root, &[0, 2, 4]);
            }
            let mut midi = deg_pitch(tonic, s.mode, deg);
            // stay below the melody, within an octave and a half
            while midi >= top {
                midi -= 12;
            }
            while midi < top - 19 {
                midi += 12;
            }
            self.add(at, P_CTR, inst, midi, vel, lead.dur[i] as f32 * 0.9, 0.0, 0.0);
        }
    }

    fn bars_until_change(&self, b: u32) -> u32 {
        let root = self.chord_at(b);
        let mut n = 1;
        while b + n < self.sec.phrase_bars && self.chord_at(b + n) == root && !self.in_intro {
            n += 1;
        }
        n
    }

    fn plan_bed(&mut self, b: u32, changed: bool, dynv: f32) {
        let s = self.sec;
        let quiet = match s.kind {
            Kind::Interlude => 0.75,
            Kind::Sparse => 0.9,
            _ => 1.0,
        };
        match self.pal.bed {
            Bed::Drone(inst) => {
                if b == 0 || self.in_intro {
                    let t = pc_near(s.pc, inst.center() + self.pal.register);
                    let bars = if self.in_intro { 1 } else { s.phrase_bars };
                    let dur = (bars * s.tpb) as f32 + 1.5;
                    self.add(0, P_BED, inst, t, 0.8 * quiet, dur, 0.0, -0.25);
                    self.add(0, P_BED, inst, t + 7, 0.62 * quiet, dur, 0.0, 0.25);
                }
            }
            Bed::Pad(inst) => {
                if changed {
                    let (pcs, n) = chord_pcs(s.pc, s.mode, self.root, s.extra);
                    let v = voice_lead(&pcs[..n], &self.voicing, inst.center());
                    self.voicing = v;
                    let bars = self.bars_until_change(b);
                    let dur = (bars * s.tpb) as f32 + 0.5;
                    let vel = (0.55 + 0.35 * dynv) * quiet;
                    for j in 0..v.n {
                        let pan = -0.5 + j as f32 / (v.n.max(2) - 1) as f32;
                        self.add(0, P_BED, inst, v.notes[j], vel, dur, 0.0, pan);
                    }
                }
            }
        }
    }

    fn chord_tones(&self, center: i32) -> [i32; 6] {
        let s = &self.sec;
        let tonic = tonic_for(s.pc, center);
        let base = if deg_pitch(tonic, s.mode, self.root) > center + 2 { self.root - 7 } else { self.root };
        [0, 2, 4, 7, 9, 11].map(|d| deg_pitch(tonic, s.mode, base + d))
    }

    fn plan_acc(&mut self, dynv: f32) {
        let s = self.sec;
        let inst = self.pal.acc;
        let style = self.pal.acc_style;
        let tones = self.chord_tones(inst.center() + self.pal.register);
        let calm = self.level == 0 || self.scene != MusicScene::Game;
        let mut step: u32 = match (style, self.level) {
            (AccStyle::Arp, 0) | (AccStyle::Alberti, 0 | 1) | (AccStyle::Harp, 0 | 1) | (AccStyle::Broken, _) => 2,
            _ => 1,
        };
        let calm_game = self.scene == MusicScene::Game && self.level == 0 && matches!(style, AccStyle::Broken | AccStyle::Harp);
        if calm_game || self.scene == MusicScene::Campaign || matches!(s.kind, Kind::Sparse | Kind::Interlude) || self.in_intro {
            step *= 2;
        }
        let ring = match inst {
            Inst::Harp | Inst::Lyre => 3.0,
            Inst::Harpsichord => 1.6,
            _ => 0.9,
        };
        let vel = dynv * if self.in_intro { 0.6 } else { 0.78 };
        let mut i = 0usize;
        let mut t = 0;
        while t < s.tpb {
            let idx: i8 = match style {
                AccStyle::Broken => s.acc_pat[i % 16],
                AccStyle::Harp => {
                    let k = (i % 10) as i8;
                    if k < 6 {
                        k
                    } else {
                        10 - k
                    }
                }
                AccStyle::Alberti => [0, 2, 1, 2][i % 4],
                AccStyle::Arp => s.acc_pat[i % 16],
            };
            let skip = idx < 0 || (calm && style == AccStyle::Broken && i % 2 == 1 && t % s.beat != 0);
            if !skip {
                let accent = if t % s.beat == 0 { 1.0 } else { 0.8 };
                self.add(t, P_ACC, inst, tones[idx as usize % 6], vel * accent, step as f32 * ring, 0.0, 0.0);
            }
            i += 1;
            t += step;
        }
    }

    fn plan_bass(&mut self, b: u32, dynv: f32) {
        let s = self.sec;
        let style = self.pal.bass_style;
        let lvl = if self.scene == MusicScene::Game { self.level } else { 0 };
        let inst = match (style, lvl) {
            (BassStyle::Synth, 0) => Inst::SubBass,
            (BassStyle::Synth, _) => Inst::SynthBass,
            _ => self.pal.bass.unwrap_or(Inst::LowStrings),
        };
        let root_pc = deg_pitch(s.pc, s.mode, self.root).rem_euclid(12);
        let r = pc_near(root_pc, inst.center());
        let fifth = if r + 7 > inst.center() + 8 { r - 5 } else { r + 7 };
        let next = pc_near(deg_pitch(s.pc, s.mode, self.chord_at(b + 1)).rem_euclid(12), inst.center());
        let half = s.tpb / 2;
        let vel = dynv * 0.9;
        let chord_start = b == 0 || self.chord_at(b.saturating_sub(1)) != self.root || self.in_intro;
        match (style, lvl) {
            (_, 0) => {
                if chord_start {
                    let bars = self.bars_until_change(b);
                    self.add(0, P_BASS, inst, r, vel, (bars * s.tpb) as f32 - 0.5, 0.0, 0.0);
                }
            }
            (BassStyle::Classical, 1) => {
                self.add(0, P_BASS, inst, r, vel, half as f32 * 0.95, 0.0, 0.0);
                self.add(half, P_BASS, inst, fifth, vel * 0.85, half as f32 * 0.9, 0.0, 0.0);
            }
            (BassStyle::Classical, _) => {
                let approach = if next > r { next - 1 } else { next + 1 };
                let q = s.beat;
                let pts = [(0, r, 1.0), (q, r + 12, 0.7), (2 * q, fifth, 0.85), (s.tpb - 2, approach, 0.75)];
                for (t, m, a) in pts {
                    if t < s.tpb {
                        self.add(t, P_BASS, inst, m, vel * a, q as f32 * 0.8, 0.0, 0.0);
                    }
                }
            }
            (BassStyle::Industrial, 1) => {
                let mut t = 0;
                while t < s.tpb {
                    let a = if t % s.beat == 0 { 1.0 } else { 0.7 };
                    self.add(t, P_BASS, inst, r, vel * a, 1.6, 0.0, 0.0);
                    t += 2;
                }
            }
            (BassStyle::Industrial, _) => {
                let mut t = 0;
                while t < s.tpb {
                    let m = if t % 4 == 2 { r + 12 } else if t + 2 >= s.tpb { next - 1 } else { r };
                    self.add(t, P_BASS, inst, m, vel * if t % s.beat == 0 { 1.0 } else { 0.75 }, 1.5, 0.0, 0.0);
                    t += 2;
                }
            }
            (BassStyle::Synth, 1) => {
                let mut t = 2;
                while t < s.tpb {
                    self.add(t, P_BASS, inst, r, vel * 0.9, 1.7, 0.0, 0.0);
                    t += 4;
                }
                self.add(0, P_BASS, inst, r, vel, 1.5, 0.0, 0.0);
            }
            (BassStyle::Synth, _) => {
                for t in 0..s.tpb {
                    if t % 8 == 3 {
                        continue;
                    }
                    let m = if t % 8 == 6 { r + 12 } else { r };
                    self.add(t, P_BASS, inst, m, vel * if t % s.beat == 0 { 1.0 } else { 0.68 }, 0.8, 0.0, 0.0);
                }
            }
        }
    }

    fn plan_ost(&mut self, dynv: f32) {
        let s = self.sec;
        let inst = self.pal.ost;
        let center = if inst == Inst::Arp { inst.center() - 12 } else { inst.center() - 7 };
        let tonic = tonic_for(s.pc, center);
        let step = if self.level >= 2 { 1 } else { 2 };
        let mut t = 0;
        while t < s.tpb {
            let v = s.ost_pat[(t % 16) as usize];
            if v != REST {
                let accent = if t % s.beat == 0 { 1.0 } else { 0.72 };
                let dur = step as f32 * if inst == Inst::Lyre || inst == Inst::Harp { 2.0 } else { 0.8 };
                self.add(t, P_OST, inst, deg_pitch(tonic, s.mode, self.root + v as i32), dynv * 0.75 * accent, dur, 0.0, 0.0);
            }
            t += step;
        }
    }

    fn plan_perc(&mut self, b: u32, dynv: f32) {
        let s = self.sec;
        let pal = self.pal;
        let last_bar = b + 1 == s.phrase_bars;
        let root_pc = deg_pitch(s.pc, s.mode, self.root).rem_euclid(12);
        if s.kind == Kind::Stinger {
            let low = match pal.perc[0] {
                Inst::Kick | Inst::Thud => Inst::Timpani,
                i => i,
            };
            let timp = pc_near(root_pc, 45);
            if self.scene == MusicScene::Victory {
                match b {
                    0 => {
                        for t in 0..s.tpb {
                            let v = 0.25 + 0.7 * t as f32 / s.tpb as f32;
                            self.add(t, P_PLOW, low, timp, v, 1.0, 0.0, 0.0);
                            self.add(t, P_PLOW, low, timp, v * 0.8, 1.0, 0.5, 0.0);
                        }
                        self.add(0, P_PHIGH, Inst::Swell, 60, 0.8, s.tpb as f32, 0.0, 0.0);
                    }
                    1 => {
                        self.add(0, P_PLOW, low, timp, 1.0, 4.0, 0.0, 0.0);
                        self.add(0, P_PHIGH, Inst::Bell, pc_near(root_pc, 79), 0.8, 8.0, 0.0, 0.0);
                    }
                    _ => {
                        self.add(0, P_PLOW, low, timp, 1.0, 4.0, 0.0, 0.0);
                        self.add(0, P_PHIGH, Inst::Swell, 60, 0.9, 0.3, 0.0, 0.0);
                        self.add(0, P_PHIGH, Inst::Bell, pc_near(root_pc, 79) + 7, 0.7, 8.0, 0.0, 0.0);
                    }
                }
            } else if b == 0 || b == 2 {
                // one heavy low stroke, then a softer one under the final chord
                self.add(0, P_PLOW, low, timp, if b == 0 { 1.0 } else { 0.5 }, 4.0, 0.0, 0.0);
            }
            return;
        }
        let lv = if self.scene == MusicScene::Game { self.level as usize } else { 0 };
        let phrase_start_only = self.scene == MusicScene::Campaign || s.kind == Kind::Interlude;
        for v in 0..3 {
            let part = P_PLOW + v;
            if !self.on(part) {
                continue;
            }
            let inst = pal.perc[v];
            let bell = inst == Inst::Bell;
            if (bell || phrase_start_only) && b != 0 {
                continue;
            }
            for t in 0..s.tpb {
                let vel = s.perc[lv][v][t as usize];
                if vel == 0 {
                    continue;
                }
                let midi = match inst {
                    Inst::Timpani => {
                        let r = pc_near(root_pc, 45);
                        if t == 0 {
                            r
                        } else if r + 7 <= 52 {
                            r + 7
                        } else {
                            r - 5
                        }
                    }
                    Inst::Bell => pc_near(root_pc, 79) + if t == 0 { 0 } else { 7 },
                    Inst::Clank => 70 + (t % 3) as i32 * 5,
                    _ => 60,
                };
                let dur = if inst == Inst::Bell { 8.0 } else { 1.0 };
                self.add(t, part, inst, midi, vel as f32 / 127.0 * (0.55 + 0.5 * dynv), dur, 0.0, 0.0);
            }
        }
        // fills into the next phrase
        if last_bar && lv >= 1 && self.on(P_PMID) && self.rng.chance(0.55) {
            let inst = pal.perc[1];
            let beat = s.beat;
            for k in 0..beat {
                let t = s.tpb - beat + k;
                let v = 0.45 + 0.5 * k as f32 / beat as f32;
                self.add(t, P_PMID, inst, 60, v * (0.6 + 0.4 * dynv), 1.0, 0.0, 0.0);
                if pal.perc_style == PercStyle::March && lv == 2 {
                    self.add(t, P_PMID, inst, 60, v * 0.7, 1.0, 0.5, 0.0);
                }
            }
        }
        // a swell into the next section
        let section_end = last_bar && self.phrase + 1 >= s.phrases;
        if section_end && lv >= 1 && self.on(P_PHIGH) {
            self.add(0, P_PHIGH, Inst::Swell, 60, 0.55 + 0.3 * dynv, s.tpb as f32, 0.0, 0.0);
        }
    }

    fn plan_brass(&mut self, b: u32, changed: bool, dynv: f32) {
        let s = self.sec;
        let Some(inst) = self.pal.brass else { return };
        let root_pc = deg_pitch(s.pc, s.mode, self.root).rem_euclid(12);
        let r = pc_near(root_pc, inst.center() - 3);
        if inst == Inst::Horn {
            // horn calls built from the head of the main theme
            if b % 2 == 0 {
                let head = self.theme.bars[0];
                let tonic = tonic_for(s.pc, inst.center());
                let mut at = 0;
                for i in 0..head.n.min(3) {
                    let dur = if i == 2 { s.tpb - at } else { s.beat };
                    let deg = snap_chord(head.deg[i] as i32, self.root, &[0, 2, 4]);
                    self.add(at, P_BRASS, inst, deg_pitch(tonic, s.mode, deg), dynv * 0.85, dur as f32 * 0.9, 0.0, 0.0);
                    self.add(at, P_BRASS, inst, deg_pitch(tonic, s.mode, deg - 4), dynv * 0.6, dur as f32 * 0.9, 0.0, 0.2);
                    at += dur;
                }
            }
        } else if changed {
            // swells on root and fifth (and the third in battle)
            let bars = self.bars_until_change(b);
            let dur = (bars * s.tpb) as f32 - 1.0;
            let fifth = pc_near(deg_pitch(s.pc, s.mode, self.root + 4).rem_euclid(12), r + 7);
            self.add(0, P_BRASS, inst, r, dynv * 0.8, dur, 0.0, -0.15);
            self.add(0, P_BRASS, inst, fifth, dynv * 0.7, dur, 0.0, 0.15);
            if self.level >= 2 {
                let third = pc_near(deg_pitch(s.pc, s.mode, self.root + 2).rem_euclid(12), r + 16);
                self.add(0, P_BRASS, inst, third, dynv * 0.6, dur, 0.0, 0.0);
            }
        } else if self.level >= 2 && self.pal.harmony == Harmony::Synth {
            for t in [0, 6, 12] {
                if t < s.tpb {
                    self.add(t, P_BRASS, inst, r + 12, dynv * 0.55, 2.0, 0.0, 0.0);
                }
            }
        }
    }
}

/// Pick the chord root (from `cands`, in preference order) whose triad holds
/// most of the bar's strong-beat notes; the second bar ends on a half cadence
/// and the fourth on the tonic.
fn harmonize(m: &Motif, beat: u32, cands: &[i32], bar: usize) -> i32 {
    if bar == 3 {
        return 0;
    }
    let mut best = cands[0];
    let mut best_score = -1.0;
    for (k, &root) in cands.iter().enumerate() {
        if bar == 0 && root != 0 && k > 2 {
            continue;
        }
        let mut score = 0.0;
        for i in 0..m.n {
            let strong = m.at[i] as u32 % beat == 0;
            let rel = (m.deg[i] as i32 - root).rem_euclid(7);
            if matches!(rel, 0 | 2 | 4) {
                score += if strong { 1.0 } else { 0.3 } * (m.dur[i] as f32).sqrt();
            }
        }
        if bar == 1 && (root == 4 || root == 6) {
            score += 0.8;
        }
        score -= k as f32 * 0.15;
        if score > best_score {
            best_score = score;
            best = root;
        }
    }
    best
}

/// The first half of a motif, repeated (transposed by `shift`) in the second half.
fn fragment(m: &Motif, tpb: u32, shift: i32) -> Motif {
    let half = tpb / 2;
    let mut f = Motif::EMPTY;
    for i in 0..m.n {
        if (m.at[i] as u32) < half {
            f.push(m.deg[i] as i32, m.at[i] as u32, 1);
        }
    }
    let n = f.n;
    for i in 0..n {
        f.push(f.deg[i] as i32 + shift, f.at[i] as u32 + half, 1);
    }
    if f.n == 0 {
        return *m;
    }
    f.close_durations(tpb);
    f
}

/// Accompaniment pattern: indices into [root, third, fifth, octave, tenth, twelfth], -1 rest.
fn gen_acc(r: &mut Rng, style: AccStyle) -> [i8; 16] {
    const BROKEN: [[i8; 8]; 4] = [[0, 2, 3, 2, 1, 2, 3, 2], [0, -1, 2, 1, 3, -1, 2, 1], [0, 2, 4, 2, 3, 2, 1, 2], [0, 3, 2, 3, 1, 3, 2, 3]];
    const ARP: [[i8; 8]; 4] = [[0, 1, 2, 3, 4, 3, 2, 1], [0, 1, 2, 3, 0, 1, 2, 3], [0, 2, 1, 3, 2, 4, 3, 5], [0, 2, 4, 5, 3, 1, 2, 4]];
    let src = match style {
        AccStyle::Arp => r.pick(&ARP),
        _ => r.pick(&BROKEN),
    };
    let mut p = [0i8; 16];
    for i in 0..16 {
        p[i] = src[i % 8];
    }
    // vary the second half a little
    for _ in 0..2 {
        let i = 8 + r.below(8) as usize;
        if i % 4 != 0 {
            p[i] = r.pick(&[0, 1, 2, 3, 4, -1]);
        }
    }
    p
}

/// Ostinato: scale-degree offsets from the chord root, REST for silence.
fn gen_ost(r: &mut Rng, style: PercStyle) -> [i8; 16] {
    const R: i8 = REST;
    const SHAPES: [[i8; 8]; 6] = [[0, 0, 4, 0, 0, 4, 0, 7], [0, 7, 4, 7, 0, 7, 4, 7], [0, R, 0, 4, R, 0, 4, R], [0, 1, 0, -1, 0, 1, 2, 1], [0, 4, 2, 4, 0, 4, 2, 4], [0, 0, 7, 0, 4, 0, 7, 4]];
    let pick = match style {
        PercStyle::Mechanical => r.pick(&[0usize, 3, 3, 5]),
        PercStyle::Electronic => r.pick(&[1usize, 4, 5]),
        PercStyle::March => r.pick(&[0usize, 4, 5]),
        _ => r.pick(&[0usize, 2, 5]),
    };
    let src = SHAPES[pick];
    let mut p = [0i8; 16];
    for i in 0..16 {
        p[i] = src[i % 8];
    }
    let i = 9 + 2 * r.below(3) as usize;
    if p[i] != REST {
        p[i] = r.pick(&[0, 2, 4, 7]);
    }
    p
}

type Tpl = &'static [&'static [u8]];

/// Percussion templates per style and level: [low, mid, high] lists of 16-step patterns
/// ('X' accent, 'x' hit, 'o' ghost, '.' rest).
fn templates(style: PercStyle, level: usize) -> [Tpl; 3] {
    use PercStyle::*;
    const E: Tpl = &[b""];
    match (style, level) {
        (Frame, 0) => [&[b"X...............", b"X.........o.....", b"X.......o......."], E, &[b"", b"....o.......o..."]],
        (Frame, 1) => [&[b"X.....x...x.....", b"X..o..x.X.......", b"X.....x.x...x..."], &[b"....x.......x...", b"..o.x...o...x.o."], &[b"o.o.o.o.o.o.o.o.", b"..x...x...x...x."]],
        (Frame, _) => [&[b"X..x..x.X.x...x.", b"X.xX..x.X..x.x..", b"X..xX.x.X..x.xX."], &[b"..x.x..xx.x.x.xo", b"o.x.xo.xo.x.x.xx"], &[b"x.o.x.o.x.o.x.o.", b"xoxoxoxoxoxoxoxo"]],
        (Medieval, 0) => [&[b"X...............", b""], &[b"", b"........o......."], &[b"x..............."]],
        (Medieval, 1) => [&[b"X.......x.......", b"X.....x.x......."], &[b"x...x.x.x...x.x.", b"x.o.x...x.o.x..."], &[b"x..............."]],
        (Medieval, _) => [&[b"X...x...X...x...", b"X..x..x.X...x.x."], &[b"x.xxx.x.x.xxx.x.", b"xoxxx.xox.xxxoxx"], &[b"x.......x......."]],
        (March, 0) => [&[b"", b"X..............."], E, E],
        (March, 1) => [&[b"X.......x.......", b"X...........x..."], &[b"x...o...x...o.o.", b"x..o..o.x...o..."], &[b"", b"....x.......x..."]],
        (March, _) => [&[b"X...x...X...x...", b"X..xX...X..xX..."], &[b"x.xxx.x.x.xxx.xx", b"xooxxoxoxooxxoxx"], &[b"x...x...x...x...", b"..x...x...x...x."]],
        (Mechanical, 0) => [&[b"", b"X..............."], E, &[b"x.......x.......", b"....o.......o..."]],
        (Mechanical, 1) => [&[b"X.......X.......", b"X.....x.X......."], &[b"", b"....x.......x..."], &[b"x.ox.ox.x.ox.ox.", b"x..x..x.x..x..x."]],
        (Mechanical, _) => [&[b"X..xX...X..xX.x.", b"X.xX..xXX.xX..x."], &[b"....X.......X...", b"....X..o....X.o."], &[b"xoxxxoxxxoxxxoxx", b"xxoxxxoxxxoxxxox"]],
        (Electronic, 0) => [E, E, &[b"", b"..o...o...o...o."]],
        (Electronic, 1) => [&[b"X......x..x.....", b"X.....x...x....."], &[b"............x...", b"....o.......x..."], &[b"x.x.x.x.x.x.x.x.", b"..x...x...x...x."]],
        (Electronic, _) => [&[b"X...X...X...X...", b"X...X...X...X.x."], &[b"....X.......X...", b"....X.......X..o"], &[b"xoxoXoxoxoxoXoxo", b"xxxxxxxxxxxxxxxx"]],
        (Concert, _) => [&[b"X...............", b"X.......x......."], E, &[b"x...............", b""]],
    }
}

fn gen_perc(r: &mut Rng, style: PercStyle, tpb: u32, high_is_bell: bool) -> [[[u8; 16]; 3]; 3] {
    let mut out = [[[0u8; 16]; 3]; 3];
    for (level, lv) in out.iter_mut().enumerate() {
        let tpl = templates(style, level);
        for v in 0..3 {
            let src: &[u8] = if v == 2 && high_is_bell { b"x..............." } else { r.pick(tpl[v]) };
            let mut p = [0u8; 16];
            for (i, &c) in src.iter().enumerate().take(16) {
                let vel = match c {
                    b'X' => 120,
                    b'x' => 94,
                    b'o' => 52,
                    _ => 0,
                };
                // map 16-step templates onto 12-tick bars
                let j = if tpb == 16 { i } else { (i * tpb as usize + 8) / 16 };
                if j < tpb as usize {
                    p[j] = p[j].max(vel);
                }
            }
            // small deterministic mutations so sections differ
            if !src.is_empty() && !(v == 2 && high_is_bell) {
                if r.chance(0.3) {
                    let j = 1 + 2 * r.below(tpb / 2 - 1) as usize;
                    if p[j] == 0 {
                        p[j] = 48;
                    }
                }
                if r.chance(0.2) {
                    let j = 1 + r.below(tpb - 1) as usize;
                    if p[j] < 110 {
                        p[j] = 0;
                    }
                }
            }
            lv[v] = p;
        }
    }
    out
}
