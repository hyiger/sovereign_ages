//! Music theory helpers for the composer: modes, scale degrees, chords and
//! voice leading, and the motif generator (rhythm cells plus a constrained
//! melodic random walk) with its variation operators. Melodies are always
//! generated here from the seed; nothing is quoted from existing music.

use super::dsp::Rng;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Ionian,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Aeolian,
    HarmonicMinor,
}

impl Mode {
    pub fn steps(self) -> [i32; 7] {
        match self {
            Mode::Ionian => [0, 2, 4, 5, 7, 9, 11],
            Mode::Dorian => [0, 2, 3, 5, 7, 9, 10],
            Mode::Phrygian => [0, 1, 3, 5, 7, 8, 10],
            Mode::Lydian => [0, 2, 4, 6, 7, 9, 11],
            Mode::Mixolydian => [0, 2, 4, 5, 7, 9, 10],
            Mode::Aeolian => [0, 2, 3, 5, 7, 8, 10],
            Mode::HarmonicMinor => [0, 2, 3, 5, 7, 8, 11],
        }
    }
}

/// MIDI pitch of scale degree `deg` (0 = tonic, may be negative or above 6).
pub fn deg_pitch(tonic: i32, mode: Mode, deg: i32) -> i32 {
    tonic + 12 * deg.div_euclid(7) + mode.steps()[deg.rem_euclid(7) as usize]
}

/// The pitch with pitch class `pc` closest to `center`.
pub fn pc_near(pc: i32, center: i32) -> i32 {
    let below = center - (center - pc).rem_euclid(12);
    if center - below > 6 {
        below + 12
    } else {
        below
    }
}

/// A tonic for a melodic part so that degrees 0..7 sit around `center`.
pub fn tonic_for(pc: i32, center: i32) -> i32 {
    pc_near(pc, center - 5)
}

/// Nearest degree to `deg` that is a chord tone of the chord on `root`
/// (tones given as degree offsets, e.g. [0, 2, 4]).
pub fn snap_chord(deg: i32, root: i32, tones: &[i32]) -> i32 {
    for delta in [0, -1, 1, -2, 2, -3, 3] {
        let d = deg + delta;
        if tones.contains(&(d - root).rem_euclid(7)) {
            return d;
        }
    }
    deg
}

/// Up to four sorted MIDI notes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voicing {
    pub n: usize,
    pub notes: [i32; 4],
}

/// Pitch classes of the chord on degree `root`: a triad, optionally with the seventh
/// (`extra = 6`), an added ninth (`extra = 8`) or a suspended second (`extra = 1`, replaces the third).
pub fn chord_pcs(pc: i32, mode: Mode, root: i32, extra: i32) -> ([i32; 4], usize) {
    let p = |d: i32| deg_pitch(pc, mode, root + d).rem_euclid(12);
    match extra {
        6 => ([p(0), p(2), p(4), p(6)], 4),
        8 => ([p(0), p(2), p(4), p(8)], 4),
        1 => ([p(0), p(1), p(4), 0], 3),
        _ => ([p(0), p(2), p(4), 0], 3),
    }
}

/// Close-position voicing of `pcs` near `center` with the least total motion from `prev`.
pub fn voice_lead(pcs: &[i32], prev: &Voicing, center: i32) -> Voicing {
    let n = pcs.len().min(4);
    let mut best = Voicing::default();
    let mut best_cost = f32::MAX;
    let prev_mean = if prev.n > 0 { prev.notes[..prev.n].iter().sum::<i32>() as f32 / prev.n as f32 } else { center as f32 };
    for k in 0..n {
        for shift in [-12, 0, 12] {
            let lo = center - 7 + shift;
            let mut v = Voicing { n, notes: [0; 4] };
            v.notes[0] = lo + (pcs[k] - lo).rem_euclid(12);
            for j in 1..n {
                let pc = pcs[(k + j) % n];
                let below = v.notes[j - 1];
                v.notes[j] = below + 1 + (pc - below - 1).rem_euclid(12);
            }
            let mean = v.notes[..n].iter().sum::<i32>() as f32 / n as f32;
            let mut cost = (mean - center as f32).abs() * 0.7;
            if prev.n == n {
                cost += (0..n).map(|j| (v.notes[j] - prev.notes[j]).abs() as f32).sum::<f32>();
            } else {
                cost += (mean - prev_mean).abs() * 1.5;
            }
            if cost < best_cost {
                best_cost = cost;
                best = v;
            }
        }
    }
    best
}

