use std::f64::consts::PI;

// 提升 2/3 模态权重（约 4.6 kHz / 6.6 kHz），强化竹笛标志性的清亮膜音
const MODE_GAIN: [f64; 3] = [0.92, 1.18, 0.78];

#[inline]
fn smooth_over(x: f64) -> f64 {
    0.5 * (x + (x * x + 0.0005).sqrt())
}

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
    crinkle_state: u64,
    crinkle_z: f64,
    crinkle_alpha: f64,
    dt: f64,
}

impl DimoMembrane {
    pub fn new(sample_rate_os: f64) -> Self {
        let f1: f64 = 2960.0;
        let f0 = (0.72 * f1).clamp(1750.0, 3000.0);
        Self {
            u0: 0.0,
            w0: 0.0,
            omega0: 2.0 * PI * f0,
            u: [0.0; 3],
            w: [0.0; 3],
            omega: [
                2.0 * PI * f1,
                2.0 * PI * (f1 * 1.54),
                2.0 * PI * (f1 * 2.18),
            ],
            zeta: [0.095, 0.100, 0.115],
            nl_dc_z: 0.0,
            nl_dc_alpha: 1.0 - (-2.0 * PI * 90.0 / (sample_rate_os * 4.0)).exp(),
            tension_env: 0.0,
            env_atk: 1.0 - (-1.0 / (sample_rate_os * 0.007)).exp(),
            env_rel: 1.0 - (-1.0 / (sample_rate_os * 0.020)).exp(),
            jitter_phase: [0.3, 1.9, 4.1],
            jitter_step: [
                2.0 * PI * 3.7 / sample_rate_os,
                2.0 * PI * 6.1 / sample_rate_os,
                2.0 * PI * 9.8 / sample_rate_os,
            ],
            crinkle_state: 0xD1B5_4A32_1927_0581,
            crinkle_z: 0.0,
            crinkle_alpha: 1.0 - (-2.0 * PI * 4200.0 / (sample_rate_os * 4.0)).exp(),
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
        self.crinkle_z = 0.0;
    }

    #[inline]
    fn next_crinkle(&mut self) -> f64 {
        let mut x = self.crinkle_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.crinkle_state = x;
        (x as f64 / u64::MAX as f64) * 2.0 - 1.0
    }

    pub fn set_params(&mut self, freq_hz: f64, damping: f64) {
        let f1 = (freq_hz * 1.12).clamp(2350.0, 4600.0);
        let f0 = (0.72 * f1).clamp(1750.0, 3100.0);
        let f2 = (f1 * 1.56).min(9800.0);
        let f3 = (f1 * 2.24).min(13200.0);
        self.omega0 = 2.0 * PI * f0;
        self.omega = [2.0 * PI * f1, 2.0 * PI * f2, 2.0 * PI * f3];
        // 允许更低阻尼（更高 Q 值），凸显 3-8 kHz 共振峰
        let z = damping.clamp(0.055, 0.22);
        self.zeta = [
            z,
            (z * 1.02).clamp(0.058, 0.23),
            (z * 1.15).clamp(0.065, 0.26),
        ];
    }

    pub fn process(&mut self, p_free: f64, drive_gain: f64, shimmer: f64) -> (f64, f64) {
        let drive = 2.8 * ((p_free * drive_gain) / 2.8).tanh();
        let target_env = drive.abs().min(1.8);
        let env_coeff = if target_env > self.tension_env {
            self.env_atk
        } else {
            self.env_rel
        };
        self.tension_env += env_coeff * (target_env - self.tension_env);

        let bloom = ((self.tension_env - 0.22) / 0.65).clamp(0.0, 1.0);
        let tension_shift = 1.0 + 0.085 * self.tension_env;
        let damp_scale = (1.0 - 0.22 * self.tension_env.min(1.1)).max(0.72);
        let w0_dt = (self.omega0 * tension_shift * self.dt).min(0.35);
        let zeta0 = 0.34;
        let jitter_amp = 0.015 * (0.25 + 0.75 * self.tension_env.min(1.2));
        for i in 0..3 {
            self.jitter_phase[i] = (self.jitter_phase[i] + self.jitter_step[i]) % (2.0 * PI);
        }
        let j0 = self.jitter_phase[0].sin();
        let j1 = self.jitter_phase[1].cos();
        let j2 = self.jitter_phase[2].sin();
        let mod_dt = [
            (self.omega[0] * tension_shift * (1.0 + 0.022 * shimmer + jitter_amp * j0) * self.dt)
                .min(0.55),
            (self.omega[1]
                * tension_shift
                * (1.0 + 0.034 * shimmer + jitter_amp * 1.25 * j1)
                * self.dt)
                .min(0.55),
            (self.omega[2]
                * tension_shift
                * (1.0 + 0.048 * shimmer + jitter_amp * 1.50 * j2)
                * self.dt)
                .min(0.55),
        ];
        let z_eff = [
            self.zeta[0] * damp_scale * (1.0 + 0.08 * j0),
            self.zeta[1] * damp_scale * (1.0 - 0.07 * j1),
            self.zeta[2] * (1.0 + 0.15 * self.tension_env.min(1.1)) * (1.0 + 0.10 * j2),
        ];

        let mut w0_acc = 0.0;
        let mut w_acc = [0.0; 3];
        for _ in 0..4 {
            let u = self.u0;
            // 降低不对称起振/拍击门限（0.12 / 0.17），让 mp-mf 即可激发清晰膜音
            let over_pos = smooth_over(u - 0.12);
            let over_neg = smooth_over(-u - 0.17);
            let snap = 9.80 * over_pos * over_pos - 7.10 * over_neg * over_neg;
            // 仅作用于高频模态激励的绷紧折点项（不扰动主振子稳定性），补充 3.5-8 kHz 脆亮高次谐波
            let snap_kink = 1.45 * over_pos - 0.95 * over_neg;
            // 增强二次非线性项（0.48 * u^2），补充偶次互调高频谐波
            let nl_force_raw = 0.48 * u * u + 1.05 * u * u * u + snap;
            let nl_force = 12.0 * (nl_force_raw / 12.0).tanh();

            let crinkle_in = self.next_crinkle();
            self.crinkle_z += self.crinkle_alpha * (crinkle_in - self.crinkle_z);
            let crinkle_mod =
                0.185 * self.crinkle_z * (0.20 + 0.80 * bloom) * self.tension_env.min(1.15);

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

            let f_nl_raw = (nl_force + snap_kink) * (1.0 + 0.07 * shimmer)
                + (snap.abs() + 0.45 * snap_kink.abs()).min(4.5) * crinkle_mod;
            self.nl_dc_z += self.nl_dc_alpha * (f_nl_raw - self.nl_dc_z);
            let excite = 4.6 * ((0.80 * (f_nl_raw - self.nl_dc_z)) / 4.6).tanh();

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
        // 强化 2/3 模态辐射（4.5-8 kHz）
        let v_rad = 0.42 * v1 + (0.46 + 0.22 * bloom) * v2 + (0.32 + 0.22 * bloom) * v3;
        let v_junction = 0.36 * w0_avg + 0.42 * v1 + 0.22 * v2;
        (v_rad, v_junction)
    }
}
