//! Synthesized instruments. A `Voice` plays one note of one `Inst`; the
//! player owns a fixed pool of voices allocated up front (each with its own
//! Karplus-Strong string buffer), so starting and rendering notes never allocates.
//!
//! Families:
//! * Pluck: Karplus-Strong string with shaped noise excitation, fractional
//!   allpass tuning and a body resonance (lyre, harp, harpsichord).
//! * Wind: band-limited saw/pulse or soft additive tone through a low-pass,
//!   plus band-passed breath noise and delayed vibrato (reed flute, flute).
//! * Bowed: detuned band-limited saws with formant band-passes (fiddle,
//!   hurdy-gurdy with its rhythmic buzz, drone, string ensembles).
//! * Fm: two-operator FM (brass and horn swells, bells, mechanical clanks).
//! * Synth: analog-style saw/pulse through a resonant filter with envelopes
//!   (pads, lead, arpeggio pulses, bass and sub bass).
//! * Drum: pitched sine with pitch envelope plus filtered noise (frame drum,
//!   tabor, snare, timpani, kick, hats, clap, shaker, swells, hammer thuds).

use super::dsp::*;

/// Internal processing block (frames).
pub const BLOCK: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Inst {
    Lyre,
    Harp,
    Harpsichord,
    ReedFlute,
    Flute,
    Fiddle,
    Gurdy,
    Drone,
    Strings,
    LowStrings,
    Spiccato,
    Brass,
    Horn,
    Bell,
    Clank,
    SynthPad,
    SynthLead,
    Arp,
    SynthBass,
    SubBass,
    FrameDrum,
    FrameTek,
    Tabor,
    Snare,
    Timpani,
    Kick,
    Hat,
    Clap,
    Shaker,
    Swell,
    Thud,
}

impl Inst {
    /// Register center (MIDI note) used to place parts played by this instrument.
    pub fn center(self) -> i32 {
        use Inst::*;
        match self {
            Lyre => 62,
            Harp => 60,
            Harpsichord => 64,
            ReedFlute => 74,
            Flute => 76,
            Fiddle => 70,
            Gurdy => 50,
            Drone => 45,
            Strings => 62,
            LowStrings => 48,
            Spiccato => 50,
            Brass => 65,
            Horn => 61,
            Bell => 79,
            Clank => 70,
            SynthPad => 62,
            SynthLead => 74,
            Arp => 67,
            SynthBass => 38,
            SubBass => 33,
            Timpani => 45,
            _ => 60,
        }
    }

    pub fn is_drum(self) -> bool {
        use Inst::*;
        matches!(self, FrameDrum | FrameTek | Tabor | Snare | Timpani | Kick | Hat | Clap | Shaker | Swell | Thud)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Pluck,
    Wind,
    Bowed,
    Fm,
    Synth,
    Drum,
}

/// A note request from the composer.
#[derive(Clone, Copy, Debug)]
pub struct NoteOn {
    pub inst: Inst,
    pub midi: f32,
    pub vel: f32,
    /// Seconds until the note is released.
    pub dur: f32,
    /// Samples to wait before the note starts (sub-block timing and humanization).
    pub delay: u32,
    pub pan: f32,
    /// Reverb send level.
    pub send: f32,
    pub deck: u8,
    pub part: u8,
    /// Tempo-related modulation rate in Hz (hurdy-gurdy buzz).
    pub rate: f32,
    /// Timbre brightness (1 = nominal): scales filter cutoffs and FM indices.
    pub bright: f32,
    pub seed: u32,
}

const ST_ATT: u8 = 0;
const ST_DEC: u8 = 1;
const ST_REL: u8 = 2;
const END_LEVEL: f32 = 1.0e-3;

/// Linear-attack, exponential decay/release envelope.
#[derive(Clone, Copy, Debug, Default)]
struct Env {
    val: f32,
    stage: u8,
    att: f32,
    dec: f32,
    sus: f32,
    rel: f32,
}

impl Env {
    fn new(a: f32, d: f32, s: f32, r: f32, sr: f32) -> Env {
        Env { val: 0.0, stage: ST_ATT, att: 1.0 / (a * sr).max(1.0), dec: pole(d, sr), sus: s, rel: pole(r, sr) }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        match self.stage {
            ST_ATT => {
                self.val += self.att;
                if self.val >= 1.0 {
                    self.val = 1.0;
                    self.stage = ST_DEC;
                }
            }
            ST_DEC => self.val = self.sus + (self.val - self.sus) * self.dec,
            _ => self.val *= self.rel,
        }
        self.val
    }

    fn release(&mut self) {
        self.stage = ST_REL;
    }

