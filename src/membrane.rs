use std::f64::consts::PI;

pub struct DimoMembrane {
    u: [f64; 3],
    v: [f64; 3],
    omega: [f64; 3],
    zeta: [f64; 3],
    prev_nl: f64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1 = 2650.0;
        Self {
            u: [0.0; 3],
            v: [0.0; 3],
            omega: [
                2.0 * PI * f1,
                2.0 * PI * (f1 * 1.44),
                2.0 * PI * (f1 * 1.96),
            ],
            zeta: [0.20, 0.23, 0.27],
            prev_nl: 0.0,
            dt: 0.5 / sample_rate_os,
        }
    }

    pub fn clear(&mut self) {
        self.u = [0.0; 3];
        self.v = [0.0; 3];
        self.prev_nl = 0.0;
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f1 = freq_hz.clamp(2000.0, 3800.0);
        let f2 = (f1 * 1.44).min(6800.0);
        let f3 = (f1 * 1.96).min(8800.0);
        self.omega = [2.0 * PI * f1, 2.0 * PI * f2, 2.0 * PI * f3];
        let z = damping.clamp(0.15, 0.34);
        self.zeta = [z, (z * 1.14).clamp(0.17, 0.38), (z * 1.32).clamp(0.20, 0.44)];
    }

    fn soft_knee(val: f64, threshold: f64, eps: f64) -> f64 {
        let d = val - threshold;
        0.5 * (d + (d * d + eps).sqrt())
    }

    pub fn process(&mut self, p_mem: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let x = (p_mem * drive_gain).clamp(-2.6, 2.6);
        let pos = Self::soft_knee(x, 0.24, 0.016) - Self::soft_knee(0.0, 0.24, 0.016);
        let neg = Self::soft_knee(-x, 0.34, 0.022) - Self::soft_knee(0.0, 0.34, 0.022);
        let nl = pos - 0.52 * neg;
        let snap = (nl - self.prev_nl) * 11.0;
        self.prev_nl = nl;
        let excite = (0.52 * nl + 0.68 * snap).clamp(-2.4, 2.4);

        let jitter_scale = [
            1.0 + 0.028 * shimmer,
            1.0 + 0.036 * shimmer,
            1.0 + 0.044 * shimmer,
        ];

        let mut v_norm_acc = [0.0; 3];

        for _ in 0..2 {
            for i in 0..3 {
                let w = self.omega[i] * jitter_scale[i];
                let v_norm = self.v[i] / w;
                let acc_norm = excite - self.u[i] - 2.0 * self.zeta[i] * v_norm;
                self.v[i] += w * w * acc_norm * self.dt;
                self.u[i] += self.v[i] * self.dt;

                if !self.u[i].is_finite() || !self.v[i].is_finite() {
                    self.clear();
                    return (0.0, 0.0);
                }
                self.u[i] = self.u[i].clamp(-2.4, 2.4);
                self.v[i] = self.v[i].clamp(-w * 6.0, w * 6.0);
                v_norm_acc[i] += self.v[i] / w;
            }
        }

        let v0 = v_norm_acc[0] * 0.5;
        let v1 = v_norm_acc[1] * 0.5;
        let v2 = v_norm_acc[2] * 0.5;
        let out = 0.46 * v0 + 0.38 * v1 + 0.24 * v2;
        (out, v0)
    }
}
