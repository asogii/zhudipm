use crate::delay::DelayLine;
use crate::filter::{Biquad, DcBlocker, OnePole};
use crate::membrane::DimoMembrane;
use std::f64::consts::PI;

#[derive(Clone, Copy)]
pub struct ControlParams {
    pub fingering_hz: f64,
    pub bend_semitones: f64,
    pub breath: f64,
    pub embouchure: f64,
    pub noise_mix: f64,
    pub membrane: f64,
    pub membrane_freq_hz: f64,
}

impl Default for ControlParams {
    fn default() -> Self {
        Self {
            fingering_hz: 587.33,
            bend_semitones: 0.0,
            breath: 0.78,
            embouchure: 0.58,
            noise_mix: 0.075,
            membrane: 0.72,
            membrane_freq_hz: 3100.0,
        }
    }
}

pub struct ZhudiModel {
    os_rate: f64,
    bore_delay: DelayLine,
    jet_delay: DelayLine,
    bore_lp: OnePole,
    bore_dc: DcBlocker,
    breath_smooth: OnePole,
    bend_smooth: OnePole,
    bore_env: OnePole,
    turb_lp: OnePole,
    pitch_initialized: bool,
    tap_a_hz: f64,
    tap_b_hz: f64,
    xfade: f64,
    xfade_step: f64,
    hole_env: f64,
    hole_decay: f64,
    noise_bpf: Biquad,
    air_bpf: Biquad,
    hole_pop_bpf: Biquad,
    body_warm: Biquad,
    body_peak: Biquad,
    mem_hp: Biquad,
    mem_peak: Biquad,
    mem_lp: Biquad,
    out_lp: Biquad,
    out_dc: DcBlocker,
    membrane: DimoMembrane,
    prev_bore: f64,
    prev_breath: f64,
    rng_state: u64,
}

