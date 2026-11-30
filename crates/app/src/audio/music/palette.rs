//! Per-era and per-scene instrument palettes: tempo, meters, modes, harmony
//! style and which instrument plays each part. This table is the main place
//! to tune how each age sounds.

use super::theory::Mode;
use super::voice::Inst;
use super::voice::Inst::*;
use Mode::*;

/// How chords are chosen and voiced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Harmony {
    /// Drone-centered modal progressions (Founding, Bronze, Campaign).
    Modal,
    /// Modal progressions over a drone with open fifths (Iron, Medieval).
    Medieval,
    /// Functional I-IV-V-vi style progressions with voice leading (Gunpowder, Enlightenment, Menu).
    Functional,
    /// Minor-key progressions over pedal points (Industrial).
    Industrial,
    /// Aeolian/Dorian loops with added ninths and suspensions (Information).
    Synth,
}

/// The sustained harmony bed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bed {
    /// Tonic and fifth held for whole phrases.
    Drone(Inst),
    /// Voice-led chords, re-voiced on every chord change.
    Pad(Inst),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccStyle {
    /// Broken chords in eighths (lyre, strings).
    Broken,
    /// Rising and falling arpeggios (harp).
    Harp,
    /// Low-high-middle-high figuration (harpsichord).
    Alberti,
    /// Sixteenth-note arpeggiator over two octaves (synth).
    Arp,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BassStyle {
    Classical,
    Industrial,
    Synth,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PercStyle {
    Frame,
    Medieval,
    March,
    Mechanical,
    Electronic,
    Concert,
}

pub struct Palette {
    pub name: &'static str,
    pub bpm: f32,
    /// (ticks per bar, ticks per beat): (16, 4) = 4/4, (12, 6) = 6/8, (12, 4) = 3/4.
    pub meters: &'static [(u8, u8)],
    pub modes: &'static [Mode],
    pub harmony: Harmony,
    pub bed: Bed,
    pub leads: &'static [Inst],
    pub resp: &'static [Inst],
    pub counter: Inst,
    /// Diatonic interval of the counter line below the lead (-2 thirds, -3 fourths, -4 fifths).
    pub counter_step: i32,
    pub acc: Inst,
    pub acc_style: AccStyle,
    pub bass: Option<Inst>,
    pub bass_style: BassStyle,
    pub ost: Inst,
    /// Low, middle and high percussion.
    pub perc: [Inst; 3],
    pub perc_style: PercStyle,
    pub brass: Option<Inst>,
    /// Off-beat delay in ticks.
    pub swing: f32,
    pub humanize_ms: f32,
    /// Reverb send multiplier.
    pub send: f32,
    /// Bass and low percussion levels in calm passages.
    pub calm_bass: f32,
    pub calm_perc: f32,
    /// Register offset (semitones) for melody, counter line, accompaniment and drone.
    pub register: i32,
    /// Timbre brightness of every instrument (1 = nominal).
    pub bright: f32,
}

pub static ERAS: [Palette; 8] = [
    Palette {
        name: "Founding",
        bpm: 66.0,
        meters: &[(12, 6), (16, 4)],
        modes: &[Dorian, Phrygian, Mixolydian],
        harmony: Harmony::Modal,
        bed: Bed::Drone(Drone),
        leads: &[ReedFlute],
        resp: &[Lyre, ReedFlute],
        counter: ReedFlute,
        counter_step: -4,
        acc: Lyre,
        acc_style: AccStyle::Broken,
        bass: None,
        bass_style: BassStyle::Classical,
        ost: Lyre,
        perc: [FrameDrum, FrameTek, Shaker],
        perc_style: PercStyle::Frame,
        brass: None,
        swing: 0.14,
        humanize_ms: 9.0,
        send: 1.25,
        calm_bass: 0.0,
        calm_perc: 0.35,
        register: -5,
        bright: 0.7,
    },
    Palette {
        name: "Bronze",
        bpm: 74.0,
        meters: &[(16, 4), (12, 6)],
        modes: &[Mixolydian, Dorian, Phrygian],
        harmony: Harmony::Modal,
        bed: Bed::Drone(Drone),
        leads: &[ReedFlute, Lyre],
        resp: &[Lyre, ReedFlute],
        counter: ReedFlute,
        counter_step: -3,
        acc: Lyre,
        acc_style: AccStyle::Harp,
        bass: None,
        bass_style: BassStyle::Classical,
        ost: Lyre,
        perc: [FrameDrum, FrameTek, Bell],
        perc_style: PercStyle::Frame,
        brass: Some(Horn),
        swing: 0.08,
        humanize_ms: 8.0,
        send: 1.1,
        calm_bass: 0.0,
        calm_perc: 0.4,
        register: 3,
        bright: 1.35,
    },
    Palette {
        name: "Iron",
        bpm: 80.0,
        meters: &[(16, 4), (12, 6)],
        modes: &[Dorian, Aeolian, Mixolydian],
        harmony: Harmony::Medieval,
        bed: Bed::Drone(Gurdy),
        leads: &[Fiddle],
        resp: &[ReedFlute, Lyre],
        counter: Fiddle,
        counter_step: -4,
        acc: Lyre,
        acc_style: AccStyle::Broken,
        bass: None,
        bass_style: BassStyle::Classical,
        ost: Fiddle,
        perc: [FrameDrum, Tabor, Bell],
        perc_style: PercStyle::Medieval,
        brass: Some(Horn),
        swing: 0.06,
        humanize_ms: 8.0,
        send: 1.0,
        calm_bass: 0.0,
        calm_perc: 0.3,
        register: 0,
        bright: 1.2,
    },
    Palette {
        name: "Medieval",
        bpm: 84.0,
        meters: &[(12, 4), (16, 4), (12, 6)],
        modes: &[Dorian, Mixolydian, Ionian],
        harmony: Harmony::Medieval,
        bed: Bed::Drone(Gurdy),
        leads: &[Fiddle, Flute],
        resp: &[Flute, Fiddle],
        counter: Flute,
        counter_step: -3,
        acc: Harp,
        acc_style: AccStyle::Harp,
        bass: None,
        bass_style: BassStyle::Classical,
        ost: Harp,
        perc: [FrameDrum, Tabor, Bell],
        perc_style: PercStyle::Medieval,
        brass: Some(Horn),
        swing: 0.04,
        humanize_ms: 7.0,
        send: 1.25,
        calm_bass: 0.0,
        calm_perc: 0.25,
        register: 0,
        bright: 0.85,
    },
    Palette {
        name: "Gunpowder",
        bpm: 92.0,
        meters: &[(16, 4), (12, 4)],
        modes: &[Ionian, HarmonicMinor],
        harmony: Harmony::Functional,
        bed: Bed::Pad(Strings),
        leads: &[Flute, Fiddle],
        resp: &[Fiddle, Harpsichord],
        counter: Fiddle,
        counter_step: -2,
        acc: Harpsichord,
        acc_style: AccStyle::Alberti,
        bass: Some(LowStrings),
        bass_style: BassStyle::Classical,
        ost: Spiccato,
        perc: [Timpani, Snare, Tabor],
        perc_style: PercStyle::March,
        brass: Some(Horn),
        swing: 0.0,
        humanize_ms: 6.0,
        send: 0.95,
        calm_bass: 0.6,
        calm_perc: 0.0,
        register: 0,
        bright: 0.85,
    },
    Palette {
        name: "Enlightenment",
        bpm: 100.0,
        meters: &[(16, 4), (12, 4)],
        modes: &[Ionian, HarmonicMinor, Mixolydian],
        harmony: Harmony::Functional,
        bed: Bed::Pad(Strings),
        leads: &[Fiddle, Horn, Flute],
        resp: &[Flute, Harpsichord, Fiddle],
        counter: Horn,
        counter_step: -2,
        acc: Harpsichord,
        acc_style: AccStyle::Alberti,
        bass: Some(LowStrings),
        bass_style: BassStyle::Classical,
        ost: Spiccato,
        perc: [Timpani, Snare, Snare],
        perc_style: PercStyle::March,
        brass: Some(Brass),
        swing: 0.0,
        humanize_ms: 5.0,
        send: 0.9,
        calm_bass: 0.65,
        calm_perc: 0.0,
        register: 0,
        bright: 1.2,
    },
    Palette {
        name: "Industrial",
        bpm: 104.0,
        meters: &[(16, 4)],
        modes: &[Aeolian, Dorian, HarmonicMinor],
        harmony: Harmony::Industrial,
        bed: Bed::Pad(LowStrings),
        leads: &[Horn, Brass, Fiddle],
        resp: &[Fiddle, Horn],
        counter: Brass,
        counter_step: -2,
        acc: Spiccato,
        acc_style: AccStyle::Broken,
        bass: Some(LowStrings),
        bass_style: BassStyle::Industrial,
        ost: Spiccato,
        perc: [Thud, Snare, Clank],
        perc_style: PercStyle::Mechanical,
        brass: Some(Brass),
        swing: 0.0,
        humanize_ms: 3.0,
        send: 0.8,
        calm_bass: 0.7,
        calm_perc: 0.25,
        register: 0,
        bright: 0.95,
    },
    Palette {
        name: "Information",
        bpm: 112.0,
        meters: &[(16, 4)],
        modes: &[Aeolian, Dorian, Lydian],
        harmony: Harmony::Synth,
        bed: Bed::Pad(SynthPad),
        leads: &[SynthLead, Flute],
        resp: &[Bell, SynthLead],
        counter: SynthLead,
        counter_step: -2,
        acc: Arp,
        acc_style: AccStyle::Arp,
        bass: Some(SynthBass),
        bass_style: BassStyle::Synth,
        ost: Arp,
        perc: [Kick, Clap, Hat],
        perc_style: PercStyle::Electronic,
        brass: Some(Brass),
        swing: 0.0,
        humanize_ms: 0.8,
        send: 0.75,
        calm_bass: 0.75,
        calm_perc: 0.0,
        register: 0,
        bright: 1.0,
    },
];

/// Main menu: a stately overture around the main theme.
pub static MENU: Palette = Palette {
    name: "Overture",
    bpm: 76.0,
    meters: &[(16, 4), (12, 4)],
    modes: &[Ionian, Mixolydian, Ionian],
    harmony: Harmony::Functional,
    bed: Bed::Pad(Strings),
    leads: &[Horn, Flute],
    resp: &[Flute, Harp, Fiddle],
    counter: Fiddle,
    counter_step: -2,
    acc: Harp,
    acc_style: AccStyle::Harp,
    bass: Some(LowStrings),
    bass_style: BassStyle::Classical,
    ost: Spiccato,
    perc: [Timpani, Snare, Bell],
    perc_style: PercStyle::Concert,
    brass: Some(Brass),
    swing: 0.0,
    humanize_ms: 6.0,
    send: 1.15,
    calm_bass: 0.75,
    calm_perc: 0.55,
    register: 0,
    bright: 1.0,
};

/// Grand Campaign map: slow and contemplative.
pub static CAMPAIGN: Palette = Palette {
    name: "Map Room",
    bpm: 60.0,
    meters: &[(12, 4), (16, 4), (12, 6)],
    modes: &[Dorian, Aeolian, Mixolydian],
    harmony: Harmony::Modal,
    bed: Bed::Pad(Strings),
    leads: &[Flute, Horn],
    resp: &[Harp, Bell, Fiddle],
    counter: Flute,
    counter_step: -2,
    acc: Harp,
    acc_style: AccStyle::Harp,
    bass: Some(LowStrings),
    bass_style: BassStyle::Classical,
    ost: Harp,
    perc: [Timpani, FrameTek, Bell],
    perc_style: PercStyle::Concert,
    brass: None,
    swing: 0.0,
    humanize_ms: 8.0,
    send: 1.4,
    calm_bass: 0.55,
    calm_perc: 0.3,
    register: -2,
    bright: 0.85,
};

/// Chord-root progressions (scale degrees, one chord per harmonic step) by
/// style and mode. Diminished chords are avoided except ii° in minor.
pub fn progressions(h: Harmony, mode: Mode) -> &'static [[i8; 4]] {
    use Harmony as H;
    match (h, mode) {
        (H::Modal | H::Medieval, Dorian) => &[[0, 0, 3, 0], [0, 3, 0, 6], [0, 6, 3, 0], [0, 2, 3, 0], [0, 6, 0, 4]],
        (H::Modal | H::Medieval, Phrygian) => &[[0, 1, 0, 0], [0, 1, 6, 0], [0, 6, 1, 0], [0, 0, 1, 0]],
        (H::Modal | H::Medieval, Mixolydian) => &[[0, 6, 0, 0], [0, 6, 3, 0], [0, 3, 6, 0], [0, 0, 6, 3]],
        (H::Modal | H::Medieval, Aeolian | HarmonicMinor) => &[[0, 5, 6, 0], [0, 3, 4, 0], [0, 6, 5, 6], [0, 0, 5, 6]],
        (H::Modal | H::Medieval, _) => &[[0, 3, 4, 0], [0, 4, 3, 0], [0, 1, 4, 0], [0, 5, 3, 4]],
        (H::Functional, HarmonicMinor | Aeolian) => &[[0, 3, 4, 0], [0, 5, 3, 4], [0, 5, 1, 4], [0, 3, 0, 4], [0, 3, 5, 4]],
        (H::Functional, Mixolydian) => &[[0, 6, 3, 0], [0, 3, 6, 0], [0, 5, 6, 0], [0, 3, 4, 6]],
        (H::Functional, _) => &[[0, 3, 4, 0], [0, 5, 3, 4], [0, 5, 1, 4], [0, 3, 0, 4], [0, 2, 3, 4], [0, 1, 4, 0]],
        (H::Industrial, Dorian) => &[[0, 3, 0, 4], [0, 6, 3, 0], [0, 0, 3, 6], [0, 2, 3, 4]],
        (H::Industrial, _) => &[[0, 0, 5, 4], [0, 5, 3, 4], [0, 3, 5, 4], [0, 3, 0, 4], [0, 0, 3, 5]],
        (H::Synth, Lydian) => &[[0, 1, 0, 1], [0, 1, 5, 4], [0, 4, 5, 1]],
        (H::Synth, Dorian) => &[[0, 3, 0, 3], [0, 6, 3, 0], [0, 2, 3, 6], [0, 4, 3, 6]],
        (H::Synth, _) => &[[0, 5, 2, 6], [0, 3, 5, 4], [0, 6, 5, 6], [0, 5, 3, 6], [0, 2, 5, 6]],
    }
}
