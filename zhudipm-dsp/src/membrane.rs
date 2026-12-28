use std::f64::consts::PI;

const MODE_GAIN: [f64; 3] = [1.0, 0.72, 0.45];

pub struct DimoMembrane {
    u0: f64,
    w0: f64,
    omega0: f64,
    u: [f64; 3],
    w: [f64; 3],
    omega: [f64; 3],
    zeta: [f64; 3],
    nl_dc_z: f64,
    nl_dc_alpha: f64,
    tension_env: f64,
    env_atk: f64,
    env_rel: f64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1: f64 = 2650.0;
        let f0 = (0.40 * f1).clamp(900.0, 1300.0);
        Self {
            u0: 0.0,
            w0: 0.0,
            omega0: 2.0 * PI * f0,
            u: [0.0; 3],
            w: [0.0; 3],
            omega: [
                2.0 * PI * f1,
                2.0 * PI * (f1 * 1.48),
                2.0 * PI * (f1 * 2.02),
            ],
            zeta: [0.16, 0.182, 0.211],
            nl_dc_z: 0.0,
            nl_dc_alpha: 1.0 - (-2.0 * PI * 90.0 / sample_rate_os).exp(),
            tension_env: 0.0,
            env_atk: 1.0 - (-1.0 / (sample_rate_os * 0.004)).exp(),
            env_rel: 1.0 - (-1.0 / (sample_rate_os * 0.020)).exp(),
            dt: 0.25 / sample_rate_os,
        }
    }

    pub fn clear(&mut self) {
        self.u0 = 0.0;
        self.w0 = 0.0;
        self.u = [0.0; 3];
        self.w = [0.0; 3];
        self.nl_dc_z = 0.0;
        self.tension_env = 0.0;
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f1 = freq_hz.clamp(2000.0, 3900.0);
        let f0 = (0.40 * f1).clamp(900.0, 1300.0);
        let f2 = (f1 * 1.48).min(8000.0);
        let f3 = (f1 * 2.02).min(10400.0);
        self.omega0 = 2.0 * PI * f0;
        self.omega = [2.0 * PI * f1, 2.0 * PI * f2, 2.0 * PI * f3];
        let z = damping.clamp(0.14, 0.26);
        self.zeta = [z, (z * 1.14).clamp(0.16, 0.30), (z * 1.32).clamp(0.18, 0.35)];
    }

    pub fn process(&mut self, p_free: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let drive = (p_free * drive_gain).clamp(-1.8, 1.8);
        let target_env = drive.abs().min(1.2);
        let env_coeff = if target_env > self.tension_env {
            self.env_atk
        } else {
            self.env_rel
        };
        self.tension_env += env_coeff * (target_env - self.tension_env);

        let w0_dt = self.omega0 * self.dt;
        let zeta0 = 0.78;
        let mut w0_acc = 0.0;
        let mut u0_acc = 0.0;
        for _ in 0..4 {
            let acc0 = drive - self.u0 * (1.0 + 0.25 * self.u0 * self.u0);
            self.w0 = (self.w0 + w0_dt * acc0) / (1.0 + 2.0 * zeta0 * w0_dt);
            self.u0 += w0_dt * self.w0;
            if !self.u0.is_finite() || !self.w0.is_finite() {
                self.clear();
                return (0.0, 0.0);
            }
            self.u0 = self.u0.clamp(-4.0, 4.0);
            self.w0 = self.w0.clamp(-6.0, 6.0);
            w0_acc += self.w0;
            u0_acc += self.u0;
        }
        let u0_avg = u0_acc * 0.25;
        let w0_avg = w0_acc * 0.25;

        let u_lim = 1.15 * (u0_avg / 1.15).tanh();
        let k: f64 = 1.85;
        let b: f64 = 0.48;
        let b_tanh = b.tanh();
        let slope = k * (1.0 - b_tanh * b_tanh);
        let nl_smooth = (k * u_lim + b).tanh() - b_tanh - slope * u_lim;
        let f_nl_raw = -0.82 * nl_smooth + 0.04 * u_lim * u_lim * shimmer;
        self.nl_dc_z += self.nl_dc_alpha * (f_nl_raw - self.nl_dc_z);
        let excite = (f_nl_raw - self.nl_dc_z).clamp(-1.5, 1.5);

        let tension_shift = 1.0 + 0.065 * self.tension_env;
        let damp_scale = (1.0 - 0.12 * self.tension_env.min(1.0)).max(0.84);
        let mod_scale = [
            tension_shift * (1.0 + 0.018 * shimmer),
            tension_shift * (1.0 + 0.025 * shimmer),
            tension_shift * (1.0 + 0.032 * shimmer),
        ];

        let mut w_acc = [0.0; 3];
        for _ in 0..4 {
            for i in 0..3 {
                let w_dt = self.omega[i] * mod_scale[i] * self.dt;
                let z = self.zeta[i] * damp_scale;
                let acc = excite * MODE_GAIN[i] - self.u[i];
                self.w[i] = (self.w[i] + w_dt * acc) / (1.0 + 2.0 * z * w_dt);
                self.u[i] += w_dt * self.w[i];

                if !self.u[i].is_finite() || !self.w[i].is_finite() {
                    self.clear();
                    return (0.0, 0.0);
                }
                self.u[i] = self.u[i].clamp(-6.0, 6.0);
                self.w[i] = self.w[i].clamp(-8.0, 8.0);
                w_acc[i] += self.w[i];
            }
        }

        let v1 = w_acc[0] * 0.25;
        let v2 = w_acc[1] * 0.25;
        let v3 = w_acc[2] * 0.25;
        let v_rad = 0.46 * v1 + 0.38 * v2 + 0.24 * v3;
        let v_junction = 0.35 * w0_avg + 0.45 * v1 + 0.20 * v2;
        (v_rad, v_junction)
    }
}
