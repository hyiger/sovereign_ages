//! Generative, adaptive music. Every note is composed at run time from the
//! session seed and synthesized in code (no samples, no audio files, no
//! quoted melodies).
//!
//! `MusicPlayer` is the whole public surface:
//!
//! ```ignore
//! let mut m = MusicPlayer::new(48_000, seed);   // allocates voices, delay lines
//! m.set_scene(MusicScene::Game);                // crossfades to a new score
//! m.set_era(3);                                 // changes palette at the next phrase
//! m.set_intensity(0.8);                         // smoothed; layers change on bar lines
//! m.render(&mut interleaved_stereo);            // ADDS into the buffer; real-time safe
//! ```
//!
//! Inside: two composer decks (`composer.rs`) so scene changes crossfade, a
//! fixed pool of synth voices (`voice.rs`), a shared FDN reverb (`reverb.rs`)
//! and a master bus (DC blocker, gentle limiter, soft clip below 0.8).
//! Rendering runs in fixed 64-frame internal blocks, so the output does not
//! depend on how the host slices its buffers. See docs/MUSIC.md.

mod composer;
mod dsp;
pub mod offline;
mod palette;
mod reverb;
mod theory;
mod voice;

#[cfg(test)]
mod tests;

use composer::{Deck, Events, NPARTS, P_BED, P_LEAD};
use dsp::{pole, soft_sat, Rng};
use reverb::Reverb;
use voice::{Voice, BLOCK};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicScene {
    Menu,
    Campaign,
    Game,
    Victory,
    Defeat,
}

const VOICES: usize = 72;
const MASTER_GAIN: f32 = 0.72;
const LIMIT: f32 = 0.6;
/// Intensity smoothing: rises over a few seconds, falls slowly, so a brief
/// skirmish does not whiplash the score.
const INTENSITY_RISE_S: f32 = 6.0;
const INTENSITY_FALL_S: f32 = 18.0;

pub struct MusicPlayer {
    seed: u64,
    era: u8,
    decks: [Deck; 2],
    active: usize,
    voices: Vec<Voice>,
    events: Events,
    reverb: Reverb,
    intensity_target: f32,
    intensity: f32,
    rise: f32,
    fall: f32,
    dry_l: [f32; BLOCK],
    dry_r: [f32; BLOCK],
    send: [f32; BLOCK],
    block: [f32; BLOCK * 2],
    blk_pos: usize,
    /// Declick residual for stolen voices (L, R, send) and its decay.
    resid: [f32; 3],
    resid_dec: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    dc_r: f32,
    lim: f32,
    lim_att: f32,
    lim_rel: f32,
}

impl MusicPlayer {
    /// Build the player (allocates every voice and delay line); starts on the menu theme.
    pub fn new(sample_rate: u32, seed: u64) -> MusicPlayer {
        let sample_rate = sample_rate.clamp(8_000, 384_000);
        let sr = sample_rate as f32;
        let mut rng = Rng::new(seed, 1);
        let theme = theory::gen_theme(&mut rng);
        // home key: D, G, A, E, C, F, B-flat or E-flat
        let home_pc = rng.pick(&[2, 7, 9, 4, 0, 5, 10, 3]);
        let blocks_per_sec = sr / BLOCK as f32;
        let mut p = MusicPlayer {
            seed,
            era: 0,
            decks: [Deck::new(0, sr, theme, home_pc), Deck::new(1, sr, theme, home_pc)],
            active: 0,
            voices: (0..VOICES).map(|_| Voice::new(sample_rate)).collect(),
            events: Events::new(),
            reverb: Reverb::new(sample_rate, 2.6),
            intensity_target: 0.0,
            intensity: 0.0,
            rise: 1.0 - pole(INTENSITY_RISE_S, blocks_per_sec),
            fall: 1.0 - pole(INTENSITY_FALL_S, blocks_per_sec),
            dry_l: [0.0; BLOCK],
            dry_r: [0.0; BLOCK],
            send: [0.0; BLOCK],
            block: [0.0; BLOCK * 2],
            blk_pos: BLOCK,
            resid: [0.0; 3],
            resid_dec: pole(0.0015, sr),
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            dc_r: 1.0 - std::f32::consts::TAU * 8.0 / sr,
            lim: 1.0,
            lim_att: 1.0 - pole(0.0006, sr),
            lim_rel: 1.0 - pole(0.35, sr),
        };
        p.decks[0].start(MusicScene::Menu, 0, seed, 0.0, 2.5);
        p
    }

    /// Change scene: the current score fades out while a new one fades in
    /// (stingers start at once).
    pub fn set_scene(&mut self, scene: MusicScene) {
        let cur = &self.decks[self.active];
        if cur.scene == scene && cur.live && !cur.fading_out() {
            return;
        }
        let (fade_out, fade_in) = match scene {
            MusicScene::Victory | MusicScene::Defeat => (1.2, 0.05),
            MusicScene::Game => (2.5, 2.0),
            _ => (3.0, 2.5),
        };
        let old = self.active;
        let new = 1 - old;
        for v in self.voices.iter_mut().filter(|v| v.active && v.deck as usize == new) {
            v.kill_soft();
        }
        self.decks[new].start(scene, self.era, self.seed, self.intensity, fade_in);
        self.decks[old].fade_out(fade_out);
        self.active = new;
    }

