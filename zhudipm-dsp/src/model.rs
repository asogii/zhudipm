use crate::delay::DelayLine;
use crate::filter::{Allpass1, Biquad, DcBlocker, OnePole};
use crate::membrane::DimoMembrane;
use std::f64::consts::PI;

#[derive(Clone, Copy)]
pub struct ControlParams {
    pub fingering_hz: f64,
    pub glide_ms: f64,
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
            glide_ms: 0.0,
            bend_semitones: 0.0,
            breath: 0.78,
            embouchure: 0.58,
            noise_mix: 0.11,
            membrane: 0.76,
            membrane_freq_hz: 2650.0,
        }
    }
}

pub struct ZhudiModel {
    os_rate: f64,
    d1_phys: f64,
    fwd1: DelayLine,
    bwd1: DelayLine,
    fwd2: DelayLine,
    bwd2: DelayLine,
    jet_delay: DelayLine,
    hole_lp: OnePole,
    disp_ap: Allpass1,
    emb_lp: OnePole,
    bore_dc: DcBlocker,
    breath_smooth: OnePole,
    bend_smooth: OnePole,
    bore_env: OnePole,
    turb_lp: OnePole,
    shimmer_lp: OnePole,
    pitch_initialized: bool,
    last_target_hz: f64,
    start_log_pitch: f64,
    target_log_pitch: f64,
    current_log_pitch: f64,
    glide_pos: f64,
    glide_step: f64,
    is_slide: bool,
    hole_env: f64,
    hole_decay: f64,
    chiff_env: f64,
    chiff_decay: f64,
    tongue_env: f64,
    tongue_decay: f64,
    noise_bpf: Biquad,
    air_bpf: Biquad,
    hole_pop_bpf: Biquad,
    tongue_bpf: Biquad,
    body_warm: Biquad,
    body_dip: Biquad,
    body_air: Biquad,
    mem_hp: Biquad,
    mem_lp: Biquad,
    out_lp: Biquad,
    out_dc: DcBlocker,
    membrane: DimoMembrane,
    prev_emb: f64,
    prev_breath: f64,
    rng_state: u64,
    decim_buf: [f64; 11],
    ctrl_div: u8,
}