    fn finished(&self) -> bool {
        (self.stage == ST_REL || (self.stage == ST_DEC && self.sus <= 0.0)) && self.val < END_LEVEL
    }
}

pub struct Voice {
    pub active: bool,
    pub inst: Inst,
    fam: Family,
    pub deck: u8,
    pub part: u8,
    pub age: u32,
    delay: u32,
    gate: u32,
    held: bool,
    lvl: f32,
    inc: f32,
    pl: f32,
    pr: f32,
    send: f32,
    env: Env,
    ph: [f32; 3],
    det: [f32; 3],
    nosc: u8,
    // vibrato / slow modulation
    lfo: f32,
    lfo_inc: f32,
    lfo2: f32,
    lfo2_inc: f32,
    vib: f32,
    vib_target: f32,
    vib_rise: f32,
    buzz: f32,
    // filters
    f: [Svf; 3],
    fmix: [f32; 3],
    cut: f32,
    cut_env: f32,
    cut_dec: f32,
    cut_amt: f32,
    q: f32,
    // noise
    rng: u32,
    nz: f32,
    nz_dec: f32,
    nz_gain: f32,
    nz_floor: f32,
    nz_mode: u8,
    // pitch envelope
    pe: f32,
    pe_dec: f32,
    pe_amt: f32,
    // FM
    ratio: f32,
    index: f32,
    idx_env: f32,
    idx_dec: f32,
    idx_floor: f32,
    idx_follow: bool,
    // drum tone
    tone: f32,
    tone_dec: f32,
    tone_gain: f32,
    f_start: f32,
    f_end: f32,
    t2: f32,
    t2_gain: f32,
    bursts: u8,
    burst_t: u32,
    burst_len: u32,
    ramp: f32,
    ramp_inc: f32,
    adsr_drum: bool,
    // Karplus-Strong string
    ks: Box<[f32]>,
    ks_n: usize,
    ks_pos: usize,
    ks_last: f32,
    ks_c: f32,
    ks_x1: f32,
    ks_y1: f32,
    ks_loss: f32,
    ks_s: f32,
    ks_rel_loss: f32,
    body_mix: f32,
    /// One-pole output smoothing (plucks, drum noise) and its coefficient.
    olp: f32,
    olp_a: f32,
    /// Last output sample (after gains), used to declick a stolen voice.
    pub last_l: f32,
    pub last_r: f32,
    pub last_s: f32,
    sr: f32,
    inv_sr: f32,
}

impl Voice {
    pub fn new(sample_rate: u32) -> Voice {
        let sr = sample_rate as f32;
        // lowest plucked string ~31 Hz
        let ks_len = (sr / 31.0) as usize + 4;
        Voice {
            active: false,
            inst: Inst::Lyre,
            fam: Family::Pluck,
            deck: 0,
            part: 0,
            age: 0,
            delay: 0,
            gate: 0,
            held: false,
            lvl: 0.0,
            inc: 0.0,
            pl: 0.0,
            pr: 0.0,
            send: 0.0,
            env: Env::default(),
            ph: [0.0; 3],
            det: [1.0; 3],
            nosc: 1,
            lfo: 0.0,
            lfo_inc: 0.0,
            lfo2: 0.0,
            lfo2_inc: 0.0,
            vib: 0.0,
            vib_target: 0.0,
            vib_rise: 0.0,
            buzz: 0.0,
            f: [Svf::default(); 3],
            fmix: [0.0; 3],
            cut: 1000.0,
            cut_env: 0.0,
            cut_dec: 0.0,
            cut_amt: 0.0,
            q: 0.7,
            rng: 1,
            nz: 0.0,
            nz_dec: 0.0,
            nz_gain: 0.0,
            nz_floor: 0.0,
            nz_mode: 0,
            pe: 0.0,
            pe_dec: 0.0,
            pe_amt: 0.0,
            ratio: 1.0,
            index: 0.0,
            idx_env: 0.0,
            idx_dec: 0.0,
            idx_floor: 0.0,
            idx_follow: false,
            tone: 0.0,
            tone_dec: 0.0,
            tone_gain: 0.0,
            f_start: 0.0,
            f_end: 0.0,
            t2: 0.0,
            t2_gain: 0.0,
            bursts: 0,
            burst_t: 0,
            burst_len: 0,
            ramp: 0.0,
            ramp_inc: 1.0,
            adsr_drum: false,
            ks: vec![0.0; ks_len].into_boxed_slice(),
            ks_n: 2,
            ks_pos: 0,
            ks_last: 0.0,
            ks_c: 0.0,
            ks_x1: 0.0,
            ks_y1: 0.0,
            ks_loss: 0.0,
            ks_s: 0.5,
            ks_rel_loss: 0.0,
            body_mix: 0.0,
            olp: 0.0,
            olp_a: 1.0,
            last_l: 0.0,
            last_r: 0.0,
            last_s: 0.0,
            sr,
            inv_sr: 1.0 / sr,
        }
    }

    /// Current loudness estimate (for voice stealing).
    pub fn loudness(&self) -> f32 {
        let e = match self.fam {
            Family::Drum if !self.adsr_drum => self.tone.max(self.nz),
            _ => self.env.val,
        };
        if self.delay > 0 {
            1.0
        } else {
            e * self.lvl
        }
    }

    pub fn releasing(&self) -> bool {
        !self.held
    }

    /// Fast (30 ms) fade-out, used when a deck is reset while still sounding.
    pub fn kill_soft(&mut self) {
        if self.delay > 0 {
            self.active = false;
            return;
        }
        self.held = false;
        let rel = pole(0.03, self.sr);
        if self.fam == Family::Drum && !self.adsr_drum {
            self.adsr_drum = true;
            self.env = Env { val: 1.0, stage: ST_REL, att: 0.0, dec: 0.0, sus: 0.0, rel };
        } else {
            self.env.stage = ST_REL;
            self.env.rel = self.env.rel.min(rel);
        }
        self.ks_loss = self.ks_loss.min(self.ks_rel_loss);
        self.bursts = 0;
    }

