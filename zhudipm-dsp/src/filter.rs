use std::f64::consts::PI;

#[derive(Default, Clone, Copy)]
pub struct OnePole {
    z1: f64,
    alpha: f64,
}

impl OnePole {
    pub fn reset(&mut self, value: f64) {
        self.z1 = value;
    }

    pub fn set_cutoff(&mut self, sample_rate: f64, cutoff_hz: f64) {
        let fc = cutoff_hz.clamp(5.0, sample_rate * 0.45);
        let x = (-2.0 * PI * fc / sample_rate).exp();
        self.alpha = 1.0 - x;
    }

    pub fn phase_delay_samples(&self, sample_rate: f64, freq_hz: f64) -> f64 {
        let a = 1.0 - self.alpha;
        let omega = 2.0 * PI * freq_hz / sample_rate;
        if omega < 1e-9 {
            return a / self.alpha.max(1e-9);
        }
        let phi = (a * omega.sin()).atan2(1.0 - a * omega.cos());
        phi / omega
    }

    pub fn process(&mut self, input: f64) -> f64 {
        self.z1 += self.alpha * (input - self.z1);
        self.z1
    }
}

#[derive(Default, Clone, Copy)]
pub struct OnePoleShelf {
    z1: f64,
    alpha: f64,
    hf_gain: f64,
}

impl OnePoleShelf {
    pub fn reset(&mut self, value: f64) {
        self.z1 = value;
    }

    pub fn set_params(&mut self, sample_rate: f64, cutoff_hz: f64, hf_gain: f64) {
        let fc = cutoff_hz.clamp(20.0, sample_rate * 0.45);
        let x = (-2.0 * PI * fc / sample_rate).exp();
        self.alpha = 1.0 - x;
        self.hf_gain = hf_gain.clamp(0.0, 1.0);
    }

    pub fn phase_delay_samples(&self, sample_rate: f64, freq_hz: f64) -> f64 {
        let a = 1.0 - self.alpha;
        let g = self.hf_gain;
        let omega = 2.0 * PI * freq_hz / sample_rate;
        if omega < 1e-9 {
            return (1.0 - g) * a / self.alpha.max(1e-9);
        }
        let cos_w = omega.cos();
        let sin_w = omega.sin();
        let den_phi = (a * sin_w).atan2(1.0 - a * cos_w);
        let num_phi = (g * a * sin_w).atan2(1.0 - a + g * a * (1.0 - cos_w));
        (den_phi - num_phi) / omega
    }

    pub fn process(&mut self, input: f64) -> f64 {
        self.z1 += self.alpha * (input - self.z1);
        self.hf_gain * input + (1.0 - self.hf_gain) * self.z1
    }
}

#[derive(Default, Clone, Copy)]
pub struct Allpass1 {
    a: f64,
    x1: f64,
    y1: f64,
}

impl Allpass1 {
    pub fn new(a: f64) -> Self {
        Self {
            a: a.clamp(-0.85, 0.85),
            x1: 0.0,
            y1: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    pub fn phase_delay_samples(&self, sample_rate: f64, freq_hz: f64) -> f64 {
        let omega = 2.0 * PI * freq_hz / sample_rate;
        if omega < 1e-9 {
            return (1.0 - self.a) / (1.0 + self.a);
        }
        let phi = (self.a * omega.sin()).atan2(1.0 + self.a * omega.cos());
        1.0 - 2.0 * phi / omega
    }

    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.a * x + self.x1 - self.a * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

#[derive(Default, Clone, Copy)]
pub struct DcBlocker {
    x1: f64,
    y1: f64,
    r: f64,
}

impl DcBlocker {
    pub fn new(sample_rate: f64) -> Self {
        let r = (-2.0 * PI * 18.0 / sample_rate).exp();
        Self { x1: 0.0, y1: 0.0, r }
    }

    pub fn phase_lead_samples(&self, sample_rate: f64, freq_hz: f64) -> f64 {
        let omega = 2.0 * PI * freq_hz / sample_rate;
        if omega < 1e-9 {
            return 0.0;
        }
        let num_phase = 0.5 * (PI - omega);
        let den_phase = (self.r * omega.sin()).atan2(1.0 - self.r * omega.cos());
        (num_phase - den_phase) / omega
    }

    pub fn process(&mut self, x: f64) -> f64 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

#[derive(Default, Clone, Copy)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn set_bandpass(&mut self, sample_rate: f64, freq_hz: f64, q: f64) {
        let f0 = freq_hz.clamp(40.0, sample_rate * 0.45);
        let q = q.max(0.2);
        let omega = 2.0 * PI * f0 / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let cos_w = omega.cos();
        let a0 = 1.0 + alpha;

        self.b0 = alpha / a0;
        self.b1 = 0.0;
        self.b2 = -alpha / a0;
        self.a1 = -2.0 * cos_w / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_lowpass(&mut self, sample_rate: f64, freq_hz: f64, q: f64) {
        let f0 = freq_hz.clamp(40.0, sample_rate * 0.45);
        let q = q.max(0.2);
        let omega = 2.0 * PI * f0 / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let cos_w = omega.cos();
        let a0 = 1.0 + alpha;

        self.b0 = ((1.0 - cos_w) * 0.5) / a0;
        self.b1 = (1.0 - cos_w) / a0;
        self.b2 = ((1.0 - cos_w) * 0.5) / a0;
        self.a1 = -2.0 * cos_w / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_highpass(&mut self, sample_rate: f64, freq_hz: f64, q: f64) {
        let f0 = freq_hz.clamp(40.0, sample_rate * 0.45);
        let q = q.max(0.2);
        let omega = 2.0 * PI * f0 / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let cos_w = omega.cos();
        let a0 = 1.0 + alpha;

        self.b0 = ((1.0 + cos_w) * 0.5) / a0;
        self.b1 = -(1.0 + cos_w) / a0;
        self.b2 = ((1.0 + cos_w) * 0.5) / a0;
        self.a1 = -2.0 * cos_w / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_peaking(&mut self, sample_rate: f64, freq_hz: f64, q: f64, gain_db: f64) {
        let f0 = freq_hz.clamp(40.0, sample_rate * 0.45);
        let q = q.max(0.2);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * f0 / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let cos_w = omega.cos();
        let a0 = 1.0 + alpha / a;

        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos_w) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos_w) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    pub fn set_high_shelf(&mut self, sample_rate: f64, freq_hz: f64, q: f64, gain_db: f64) {
        let f0 = freq_hz.clamp(40.0, sample_rate * 0.45);
        let q = q.max(0.2);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * f0 / sample_rate;
        let cos_w = omega.cos();
        let sin_w = omega.sin();
        let alpha = sin_w / (2.0 * q);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let a0 = (a + 1.0) - (a - 1.0) * cos_w + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) + (a - 1.0) * cos_w + two_sqrt_a_alpha)) / a0;
        self.b1 = (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w)) / a0;
        self.b2 = (a * ((a + 1.0) + (a - 1.0) * cos_w - two_sqrt_a_alpha)) / a0;
        self.a1 = (2.0 * ((a - 1.0) - (a + 1.0) * cos_w)) / a0;
        self.a2 = ((a + 1.0) - (a - 1.0) * cos_w - two_sqrt_a_alpha) / a0;
    }

    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}
