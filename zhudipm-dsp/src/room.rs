use crate::filter::OnePole;

const ER_MS: [f64; 6] = [4.7, 7.3, 10.9, 14.1, 17.8, 21.4];
const ER_GAIN_L: [f64; 6] = [0.34, -0.14, 0.26, -0.20, 0.17, -0.13];
const ER_GAIN_R: [f64; 6] = [0.16, 0.32, -0.18, 0.24, 0.15, -0.16];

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
    er_taps: [usize; 6],
    er_lp: OnePole,
    tail_hp_lp: OnePole,
    ap1: Allpass,
    ap2: Allpass,
    lines: [Vec<f64>; 4],
    idx: [usize; 4],
    lp: [OnePole; 4],
    feedback: f64,
}

impl NearFieldRoom {
    pub fn new(sample_rate: f64) -> Self {
        let scale = sample_rate / 48_000.0;
        let er_len = ((0.026 * sample_rate) as usize).max(32);
        let mut er_taps = [1usize; 6];
        for i in 0..6 {
            er_taps[i] = ((ER_MS[i] * 0.001 * sample_rate) as usize).clamp(1, er_len - 1);
        }
        let mut er_lp = OnePole::default();
        er_lp.set_cutoff(sample_rate, 9500.0);
        let mut tail_hp_lp = OnePole::default();
        tail_hp_lp.set_cutoff(sample_rate, 240.0);

        let lens = [
            ((1279.0 * scale) as usize).max(16),
            ((1789.0 * scale) as usize).max(16),
            ((2417.0 * scale) as usize).max(16),
            ((3253.0 * scale) as usize).max(16),
        ];
        let lp_cutoffs = [8200.0, 7800.0, 7500.0, 7200.0];
        let mut lp = [OnePole::default(); 4];
        for (i, f) in lp.iter_mut().enumerate() {
            f.set_cutoff(sample_rate, lp_cutoffs[i]);
        }
        Self {
            er_buf: vec![0.0; er_len],
            er_idx: 0,
            er_taps,
            er_lp,
            tail_hp_lp,
            ap1: Allpass::new((263.0 * scale) as usize, 0.54),
            ap2: Allpass::new((449.0 * scale) as usize, 0.50),
            lines: [
                vec![0.0; lens[0]],
                vec![0.0; lens[1]],
                vec![0.0; lens[2]],
                vec![0.0; lens[3]],
            ],
            idx: [0; 4],
            lp,
            feedback: 0.72,
        }
    }

    pub fn reset(&mut self) {
        self.er_buf.fill(0.0);
        self.er_idx = 0;
        self.er_lp.reset(0.0);
        self.tail_hp_lp.reset(0.0);
        self.ap1.buf.fill(0.0);
        self.ap1.idx = 0;
        self.ap2.buf.fill(0.0);
        self.ap2.idx = 0;
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.idx = [0; 4];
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
        for i in 0..6 {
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
        let diff = self.ap2.process(self.ap1.process(0.72 * tail_in + 0.28 * 0.5 * (er_l + er_r)));
        let mut d = [0.0; 4];
        for i in 0..4 {
            let raw = self.lines[i][self.idx[i]];
            d[i] = self.lp[i].process(raw);
        }
        let sum = 0.5 * (d[0] + d[1] + d[2] + d[3]);
        for i in 0..4 {
            let reflected = (d[i] - sum) * self.feedback;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            self.lines[i][self.idx[i]] = diff * 0.32 * sign + reflected;
            self.idx[i] += 1;
            if self.idx[i] >= self.lines[i].len() {
                self.idx[i] = 0;
            }
        }
        let late_l = 0.32 * (d[0] - d[1] + d[2] - d[3]);
        let late_r = 0.32 * (d[0] + d[1] - d[2] - d[3]);
        let wet_l = 0.55 * er_l + 0.85 * late_l;
        let wet_r = 0.55 * er_r + 0.85 * late_r;
        let w = wet.clamp(0.0, 0.55) as f64;
        let dry_g = 1.0 - 0.28 * w;
        let l = (dry_g * x + w * wet_l).clamp(-1.0, 1.0) as f32;
        let r = (dry_g * x + w * wet_r).clamp(-1.0, 1.0) as f32;
        (l, r)
    }

    pub fn process(&mut self, input: f32, wet: f32) -> f32 {
        let (l, r) = self.process_stereo(input, wet);
        0.5 * (l + r)
    }
}
