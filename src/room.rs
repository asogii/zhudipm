use crate::filter::OnePole;

pub struct NearFieldRoom {
    lines: [Vec<f64>; 4],
    idx: [usize; 4],
    lp: [OnePole; 4],
    feedback: f64,
}

impl NearFieldRoom {
    pub fn new(sample_rate: f64) -> Self {
        let scale = sample_rate / 48_000.0;
        let lens = [
            ((659.0 * scale) as usize).max(16),
            ((929.0 * scale) as usize).max(16),
            ((1301.0 * scale) as usize).max(16),
            ((1823.0 * scale) as usize).max(16),
        ];
        let mut lp = [OnePole::default(); 4];
        for f in &mut lp {
            f.set_cutoff(sample_rate, 4200.0);
        }
        Self {
            lines: [
                vec![0.0; lens[0]],
                vec![0.0; lens[1]],
                vec![0.0; lens[2]],
                vec![0.0; lens[3]],
            ],
            idx: [0; 4],
            lp,
            feedback: 0.40,
        }
    }

    pub fn process(&mut self, input: f32, wet: f32) -> f32 {
        let x = input as f64;
        let mut d = [0.0; 4];
        for i in 0..4 {
            let raw = self.lines[i][self.idx[i]];
            d[i] = self.lp[i].process(raw);
        }
        let sum = 0.5 * (d[0] + d[1] + d[2] + d[3]);
        for i in 0..4 {
            let reflected = (d[i] - sum) * self.feedback;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            self.lines[i][self.idx[i]] = x * 0.35 * sign + reflected;
            self.idx[i] += 1;
            if self.idx[i] >= self.lines[i].len() {
                self.idx[i] = 0;
            }
        }
        let wet_sig = 0.25 * (d[0] - d[1] + d[2] - d[3]);
        let w = wet.clamp(0.0, 0.5) as f64;
        let y = (1.0 - 0.35 * w) * x + w * wet_sig;
        y.clamp(-1.0, 1.0) as f32
    }
}
