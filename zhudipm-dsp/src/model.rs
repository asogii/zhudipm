use crate::delay::DelayLine;
use crate::filter::{Allpass1, Biquad, DcBlocker, OnePole, OnePoleShelf};
use crate::membrane::DimoMembrane;
use std::f64::consts::PI;

#[inline]
fn jade_limit(x: f64) -> f64 {
    const THRESH: f64 = 0.62;
    let ax = x.abs();
    if ax <= THRESH {
        x
    } else {
        let head = 0.98 - THRESH;
        x.signum() * (THRESH + head * ((ax - THRESH) / head).tanh())
    }
}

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
    mouth_rad_delay: DelayLine,
    hole_rad_delay: DelayLine,
    rad_mouth: f64,
    rad_hole_near: f64,
    rad_hole_far: f64,
    wall_shelf: OnePoleShelf,
    hole_lp: OnePole,
    disp_ap: Allpass1,
    emb_lp: OnePole,
    mouth_rad_lp: OnePole,
    hole_rad_lp: OnePole,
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
    hole_is_up: bool,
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
    onset_seed_bpf: Biquad,
    sub_bore_bpf: Biquad,
    body_warm: Biquad,
    body_dip: Biquad,
    body_air: Biquad,
    mem_hp: Biquad,
    mem_deharsh: Biquad,
    mem_lp: Biquad,
    out_lp: Biquad,
    out_dc: DcBlocker,
    membrane: DimoMembrane,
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
        let max_rad = (os_rate * 0.002).max(64.0) as usize;

        let mut wall_shelf = OnePoleShelf::default();
        wall_shelf.set_params(os_rate, 1350.0, 0.968);

        let mut hole_lp = OnePole::default();
        hole_lp.set_cutoff(os_rate, 6200.0);

        let mut emb_lp = OnePole::default();
        emb_lp.set_cutoff(os_rate, 9600.0);

        let mut mouth_rad_lp = OnePole::default();
        mouth_rad_lp.set_cutoff(os_rate, 3600.0);

        let mut hole_rad_lp = OnePole::default();
        hole_rad_lp.set_cutoff(os_rate, 4200.0);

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
        noise_bpf.set_bandpass(os_rate, 2350.0, 0.85);

        let mut air_bpf = Biquad::default();
        air_bpf.set_bandpass(os_rate, 5200.0, 0.95);

        let mut hole_pop_bpf = Biquad::default();
        hole_pop_bpf.set_bandpass(os_rate, 1050.0, 1.50);

        let mut tongue_bpf = Biquad::default();
        tongue_bpf.set_bandpass(os_rate, 1100.0, 2.2);

        let mut onset_seed_bpf = Biquad::default();
        onset_seed_bpf.set_bandpass(os_rate, 587.33, 2.0);

        let mut sub_bore_bpf = Biquad::default();
        sub_bore_bpf.set_bandpass(os_rate, 440.0, 4.5);

        let mut body_warm = Biquad::default();
        body_warm.set_peaking(os_rate, 660.0, 0.85, 1.3);

        let mut body_dip = Biquad::default();
        body_dip.set_peaking(os_rate, 1550.0, 0.88, -2.2);

        let mut body_air = Biquad::default();
        body_air.set_peaking(os_rate, 5400.0, 0.75, 0.3);

        let mut mem_hp = Biquad::default();
        mem_hp.set_highpass(os_rate, 1850.0, 0.70);

        let mut mem_deharsh = Biquad::default();
        mem_deharsh.set_peaking(os_rate, 3700.0, 1.15, -1.9);

        let mut mem_lp = Biquad::default();
        mem_lp.set_lowpass(os_rate, 9400.0, 0.60);

        let mut out_lp = Biquad::default();
        out_lp.set_lowpass(os_rate, 13200.0, 0.62);

        Self {
            os_rate,
            d1_phys: 0.000248 * os_rate,
            fwd1: DelayLine::new(max_d1),
            bwd1: DelayLine::new(max_d1),
            fwd2: DelayLine::new(max_d2),
            bwd2: DelayLine::new(max_d2),
            jet_delay: DelayLine::new(2048),
            mouth_rad_delay: DelayLine::new(max_rad),
            hole_rad_delay: DelayLine::new(max_rad),
            rad_mouth: 0.00012 * os_rate,
            rad_hole_near: 0.00011 * os_rate,
            rad_hole_far: 0.00016 * os_rate,
            wall_shelf,
            hole_lp,
            disp_ap: Allpass1::new(-0.56),
            emb_lp,
            mouth_rad_lp,
            hole_rad_lp,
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
            hole_is_up: true,
            hole_env: 0.0,
            hole_decay: (-1.0 / (os_rate * 0.0045)).exp(),
            chiff_env: 0.0,
            chiff_decay: (-1.0 / (os_rate * 0.011)).exp(),
            tongue_env: 0.0,
            tongue_decay: (-1.0 / (os_rate * 0.0085)).exp(),
            noise_bpf,
            air_bpf,
            hole_pop_bpf,
            tongue_bpf,
            onset_seed_bpf,
            sub_bore_bpf,
            body_warm,
            body_dip,
            body_air,
            mem_hp,
            mem_deharsh,
            mem_lp,
            out_lp,
            out_dc: DcBlocker::new(os_rate),
            membrane: DimoMembrane::new(os_rate),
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
        self.mouth_rad_delay.clear();
        self.hole_rad_delay.clear();
        self.membrane.clear();
        self.wall_shelf.reset(0.0);
        self.hole_lp.reset(0.0);
        self.disp_ap.reset();
        self.emb_lp.reset(0.0);
        self.mouth_rad_lp.reset(0.0);
        self.hole_rad_lp.reset(0.0);
        self.breath_smooth.reset(0.0);
        self.bend_smooth.reset(0.0);
        self.bore_env.reset(0.0);
        self.turb_lp.reset(0.0);
        self.shimmer_lp.reset(0.0);
        self.pitch_initialized = false;
        self.glide_pos = 1.0;
        self.hole_is_up = true;
        self.hole_env = 0.0;
        self.chiff_env = 0.0;
        self.tongue_env = 0.0;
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
        let wall_delay = self.wall_shelf.phase_delay_samples(self.os_rate, pitch_hz);
        let hole_lp_delay = self.hole_lp.phase_delay_samples(self.os_rate, pitch_hz);
        let disp_delay = self.disp_ap.phase_delay_samples(self.os_rate, pitch_hz);
        let emb_lp_delay = self.emb_lp.phase_delay_samples(self.os_rate, pitch_hz);
        let dc_lead = self.bore_dc.phase_lead_samples(self.os_rate, pitch_hz);
        let angle = 2.0 * PI * jet_ratio;
        let r_base = 0.905;
        let neg_cos = (-angle.cos()).max(0.25);
        let g_ss = ((1.0 - r_base * 0.990) / neg_cos).clamp(0.05, 0.38);
        let jet_lead = (g_ss * angle.sin()).atan2(r_base - g_ss * angle.cos()) / (2.0 * PI) * period;
        (period - wall_delay - hole_lp_delay - disp_delay - emb_lp_delay + dc_lead + jet_lead)
            .max(12.0)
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
                let is_up = new_lp > self.start_log_pitch;
                self.hole_is_up = is_up;
                let dur_sec = 0.0055 + 0.0045 * (semitones / 12.0).min(1.0);
                self.glide_step = 1.0 / (self.os_rate * dur_sec);
                let leap_weight = (0.48 + 0.52 * (semitones / 7.0).min(1.0)).clamp(0.48, 1.0);
                if is_up {
                    let pop_hz = (1280.0 + 0.65 * target_finger).clamp(1450.0, 2600.0);
                    self.hole_pop_bpf.set_bandpass(self.os_rate, pop_hz, 1.85);
                    self.hole_env = 0.80 * leap_weight;
                    self.chiff_env = 0.58 * leap_weight;
                } else {
                    let pop_hz = (520.0 + 0.42 * target_finger).clamp(640.0, 1250.0);
                    self.hole_pop_bpf.set_bandpass(self.os_rate, pop_hz, 1.55);
                    self.hole_env = 0.88 * leap_weight;
                    self.chiff_env = 0.42 * leap_weight;
                }
            }
        }

        let mut half_hole_damp = 0.0;
        let mut slide_leak = 0.0;
        if self.glide_pos < 1.0 {
            self.glide_pos = (self.glide_pos + self.glide_step).min(1.0);
            let u = self.glide_pos;
            let uw = if self.is_slide { u.powf(1.25) } else { u };
            let ease = uw * uw * (3.0 - 2.0 * uw);
            self.current_log_pitch =
                self.start_log_pitch + (self.target_log_pitch - self.start_log_pitch) * ease;
            let arch = (PI * u).sin();
            if self.is_slide {
                half_hole_damp = 0.042 * arch;
                slide_leak = 0.48 * arch;
            } else {
                half_hole_damp = 0.030 * arch;
                slide_leak = 0.22 * arch;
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
        let breath_pitch_semi = 0.08 * (breath_eff.max(0.48) - 0.78);
        let pitch = 2.0_f64
            .powf(self.current_log_pitch + (bend + breath_pitch_semi) / 12.0)
            .clamp(200.0, 2800.0);

        let reg = (pitch / 587.33).log2().clamp(0.0, 1.5);
        let hi_reg = ((reg - 0.35) / 0.75).clamp(0.0, 1.0);
        let emb_eff = (emb + 0.06 * reg - 0.04 * hi_reg).clamp(0.0, 1.0);
        let mem_bloom = ((breath_eff - 0.62) / 0.46).clamp(0.0, 1.0);
        let update_ctrl = self.ctrl_div == 0;
        self.ctrl_div = (self.ctrl_div + 1) & 15;
        if update_ctrl {
            let lp_damp = (1.0 - 0.28 * self.hole_env - 4.2 * half_hole_damp).max(0.42);
            let hi_smooth = 1.0 - 0.26 * hi_reg;
            let hole_cutoff = ((1650.0 + 1.75 * pitch + 1150.0 * breath_eff.powf(1.15))
                * lp_damp
                * hi_smooth)
                .clamp(1600.0, 5200.0);
            let emb_cutoff = (6200.0 + 0.8 * pitch - 1200.0 * hi_reg).clamp(4800.0, 9600.0);
            self.wall_shelf.set_params(
                self.os_rate,
                1350.0 + 320.0 * reg,
                (0.968 - 0.010 * reg - 0.025 * self.hole_env).clamp(0.91, 0.975),
            );
            self.hole_lp.set_cutoff(self.os_rate, hole_cutoff);
            self.emb_lp.set_cutoff(self.os_rate, emb_cutoff);
            self.noise_bpf.set_bandpass(
                self.os_rate,
                (1900.0 + 0.75 * pitch + 300.0 * breath_eff).clamp(2000.0, 3800.0),
                0.85,
            );
            self.tongue_bpf.set_bandpass(
                self.os_rate,
                (pitch * 1.85).clamp(1100.0, 3400.0),
                2.2,
            );
            self.onset_seed_bpf.set_bandpass(
                self.os_rate,
                pitch.clamp(240.0, 2600.0),
                2.0,
            );
            self.body_warm.set_peaking(
                self.os_rate,
                660.0 + 340.0 * reg,
                0.80,
                1.35 + 0.35 * hi_reg,
            );
            self.body_dip.set_peaking(
                self.os_rate,
                1550.0 + 260.0 * reg,
                0.88,
                -2.1 - 0.4 * hi_reg,
            );
            self.body_air.set_peaking(
                self.os_rate,
                5400.0 + 250.0 * reg,
                0.75,
                0.3 - 1.5 * hi_reg,
            );
            self.sub_bore_bpf
                .set_bandpass(self.os_rate, (0.5 * pitch).clamp(240.0, 1200.0), 4.5);
            let mem_hp_hz = (pitch * 2.25).clamp(1750.0, 2950.0);
            self.mem_hp.set_highpass(self.os_rate, mem_hp_hz, 0.70);
            self.mem_deharsh.set_peaking(
                self.os_rate,
                3700.0 + 300.0 * reg,
                1.15,
                -1.9 - 1.9 * hi_reg - 0.3 * mem_bloom,
            );
            self.mem_lp.set_lowpass(
                self.os_rate,
                (9200.0 + 1300.0 * mem_bloom - 1500.0 * hi_reg).clamp(7400.0, 10800.0),
                0.60,
            );
            self.membrane.set_params(
                ctrl.membrane_freq_hz + 40.0 + 120.0 * reg,
                0.128 + 0.072 * (1.0 - mem_amt) + 0.032 * hi_reg,
            );
        }

        let jet_ratio_ss = (0.422 - 0.014 * emb_eff - 0.010 * reg - 0.016 * breath_eff)
            .clamp(0.380, 0.450);
        let jet_ratio = (jet_ratio_ss
            - 0.024 * breath_slope
            - 0.034 * self.tongue_env
            + 0.08 * turb)
            .clamp(0.335, 0.455);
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

        let onset_need = (1.0 - (env / 0.24).clamp(0.0, 1.0)).powi(2);
        let jet_offset = (0.26 + 0.08 * emb_eff + 0.05 * (breath_eff - 0.65).clamp(-0.25, 0.45)
            - 0.13 * hi_reg)
            .clamp(0.11, 0.38);
        let tongue_hit = self.tongue_env;
        let startup_boost = tongue_hit * onset_need;
        let jet_k = 1.66
            + 0.20 * emb_eff
            + 0.18 * (breath_eff - 0.60).max(0.0)
            + 0.25 * tongue_hit
            + 0.40 * startup_boost
            - 0.34 * hi_reg;
        let jet_gain = (0.195 + 0.055 * emb_eff)
            * (1.0 - 0.04 * hi_reg)
            * (1.0 + 0.30 * tongue_hit + 0.65 * startup_boost);
        let zero_bias = (-jet_offset).tanh();
        let jet_arg = jet_k * jet_delayed - jet_offset;
        let jet_tanh = jet_arg.tanh();
        let jet_onset = ((breath_eff - 0.01) / 0.06).clamp(0.0, 1.0);
        let jet_gate = jet_onset * jet_onset * (3.0 - 2.0 * jet_onset);
        let jet_breath = breath_eff.powf(0.78) * jet_gate;
        let jet_drive = -jet_gain * jet_breath * (jet_tanh - zero_bias);

        let edge_cross = 1.0 - jet_tanh * jet_tanh;
        let pre_air = (breath_eff / 0.32).clamp(0.0, 1.0)
            * (1.0 - (env / 0.18).clamp(0.0, 1.0)).powi(2);
        let tail_air =
            (breath_eff / 0.10).clamp(0.0, 1.0) * (1.0 - (breath_eff / 0.44).clamp(0.0, 1.0));
        let chiff_boost = 0.28
            + 0.65 / (1.0 + 3.6 * env)
            + 0.75 * breath_slope
            + 0.70 * self.chiff_env
            + slide_leak
            + 0.30 * pre_air
            + 1.25 * tail_air;
        self.chiff_env *= self.chiff_decay;
        let edge_turb = self.noise_bpf.process(white)
            * noise_mix
            * breath_eff
            * (0.40 + 0.85 * edge_cross)
            * chiff_boost;
        let air_noise = self.air_bpf.process(shimmer_raw)
            * noise_mix
            * (breath_eff.powf(1.25) * (0.42 + 0.55 * chiff_boost)
                + 0.34 * tail_air
                + 0.15 * pre_air * breath_eff);
        let sub_exc = (white
            * (0.18 * breath_eff + 0.55 * tongue_hit + 0.40 * self.chiff_env + 0.85 * breath_slope)
            + 0.18 * edge_turb)
            * (0.30 + 0.70 * hi_reg)
            * breath_eff;
        let sub_chiff = self.sub_bore_bpf.process(sub_exc);
        let tongue_noise = self.tongue_bpf.process(white)
            * (0.06 + 0.65 * noise_mix)
            * tongue_hit
            * 1.45;
        let onset_seed = self.onset_seed_bpf.process(white)
            * onset_need
            * (0.95 * tongue_hit + 0.55 * breath_slope)
            * breath_eff.sqrt();
        self.tongue_env *= self.tongue_decay;

        let hole_click = self
            .hole_pop_bpf
            .process(white * self.hole_env * self.hole_env)
            * (0.30 + 0.70 * breath_eff);

        self.jet_delay.push(emb_filtered + 0.46 * edge_turb + 0.55 * tongue_noise);

        let p_free = fwd1_out + bwd2_out;
        let reg_taper = (1.0 - 0.12 * reg - 0.12 * hi_reg).clamp(0.70, 1.0);
        let breath_dyn = ((breath_eff - 0.21).max(0.0) / 0.79).powf(1.62);
        let drive_gain = reg_taper * (0.34 + 0.78 * mem_amt) * (0.06 + 1.40 * breath_dyn);
        let shimmer_norm = (shimmer * 6.0).clamp(-1.0, 1.0);
        let (mem_raw, mem_vel) =
            self.membrane
                .process(p_free + 0.025 * edge_turb, drive_gain, shimmer_norm);
        let mem_shaped = self
            .mem_lp
            .process(self.mem_deharsh.process(self.mem_hp.process(mem_raw)));
        let mem_ceil = 1.04 + 0.38 * mem_bloom;
        let mem_rad = mem_ceil * (mem_shaped / mem_ceil).tanh();

        let mem_scatter = 0.30 * ((0.068 * mem_amt * mem_vel) / 0.30).tanh();
        let fwd2_in = (fwd1_out - mem_scatter).clamp(-3.5, 3.5);
        let bwd1_in = (bwd2_out - mem_scatter).clamp(-3.5, 3.5);

        let wall_out = self.wall_shelf.process(fwd2_out);
        let hole_lp_out = self.hole_lp.process(wall_out);
        let hole_disp = self.disp_ap.process(hole_lp_out);
        let hole_r_drop = if self.hole_is_up { 0.095 } else { 0.125 };
        let r_hole = (0.964 - hole_r_drop * self.hole_env - half_hole_damp).max(0.68);
        let bwd2_in = (-r_hole * hole_disp).clamp(-3.5, 3.5);
        self.hole_env *= self.hole_decay;

        let r_emb = 0.964;
        let hole_tap_bore = if self.hole_is_up { 0.012 } else { 0.018 };
        let fwd1_in = r_emb * emb_filtered
            + jet_drive
            + 1.10 * edge_turb
            + 1.05 * tongue_noise * (0.35 + 0.65 * onset_need)
            + 0.95 * onset_seed
            + hole_tap_bore * hole_click;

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
            self.mouth_rad_delay.clear();
            self.hole_rad_delay.clear();
            self.membrane.clear();
        }

        let mouth_rad = emb_return - 0.54 * self.mouth_rad_lp.process(emb_return);
        let hole_rad = -(fwd2_out - 0.58 * self.hole_rad_lp.process(fwd2_out));
        self.mouth_rad_delay.push(mouth_rad);
        self.hole_rad_delay.push(hole_rad);
        let mouth_del = self.mouth_rad_delay.read_frac(self.rad_mouth);
        let hole_near = self.hole_rad_delay.read_frac(self.rad_hole_near);
        let hole_far = self.hole_rad_delay.read_frac(self.rad_hole_far);
        let hole_blend = (reg / 1.1).clamp(0.0, 1.0);
        let hole_del = hole_far + (hole_near - hole_far) * hole_blend;
        let bore_rad = 0.74 * mouth_del + (0.34 + 0.02 * reg) * hole_del + 0.05 * sub_chiff;

        let shaped_bore = self
            .body_air
            .process(self.body_dip.process(self.body_warm.process(bore_rad)));
        let bore_gain = 0.92 - 0.18 * hi_reg;
        let mem_dyn_mix = 0.88 + 0.22 * mem_bloom;
        let mem_mix_gain =
            (0.50 - 0.08 * reg - 0.10 * hi_reg).clamp(0.26, 0.50) * mem_amt * mem_dyn_mix;
        let hole_tap_mix = if self.hole_is_up { 0.011 } else { 0.013 };
        let mix = shaped_bore * bore_gain
            + mem_rad * mem_mix_gain
            + edge_turb * 0.13
            + air_noise * 0.11
            + tongue_noise * 0.05
            + hole_click * hole_tap_mix;
        let limited = jade_limit(self.out_dc.process(mix) * 0.92);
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
