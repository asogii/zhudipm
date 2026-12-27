use std::f64::consts::PI;

pub struct DimoMembrane {
    u: [f64; 3],
    v: [f64; 3],
    omega: [f64; 3],
    zeta: [f64; 3],
    prev_nl: f64,
    tension_env: f64,
    env_atk: f64,
    env_rel: f64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1 = 2750.0;
        Self {
            u: [0.0; 3],
            v: [0.0; 3],
            omega: [
                2.0 * PI * f1,
                2.0 * PI * (f1 * 1.593),
                2.0 * PI * (f1 * 2.136),
            ],
            zeta: [0.16, 0.19, 0.23],
            prev_nl: 0.0,
            tension_env: 0.0,
            env_atk: 1.0 - (-1.0 / (sample_rate_os * 0.003)).exp(),
            env_rel: 1.0 - (-1.0 / (sample_rate_os * 0.018)).exp(),
            dt: 0.5 / sample_rate_os,
        }
    }

    pub fn clear(&mut self) {
        self.u = [0.0; 3];
        self.v = [0.0; 3];
        self.prev_nl = 0.0;
        self.tension_env = 0.0;
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f1 = freq_hz.clamp(2100.0, 3900.0);
        let f2 = (f1 * 1.593).min(7200.0);
        let f3 = (f1 * 2.136).min(9200.0);
        self.omega = [2.0 * PI * f1, 2.0 * PI * f2, 2.0 * PI * f3];
        let z = damping.clamp(0.13, 0.30);
        self.zeta = [z, (z * 1.12).clamp(0.14, 0.35), (z * 1.28).clamp(0.16, 0.42)];
    }

    fn soft_knee(val: f64, threshold: f64, eps: f64) -> f64 {
        let d = val - threshold;
        0.5 * (d + (d * d + eps).sqrt())
    }

    pub fn process(&mut self, p_mem: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let x = (p_mem * drive_gain).clamp(-2.6, 2.6);
        let target_env = x.abs().min(1.4);
        let coeff = if target_env > self.tension_env {
            self.env_atk
        } else {
            self.env_rel
        };
        self.tension_env += coeff * (target_env - self.tension_env);

        let pos = Self::soft_knee(x, 0.25, 0.0032) - Self::soft_knee(0.0, 0.25, 0.0032);
        let neg = Self::soft_knee(-x, 0.36, 0.006) - Self::soft_knee(0.0, 0.36, 0.006);
        let nl = pos - 0.42 * neg + 0.22 * pos * pos;
        let snap = (nl - self.prev_nl) * 15.0;
        self.prev_nl = nl;
        let paper_grain = nl.abs() * shimmer * 0.27;
        let excite = (0.44 * nl + 0.78 * snap + paper_grain).clamp(-2.9, 2.9);

        let tension_shift = 1.0 + 0.125 * self.tension_env;
        let damp_scale = 1.0 - 0.24 * self.tension_env.min(1.0);
        let jitter_scale = [
            tension_shift * (1.0 + 0.036 * shimmer),
            tension_shift * (1.0 + 0.046 * shimmer),
            tension_shift * (1.0 + 0.056 * shimmer),
        ];

        let mut v_norm_acc = [0.0; 3];

        for _ in 0..2 {
            for i in 0..3 {
                let w = self.omega[i] * jitter_scale[i];
                let z = (self.zeta[i] * damp_scale).max(0.095);
                let v_norm = self.v[i] / w;
                let acc_norm = excite - self.u[i] - 2.0 * z * v_norm;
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
        let out = 0.38 * v0 + 0.45 * v1 + 0.34 * v2;
        (out, v0)
    }
}
