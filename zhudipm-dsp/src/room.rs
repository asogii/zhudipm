use crate::filter::{OnePole, OnePoleShelf};
use std::f64::consts::PI;

const ER_MS: [f64; 8] = [5.3, 8.7, 12.1, 16.4, 20.9, 25.3, 30.8, 36.2];
const ER_GAIN_L: [f64; 8] = [0.28, -0.11, 0.23, -0.17, 0.16, -0.12, 0.11, -0.09];
const ER_GAIN_R: [f64; 8] = [0.13, 0.27, -0.15, 0.22, -0.13, 0.16, -0.10, 0.12];

const FDN_BASE_48K: [f64; 8] = [1103.0, 1361.0, 1627.0, 1949.0, 2297.0, 2683.0, 3119.0, 3613.0];
const FDN_LP_HZ: [f64; 8] = [4300.0, 4150.0, 4000.0, 3850.0, 3700.0, 3550.0, 3400.0, 3250.0];
const FDN_IN: [f64; 8] = [0.28, -0.24, 0.22, -0.26, 0.25, 0.21, -0.23, -0.23];
const LFO_RATE_HZ: [f64; 8] = [0.23, 0.29, 0.34, 0.39, 0.43, 0.49, 0.53, 0.59];
const LFO_DEPTH_48K: [f64; 8] = [2.2, 2.5, 2.8, 3.1, 3.3, 3.6, 3.9, 4.2];
const LFO_INIT: [f64; 8] = [0.1, 0.9, 1.7, 2.5, 3.3, 4.1, 4.9, 5.7];
const RT60_SEC: f64 = 1.65;

#[inline]
fn hadamard8(x: &mut [f64; 8]) {
    for i in (0..8).step_by(2) {
        let a = x[i];
        let b = x[i + 1];
        x[i] = a + b;
        x[i + 1] = a - b;
    }
    for i in (0..8).step_by(4) {
        for j in 0..2 {
            let a = x[i + j];
            let b = x[i + j + 2];
            x[i + j] = a + b;
            x[i + j + 2] = a - b;
        }
    }
    for j in 0..4 {
        let a = x[j];
        let b = x[j + 4];
        x[j] = a + b;
        x[j + 4] = a - b;
    }
    const INV_SQRT8: f64 = 0.353_553_390_593_273_8;
    for v in x.iter_mut() {
        *v *= INV_SQRT8;
    }
}

struct Allpass {
    buf: Vec<f64>,
    idx: usize,
    gain: f64,
}

impl Allpass {
    fn new(len: usize, gain: f64) -> Self {
        Self {
            buf: vec![0.0; len.max(4)],
            idx: 0,
            gain,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }

    fn process(&mut self, x: f64) -> f64 {
        let d = self.buf[self.idx];
        let v = x + self.gain * d;
        self.buf[self.idx] = v;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        d - self.gain * v
    }
}

pub struct NearFieldRoom {
    er_buf: Vec<f64>,
    er_idx: usize,
    er_taps: [usize; 8],
    er_lp: OnePole,
    dry_air: OnePoleShelf,
    tail_hp_lp: OnePole,
    ap1: Allpass,
    ap2: Allpass,
    ap3: Allpass,
    lines: [Vec<f64>; 8],
    idx: [usize; 8],
    base_delay: [f64; 8],
    mod_depth: [f64; 8],
    lfo_phase: [f64; 8],
    lfo_step: [f64; 8],
    lp: [OnePole; 8],
    line_gain: [f64; 8],
}

impl NearFieldRoom {
    pub fn new(sample_rate: f64) -> Self {
        let scale = sample_rate / 48_000.0;
        let er_len = ((0.042 * sample_rate) as usize).max(64);
        let mut er_taps = [1usize; 8];
        for i in 0..8 {
            er_taps[i] = ((ER_MS[i] * 0.001 * sample_rate) as usize).clamp(1, er_len - 1);
        }
        let mut er_lp = OnePole::default();
        er_lp.set_cutoff(sample_rate, 5500.0);
        let mut dry_air = OnePoleShelf::default();
        dry_air.set_params(sample_rate, 7200.0, 0.86);
        let mut tail_hp_lp = OnePole::default();
        tail_hp_lp.set_cutoff(sample_rate, 220.0);

        let mut base_delay = [0.0; 8];
        let mut mod_depth = [0.0; 8];
        let mut lfo_step = [0.0; 8];
        let mut line_gain = [0.0; 8];
        let mut lp = [OnePole::default(); 8];
        let mut buf_lens = [32usize; 8];

        for i in 0..8 {
            let base = (FDN_BASE_48K[i] * scale).round().max(16.0);
            let depth = (LFO_DEPTH_48K[i] * scale).min(base * 0.2);
            base_delay[i] = base;
            mod_depth[i] = depth;
            lfo_step[i] = 2.0 * PI * LFO_RATE_HZ[i] / sample_rate;
            line_gain[i] = 10.0_f64.powf(-3.0 * (base / sample_rate) / RT60_SEC);
            lp[i].set_cutoff(sample_rate, FDN_LP_HZ[i]);
            buf_lens[i] = (base as usize) + (depth.ceil() as usize) + 4;
        }

        Self {
            er_buf: vec![0.0; er_len],
            er_idx: 0,
            er_taps,
            er_lp,
            dry_air,
            tail_hp_lp,
            ap1: Allpass::new((179.0 * scale) as usize, 0.52),
            ap2: Allpass::new((311.0 * scale) as usize, 0.48),
            ap3: Allpass::new((521.0 * scale) as usize, 0.45),
            lines: std::array::from_fn(|i| vec![0.0; buf_lens[i]]),
            idx: [0; 8],
            base_delay,
            mod_depth,
            lfo_phase: LFO_INIT,
            lfo_step,
            lp,
            line_gain,
        }
    }

