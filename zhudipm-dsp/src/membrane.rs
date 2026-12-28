use std::f64::consts::PI;

const MODAL_IN: [f64; 3] = [1.0, 0.55, 0.30];

pub struct DimoMembrane {
    u: [f64; 3],
    w: [f64; 3],
    omega: [f64; 3],
    zeta: [f64; 3],
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f0 = 2650.0;
        Self {
            u: [0.0; 3],
            w: [0.0; 3],
            omega: [
                2.0 * PI * f0,
                2.0 * PI * (f0 * 1.593),
                2.0 * PI * (f0 * 2.136),
            ],
            zeta: [0.115, 0.132, 0.155],
            dt: 0.25 / sample_rate_os,
        }
    }

    pub fn clear(&mut self) {
        self.u = [0.0; 3];
        self.w = [0.0; 3];
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f0 = freq_hz.clamp(1900.0, 3900.0);
        let f1 = (f0 * 1.593).min(7600.0);
        let f2 = (f0 * 2.136).min(9800.0);
        self.omega = [2.0 * PI * f0, 2.0 * PI * f1, 2.0 * PI * f2];
        let z = damping.clamp(0.085, 0.24);
        self.zeta = [z, (z * 1.15).clamp(0.095, 0.28), (z * 1.35).clamp(0.11, 0.34)];
    }

    pub fn process(&mut self, p_free: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let drive = (p_free * drive_gain).clamp(-2.0, 2.0);
        let mut w_acc = [0.0; 3];

        for _ in 0..4 {
            let u_tot = self.u[0] + 0.50 * self.u[1] + 0.25 * self.u[2];
            let stiff = ((1.0 + 0.52 * u_tot + 1.45 * u_tot * u_tot) * (1.0 + 0.025 * shimmer))
                .min(6.0);

            for i in 0..3 {
                let w_dt = self.omega[i] * self.dt;
                let acc = drive * MODAL_IN[i] - self.u[i] * stiff;
                self.w[i] = (self.w[i] + w_dt * acc) / (1.0 + 2.0 * self.zeta[i] * w_dt);
                self.u[i] += w_dt * self.w[i];

                if !self.u[i].is_finite() || !self.w[i].is_finite() {
                    self.clear();
                    return (0.0, 0.0);
                }
                self.u[i] = self.u[i].clamp(-2.5, 2.5);
                self.w[i] = self.w[i].clamp(-4.0, 4.0);
                w_acc[i] += self.w[i];
            }
        }

        let v0 = w_acc[0] * 0.25;
        let v1 = w_acc[1] * 0.25;
        let v2 = w_acc[2] * 0.25;
        let v_rad = 0.52 * v0 + 0.38 * v1 + 0.26 * v2;
        let v_junction = 0.65 * v0 + 0.25 * v1 + 0.10 * v2;
        (v_rad, v_junction)
    }
}