    /// Prepare the voice for a note (no allocation).
    pub fn start(&mut self, n: &NoteOn) {
        use Inst::*;
        let sr = self.sr;
        let vel = n.vel.clamp(0.0, 1.2);
        let freq = midi_hz(n.midi);
        let b = n.bright.clamp(0.4, 2.5);
        let (pl, pr) = pan_gains(n.pan);
        self.active = true;
        self.inst = n.inst;
        self.deck = n.deck;
        self.part = n.part;
        self.age = 0;
        self.delay = n.delay;
        self.gate = (n.dur.max(0.005) * sr) as u32;
        self.held = true;
        self.pl = pl;
        self.pr = pr;
        self.send = n.send;
        self.inc = freq * self.inv_sr;
        self.ph = [0.0, 0.31, 0.67];
        self.det = [1.0; 3];
        self.nosc = 1;
        self.rng = n.seed | 1;
        self.lfo = (n.seed & 0xff) as f32 / 256.0;
        self.lfo2 = 0.0;
        self.lfo_inc = 5.0 * self.inv_sr;
        self.lfo2_inc = 0.0;
        self.vib = 0.0;
        self.vib_target = 0.0;
        self.vib_rise = 0.0;
        self.buzz = 0.0;
        for f in &mut self.f {
            f.reset();
        }
        self.fmix = [0.0; 3];
        self.cut_env = 1.0;
        self.cut_dec = 1.0;
        self.cut_amt = 0.0;
        self.q = 0.7;
        self.nz = 0.0;
        self.nz_dec = 0.0;
        self.nz_gain = 0.0;
        self.nz_floor = 0.0;
        self.nz_mode = 0;
        self.pe = 0.0;
        self.pe_dec = 0.0;
        self.pe_amt = 0.0;
        self.idx_follow = false;
        self.idx_floor = 0.0;
        self.tone = 0.0;
        self.t2_gain = 0.0;
        self.bursts = 0;
        self.ramp = 0.0;
        self.ramp_inc = 1.0 / (0.0008 * sr);
        self.adsr_drum = false;
        self.olp = 0.0;
        self.olp_a = 1.0;
        self.last_l = 0.0;
        self.last_r = 0.0;
        self.last_s = 0.0;
        let inv = self.inv_sr;
        let vib = |depth: f32, onset: f32| (depth, 1.0 - pole(onset, sr / BLOCK as f32));
        match n.inst {
            Lyre | Harp | Harpsichord => {
                self.fam = Family::Pluck;
                // (smoothing, T60 at 220 Hz, excitation cutoff, pick position, body Hz, body mix, level)
                let (s, t60, exc, pos, body, mix, lvl) = match n.inst {
                    Lyre => (0.5, 2.4, 1800.0 + 2200.0 * vel, 0.21, 390.0, 0.9, 0.6),
                    Harp => (0.5, 3.6, 1200.0 + 1500.0 * vel, 0.31, 260.0, 0.7, 0.55),
                    _ => (0.18, 1.9, 5000.0 + 4000.0 * vel, 0.11, 1900.0, 0.5, 0.4),
                };
                let smooth_hz = if n.inst == Harpsichord { 9000.0 } else { 5500.0 };
                self.olp_a = 1.0 - pole(1.0 / (std::f32::consts::TAU * smooth_hz), sr);
                self.lvl = lvl * (0.35 + 0.65 * vel);
                self.env = Env::new(0.0025, 10.0, 1.0, if n.inst == Harpsichord { 0.06 } else { 0.25 }, sr);
                self.f[0].set(body, 1.3, inv);
                self.body_mix = mix;
                self.excite_string(freq, s, t60, exc * b, pos, vel);
                let rel_t60 = if n.inst == Harpsichord { 0.09 } else { 0.35 };
                self.ks_rel_loss = 0.001f32.powf(1.0 / (rel_t60 * freq.max(20.0)));
            }
            ReedFlute | Flute => {
                self.fam = Family::Wind;
                let flute = n.inst == Flute;
                self.env = Env::new(if flute { 0.045 } else { 0.035 }, 0.35, 0.82, 0.12, sr);
                self.lvl = (if flute { 0.21 } else { 0.17 }) * (0.45 + 0.55 * vel);
                self.cut = (freq * if flute { 2.5 } else { 3.2 }) * b;
                self.cut_amt = (freq * (if flute { 1.5 } else { 3.5 }) * vel) * b;
                self.q = if flute { 0.6 } else { 0.9 };
                self.f[1].set(freq * if flute { 1.0 } else { 2.0 }, if flute { 1.4 } else { 2.5 }, inv);
                self.f[2].set(if flute { 2200.0 } else { 1250.0 }, 1.1, inv);
                self.nz = 1.0;
                self.nz_dec = pole(0.05, sr);
                self.nz_gain = if flute { 0.35 } else { 0.28 };
                self.nz_floor = if flute { 0.09 } else { 0.06 };
                let (d, r) = vib(if flute { 0.0035 } else { 0.0045 }, 0.35);
                self.vib_target = d;
                self.vib_rise = r;
                self.lfo_inc = (if flute { 5.1 } else { 5.6 }) * inv;
            }
            Fiddle | Gurdy | Drone | Strings | LowStrings | Spiccato => {
                self.fam = Family::Bowed;
                let c = |cents: f32| (cents / 1200.0).exp2();
                match n.inst {
                    Fiddle => {
                        self.env = Env::new(0.07, 0.4, 0.86, 0.18, sr);
                        self.lvl = 0.12 * (0.45 + 0.55 * vel);
                        self.nosc = 2;
                        self.det = [1.0, c(4.0), 1.0];
                        self.f[0].set((5200.0) * b, 0.7, inv);
                        self.f[1].set(520.0, 1.5, inv);
                        self.f[2].set(1650.0, 2.2, inv);
                        self.fmix = [0.30, 0.95, 0.70];
                        let (d, r) = vib(0.0055, 0.25);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 5.7 * inv;
                        self.nz_floor = 0.025;
                    }
                    Gurdy => {
                        self.env = Env::new(0.18, 1.0, 0.92, 0.35, sr);
                        self.lvl = 0.17 * (0.5 + 0.5 * vel);
                        self.nosc = 2;
                        self.det = [1.0, c(-3.0), 1.0];
                        self.f[0].set((3800.0) * b, 0.7, inv);
                        self.f[1].set(720.0, 1.6, inv);
                        self.f[2].set(1900.0, 2.4, inv);
                        self.fmix = [0.30, 0.95, 0.6];
                        self.buzz = 0.32;
                        self.lfo2_inc = n.rate.max(0.5) * inv;
                        self.nz_floor = 0.05;
                    }
                    Drone => {
                        self.env = Env::new(1.1, 2.0, 0.95, 1.0, sr);
                        self.lvl = 0.13 * (0.5 + 0.5 * vel);
                        self.nosc = 2;
                        self.det = [1.0, c(4.0), 1.0];
                        self.f[0].set(((freq * 3.2).min(1400.0)) * b, 0.9, inv);
                        self.fmix = [1.0, 0.0, 0.0];
                        self.lfo_inc = 0.13 * inv;
                        self.nz_floor = 0.0;
                    }
                    Strings => {
                        self.env = Env::new(0.38, 1.0, 1.0, 0.45, sr);
                        self.lvl = 0.065 * (0.5 + 0.5 * vel);
                        self.nosc = 3;
                        self.det = [c(-7.0), 1.0, c(6.0)];
                        self.f[0].set((1700.0 + 1900.0 * vel) * b, 0.7, inv);
                        self.fmix = [1.0, 0.0, 0.0];
                        let (d, r) = vib(0.0028, 0.5);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 4.9 * inv;
                    }
                    LowStrings => {
                        self.env = Env::new(0.12, 0.8, 0.9, 0.3, sr);
                        self.lvl = 0.10 * (0.45 + 0.55 * vel);
                        self.nosc = 2;
                        self.det = [c(-5.0), c(5.0), 1.0];
                        self.f[0].set((1100.0 + 900.0 * vel) * b, 0.8, inv);
                        self.fmix = [1.0, 0.0, 0.0];
                        let (d, r) = vib(0.002, 0.4);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 5.2 * inv;
                    }
                    _ => {
                        // Spiccato: short bowed strokes for ostinatos
                        self.env = Env::new(0.006, 0.09, 0.25, 0.07, sr);
                        self.lvl = 0.20 * (0.4 + 0.6 * vel);
                        self.nosc = 2;
                        self.det = [c(-6.0), c(6.0), 1.0];
                        self.f[0].set((1500.0 + 1500.0 * vel) * b, 0.9, inv);
                        self.fmix = [1.0, 0.0, 0.0];
                        self.nz_floor = 0.0;
                    }
                }
            }
            Brass | Horn | Bell | Clank => {
                self.fam = Family::Fm;
                match n.inst {
                    Brass => {
                        let att = 0.07 + 0.5 * (1.0 - vel).max(0.0) + 0.25 * (n.dur > 1.5) as u8 as f32;
                        self.env = Env::new(att, 0.6, 0.85, 0.22, sr);
                        self.lvl = 0.18 * (0.45 + 0.55 * vel);
                        self.ratio = 1.0;
                        self.index = (1.2 + 2.4 * vel) * b;
                        self.idx_follow = true;
                        self.idx_floor = 0.12;
                        self.pe = -0.018;
                        self.pe_dec = pole(0.05, sr);
                        self.f[0].set((5200.0) * b, 0.7, inv);
                        let (d, r) = vib(0.0022, 0.4);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 5.0 * inv;
                    }
                    Horn => {
                        self.env = Env::new(0.11 + 0.15 * (1.0 - vel).max(0.0), 0.6, 0.85, 0.26, sr);
                        self.lvl = 0.19 * (0.45 + 0.55 * vel);
                        self.ratio = 1.0;
                        self.index = (0.6 + 1.3 * vel) * b;
                        self.idx_follow = true;
                        self.idx_floor = 0.15;
                        self.pe = -0.012;
                        self.pe_dec = pole(0.06, sr);
                        self.f[0].set((2300.0) * b, 0.7, inv);
                        let (d, r) = vib(0.0018, 0.5);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 4.6 * inv;
                    }
                    Bell => {
                        self.env = Env::new(0.001, 1.1, 0.0, 0.6, sr);
                        self.lvl = 0.16 * (0.4 + 0.6 * vel);
                        self.ratio = 3.51;
                        self.index = 2.2 + 1.5 * vel;
                        self.idx_env = 1.0;
                        self.idx_dec = pole(0.35, sr);
                        self.f[0].set(9000.0, 0.7, inv);
                    }
                    _ => {
                        // Clank: metallic mechanical hit
                        self.env = Env::new(0.0008, 0.075, 0.0, 0.05, sr);
                        self.lvl = 0.13 * (0.4 + 0.6 * vel);
                        self.ratio = 1.414;
                        self.index = 4.0 + 2.0 * vel;
                        self.idx_env = 1.0;
                        self.idx_dec = pole(0.03, sr);
                        self.f[0].set(7000.0, 0.7, inv);
                        self.nz = 1.0;
                        self.nz_dec = pole(0.012, sr);
                        self.nz_gain = 0.5;
                        self.f[1].set(3800.0, 1.2, inv);
                    }
                }
            }
            SynthPad | SynthLead | Arp | SynthBass | SubBass => {
                self.fam = Family::Synth;
                let c = |cents: f32| (cents / 1200.0).exp2();
                match n.inst {
                    SynthPad => {
                        self.env = Env::new(0.7, 1.5, 1.0, 0.55, sr);
                        self.lvl = 0.09 * (0.5 + 0.5 * vel);
                        self.nosc = 2;
                        self.det = [c(-9.0), c(8.0), 1.0];
                        self.cut = (900.0 + 900.0 * vel) * b;
                        self.cut_amt = 500.0;
                        self.q = 1.1;
                        self.lfo_inc = 0.09 * inv;
                    }
                    SynthLead => {
                        self.env = Env::new(0.012, 0.5, 0.8, 0.16, sr);
                        self.lvl = 0.24 * (0.45 + 0.55 * vel);
                        self.nosc = 2;
                        self.det = [1.0, c(5.0), 1.0];
                        self.cut = (freq * 2.5 + 400.0) * b;
                        self.cut_amt = (2200.0 * vel) * b;
                        self.cut_dec = pole(0.35, sr / BLOCK as f32);
                        self.q = 1.0;
                        let (d, r) = vib(0.004, 0.3);
                        self.vib_target = d;
                        self.vib_rise = r;
                        self.lfo_inc = 5.4 * inv;
                    }
                    Arp => {
                        self.env = Env::new(0.002, 0.22, 0.18, 0.09, sr);
                        self.lvl = 0.16 * (0.4 + 0.6 * vel);
                        self.cut = (500.0) * b;
                        self.cut_amt = (2400.0 + 2600.0 * vel) * b;
                        self.cut_dec = pole(0.09, sr / BLOCK as f32);
                        self.q = 2.2;
                    }
                    SynthBass => {
                        self.env = Env::new(0.004, 0.3, 0.6, 0.08, sr);
                        self.lvl = 0.22 * (0.45 + 0.55 * vel);
                        self.det = [1.0, 0.5, 1.0];
                        self.cut = (220.0) * b;
                        self.cut_amt = (900.0 + 900.0 * vel) * b;
                        self.cut_dec = pole(0.12, sr / BLOCK as f32);
                        self.q = 1.5;
                    }
                    _ => {
                        self.env = Env::new(0.012, 0.6, 0.85, 0.12, sr);
                        self.lvl = 0.16 * (0.5 + 0.5 * vel);
                    }
                }
            }
            _ => {
                self.fam = Family::Drum;
                self.setup_drum(n, vel, freq);
            }
        }
    }