    pub fn reset(&mut self) {
        self.er_buf.fill(0.0);
        self.er_idx = 0;
        self.er_lp.reset(0.0);
        self.dry_air.reset(0.0);
        self.tail_hp_lp.reset(0.0);
        self.ap1.reset();
        self.ap2.reset();
        self.ap3.reset();
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.idx = [0; 8];
        self.lfo_phase = LFO_INIT;
        for f in &mut self.lp {
            f.reset(0.0);
        }
    }

    pub fn process_stereo(&mut self, input: f32, wet: f32) -> (f32, f32) {
        let x = input as f64;
        let er_len = self.er_buf.len();
        let er_in = self.er_lp.process(x);
        self.er_buf[self.er_idx] = er_in;
        let mut er_l = 0.0;
        let mut er_r = 0.0;
        for i in 0..8 {
            let tap_idx = (self.er_idx + er_len - self.er_taps[i]) % er_len;
            let s = self.er_buf[tap_idx];
            er_l += s * ER_GAIN_L[i];
            er_r += s * ER_GAIN_R[i];
        }
        self.er_idx += 1;
        if self.er_idx >= er_len {
            self.er_idx = 0;
        }
        let tail_in = x - self.tail_hp_lp.process(x);
        let diff = self.ap3.process(self.ap2.process(
            self.ap1
                .process(0.74 * tail_in + 0.26 * 0.5 * (er_l + er_r)),
        ));

        let two_pi = 2.0 * PI;
        let mut d = [0.0; 8];
        for i in 0..8 {
            self.lfo_phase[i] += self.lfo_step[i];
            if self.lfo_phase[i] >= two_pi {
                self.lfo_phase[i] -= two_pi;
            }
            let delay = self.base_delay[i] + self.mod_depth[i] * self.lfo_phase[i].sin();
            let d_floor = delay.floor() as usize;
            let frac = delay - d_floor as f64;
            let len = self.lines[i].len();
            let r0 = (self.idx[i] + len - d_floor) % len;
            let r1 = (self.idx[i] + len - d_floor - 1) % len;
            let raw = self.lines[i][r0] + frac * (self.lines[i][r1] - self.lines[i][r0]);
            d[i] = self.lp[i].process(raw) * self.line_gain[i];
        }

        let mut fb = d;
        hadamard8(&mut fb);
        for i in 0..8 {
            self.lines[i][self.idx[i]] = diff * FDN_IN[i] + fb[i];
            self.idx[i] += 1;
            if self.idx[i] >= self.lines[i].len() {
                self.idx[i] = 0;
            }
        }

        let late_l = 0.28 * (d[0] - d[1] + d[2] - d[3] + d[4] - d[5] + d[6] - d[7]);
        let late_r = 0.28 * (d[0] + d[1] - d[2] - d[3] + d[4] + d[5] - d[6] - d[7]);
        let wet_l = 0.72 * er_l + 1.75 * late_l;
        let wet_r = 0.72 * er_r + 1.75 * late_r;
        let w = wet.clamp(0.0, 0.55) as f64;
        let air_blend = (w / 0.35).clamp(0.0, 1.0);
        let x_dry = x + air_blend * (self.dry_air.process(x) - x);
        let dry_g = 1.0 - 0.32 * w;
        let l = (dry_g * x_dry + w * wet_l).clamp(-1.0, 1.0) as f32;
        let r = (dry_g * x_dry + w * wet_r).clamp(-1.0, 1.0) as f32;
        (l, r)
    }

    pub fn process(&mut self, input: f32, wet: f32) -> f32 {
        let (l, r) = self.process_stereo(input, wet);
        0.5 * (l + r)
    }
}