pub const MAXN: usize = 16;

/// A one-bar melodic cell: scale degrees with onsets and durations in ticks (16ths).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motif {
    pub n: usize,
    pub deg: [i8; MAXN],
    pub at: [u8; MAXN],
    pub dur: [u8; MAXN],
}

impl Motif {
    pub const EMPTY: Motif = Motif { n: 0, deg: [0; MAXN], at: [0; MAXN], dur: [0; MAXN] };

    pub fn push(&mut self, deg: i32, at: u32, dur: u32) {
        if self.n < MAXN && dur > 0 {
            self.deg[self.n] = deg.clamp(-20, 27) as i8;
            self.at[self.n] = at as u8;
            self.dur[self.n] = dur as u8;
            self.n += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn first_deg(&self) -> i32 {
        if self.n == 0 {
            0
        } else {
            self.deg[0] as i32
        }
    }

    pub fn last_deg(&self) -> i32 {
        if self.n == 0 {
            0
        } else {
            self.deg[self.n - 1] as i32
        }
    }

    pub fn transposed(&self, d: i32) -> Motif {
        let mut m = *self;
        for i in 0..m.n {
            m.deg[i] = (m.deg[i] as i32 + d).clamp(-20, 27) as i8;
        }
        m
    }

    /// Mirror the contour around the first note.
    pub fn inverted(&self) -> Motif {
        let mut m = *self;
        let f = self.first_deg();
        for i in 0..m.n {
            m.deg[i] = (2 * f - m.deg[i] as i32).clamp(-20, 27) as i8;
        }
        m
    }

    /// Same rhythm, pitches in reverse order.
    pub fn retro_pitch(&self) -> Motif {
        let mut m = *self;
        for i in 0..m.n {
            m.deg[i] = self.deg[m.n - 1 - i];
        }
        m
    }

    /// Scale onsets/durations from a bar of `from` ticks to one of `to` ticks.
    pub fn fit(&self, from: u32, to: u32) -> Motif {
        if from == to {
            return *self;
        }
        let mut m = Motif::EMPTY;
        let mut last_at: i32 = -1;
        for i in 0..self.n {
            let at = (self.at[i] as u32 * to + from / 2) / from;
            if at as i32 <= last_at || at >= to {
                continue;
            }
            m.push(self.deg[i] as i32, at, 1);
            last_at = at as i32;
        }
        m.close_durations(to);
        m
    }

    /// Make each note last until the next onset (the last one to the bar end).
    pub fn close_durations(&mut self, tpb: u32) {
        for i in 0..self.n {
            let end = if i + 1 < self.n { self.at[i + 1] as u32 } else { tpb };
            self.dur[i] = end.saturating_sub(self.at[i] as u32).max(1) as u8;
        }
    }

    /// Calmer version: drop notes that start off the beat grid (`beat` ticks).
    pub fn thinned(&self, beat: u32, tpb: u32) -> Motif {
        let mut m = Motif::EMPTY;
        for i in 0..self.n {
            if self.at[i] as u32 % beat == 0 || i == 0 {
                m.push(self.deg[i] as i32, self.at[i] as u32, 1);
            }
        }
        if m.n == 0 {
            return *self;
        }
        m.close_durations(tpb);
        m
    }

    /// Busier version: split long notes into two, adding a neighbor or passing tone.
    pub fn diminished(&self, rng: &mut Rng, tpb: u32) -> Motif {
        let mut m = Motif::EMPTY;
        for i in 0..self.n {
            let (d, at, dur) = (self.deg[i] as i32, self.at[i] as u32, self.dur[i] as u32);
            if dur >= 4 && m.n + 2 <= MAXN && rng.chance(0.7) {
                let half = dur / 2;
                let next = if i + 1 < self.n { self.deg[i + 1] as i32 } else { d };
                let mid = if next > d + 1 {
                    d + 1
                } else if next < d - 1 {
                    d - 1
                } else if rng.chance(0.5) {
                    d + 1
                } else {
                    d - 1
                };
                m.push(d, at, half);
                m.push(mid, at + half, dur - half);
            } else {
                m.push(d, at, dur);
            }
        }
        m.close_durations(tpb);
        m
    }

    /// Doubled durations over two bars: returns (first bar, second bar).
    pub fn augmented(&self, tpb: u32) -> (Motif, Motif) {
        let mut a = Motif::EMPTY;
        let mut b = Motif::EMPTY;
        for i in 0..self.n {
            let at = self.at[i] as u32 * 2;
            if at < tpb {
                a.push(self.deg[i] as i32, at, 1);
            } else {
                b.push(self.deg[i] as i32, at - tpb, 1);
            }
        }
        a.close_durations(tpb);
        b.close_durations(tpb);
        (a, b)
    }

    /// Force the final note to `target`, approached by step.
    pub fn with_ending(&self, target: i32) -> Motif {
        let mut m = *self;
        if m.n == 0 {
            return m;
        }
        m.deg[m.n - 1] = target as i8;
        if m.n >= 2 {
            let p = m.deg[m.n - 2] as i32;
            if (p - target).abs() > 2 {
                m.deg[m.n - 2] = (target + if p > target { 1 } else { -1 }) as i8;
            }
        }
        m
    }
}

const R16_SPARSE: &[&[u8]] = &[&[16], &[8, 8], &[12, 4], &[6, 2, 8], &[8, 4, 4], &[4, 12]];
const R16_MED: &[&[u8]] = &[&[4, 4, 8], &[6, 2, 4, 4], &[4, 4, 4, 4], &[8, 4, 4], &[4, 2, 2, 8], &[2, 2, 4, 8], &[4, 8, 4], &[6, 2, 6, 2], &[3, 1, 4, 8]];
const R16_DENSE: &[&[u8]] = &[
    &[2, 2, 2, 2, 4, 4],
    &[4, 2, 2, 4, 2, 2],
    &[2, 2, 4, 2, 2, 4],
    &[3, 1, 2, 2, 4, 4],
    &[2, 2, 2, 2, 2, 2, 4],
    &[4, 1, 1, 2, 4, 4],
    &[2, 1, 1, 2, 2, 4, 4],
    &[1, 1, 2, 4, 2, 2, 4],
];
const R16_CAD: &[&[u8]] = &[&[8, 8], &[4, 4, 8], &[6, 2, 8], &[4, 12], &[2, 2, 12], &[4, 2, 2, 8]];
const R12_SPARSE: &[&[u8]] = &[&[12], &[6, 6], &[9, 3], &[6, 4, 2], &[8, 4]];
const R12_MED: &[&[u8]] = &[&[4, 2, 6], &[3, 3, 6], &[6, 4, 2], &[4, 2, 4, 2], &[2, 2, 2, 6], &[6, 3, 3], &[4, 4, 4]];
const R12_DENSE: &[&[u8]] = &[&[2, 2, 2, 2, 2, 2], &[4, 2, 2, 2, 2], &[2, 1, 1, 2, 4, 2], &[3, 1, 2, 3, 1, 2], &[4, 2, 3, 3], &[2, 2, 1, 1, 2, 4]];
const R12_CAD: &[&[u8]] = &[&[6, 6], &[12], &[4, 2, 6], &[3, 3, 6], &[2, 2, 8]];

/// Rhythm for one bar: a list of durations filling `tpb` ticks.
fn pick_rhythm(rng: &mut Rng, tpb: u32, density: f32, cadence: bool) -> &'static [u8] {
    let twelve = tpb == 12;
    if cadence {
        return rng.pick(if twelve { R12_CAD } else { R16_CAD });
    }
    let d = density.clamp(0.0, 1.0);
    let w = [(1.0 - d) * (1.0 - d) + 0.05, 0.9 - (d - 0.5).abs(), d * d + 0.02];
    let sets: [&[&[u8]]; 3] = if twelve { [R12_SPARSE, R12_MED, R12_DENSE] } else { [R16_SPARSE, R16_MED, R16_DENSE] };
    let k = rng.weighted(&w);
    rng.pick(sets[k])
}

/// Melodic random walk over scale degrees: mostly steps, some leaps that are
/// followed by a step back (gap fill), kept inside [lo, hi]. `contour` biases
/// direction: 1 rising, -1 falling, 0 arch.
fn walk(rng: &mut Rng, n: usize, start: i32, lo: i32, hi: i32, contour: i32, out: &mut [i8; MAXN]) {
    let mut d = start.clamp(lo, hi);
    let mut prev_move: i32 = 0;
    for (i, o) in out.iter_mut().enumerate().take(n) {
        if i > 0 {
            let mv = if prev_move.abs() >= 3 && rng.chance(0.8) {
                -prev_move.signum()
            } else {
                let r = rng.f32();
                let mag = if r < 0.12 {
                    0
                } else if r < 0.68 {
                    1
                } else if r < 0.85 {
                    2
                } else if r < 0.95 {
                    3
                } else {
                    4
                };
                let half = i * 2 < n;
                let p_up = match contour {
                    1 => 0.66,
                    -1 => 0.34,
                    _ => {
                        if half {
                            0.64
                        } else {
                            0.36
                        }
                    }
                };
                if rng.chance(p_up) {
                    mag
                } else {
                    -mag
                }
            };
            let mut nd = d + mv;
            if nd > hi || nd < lo {
                nd = d - mv;
            }
            nd = nd.clamp(lo, hi);
            prev_move = nd - d;
            d = nd;
        }
        *o = d as i8;
    }
}

/// Generate a one-bar motif.
pub fn gen_motif(rng: &mut Rng, tpb: u32, density: f32, start: i32, contour: i32, end: Option<i32>, cadence: bool) -> Motif {
    let cells = pick_rhythm(rng, tpb, density, cadence);
    let mut m = Motif::EMPTY;
    let mut at = 0u32;
    // occasionally start after a short rest (a pickup feel)
    let skip_first = !cadence && cells.len() >= 3 && rng.chance(0.18 * (1.0 - density));
    for (i, &d) in cells.iter().enumerate() {
        if !(skip_first && i == 0) {
            m.push(0, at, d as u32);
        }
        at += d as u32;
    }
    let mut degs = [0i8; MAXN];
    walk(rng, m.n, start, -4, 10, contour, &mut degs);
    m.deg = degs;
    if let Some(t) = end {
        m = m.with_ending(t);
    }
    m
}

/// A four-bar main theme (antecedent: bars 1-2 ending on a half cadence;
/// consequent: bars 3-4 ending on the tonic), always in 16-tick bars.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bars: [Motif; 4],
}