    fn setup_drum(&mut self, n: &NoteOn, vel: f32, freq: f32) {
        use Inst::*;
        let sr = self.sr;
        let inv = self.inv_sr;
        // (tone start Hz, tone end Hz, pitch decay s, tone T60, tone gain,
        //  noise mode 1 band / 2 high / 3 low, noise Hz, noise q, noise T60, noise gain, level)
        let (fs, fe, pd, tt, tg, nm, nf, nq, nt, ng, lvl) = match n.inst {
            FrameDrum => (118.0, 74.0, 0.05, 0.55, 1.0, 1, 760.0, 1.0, 0.07, 0.30, 0.62),
            FrameTek => (360.0, 330.0, 0.02, 0.10, 0.55, 1, 2700.0, 1.3, 0.07, 0.75, 0.30),
            Tabor => (230.0, 186.0, 0.03, 0.20, 0.7, 1, 3300.0, 0.8, 0.20, 0.70, 0.32),
            Snare => (205.0, 168.0, 0.03, 0.12, 0.55, 2, 1900.0, 0.7, 0.24, 0.85, 0.30),
            Timpani => (freq * 1.03, freq, 0.12, 1.9, 1.0, 1, 520.0, 1.0, 0.05, 0.22, 0.38),
            Kick => (165.0, 47.0, 0.035, 0.5, 1.0, 3, 2600.0, 0.7, 0.012, 0.35, 0.62),
            Hat => (0.0, 0.0, 0.01, 0.01, 0.0, 2, 7200.0, 0.8, if n.dur > 0.2 { 0.32 } else { 0.06 }, 1.0, 0.16),
            Clap => (0.0, 0.0, 0.01, 0.01, 0.0, 1, 1350.0, 1.1, 0.16, 1.0, 0.45),
            Shaker => (0.0, 0.0, 0.01, 0.01, 0.0, 2, 5600.0, 0.7, 0.09, 1.0, 0.2),
            Swell => (0.0, 0.0, 0.01, 0.01, 0.0, 1, 3600.0, 0.5, 10.0, 1.0, 0.35),
            _ => (95.0, 54.0, 0.03, 0.26, 1.0, 3, 520.0, 0.8, 0.07, 0.6, 0.55), // Thud
        };
        self.lvl = lvl * (0.3 + 0.7 * vel);
        self.f_start = fs;
        self.f_end = fe;
        self.pe = 1.0;
        self.pe_dec = pole(pd, sr);
        self.tone = if tg > 0.0 { 1.0 } else { 0.0 };
        self.tone_dec = t60_coef(tt, sr);
        self.tone_gain = tg;
        self.t2 = 1.0;
        self.t2_gain = 0.0;
        if n.inst == Timpani {
            self.t2 = 1.504;
            self.t2_gain = 0.42;
        } else if n.inst == FrameDrum {
            self.t2 = 1.59;
            self.t2_gain = 0.22;
        } else if n.inst == Tabor {
            self.t2 = 1.47;
            self.t2_gain = 0.3;
        }
        self.nz_mode = nm;
        self.f[0].set(nf * (0.85 + 0.3 * vel), nq, inv);
        // tame the energy right below Nyquist (harsh, and steep sample-to-sample steps)
        let smooth_hz = match n.inst {
            Hat => 12000.0,
            Shaker => 10000.0,
            Snare => 8000.0,
            _ => 9000.0,
        };
        self.olp_a = 1.0 - pole(1.0 / (std::f32::consts::TAU * smooth_hz), sr);
        self.nz = 1.0;
        self.nz_dec = t60_coef(nt, sr);
        self.nz_gain = ng;
        if n.inst == Clap {
            self.bursts = 3;
            self.burst_len = (0.009 * sr) as u32;
            self.burst_t = self.burst_len;
            self.nz_dec = t60_coef(0.03, sr);
        }
        if n.inst == Swell {
            // a noise swell (cymbal roll or wind) that rises over its duration
            self.adsr_drum = true;
            self.env = Env::new(n.dur.max(0.05), 1.0, 1.0, 0.9, self.sr);
            self.gate = (n.dur.max(0.05) * sr) as u32;
        } else if n.inst == Shaker {
            self.ramp_inc = 1.0 / (0.012 * sr);
        }
    }

