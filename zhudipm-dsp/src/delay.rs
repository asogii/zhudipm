pub struct DelayLine {
    buf: Vec<f64>,
    write_idx: usize,
}

impl DelayLine {
    pub fn new(max_delay_samples: usize) -> Self {
        let len = max_delay_samples.max(16);
        Self {
            buf: vec![0.0; len],
            write_idx: 0,
        }
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.write_idx = 0;
    }

    pub fn push(&mut self, sample: f64) {
        self.buf[self.write_idx] = sample;
        self.write_idx += 1;
        if self.write_idx >= self.buf.len() {
            self.write_idx = 0;
        }
    }

    pub fn read_frac(&self, delay_samples: f64) -> f64 {
        let len = self.buf.len();
        let d = delay_samples.clamp(2.0, (len - 3) as f64);
        let d_floor = d.floor();
        let t = d - d_floor;
        let i1 = d_floor as usize;

        let idx0 = (self.write_idx + len - (i1 - 1)) % len;
        let idx1 = (self.write_idx + len - i1) % len;
        let idx2 = (self.write_idx + len - (i1 + 1)) % len;
        let idx3 = (self.write_idx + len - (i1 + 2)) % len;

        let y0 = self.buf[idx0];
        let y1 = self.buf[idx1];
        let y2 = self.buf[idx2];
        let y3 = self.buf[idx3];

        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);

        ((c3 * t + c2) * t + c1) * t + c0
    }
}
