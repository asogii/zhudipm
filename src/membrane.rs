use std::f64::consts::PI;

pub struct DimoMembrane {
    u1: f64,
    v1: f64,
    u2: f64,
    v2: f64,
    omega1: f64,
    omega2: f64,
    zeta1: f64,
    zeta2: f64,
    alpha: f64,
    beta: f64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1 = 3150.0;
        Self {
            u1: 0.0,
            v1: 0.0,
            u2: 0.0,
            v2: 0.0,
            omega1: 2.0 * PI * f1,
            omega2: 2.0 * PI * (f1 * 1.54),
            zeta1: 0.14,
            zeta2: 0.18,
            alpha: 4.0,
            beta: 1.5,
            dt: 0.25 / sample_rate_os,
        }
    }

    pub fn clear(&mut self) {
        self.u1 = 0.0;
        self.v1 = 0.0;
        self.u2 = 0.0;
        self.v2 = 0.0;
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64, nonlinearity: f64) {
        let f1 = freq_hz.clamp(2100.0, 4600.0);
        self.omega1 = 2.0 * PI * f1;
        self.omega2 = 2.0 * PI * (f1 * 1.52);
        self.zeta1 = damping.clamp(0.07, 0.32);
        self.zeta2 = (self.zeta1 * 1.15).clamp(0.08, 0.38);
        self.alpha = nonlinearity.clamp(0.3, 5.5);
        self.beta = 0.42 * self.alpha;
    }

    pub fn process(&mut self, raw_drive: f64, jitter: f64) -> f64 {
        let drive = 1.50 * (raw_drive / 1.50).tanh();
        let w1 = self.omega1 * (1.0 + 0.03 * jitter);
        let w2 = self.omega2 * (1.0 + 0.035 * jitter);
        let w1_2 = w1 * w1;
        let w2_2 = w2 * w2;
        let two_z1 = 2.0 * self.zeta1;
        let two_z2 = 2.0 * self.zeta2;
        let mut acc_sum = 0.0;

        for _ in 0..4 {
            let u = self.u1;
            let excess = (u.abs() - 0.15).max(0.0);
            let e2 = excess * excess;
            let taut = e2 / (e2 + 0.08);
            let asym = if u > 0.0 { self.beta * excess * taut } else { 0.0 };
            let nl_force = u.signum() * self.alpha * excess * taut + asym;
            let restoring1 = u + nl_force;

            let acc1_norm = drive - restoring1 - two_z1 * (self.v1 / w1);
            self.v1 += w1_2 * acc1_norm * self.dt;
            self.u1 += self.v1 * self.dt;

            let drive2 = 0.95 * nl_force;
            let acc2_norm = drive2 - self.u2 - two_z2 * (self.v2 / w2);
            self.v2 += w2_2 * acc2_norm * self.dt;
            self.u2 += self.v2 * self.dt;

            if !self.u1.is_finite() || !self.v1.is_finite() || !self.u2.is_finite() || !self.v2.is_finite() {
                self.clear();
                return 0.0;
            }
            self.u1 = self.u1.clamp(-1.8, 1.8);
            self.v1 = self.v1.clamp(-self.omega1 * 6.0, self.omega1 * 6.0);
            self.u2 = self.u2.clamp(-1.8, 1.8);
            self.v2 = self.v2.clamp(-self.omega2 * 6.0, self.omega2 * 6.0);

            acc_sum += 0.58 * acc1_norm + 0.52 * acc2_norm;
        }

        acc_sum * 0.25
    }
}