    /// Fill the string with shaped noise and tune the loop.
    fn excite_string(&mut self, freq: f32, s: f32, t60: f32, exc_hz: f32, pos: f32, vel: f32) {
        let sr = self.sr;
        let mut f = freq.max(20.0);
        while sr / f + 2.0 > self.ks.len() as f32 {
            f *= 2.0;
        }
        let period = sr / f;
        let base = period - s;
        let n = (base - 0.1).floor().max(2.0);
        let d = base - n;
        self.ks_n = n as usize;
        self.ks_c = (1.0 - d) / (1.0 + d);
        self.ks_s = s;
        self.ks_pos = 0;
        self.ks_last = 0.0;
        self.ks_x1 = 0.0;
        self.ks_y1 = 0.0;
        // higher strings ring shorter
        let t = t60 * (220.0 / f).powf(0.35).clamp(0.35, 2.0);
        self.ks_loss = 0.001f32.powf(1.0 / (t * f));
        let a = 1.0 - pole(1.0 / (std::f32::consts::TAU * exc_hz), sr);
        let len = self.ks_n;
        let (mut lp, mut lp2) = (0.0, 0.0);
        for i in 0..len {
            lp += a * (noise(&mut self.rng) - lp);
            lp2 += a * (lp - lp2);
            self.ks[i] = lp2;
        }
        // pluck position comb (backwards so the source samples are still unmodified)
        let m = ((pos * len as f32) as usize).clamp(1, len - 1);
        for i in (m..len).rev() {
            self.ks[i] -= self.ks[i - m];
        }
        let mean = self.ks[..len].iter().sum::<f32>() / len as f32;
        let mut peak: f32 = 1.0e-6;
        for v in &mut self.ks[..len] {
            *v -= mean;
            peak = peak.max(v.abs());
        }
        let g = (0.6 + 0.4 * vel) / peak;
        for v in &mut self.ks[..len] {
            *v *= g;
        }
    }