    /// Current era (0 Founding .. 7 Information); the palette changes at the next phrase.
    pub fn set_era(&mut self, era: u8) {
        self.era = era.min(7);
        for d in &mut self.decks {
            d.set_era(self.era);
        }
    }

    /// 0 calm .. 1 full battle.
    pub fn set_intensity(&mut self, intensity: f32) {
        if intensity.is_finite() {
            self.intensity_target = intensity.clamp(0.0, 1.0);
        }
    }

    /// Render interleaved stereo, ADDING into `out`. Real-time safe: no
    /// allocation, no locks, bounded work per frame.
    pub fn render(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let mut i = 0;
        while i < frames {
            if self.blk_pos >= BLOCK {
                self.render_block();
                self.blk_pos = 0;
            }
            let take = (BLOCK - self.blk_pos).min(frames - i);
            let src = &self.block[self.blk_pos * 2..(self.blk_pos + take) * 2];
            for (o, s) in out[i * 2..(i + take) * 2].iter_mut().zip(src) {
                *o += *s;
            }
            i += take;
            self.blk_pos += take;
        }
    }

    fn note_on(&mut self, ev: &voice::NoteOn) {
        let idx = match self.voices.iter().position(|v| !v.active) {
            Some(i) => i,
            None => {
                let mut best = 0;
                let mut best_score = f32::MAX;
                for (i, v) in self.voices.iter().enumerate() {
                    let mut score = v.loudness();
                    if !v.releasing() {
                        score += 0.5;
                    }
                    if v.part as usize == P_BED || v.part as usize == P_LEAD {
                        score += 0.3;
                    }
                    if score < best_score {
                        best_score = score;
                        best = i;
                    }
                }
                let v = &self.voices[best];
                self.resid[0] += v.last_l;
                self.resid[1] += v.last_r;
                self.resid[2] += v.last_s;
                best
            }
        };
        self.voices[idx].start(ev);
    }

    fn render_block(&mut self) {
        let c = if self.intensity_target > self.intensity { self.rise } else { self.fall };
        self.intensity += (self.intensity_target - self.intensity) * c;
        self.events.n = 0;
        for d in &mut self.decks {
            d.intensity = self.intensity;
            d.process(BLOCK, &mut self.events);
        }
        for e in 0..self.events.n {
            let ev = self.events.buf[e];
            self.note_on(&ev);
        }
        let mut g0 = [[0.0f32; NPARTS]; 2];
        let mut g1 = [[0.0f32; NPARTS]; 2];
        for (d, deck) in self.decks.iter_mut().enumerate() {
            for p in 0..NPARTS {
                g0[d][p] = deck.gain * deck.part_gain[p];
            }
            deck.advance_gains();
            for p in 0..NPARTS {
                g1[d][p] = deck.gain * deck.part_gain[p];
            }
        }
        self.dry_l = [0.0; BLOCK];
        self.dry_r = [0.0; BLOCK];
        self.send = [0.0; BLOCK];
        for v in self.voices.iter_mut() {
            if !v.active {
                continue;
            }
            let d = (v.deck as usize).min(1);
            if !self.decks[d].live {
                // the deck faded out completely: its voices are silent already
                v.active = false;
                continue;
            }
            let p = (v.part as usize).min(NPARTS - 1);
            v.render(BLOCK, g0[d][p], g1[d][p], &mut self.dry_l, &mut self.dry_r, &mut self.send);
        }
        if self.resid.iter().any(|r| r.abs() > 1.0e-7) {
            for i in 0..BLOCK {
                self.dry_l[i] += self.resid[0];
                self.dry_r[i] += self.resid[1];
                self.send[i] += self.resid[2];
                for r in &mut self.resid {
                    *r *= self.resid_dec;
                }
            }
        } else {
            self.resid = [0.0; 3];
        }
        self.reverb.process(&self.send, &mut self.dry_l, &mut self.dry_r);
        for i in 0..BLOCK {
            let mut s = [self.dry_l[i] * MASTER_GAIN, self.dry_r[i] * MASTER_GAIN];
            for ch in 0..2 {
                let y = s[ch] - self.dc_x[ch] + self.dc_r * self.dc_y[ch];
                self.dc_x[ch] = s[ch];
                self.dc_y[ch] = y;
                s[ch] = y;
            }
            let a = s[0].abs().max(s[1].abs());
            let target = if a > LIMIT { LIMIT / a } else { 1.0 };
            let k = if target < self.lim { self.lim_att } else { self.lim_rel };
            self.lim += (target - self.lim) * k;
            for (ch, v) in s.iter().enumerate() {
                self.block[i * 2 + ch] = soft_clip(v * self.lim);
            }
        }
    }
}

/// Linear below 0.6, then a smooth knee that never exceeds 0.79.
#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.6 {
        x
    } else if a.is_finite() {
        (0.6 + 0.19 * soft_sat((a - 0.6) / 0.19)).copysign(x)
    } else {
        0.0
    }
}