impl ZhudiModel {
    pub fn new(sample_rate: f64) -> Self {
        let os_rate = sample_rate * 2.0;
        let max_delay = (os_rate * 0.05) as usize;

        let mut bore_lp = OnePole::default();
        bore_lp.set_cutoff(os_rate, 6800.0);

        let mut breath_smooth = OnePole::default();
        breath_smooth.set_cutoff(os_rate, 140.0);

        let mut bend_smooth = OnePole::default();
        bend_smooth.set_cutoff(os_rate, 40.0);

        let mut bore_env = OnePole::default();
        bore_env.set_cutoff(os_rate, 45.0);

        let mut turb_lp = OnePole::default();
        turb_lp.set_cutoff(os_rate, 28.0);

        let mut noise_bpf = Biquad::default();
        noise_bpf.set_bandpass(os_rate, 2400.0, 1.35);

        let mut air_bpf = Biquad::default();
        air_bpf.set_bandpass(os_rate, 5400.0, 0.65);

        let mut hole_pop_bpf = Biquad::default();
        hole_pop_bpf.set_bandpass(os_rate, 1350.0, 1.6);

        let mut body_warm = Biquad::default();
        body_warm.set_peaking(os_rate, 880.0, 0.85, 1.5);

        let mut body_peak = Biquad::default();
        body_peak.set_peaking(os_rate, 2750.0, 0.95, 1.8);

        let mut mem_hp = Biquad::default();
        mem_hp.set_highpass(os_rate, 2350.0, 0.707);

        let mut mem_peak = Biquad::default();
        mem_peak.set_peaking(os_rate, 3650.0, 1.1, 3.0);

        let mut mem_lp = Biquad::default();
        mem_lp.set_lowpass(os_rate, 9200.0, 0.707);

        let mut out_lp = Biquad::default();
        out_lp.set_lowpass(os_rate, 12500.0, 0.707);

        Self {
            os_rate,
            bore_delay: DelayLine::new(max_delay),
            jet_delay: DelayLine::new(2048),
            bore_lp,
            bore_dc: DcBlocker::new(os_rate),
            breath_smooth,
            bend_smooth,
            bore_env,
            turb_lp,
            pitch_initialized: false,
            tap_a_hz: 587.33,
            tap_b_hz: 587.33,
            xfade: 1.0,
            xfade_step: 1.0 / (os_rate * 0.0045),
            hole_env: 0.0,
            hole_decay: (-1.0 / (os_rate * 0.0035)).exp(),
            noise_bpf,
            air_bpf,
            hole_pop_bpf,
            body_warm,
            body_peak,
            mem_hp,
            mem_peak,
            mem_lp,
            out_lp,
            out_dc: DcBlocker::new(os_rate),
            membrane: DimoMembrane::new(os_rate),
            prev_bore: 0.0,
            prev_breath: 0.0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_noise(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x as f64 / u64::MAX as f64) * 2.0 - 1.0
    }

    fn bore_delay_for(&self, pitch_hz: f64, jet_ratio: f64) -> f64 {
        let period = self.os_rate / pitch_hz;
        let lp_delay = self.bore_lp.phase_delay_samples(self.os_rate, pitch_hz);
        let dc_lead = self.bore_dc.phase_lead_samples(self.os_rate, pitch_hz);
        let angle = 2.0 * PI * jet_ratio;
        let g_ss = 0.095;
        let jet_lead = (g_ss * angle.sin()).atan2(0.935 - g_ss * angle.cos()) / (2.0 * PI) * period;
        (period - lp_delay + dc_lead + jet_lead).max(4.0)
    }

    fn tick_os(&mut self, ctrl: ControlParams) -> f64 {
        let target_finger = ctrl.fingering_hz.clamp(220.0, 2600.0);
        let target_bend = ctrl.bend_semitones.clamp(-12.0, 12.0);
        if !self.pitch_initialized {
            self.tap_a_hz = target_finger;
            self.tap_b_hz = target_finger;
            self.xfade = 1.0;
            self.bend_smooth.reset(target_bend);
            self.pitch_initialized = true;
        } else if (target_finger - self.tap_a_hz).abs() > 0.5 {
            self.tap_b_hz = self.tap_a_hz;
            self.tap_a_hz = target_finger;
            self.xfade = 0.0;
            self.hole_env = 1.0;
        }

        let bend = self.bend_smooth.process(target_bend);
        let bend_ratio = 2.0_f64.powf(bend / 12.0);
        let pitch_a = (self.tap_a_hz * bend_ratio).clamp(200.0, 3000.0);
        let pitch_b = (self.tap_b_hz * bend_ratio).clamp(200.0, 3000.0);

        let breath = self.breath_smooth.process(ctrl.breath.clamp(0.0, 1.25));
        let emb = ctrl.embouchure.clamp(0.0, 1.0);
        let noise_mix = ctrl.noise_mix.clamp(0.0, 1.0);
        let mem_amt = ctrl.membrane.clamp(0.0, 1.0);

        let breath_slope = ((breath - self.prev_breath) * self.os_rate * 0.014).clamp(0.0, 1.6);
        self.prev_breath = breath;

        let white = self.next_noise();
        let turb = self.turb_lp.process(white);
        let breath_eff = (breath * (1.0 + 1.15 * turb)).clamp(0.0, 1.3);

        let cutoff = (2400.0 + 3.0 * pitch_a + 1200.0 * breath_eff).clamp(2800.0, 8600.0);
        self.bore_lp.set_cutoff(self.os_rate, cutoff);

        let jet_ratio = (0.405 - 0.014 * emb - 0.012 * breath_eff - 0.042 * breath_slope + 0.22 * turb)
            .clamp(0.32, 0.43);
        let delay_a = self.bore_delay_for(pitch_a, jet_ratio);
        let jet_a = ((self.os_rate / pitch_a) * jet_ratio).clamp(2.0, 1024.0);

        let (bore_out, jet_delayed) = if self.xfade < 1.0 {
            let w_a = 0.5 - 0.5 * (PI * self.xfade).cos();
            let w_b = 1.0 - w_a;
            let delay_b = self.bore_delay_for(pitch_b, jet_ratio);
            let jet_b = ((self.os_rate / pitch_b) * jet_ratio).clamp(2.0, 1024.0);
            let bo = w_a * self.bore_delay.read_frac(delay_a) + w_b * self.bore_delay.read_frac(delay_b);
            let jd = w_a * self.jet_delay.read_frac(jet_a) + w_b * self.jet_delay.read_frac(jet_b);
            self.xfade = (self.xfade + self.xfade_step).min(1.0);
            (bo, jd)
        } else {
            (
                self.bore_delay.read_frac(delay_a),
                self.jet_delay.read_frac(jet_a),
            )
        };

        let bore_filtered = self.bore_dc.process(self.bore_lp.process(bore_out));
        let env = self.bore_env.process(bore_out.abs());

        self.noise_bpf
            .set_bandpass(self.os_rate, (pitch_a * 2.0).clamp(1100.0, 3400.0), 1.5);
        let chiff_boost = 0.14 + 0.86 / (1.0 + 4.5 * env) + 1.45 * breath_slope;
        let breath_noise = self.noise_bpf.process(white) * noise_mix * breath_eff * chiff_boost;
        let air_noise = self.air_bpf.process(white) * noise_mix * breath_eff * (0.42 + 0.58 * chiff_boost);

        let hole_click = self.hole_pop_bpf.process(white * self.hole_env * self.hole_env) * (0.25 + 0.75 * breath_eff);

        self.jet_delay.push(bore_filtered + 0.25 * breath_noise);

        let jet_offset = 0.26 + 0.08 * emb;
        let jet_k = 1.35 + 0.25 * emb;
        let jet_gain = 0.145 + 0.045 * emb;
        let zero_bias = (-jet_offset).tanh();
        let jet_drive = -jet_gain * breath_eff * ((jet_k * jet_delayed - jet_offset).tanh() - zero_bias);

        self.membrane.set_params(
            ctrl.membrane_freq_hz,
            0.095 + 0.04 * (1.0 - mem_amt),
            1.2 + 3.4 * mem_amt,
        );
        let pitch_scale = (760.0 / pitch_a).powf(0.30).clamp(0.74, 1.15);
        let mem_drive = (bore_out * pitch_scale + 0.07 * breath_noise) * (0.42 + 0.68 * mem_amt) * (0.35 + 0.72 * breath_eff);
        let mem_acc = self.membrane.process(mem_drive, turb);
        let mem_shaped = self.mem_lp.process(self.mem_peak.process(self.mem_hp.process(mem_acc)));
        let mem_rad = 0.45 * (mem_shaped / 0.45).tanh();

        let r_bore = 0.935 - 0.038 * self.hole_env;
        self.hole_env *= self.hole_decay;

        let bore_in = r_bore * bore_filtered
            + jet_drive
            + 0.35 * breath_noise
            + 0.016 * hole_click
            - 0.012 * mem_amt * mem_rad;

        if bore_in.is_finite() {
            self.bore_delay.push(bore_in.clamp(-3.5, 3.5));
        } else {
            self.bore_delay.clear();
            self.jet_delay.clear();
            self.membrane.clear();
        }

        let bore_rad = bore_out - 0.62 * self.prev_bore;
        self.prev_bore = bore_out;

        let shaped_bore = self.body_peak.process(self.body_warm.process(bore_rad));
        let mix = shaped_bore * 1.48 + mem_rad * (0.46 * mem_amt) + breath_noise * 0.12 + air_noise * 0.13 + hole_click * 0.016;
        let filtered = self.out_lp.process(self.out_dc.process(mix));
        (filtered * 0.88).tanh()
    }

    pub fn tick(&mut self, ctrl: ControlParams) -> f32 {
        let s0 = self.tick_os(ctrl);
        let s1 = self.tick_os(ctrl);
        let out = 0.5 * (s0 + s1);
        if out.is_finite() {
            out as f32
        } else {
            0.0
        }
    }
}
