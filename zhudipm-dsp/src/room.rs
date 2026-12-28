use crate::filter::OnePole;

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
        let lens = [
            ((1361.0 * scale) as usize).max(16),
            ((1877.0 * scale) as usize).max(16),
            ((2503.0 * scale) as usize).max(16),
            ((3347.0 * scale) as usize).max(16),
        ];
        let mut lp = [OnePole::default(); 4];
        for f in &mut lp {
            f.set_cutoff(sample_rate, 4600.0);
        }
        Self {
            ap1: Allpass::new((251.0 * scale) as usize, 0.55),
            ap2: Allpass::new((431.0 * scale) as usize, 0.50),
            lines: [
                vec![0.0; lens[0]],
                vec![0.0; lens[1]],
                vec![0.0; lens[2]],
                vec![0.0; lens[3]],
            ],
            idx: [0; 4],
            lp,
            feedback: 0.62,
        }
    }

    pub fn reset(&mut self) {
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
        let diff = self.ap2.process(self.ap1.process(x));
        let mut d = [0.0; 4];
        for i in 0..4 {
            let raw = self.lines[i][self.idx[i]];
            d[i] = self.lp[i].process(raw);
        }
        let sum = 0.5 * (d[0] + d[1] + d[2] + d[3]);
        for i in 0..4 {
            let reflected = (d[i] - sum) * self.feedback;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            self.lines[i][self.idx[i]] = diff * 0.34 * sign + reflected;
            self.idx[i] += 1;
            if self.idx[i] >= self.lines[i].len() {
                self.idx[i] = 0;
            }
        }
        let wet_l = 0.30 * (d[0] - d[1] + d[2] - d[3]);
        let wet_r = 0.30 * (d[0] + d[1] - d[2] - d[3]);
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