const T_OPEN: &[&[u8]] = &[&[4, 4, 6, 2], &[6, 2, 4, 4], &[4, 4, 8], &[8, 4, 4], &[4, 2, 2, 8], &[6, 2, 8], &[4, 4, 4, 4], &[2, 2, 4, 8]];
const T_HALF: &[&[u8]] = &[&[4, 4, 8], &[6, 2, 8], &[8, 8], &[4, 2, 2, 8], &[2, 2, 4, 8], &[4, 12]];

fn motif_from(cells: &[u8], degs: &[i32]) -> Motif {
    let mut m = Motif::EMPTY;
    let mut at = 0;
    for (i, &d) in cells.iter().enumerate() {
        m.push(degs[i.min(degs.len() - 1)], at, d as u32);
        at += d as u32;
    }
    m
}

pub fn gen_theme(rng: &mut Rng) -> Theme {
    let tpb = 16;
    // bar 1: a stately opening with an early rising leap
    let r1 = rng.pick(T_OPEN);
    let start = rng.pick(&[0, 0, 2, 4, -3]);
    let mut d1 = [0i32; MAXN];
    d1[0] = start;
    let leap = if rng.chance(0.75) { rng.pick(&[3, 4, 4, 2]) } else { 1 };
    if r1.len() > 1 {
        d1[1] = (start + leap).min(9);
    }
    let mut tail = [0i8; MAXN];
    walk(rng, r1.len().saturating_sub(1).max(1), d1[1.min(r1.len() - 1)], -3, 9, 0, &mut tail);
    for i in 2..r1.len() {
        d1[i] = tail[i - 1] as i32;
    }
    let bar1 = motif_from(r1, &d1[..r1.len()]);
    // bar 2: answer and half cadence on the fifth or second degree
    let r2 = rng.pick(T_HALF);
    let mut tail2 = [0i8; MAXN];
    let s2 = bar1.last_deg() + rng.pick(&[-1, 1, 0]);
    walk(rng, r2.len(), s2, -3, 9, -1, &mut tail2);
    let d2: Vec<i32> = (0..r2.len()).map(|i| tail2[i] as i32).collect();
    let bar2 = motif_from(r2, &d2).with_ending(rng.pick(&[4, 4, 1, 6]).min(7));
    // bar 3: the opening again, sequenced up or with a new continuation
    let bar3 = if rng.chance(0.5) {
        bar1.transposed(rng.pick(&[1, 2, -1]))
    } else {
        let mut m = bar1;
        let keep = (m.n / 2).max(1);
        let mut t3 = [0i8; MAXN];
        walk(rng, m.n - keep + 1, m.deg[keep - 1] as i32, -3, 10, 1, &mut t3);
        for i in keep..m.n {
            m.deg[i] = t3[i - keep + 1];
        }
        m
    };
    // bar 4: cadence to the tonic
    let r4 = rng.pick(R16_CAD);
    let mut t4 = [0i8; MAXN];
    let s4 = bar3.last_deg() + rng.pick(&[-1, 1]);
    walk(rng, r4.len(), s4, -2, 8, -1, &mut t4);
    let d4: Vec<i32> = (0..r4.len()).map(|i| t4[i] as i32).collect();
    let mut bar4 = motif_from(r4, &d4).with_ending(if rng.chance(0.8) { 0 } else { 7 });
    bar4.close_durations(tpb);
    Theme { bars: [bar1, bar2, bar3, bar4] }
}

/// A variation of a theme bar for use as a section motif.
pub fn vary(m: &Motif, rng: &mut Rng, tpb: u32) -> Motif {
    match rng.below(6) {
        0 => m.transposed(rng.pick(&[-2, -1, 1, 2, 3])),
        1 => m.inverted(),
        2 => m.diminished(rng, tpb),
        3 => m.retro_pitch(),
        4 => {
            // swap two adjacent durations (keeps the bar length)
            let mut v = *m;
            if v.n >= 3 {
                let i = 1 + rng.below(v.n as u32 - 2) as usize;
                let (a, b) = (v.dur[i - 1], v.dur[i]);
                v.dur[i - 1] = b;
                v.dur[i] = a;
                v.at[i] = v.at[i - 1] + b;
            }
            v
        }
        _ => *m,
    }
}
