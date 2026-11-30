//! Music generator (placeholder).
//!
//! This stub implements the music contract so the audio engine compiles and
//! plays: a quiet, slow two-note pad whose notes change gently with the scene
//! and era. The real algorithmic score replaces this file wholesale.
//!
//! Contract: `new` may allocate (called off the audio thread); `set_*` and
//! `render` are real-time safe (no allocation, no locks, no I/O); `render`
//! ADDS interleaved stereo into `out`; every change is a gradual crossfade.

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicScene {
    Menu,
    Campaign,
    Game,
    Victory,
    Defeat,
}

/// One pad layer: two soft tones.
#[derive(Clone, Copy)]
struct Layer {
    f: [f32; 2],
    ph: [f32; 4],
    gain: f32,
    target: f32,
}

pub struct MusicPlayer {
    rate: f32,
    scene: MusicScene,
    era: u8,
    intensity: f32,
    smooth_intensity: f32,
    layers: [Layer; 2],
    active: usize,
    /// Frames until the next phrase boundary (where note changes take effect).
    phrase_left: u32,
    phrase_idx: u32,
    dirty: bool,
    lp: [f32; 2],
    seed: u64,
    /// One cycle of a sine (allocated in `new`, read in `render`).
    table: Vec<f32>,
}

const TABLE: usize = 2048;

const PHRASE_SECS: f32 = 6.0;

impl MusicPlayer {
    pub fn new(sample_rate: u32, seed: u64) -> MusicPlayer {
        let rate = sample_rate.max(8000) as f32;
        let mut m = MusicPlayer {
            rate,
            scene: MusicScene::Menu,
            era: 0,
            intensity: 0.0,
            smooth_intensity: 0.0,
            layers: [Layer { f: [110.0, 165.0], ph: [0.0; 4], gain: 0.0, target: 1.0 }; 2],
            active: 0,
            phrase_left: (PHRASE_SECS * rate) as u32,
            phrase_idx: 0,
            dirty: false,
            lp: [0.0; 2],
            seed,
            table: (0..TABLE + 1).map(|i| (i as f32 / TABLE as f32 * TAU).sin()).collect(),
        };
        m.layers[0].f = m.notes();
        m.layers[1].target = 0.0;
        m
    }

    pub fn set_scene(&mut self, scene: MusicScene) {
        if scene != self.scene {
            self.scene = scene;
            self.dirty = true;
        }
    }

    pub fn set_era(&mut self, era: u8) {
        let era = era.min(7);
        if era != self.era {
            self.era = era;
            self.dirty = true;
        }
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.intensity = if intensity.is_finite() { intensity.clamp(0.0, 1.0) } else { 0.0 };
    }

    /// Two pad tones for the current scene, era and phrase.
    fn notes(&self) -> [f32; 2] {
        let base = match self.scene {
            MusicScene::Menu => 45.0,
            MusicScene::Campaign => 43.0,
            MusicScene::Game => 40.0 + self.era as f32,
            MusicScene::Victory => 48.0,
            MusicScene::Defeat => 38.0,
        };
        // alternate between a fifth and a fourth above the root, phrase by phrase
        let alt = ((self.phrase_idx as u64 ^ self.seed) & 1) == 1;
        let upper = if alt { 5.0 } else { 7.0 };
        let hz = |m: f32| 440.0 * 2f32.powf((m - 69.0) / 12.0);
        [hz(base), hz(base + upper)]
    }

    pub fn render(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let fade = 1.0 / (2.5 * self.rate); // per-frame crossfade step (2.5 s)
        let ik = 1.0 / (1.5 * self.rate);
        let lpa = 1.0 - (-TAU * 900.0 / self.rate).exp();
        for i in 0..frames {
            if self.phrase_left == 0 {
                self.phrase_left = (PHRASE_SECS * self.rate) as u32;
                self.phrase_idx = self.phrase_idx.wrapping_add(1);
                if self.dirty || self.phrase_idx % 2 == 0 {
                    self.dirty = false;
                    // crossfade into the idle layer with the new notes
                    let next = 1 - self.active;
                    self.layers[next].f = self.notes();
                    self.layers[next].target = 1.0;
                    self.layers[self.active].target = 0.0;
                    self.active = next;
                }
            }
            self.phrase_left -= 1;
            self.smooth_intensity += (self.intensity - self.smooth_intensity) * ik;
            let level = 0.035 * (1.0 + 0.4 * self.smooth_intensity);
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for layer in self.layers.iter_mut() {
                if layer.gain < layer.target {
                    layer.gain = (layer.gain + fade).min(layer.target);
                } else if layer.gain > layer.target {
                    layer.gain = (layer.gain - fade).max(layer.target);
                }
                if layer.gain <= 0.0 {
                    continue;
                }
                let mut s = [0.0f32; 2];
                let table = &self.table;
                let sine = |ph: f32| {
                    let x = ph * TABLE as f32;
                    let i = (x as usize).min(TABLE - 1);
                    let fr = x - i as f32;
                    table[i] + (table[i + 1] - table[i]) * fr
                };
                for k in 0..2 {
                    // two slightly detuned partials per note, spread left/right
                    let f = layer.f[k];
                    layer.ph[k * 2] = (layer.ph[k * 2] + f * 1.002 / self.rate).fract();
                    layer.ph[k * 2 + 1] = (layer.ph[k * 2 + 1] + f * 0.998 / self.rate).fract();
                    s[0] += sine(layer.ph[k * 2]);
                    s[1] += sine(layer.ph[k * 2 + 1]);
                }
                l += s[0] * layer.gain;
                r += s[1] * layer.gain;
            }
            self.lp[0] += lpa * (l - self.lp[0]);
            self.lp[1] += lpa * (r - self.lp[1]);
            out[i * 2] += self.lp[0] * level;
            out[i * 2 + 1] += self.lp[1] * level;
        }
    }
}