impl ZhudiModel {
    pub fn new(sample_rate: f64) -> Self {
        let os_rate = sample_rate * 2.0;
        let max_d1 = (os_rate * 0.005).max(64.0) as usize;
        let max_d2 = (os_rate * 0.015).max(256.0) as usize;

        let mut hole_lp = OnePole::default();
        hole_lp.set_cutoff(os_rate, 6200.0);

        let mut emb_lp = OnePole::default();
        emb_lp.set_cutoff(os_rate, 9600.0);

        let mut breath_smooth = OnePole::default();
        breath_smooth.set_cutoff(os_rate, 220.0);

        let mut bend_smooth = OnePole::default();
        bend_smooth.set_cutoff(os_rate, 130.0);

        let mut bore_env = OnePole::default();
        bore_env.set_cutoff(os_rate, 48.0);

        let mut turb_lp = OnePole::default();
        turb_lp.set_cutoff(os_rate, 20.0);

        let mut shimmer_lp = OnePole::default();
        shimmer_lp.set_cutoff(os_rate, 110.0);

        let mut noise_bpf = Biquad::default();
        noise_bpf.set_bandpass(os_rate, 2900.0, 0.48);

        let mut air_bpf = Biquad::default();
        air_bpf.set_bandpass(os_rate, 4400.0, 0.50);

        let mut hole_pop_bpf = Biquad::default();
        hole_pop_bpf.set_bandpass(os_rate, 960.0, 1.35);

        let mut tongue_bpf = Biquad::default();
        tongue_bpf.set_bandpass(os_rate, 1850.0, 0.62);

        let mut body_warm = Biquad::default();
        body_warm.set_peaking(os_rate, 760.0, 0.85, 1.2);

        let mut body_dip = Biquad::default();
        body_dip.set_peaking(os_rate, 1450.0, 0.90, -2.6);

        let mut body_air = Biquad::default();
        body_air.set_peaking(os_rate, 4000.0, 0.62, 2.4);

        let mut mem_hp = Biquad::default();
        mem_hp.set_highpass(os_rate, 1250.0, 0.65);

        let mut mem_lp = Biquad::default();
        mem_lp.set_lowpass(os_rate, 11500.0, 0.707);

        let mut out_lp = Biquad::default();
        out_lp.set_lowpass(os_rate, 15500.0, 0.707);

        Self {
            os_rate,
            d1_phys: 0.000248 * os_rate,
            fwd1: DelayLine::new(max_d1),
            bwd1: DelayLine::new(max_d1),
            fwd2: DelayLine::new(max_d2),
            bwd2: DelayLine::new(max_d2),
            jet_delay: DelayLine::new(2048),
            hole_lp,
            disp_ap: Allpass1::new(-0.56),
            emb_lp,
            bore_dc: DcBlocker::new(os_rate),
            breath_smooth,
            bend_smooth,
            bore_env,
            turb_lp,
            shimmer_lp,
            pitch_initialized: false,
            last_target_hz: 587.33,
            start_log_pitch: 587.33_f64.log2(),
            target_log_pitch: 587.33_f64.log2(),
            current_log_pitch: 587.33_f64.log2(),
            glide_pos: 1.0,
            glide_step: 0.0,
            is_slide: false,
            hole_env: 0.0,
            hole_decay: (-1.0 / (os_rate * 0.0028)).exp(),
            chiff_env: 0.0,
            chiff_decay: (-1.0 / (os_rate * 0.011)).exp(),
            tongue_env: 0.0,
            tongue_decay: (-1.0 / (os_rate * 0.010)).exp(),
            noise_bpf,
            air_bpf,
            hole_pop_bpf,
            tongue_bpf,
            body_warm,
            body_dip,
            body_air,
            mem_hp,
            mem_lp,
            out_lp,
            out_dc: DcBlocker::new(os_rate),
            membrane: DimoMembrane::new(os_rate),
            prev_emb: 0.0,
            prev_breath: 0.0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
            decim_buf: [0.0; 11],
            ctrl_div: 0,
        }
    }

    pub fn reset(&mut self) {
        self.fwd1.clear();
        self.bwd1.clear();
        self.fwd2.clear();
        self.bwd2.clear();
        self.jet_delay.clear();
        self.membrane.clear();
        self.hole_lp.reset(0.0);
        self.disp_ap.reset();
        self.emb_lp.reset(0.0);
        self.breath_smooth.reset(0.0);
        self.bend_smooth.reset(0.0);
        self.bore_env.reset(0.0);
        self.turb_lp.reset(0.0);
        self.shimmer_lp.reset(0.0);
        self.pitch_initialized = false;
        self.glide_pos = 1.0;
        self.hole_env = 0.0;
        self.chiff_env = 0.0;
        self.tongue_env = 0.0;
        self.prev_emb = 0.0;
        self.prev_breath = 0.0;
        self.decim_buf.fill(0.0);
        self.ctrl_div = 0;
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
        let hole_lp_delay = self.hole_lp.phase_delay_samples(self.os_rate, pitch_hz);
        let disp_delay = self.disp_ap.phase_delay_samples(self.os_rate, pitch_hz);
        let emb_lp_delay = self.emb_lp.phase_delay_samples(self.os_rate, pitch_hz);
        let dc_lead = self.bore_dc.phase_lead_samples(self.os_rate, pitch_hz);
        let angle = 2.0 * PI * jet_ratio;
        let r_base = 0.912;
        let neg_cos = (-angle.cos()).max(0.25);
        let g_ss = ((1.0 - r_base * 0.990) / neg_cos).clamp(0.05, 0.38);
        let jet_lead = (g_ss * angle.sin()).atan2(r_base - g_ss * angle.cos()) / (2.0 * PI) * period;
        (period - hole_lp_delay - disp_delay - emb_lp_delay + dc_lead + jet_lead).max(12.0)
    }

    fn split_bore_delay(&self, total_delay: f64) -> (f64, f64) {
        let half = 0.5 * total_delay;
        let d1 = self.d1_phys.min(half - 3.0).max(2.5);
        let d2 = (half - d1).max(2.5);
        (d1, d2)
    }

