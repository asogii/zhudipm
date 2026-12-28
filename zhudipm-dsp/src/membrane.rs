use std::f64::consts::PI;

const MODE_GAIN: [f64; 3] = [1.0, 0.85, 0.62];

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
    jitter_phase: [f64; 3],
    jitter_step: [f64; 3],
    grain_state: u64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1: f64 = 2650.0;
        let f0 = (0.62 * f1).clamp(1350.0, 2300.0);
        Self {
            u0: 0.0,
            w0: 0.0,
            omega0: 2.0 * PI * f0,
            u: [0.0; 3],
            w: [0.0; 3],
            omega: [
                2.0 * PI * f1,
                2.0 * PI * (f1 * 1.58),
                2.0 * PI * (f1 * 2.30),
            ],
            zeta: [0.12, 0.138, 0.162],
            nl_dc_z: 0.0,
            nl_dc_alpha: 1.0 - (-2.0 * PI * 90.0 / (sample_rate_os * 4.0)).exp(),
            tension_env: 0.0,
            env_atk: 1.0 - (-1.0 / (sample_rate_os * 0.004)).exp(),
            env_rel: 1.0 - (-1.0 / (sample_rate_os * 0.022)).exp(),
            jitter_phase: [0.3, 1.9, 4.1],
            jitter_step: [
                2.0 * PI * 3.7 / sample_rate_os,
                2.0 * PI * 6.1 / sample_rate_os,
                2.0 * PI * 9.8 / sample_rate_os,
            ],
            grain_state: 0xD1B5_4A32_1927_0581,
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

    #[inline]
    fn next_grain(&mut self) -> f64 {
        let mut x = self.grain_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.grain_state = x;
        (x as f64 / u64::MAX as f64) * 2.0 - 1.0
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f1 = freq_hz.clamp(2000.0, 3900.0);
        let f0 = (0.62 * f1).clamp(1350.0, 2300.0);
        let f2 = (f1 * 1.58).min(8800.0);
        let f3 = (f1 * 2.30).min(11500.0);
        self.omega0 = 2.0 * PI * f0;
        self.omega = [2.0 * PI * f1, 2.0 * PI * f2, 2.0 * PI * f3];
        let z = damping.clamp(0.09, 0.22);
        self.zeta = [z, (z * 1.15).clamp(0.11, 0.26), (z * 1.35).clamp(0.13, 0.30)];
    }

    pub fn process(&mut self, p_free: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let drive = (p_free * drive_gain).clamp(-2.2, 2.2);
        let target_env = drive.abs().min(1.5);
        let env_coeff = if target_env > self.tension_env {
            self.env_atk
        } else {
            self.env_rel
        };
        self.tension_env += env_coeff * (target_env - self.tension_env);

        let tension_shift = 1.0 + 0.085 * self.tension_env;
        let damp_scale = (1.0 - 0.14 * self.tension_env.min(1.0)).max(0.82);
        let w0_dt = self.omega0 * tension_shift * self.dt;
        let zeta0 = 0.36;
        let jitter_amp = 0.014 * (0.25 + 0.75 * self.tension_env.min(1.2));
        for i in 0..3 {
            self.jitter_phase[i] = (self.jitter_phase[i] + self.jitter_step[i]) % (2.0 * PI);
        }
        let j0 = self.jitter_phase[0].sin();
        let j1 = self.jitter_phase[1].cos();
        let j2 = self.jitter_phase[2].sin();
        let mod_dt = [
            self.omega[0] * tension_shift * (1.0 + 0.022 * shimmer + jitter_amp * j0) * self.dt,
            self.omega[1] * tension_shift * (1.0 + 0.034 * shimmer + jitter_amp * 1.25 * j1) * self.dt,
            self.omega[2] * tension_shift * (1.0 + 0.048 * shimmer + jitter_amp * 1.50 * j2) * self.dt,
        ];
        let z_eff = [
            self.zeta[0] * damp_scale * (1.0 + 0.08 * j0),
            self.zeta[1] * damp_scale * (1.0 - 0.07 * j1),
            self.zeta[2] * damp_scale * (1.0 + 0.10 * j2),
        ];

        let mut w0_acc = 0.0;
        let mut w_acc = [0.0; 3];
        for _ in 0..4 {
            let u = self.u0;
            let over_pos = (u - 0.22).max(0.0);
            let over_neg = (-u - 0.30).max(0.0);
            let nl_force = (0.55 * u * u
                + 1.80 * u * u * u
                + 7.50 * over_pos * over_pos
                - 5.20 * over_neg * over_neg)
                .clamp(-14.0, 14.0);

            let acc0 = drive - (u + nl_force);
            self.w0 = (self.w0 + w0_dt * acc0) / (1.0 + 2.0 * zeta0 * w0_dt);
            self.u0 += w0_dt * self.w0;
            if !self.u0.is_finite() || !self.w0.is_finite() {
                self.clear();
                return (0.0, 0.0);
            }
            self.u0 = self.u0.clamp(-2.5, 2.5);
            self.w0 = self.w0.clamp(-6.0, 6.0);
            w0_acc += self.w0;

            let grain = self.next_grain() * 0.06 * self.tension_env.min(1.3);
            let f_nl_raw = nl_force + 0.11 * nl_force.abs() * shimmer + grain * nl_force.abs().min(4.0);
            self.nl_dc_z += self.nl_dc_alpha * (f_nl_raw - self.nl_dc_z);
            let excite = (0.48 * (f_nl_raw - self.nl_dc_z)).clamp(-2.4, 2.4);

            for i in 0..3 {
                let w_dt = mod_dt[i];
                let acc = excite * MODE_GAIN[i] - self.u[i];
                self.w[i] = (self.w[i] + w_dt * acc) / (1.0 + 2.0 * z_eff[i] * w_dt);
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

        let w0_avg = w0_acc * 0.25;
        let v1 = w_acc[0] * 0.25;
        let v2 = w_acc[1] * 0.25;
        let v3 = w_acc[2] * 0.25;
        let v_rad = 0.42 * v1 + 0.40 * v2 + 0.32 * v3;
        let v_junction = 0.42 * w0_avg + 0.38 * v1 + 0.20 * v2;
        (v_rad, v_junction)
    }
}