    fn release(&mut self) {
        self.held = false;
        if self.fam == Family::Pluck {
            self.ks_loss = self.ks_loss.min(self.ks_rel_loss);
        }
        if self.fam != Family::Drum || self.adsr_drum {
            self.env.release();
        }
    }

    fn finished(&self) -> bool {
        match self.fam {
            Family::Drum if !self.adsr_drum => self.ramp >= 1.0 && self.tone < END_LEVEL && self.nz < END_LEVEL && self.bursts == 0,
            _ => self.env.finished(),
        }
    }

    /// Render one block (`n` <= BLOCK frames) and add it into the buses with a
    /// gain ramp `g0` -> `g1`.
    pub fn render(&mut self, n: usize, g0: f32, g1: f32, l: &mut [f32], r: &mut [f32], s: &mut [f32]) {
        if !self.active {
            return;
        }
        let mut start = 0;
        if self.delay > 0 {
            if self.delay as usize >= n {
                self.delay -= n as u32;
                return;
            }
            start = self.delay as usize;
            self.delay = 0;
        }
        if self.held && self.gate == 0 {
            self.release();
        }
        let mut buf = [0.0f32; BLOCK];
        let out = &mut buf[start..n];
        match self.fam {
            Family::Pluck => self.r_pluck(out),
            Family::Wind => self.r_wind(out),
            Family::Bowed => self.r_bowed(out),
            Family::Fm => self.r_fm(out),
            Family::Synth => self.r_synth(out),
            Family::Drum => self.r_drum(out),
        }
        // flush decayed modulators before they reach the (slow) denormal range
        for x in [&mut self.nz, &mut self.pe, &mut self.idx_env, &mut self.tone, &mut self.cut_env] {
            if x.abs() < 1.0e-9 {
                *x = 0.0;
            }
        }
        let frames = (n - start) as u32;
        self.gate = self.gate.saturating_sub(frames);
        self.age = self.age.saturating_add(frames);
        let dg = (g1 - g0) / n as f32;
        let mut g = g0 + dg * start as f32;
        let (pl, pr, ps) = (self.pl, self.pr, self.send);
        let (l, r, s) = (&mut l[start..n], &mut r[start..n], &mut s[start..n]);
        for (((x, l), r), s) in buf[start..n].iter().zip(l.iter_mut()).zip(r.iter_mut()).zip(s.iter_mut()) {
            let v = x * g;
            g += dg;
            *l += v * pl;
            *r += v * pr;
            *s += v * ps;
        }
        let v = buf[n - 1] * g1;
        self.last_l = v * pl;
        self.last_r = v * pr;
        self.last_s = v * ps;
        if self.finished() {
            self.active = false;
            self.last_l = 0.0;
            self.last_r = 0.0;
            self.last_s = 0.0;
        }
    }