    fn tick_os(&mut self, ctrl: ControlParams) -> f64 {
        let target_finger = ctrl.fingering_hz.clamp(220.0, 2600.0);
        let target_bend = ctrl.bend_semitones.clamp(-12.0, 12.0);
        if !self.pitch_initialized {
            let lp = target_finger.log2();
            self.last_target_hz = target_finger;
            self.start_log_pitch = lp;
            self.target_log_pitch = lp;
            self.current_log_pitch = lp;
            self.glide_pos = 1.0;
            self.is_slide = false;
            self.bend_smooth.reset(target_bend);
            self.pitch_initialized = true;
        } else if (target_finger - self.last_target_hz).abs() > 0.5 {
            let new_lp = target_finger.log2();
            let semitones = ((new_lp - self.current_log_pitch) * 12.0).abs();
            self.last_target_hz = target_finger;
            self.start_log_pitch = self.current_log_pitch;
            self.target_log_pitch = new_lp;
            if self.prev_breath < 0.05 {
                self.is_slide = false;
                self.glide_pos = 1.0;
                self.current_log_pitch = new_lp;
            } else if ctrl.glide_ms > 5.0 {
                self.is_slide = true;
                self.glide_pos = 0.0;
                let dur_sec = (ctrl.glide_ms * 0.001).clamp(0.006, 0.6);
                self.glide_step = 1.0 / (self.os_rate * dur_sec);
            } else {
                self.is_slide = false;
                self.glide_pos = 0.0;
                let dur_sec = 0.0015 + 0.0009 * (semitones / 12.0).min(1.0);
                self.glide_step = 1.0 / (self.os_rate * dur_sec);
                let leap_weight = (0.48 + 0.52 * (semitones / 7.0).min(1.0)).clamp(0.48, 1.0);
                self.hole_env = leap_weight;
                self.chiff_env = 0.68 * leap_weight;
            }
        }

        let mut half_hole_damp = 0.0;
        let mut slide_leak = 0.0;
        if self.glide_pos < 1.0 {
            self.glide_pos = (self.glide_pos + self.glide_step).min(1.0);
            let u = self.glide_pos;
            let uw = if self.is_slide { u.powf(0.84) } else { u };
            let ease = uw * uw * (3.0 - 2.0 * uw);
            self.current_log_pitch =
                self.start_log_pitch + (self.target_log_pitch - self.start_log_pitch) * ease;
            let arch = (PI * u).sin();
            if self.is_slide {
                half_hole_damp = 0.030 * arch;
                slide_leak = 0.36 * arch;
            } else {
                half_hole_damp = 0.048 * arch;
                slide_leak = 0.28 * arch;
            }
        } else {
            self.current_log_pitch = self.target_log_pitch;
        }

        let breath = self.breath_smooth.process(ctrl.breath.clamp(0.0, 1.25));
        let emb = ctrl.embouchure.clamp(0.0, 1.0);
        let noise_mix = ctrl.noise_mix.clamp(0.0, 1.0);
        let mem_amt = ctrl.membrane.clamp(0.0, 1.0);

        let breath_slope = ((breath - self.prev_breath) * self.os_rate * 0.015).clamp(0.0, 1.6);
        self.prev_breath = breath;
        let tongue_trig = (breath_slope - 0.16).clamp(0.0, 1.15);
        if tongue_trig > self.tongue_env {
            self.tongue_env = tongue_trig;
        }

        let white = self.next_noise();
        let turb = self.turb_lp.process(white);
        let shimmer_raw = self.next_noise();
        let shimmer = self.shimmer_lp.process(shimmer_raw);
        let breath_eff = (breath * (1.0 + 0.95 * turb)).clamp(0.0, 1.28);

        let bend = self.bend_smooth.process(target_bend);
        let breath_pitch_semi = 0.16 * (breath_eff - 0.78);
        let pitch = 2.0_f64
            .powf(self.current_log_pitch + (bend + breath_pitch_semi) / 12.0)
            .clamp(200.0, 2800.0);

        let reg = (pitch / 587.33).log2().clamp(0.0, 1.5);
        let emb_eff = (emb + 0.08 * reg).clamp(0.0, 1.0);
        let update_ctrl = self.ctrl_div == 0;
        self.ctrl_div = (self.ctrl_div + 1) & 15;
        if update_ctrl {
            let lp_damp = (1.0 - 0.28 * self.hole_env - 4.2 * half_hole_damp).max(0.42);
            let hole_cutoff = ((2400.0 + 2.4 * pitch + 2400.0 * breath_eff.powf(1.30)) * lp_damp)
                .clamp(2100.0, 10400.0);
            let emb_cutoff = (7600.0 + 1.6 * pitch).clamp(7400.0, 14800.0);
            self.hole_lp.set_cutoff(self.os_rate, hole_cutoff);
            self.emb_lp.set_cutoff(self.os_rate, emb_cutoff);
            self.noise_bpf.set_bandpass(
                self.os_rate,
                (2500.0 + 700.0 * reg + 450.0 * breath_eff).clamp(2100.0, 4600.0),
                0.48,
            );
            self.membrane.set_params(
                ctrl.membrane_freq_hz + 40.0 + 100.0 * reg,
                0.105 + 0.075 * (1.0 - mem_amt),
            );
        }

        let jet_ratio_ss = (0.422 - 0.014 * emb_eff - 0.010 * reg - 0.016 * breath_eff)
            .clamp(0.380, 0.450);
        let jet_ratio = (jet_ratio_ss
            - 0.048 * breath_slope
            - 0.068 * self.tongue_env
            + 0.08 * turb)
            .clamp(0.285, 0.455);
        let total_delay = self.bore_delay_for(pitch, jet_ratio_ss);
        let (d1, d2) = self.split_bore_delay(total_delay);
        let jet_delay_samples = ((self.os_rate / pitch) * jet_ratio).clamp(2.0, 1024.0);

        let fwd1_out = self.fwd1.read_frac(d1);
        let bwd1_out = self.bwd1.read_frac(d1);
        let fwd2_out = self.fwd2.read_frac(d2);
        let bwd2_out = self.bwd2.read_frac(d2);
        let jet_delayed = self.jet_delay.read_frac(jet_delay_samples);

        let emb_return = -bwd1_out;
        let emb_filtered = self.bore_dc.process(self.emb_lp.process(emb_return));
        let env = self.bore_env.process(emb_return.abs());

        let jet_offset =
            0.34 + 0.11 * emb_eff + 0.08 * (breath_eff - 0.65).clamp(-0.25, 0.45);
        let jet_k = 2.00
            + 0.30 * emb_eff
            + 0.24 * (breath_eff - 0.60).max(0.0)
            + 0.06 * reg;
        let jet_gain = 0.165 + 0.055 * emb_eff;
        let zero_bias = (-jet_offset).tanh();
        let jet_arg = jet_k * jet_delayed - jet_offset;
        let jet_tanh = jet_arg.tanh();
        let jet_drive = -jet_gain * breath_eff * (jet_tanh - zero_bias);

        let edge_cross = 1.0 - jet_tanh * jet_tanh;
        let tail_air =
            (breath_eff / 0.14).clamp(0.0, 1.0) * (1.0 - (breath_eff / 0.56).clamp(0.0, 1.0));
        let chiff_boost = 0.24
            + 0.72 / (1.0 + 3.6 * env)
            + 1.55 * breath_slope
            + 0.75 * self.chiff_env
            + slide_leak
            + 1.15 * tail_air;
        self.chiff_env *= self.chiff_decay;
        let edge_turb = self.noise_bpf.process(white)
            * noise_mix
            * breath_eff
            * (0.40 + 0.85 * edge_cross)
            * chiff_boost;
        let air_noise = self.air_bpf.process(shimmer_raw)
            * noise_mix
            * (breath_eff * (0.28 + 0.62 * chiff_boost) + 0.22 * tail_air);
        let tongue_noise = self.tongue_bpf.process(white) * noise_mix * self.tongue_env * 0.85;
        self.tongue_env *= self.tongue_decay;

        let hole_click = self
            .hole_pop_bpf
            .process(white * self.hole_env * self.hole_env)
            * (0.25 + 0.75 * breath_eff);

        self.jet_delay.push(emb_filtered + 0.46 * edge_turb + 0.24 * tongue_noise);

        let p_free = fwd1_out + bwd2_out;
        let reg_taper = (1.0 - 0.12 * reg).clamp(0.82, 1.0);
        let breath_dyn = breath_eff.powf(1.45);
        let drive_gain = reg_taper * (0.38 + 0.62 * mem_amt) * (0.14 + 0.96 * breath_dyn);
        let shimmer_norm = (shimmer * 6.0).clamp(-1.0, 1.0);
        let (mem_raw, mem_vel) =
            self.membrane
                .process(p_free + 0.025 * edge_turb, drive_gain, shimmer_norm);
        let mem_shaped = self.mem_lp.process(self.mem_hp.process(mem_raw));
        let mem_rad = 1.25 * (mem_shaped / 1.25).tanh();

        let mem_scatter = 0.35 * ((0.085 * mem_amt * mem_vel) / 0.35).tanh();
        let fwd2_in = (fwd1_out - mem_scatter).clamp(-3.5, 3.5);
        let bwd1_in = (bwd2_out - mem_scatter).clamp(-3.5, 3.5);

        let hole_lp_out = self.hole_lp.process(fwd2_out);
        let hole_disp = self.disp_ap.process(hole_lp_out);
        let r_hole = (0.954 - 0.185 * self.hole_env - half_hole_damp).max(0.68);
        let bwd2_in = (-r_hole * hole_disp).clamp(-3.5, 3.5);
        self.hole_env *= self.hole_decay;

        let r_emb = 0.956;
        let fwd1_in = r_emb * emb_filtered
            + jet_drive
            + 0.96 * edge_turb
            + 0.72 * tongue_noise
            + 0.012 * hole_click;

        if fwd1_in.is_finite() && fwd2_in.is_finite() && bwd1_in.is_finite() && bwd2_in.is_finite()
        {
            self.fwd1.push(fwd1_in.clamp(-3.5, 3.5));
            self.bwd1.push(bwd1_in);
            self.fwd2.push(fwd2_in);
            self.bwd2.push(bwd2_in);
        } else {
            self.fwd1.clear();
            self.bwd1.clear();
            self.fwd2.clear();
            self.bwd2.clear();
            self.jet_delay.clear();
            self.membrane.clear();
        }

        let mouth_rad = emb_return - 0.72 * self.prev_emb;
        self.prev_emb = emb_return;
        let hole_rad = -(fwd2_out - 0.76 * hole_lp_out);
        let bore_rad = 0.74 * mouth_rad + (0.34 + 0.06 * reg) * hole_rad;

        let shaped_bore = self
            .body_air
            .process(self.body_dip.process(self.body_warm.process(bore_rad)));
        let mem_mix_gain = (0.78 - 0.10 * reg).clamp(0.62, 0.78) * mem_amt;
        let mix = shaped_bore * 1.24
            + mem_rad * mem_mix_gain
            + edge_turb * 0.028
            + air_noise * 0.036
            + tongue_noise * 0.042
            + hole_click * 0.009;
        let limited = (self.out_dc.process(mix) * 0.78).tanh();
        self.out_lp.process(limited)
    }

    pub fn tick(&mut self, ctrl: ControlParams) -> f32 {
        let s0 = self.tick_os(ctrl);
        let s1 = self.tick_os(ctrl);
        for i in (2..11).rev() {
            self.decim_buf[i] = self.decim_buf[i - 2];
        }
        self.decim_buf[1] = s0;
        self.decim_buf[0] = s1;
        let out = 0.5 * self.decim_buf[5]
            + 0.299_140_9 * (self.decim_buf[4] + self.decim_buf[6])
            - 0.053_436_3 * (self.decim_buf[2] + self.decim_buf[8])
            + 0.004_295_4 * (self.decim_buf[0] + self.decim_buf[10]);
        if out.is_finite() {
            out as f32
        } else {
            0.0
        }
    }
}
