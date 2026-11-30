//! Shared hall reverb for the score: pre-delay, three input diffusers and an
//! eight-line feedback delay network (Hadamard mixing, damped feedback).
//! All delay memory is allocated in `new`; `process` is allocation-free and
//! costs a few dozen operations per sample.

use super::dsp::pole;

const LINES: usize = 8;
/// Delay line lengths in milliseconds (mutually incommensurate).
const LINE_MS: [f32; LINES] = [31.7, 37.1, 41.9, 47.3, 53.9, 61.1, 67.3, 73.7];
const DIFF_MS: [f32; 3] = [4.7, 3.3, 1.7];
const PRE_MS: f32 = 19.0;
/// Keeps the recirculating state away from denormals in silence.
const ANTI_DENORMAL: f32 = 1.0e-20;

pub struct Reverb {
    buf: Box<[f32]>,
    start: [usize; LINES],
    len: [usize; LINES],
    pos: [usize; LINES],
    fb: [f32; LINES],
    lp: [f32; LINES],
    damp: f32,
    diff: Box<[f32]>,
    d_start: [usize; 3],
    d_len: [usize; 3],
    d_pos: [usize; 3],
    pre: Box<[f32]>,
    pre_pos: usize,
    /// Input high-pass (keeps bass out of the tail).
    hp_x: f32,
    hp_y: f32,
    hp_a: f32,
}

fn samples(ms: f32, sr: f32) -> usize {
    ((ms * 0.001 * sr) as usize).max(8) | 1
}

impl Reverb {
    pub fn new(sample_rate: u32, rt60: f32) -> Reverb {
        let sr = sample_rate as f32;
        let mut start = [0; LINES];
        let mut len = [0; LINES];
        let mut total = 0;
        for i in 0..LINES {
            len[i] = samples(LINE_MS[i], sr);
            start[i] = total;
            total += len[i];
        }
        let mut d_start = [0; 3];
        let mut d_len = [0; 3];
        let mut d_total = 0;
        for i in 0..3 {
            d_len[i] = samples(DIFF_MS[i], sr);
            d_start[i] = d_total;
            d_total += d_len[i];
        }
        let mut fb = [0.0; LINES];
        for i in 0..LINES {
            fb[i] = 10f32.powf(-3.0 * len[i] as f32 / (rt60 * sr));
        }
        Reverb {
            buf: vec![0.0; total].into_boxed_slice(),
            start,
            len,
            pos: [0; LINES],
            fb,
            lp: [0.0; LINES],
            damp: 1.0 - pole(1.0 / (2.0 * std::f32::consts::PI * 5200.0), sr),
            diff: vec![0.0; d_total].into_boxed_slice(),
            d_start,
            d_len,
            d_pos: [0; 3],
            pre: vec![0.0; samples(PRE_MS, sr)].into_boxed_slice(),
            pre_pos: 0,
            hp_x: 0.0,
            hp_y: 0.0,
            hp_a: pole(1.0 / (2.0 * std::f32::consts::PI * 140.0), sr),
        }
    }

    /// Adds the wet signal for the mono `send` into `l` / `r`.
    pub fn process(&mut self, send: &[f32], l: &mut [f32], r: &mut [f32]) {
        let n = send.len().min(l.len()).min(r.len());
        for i in 0..n {
            // high-passed, pre-delayed input
            let x = send[i] + ANTI_DENORMAL;
            self.hp_y = self.hp_a * (self.hp_y + x - self.hp_x);
            self.hp_x = x;
            let delayed = self.pre[self.pre_pos];
            self.pre[self.pre_pos] = self.hp_y;
            self.pre_pos += 1;
            if self.pre_pos == self.pre.len() {
                self.pre_pos = 0;
            }
            // series allpass diffusion
            let mut v = delayed + ANTI_DENORMAL;
            for d in 0..3 {
                let idx = self.d_start[d] + self.d_pos[d];
                let z = self.diff[idx];
                let w = v + 0.62 * z;
                self.diff[idx] = w;
                v = z - 0.62 * w;
                self.d_pos[d] += 1;
                if self.d_pos[d] == self.d_len[d] {
                    self.d_pos[d] = 0;
                }
            }
            // feedback delay network
            let mut y = [0.0f32; LINES];
            for k in 0..LINES {
                let o = self.buf[self.start[k] + self.pos[k]];
                self.lp[k] += self.damp * (o - self.lp[k]);
                y[k] = self.lp[k] * self.fb[k];
            }
            let out_l = y[0] - y[2] + y[4] - y[6] + 0.5 * (y[1] + y[5]);
            let out_r = y[1] - y[3] + y[5] - y[7] + 0.5 * (y[2] + y[6]);
            // fast Walsh-Hadamard transform, scaled to be orthogonal
            let mut h = y;
            let mut span = 1;
            while span < LINES {
                let mut j = 0;
                while j < LINES {
                    for k in j..j + span {
                        let a = h[k];
                        let b = h[k + span];
                        h[k] = a + b;
                        h[k + span] = a - b;
                    }
                    j += span * 2;
                }
                span *= 2;
            }
            const NORM: f32 = 0.353_553_4; // 1/sqrt(8)
            for k in 0..LINES {
                let sign = if k & 1 == 0 { 1.0 } else { -1.0 };
                self.buf[self.start[k] + self.pos[k]] = h[k] * NORM + v * sign * 0.5;
                self.pos[k] += 1;
                if self.pos[k] == self.len[k] {
                    self.pos[k] = 0;
                }
            }
            l[i] += out_l * 0.5;
            r[i] += out_r * 0.5;
        }
    }
}