    /// Advance the vibrato LFO by one block; returns the pitch factor for it.
    fn tick_vibrato(&mut self, n: usize) -> f32 {
        self.vib += (self.vib_target - self.vib) * self.vib_rise;
        self.lfo = wrap(self.lfo + self.lfo_inc * n as f32);
        1.0 + self.vib * fast_sin(self.lfo)
    }

    fn r_pluck(&mut self, out: &mut [f32]) {
        let (s, c, loss, n) = (self.ks_s, self.ks_c, self.ks_loss, self.ks_n);
        let lvl = self.lvl;
        let mix = self.body_mix;
        for o in out.iter_mut() {
            let cur = self.ks[self.ks_pos];
            let a = cur + s * (self.ks_last - cur);
            self.ks_last = cur;
            let y = c * a + self.ks_x1 - c * self.ks_y1;
            self.ks_x1 = a;
            self.ks_y1 = y;
            self.ks[self.ks_pos] = y * loss;
            self.ks_pos += 1;
            if self.ks_pos >= n {
                self.ks_pos = 0;
            }
            let body = self.f[0].band(cur);
            self.olp += self.olp_a * (cur + body * mix - self.olp);
            let e = self.env.next();
            *o = self.olp * e * lvl;
        }
    }

    fn r_wind(&mut self, out: &mut [f32]) {
        let dt = self.inc * self.tick_vibrato(out.len());
        let cut = (self.cut + self.cut_amt * self.env.val).min(14000.0);
        self.f[0].set(cut, self.q, self.inv_sr);
        let flute = self.inst == Inst::Flute;
        let lvl = self.lvl;
        for o in out.iter_mut() {
            self.ph[0] += dt;
            if self.ph[0] >= 1.0 {
                self.ph[0] -= 1.0;
            }
            let p = self.ph[0];
            let osc = if flute {
                let p2 = step(p, p);
                fast_sin(p) + 0.2 * fast_sin(p2) + 0.06 * fast_sin(step(p2, p))
            } else {
                0.55 * saw(p, dt) + 0.45 * pulse(p, dt, 0.32)
            };
            let mut tone = self.f[0].low(osc);
            if !flute {
                tone += 0.6 * self.f[2].band(tone);
            }
            let nz = noise(&mut self.rng);
            let breath = self.f[1].band(nz) * (self.nz_floor + self.nz * self.nz_gain);
            self.nz *= self.nz_dec;
            let e = self.env.next();
            *o = (tone + breath) * e * lvl;
        }
    }

    fn r_bowed(&mut self, out: &mut [f32]) {
        let base = self.inc * self.tick_vibrato(out.len());
        let lvl = self.lvl;
        let [m0, m1, m2] = self.fmix;
        let formant = m1 > 0.0;
        let nosc = (self.nosc as usize).min(3);
        let drone_trem = if self.inst == Inst::Drone { 1.0 + 0.18 * fast_sin(self.lfo) } else { 1.0 };
        let dts = [base * self.det[0], base * self.det[1], base * self.det[2]];
        for o in out.iter_mut() {
            let mut osc = 0.0;
            for k in 0..nosc {
                self.ph[k] += dts[k];
                if self.ph[k] >= 1.0 {
                    self.ph[k] -= 1.0;
                }
                osc += saw(self.ph[k], dts[k]);
            }
            if self.nz_floor > 0.0 {
                osc += noise(&mut self.rng) * self.nz_floor;
            }
            let mut amp = 1.0;
            if self.buzz > 0.0 {
                self.lfo2 = step(self.lfo2, self.lfo2_inc);
                let b = 0.5 + 0.5 * fast_sin(self.lfo2);
                let b3 = b * b * b;
                amp = 1.0 - self.buzz + self.buzz * (0.6 + 0.8 * b3);
                osc += noise(&mut self.rng) * 0.25 * b3;
            }
            amp *= drone_trem;
            let y = if formant {
                let lp = self.f[0].low(osc);
                lp * m0 + self.f[1].band(osc) * m1 + self.f[2].band(osc) * m2
            } else {
                self.f[0].low(osc) * m0
            };
            let e = self.env.next();
            *o = y * amp * e * lvl;
        }
    }

    fn r_fm(&mut self, out: &mut [f32]) {
        let vib = self.tick_vibrato(out.len());
        let lvl = self.lvl;
        let lp = matches!(self.inst, Inst::Horn | Inst::Brass);
        let clank = self.inst == Inst::Clank;
        for o in out.iter_mut() {
            let dt = self.inc * (vib + self.pe);
            self.pe *= self.pe_dec;
            self.ph[0] += dt;
            if self.ph[0] >= 1.0 {
                self.ph[0] -= 1.0;
            }
            self.ph[1] = step(self.ph[1], dt * self.ratio);
            let e = self.env.next();
            let idx = if self.idx_follow {
                self.index * (self.idx_floor + e * e)
            } else {
                self.idx_env *= self.idx_dec;
                self.index * (0.08 + self.idx_env)
            };
            let m = fast_sin(self.ph[1]);
            let mut y = fast_sin(wrap(self.ph[0] + idx * m * 0.159_154_9));
            if lp {
                y = self.f[0].low(y);
            }
            if clank {
                let nz = noise(&mut self.rng);
                y += self.f[1].band(nz) * self.nz * self.nz_gain;
                self.nz *= self.nz_dec;
            }
            *o = y * e * lvl;
        }
    }

    fn r_synth(&mut self, out: &mut [f32]) {
        let vib = self.tick_vibrato(out.len());
        let inst = self.inst;
        let lvl = self.lvl;
        if inst == Inst::SubBass {
            for o in out.iter_mut() {
                self.ph[0] += self.inc;
                if self.ph[0] >= 1.0 {
                    self.ph[0] -= 1.0;
                }
                let x = fast_sin(self.ph[0]);
                let e = self.env.next();
                *o = soft_sat(1.7 * x) * e * lvl;
            }
            return;
        }
        // control-rate filter modulation
        self.cut_env *= self.cut_dec;
        let mut cut = self.cut + self.cut_amt * self.cut_env;
        if inst == Inst::SynthPad {
            cut = self.cut * (1.0 + 0.3 * fast_sin(self.lfo)) + self.cut_amt * self.env.val;
        }
        self.f[0].set(cut.min(15000.0), self.q, self.inv_sr);
        let base = self.inc * if inst == Inst::SynthPad { 1.0 } else { vib };
        for o in out.iter_mut() {
            let osc = match inst {
                Inst::SynthPad => {
                    let mut acc = 0.0;
                    for k in 0..2 {
                        let dt = base * self.det[k];
                        self.ph[k] += dt;
                        if self.ph[k] >= 1.0 {
                            self.ph[k] -= 1.0;
                        }
                        acc += saw(self.ph[k], dt);
                    }
                    acc
                }
                Inst::SynthLead => {
                    let d1 = base * self.det[1];
                    self.ph[0] = step(self.ph[0], base);
                    self.ph[1] = step(self.ph[1], d1);
                    0.6 * saw(self.ph[0], base) + 0.5 * pulse(self.ph[1], d1, 0.5)
                }
                Inst::Arp => {
                    self.ph[0] = step(self.ph[0], base);
                    pulse(self.ph[0], base, 0.27)
                }
                _ => {
                    // SynthBass: saw plus a sine an octave below
                    self.ph[0] = step(self.ph[0], base);
                    self.ph[1] = step(self.ph[1], base * 0.5);
                    saw(self.ph[0], base) + 0.8 * fast_sin(self.ph[1])
                }
            };
            let y = self.f[0].low(osc);
            let e = self.env.next();
            *o = y * e * lvl;
        }
    }

    fn r_drum(&mut self, out: &mut [f32]) {
        let lvl = self.lvl;
        let mode = self.nz_mode;
        let span = self.f_start - self.f_end;
        let has_tone = self.tone_gain > 0.0;
        for o in out.iter_mut() {
            let mut y = 0.0;
            if has_tone {
                let hz = self.f_end + span * self.pe;
                self.pe *= self.pe_dec;
                let dt = hz * self.inv_sr;
                self.ph[0] = step(self.ph[0], dt);
                let mut t = fast_sin(self.ph[0]);
                if self.t2_gain > 0.0 {
                    self.ph[1] = step(self.ph[1], dt * self.t2);
                    t += fast_sin(self.ph[1]) * self.t2_gain * self.tone;
                }
                y += t * self.tone * self.tone_gain;
                self.tone *= self.tone_dec;
            }
            if self.bursts > 0 {
                self.burst_t -= 1;
                if self.burst_t == 0 {
                    self.bursts -= 1;
                    self.nz = 1.0;
                    if self.bursts == 0 {
                        self.nz_dec = t60_coef(0.16, self.sr);
                    } else {
                        self.burst_t = self.burst_len;
                    }
                }
            }
            let nz = noise(&mut self.rng);
            let f = match mode {
                1 => self.f[0].band(nz),
                2 => self.f[0].high(nz),
                _ => self.f[0].low(nz),
            };
            self.olp += self.olp_a * (f - self.olp);
            y += self.olp * self.nz * self.nz_gain;
            self.nz *= self.nz_dec;
            if self.ramp < 1.0 {
                self.ramp = (self.ramp + self.ramp_inc).min(1.0);
            }
            let mut a = self.ramp;
            if self.adsr_drum {
                a *= self.env.next();
            }
            *o = y * a * lvl;
        }
    }
}
