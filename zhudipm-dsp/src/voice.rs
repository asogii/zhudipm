use crate::model::{ControlParams, ZhudiModel};
use crate::room::NearFieldRoom;
use std::f64::consts::PI;

#[derive(Clone, Copy)]
pub struct VoiceParams {
    pub embouchure: f64,
    pub noise_mix: f64,
    pub membrane: f64,
    pub membrane_freq_hz: f64,
    pub glide_ms: f64,
    pub vib_rate_hz: f64,
    pub vib_depth: f64,
    pub bend_range: f64,
    pub room_wet: f64,
    pub output_gain: f64,
}

impl Default for VoiceParams {
    fn default() -> Self {
        Self {
            embouchure: 0.58,
            noise_mix: 0.11,
            membrane: 0.76,
            membrane_freq_hz: 2650.0,
            glide_ms: 0.0,
            vib_rate_hz: 5.5,
            vib_depth: 0.11,
            bend_range: 2.0,
            room_wet: 0.32,
            output_gain: 1.0,
        }
    }
}

pub struct ZhudiVoice {
    dt: f64,
    model: ZhudiModel,
    room: NearFieldRoom,
    held_notes: [u8; 16],
    held_len: usize,
    current_note: u8,
    fingering_hz: f64,
    active_glide_ms: f64,
    velocity: f64,
    is_tongued: bool,
    note_age: f64,
    phrase_age: f64,
    release_env: f64,
    release_age: f64,
    pitch_bend: f64,
    poly_tuning: f64,
    mod_wheel: f64,
    cc_breath: f64,
    cc_breath_active: bool,
    cc_expression: f64,
    cc_expr_active: bool,
    rpn_msb: u8,
    rpn_lsb: u8,
    rpn_bend_semi: f64,
    rpn_bend_active: bool,
    vib_phase: f64,
    rate_lp1: f64,
    rate_lp2: f64,
    depth_lp1: f64,
    depth_lp2: f64,
    rate_a: f64,
    rate_g: f64,
    depth_a: f64,
    depth_g: f64,
    rng_state: u64,
    micro_phase: f64,
    note_seed: u32,
    vib_delay_sec: f64,
    vib_rate_bias: f64,
}

impl ZhudiVoice {
    fn lp2_coeffs(sample_rate: f64, cutoff_hz: f64) -> (f64, f64) {
        let a = 1.0 - (-2.0 * PI * cutoff_hz / sample_rate).exp();
        let p = 1.0 - a;
        // 均匀白噪 [-1, 1]（方差 1/3）经两级一阶低通级联（-12 dB/oct）的稳态单位方差增益
        let g = (3.0 * a * (2.0 - a).powi(3) / (1.0 + p * p)).sqrt();
        (a, g)
    }

    #[inline]
    fn next_rand(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x as f64 / u64::MAX as f64) * 2.0 - 1.0
    }

    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(8000.0);
        let (rate_a, rate_g) = Self::lp2_coeffs(sr, 0.55);
        let (depth_a, depth_g) = Self::lp2_coeffs(sr, 0.45);
        Self {
            dt: 1.0 / sr,
            model: ZhudiModel::new(sr),
            room: NearFieldRoom::new(sr),
            held_notes: [0; 16],
            held_len: 0,
            current_note: 74,
            fingering_hz: 587.33,
            active_glide_ms: 0.0,
            velocity: 0.8,
            is_tongued: false,
            note_age: 0.0,
            phrase_age: 0.0,
            release_env: 0.0,
            release_age: 1.0,
            pitch_bend: 0.0,
            poly_tuning: 0.0,
            mod_wheel: 0.0,
            cc_breath: 1.0,
            cc_breath_active: false,
            cc_expression: 1.0,
            cc_expr_active: false,
            rpn_msb: 127,
            rpn_lsb: 127,
            rpn_bend_semi: 2.0,
            rpn_bend_active: false,
            vib_phase: 0.0,
            rate_lp1: 0.0,
            rate_lp2: 0.0,
            depth_lp1: 0.0,
            depth_lp2: 0.0,
            rate_a,
            rate_g,
            depth_a,
            depth_g,
            rng_state: 0xA3C5_9AC3_7B4E_1F29,
            micro_phase: 0.4,
            note_seed: 0x51A7_C3E1,
            vib_delay_sec: 0.20,
            vib_rate_bias: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.model.reset();
        self.room.reset();
        self.held_len = 0;
        self.is_tongued = false;
        self.note_age = 0.0;
        self.phrase_age = 0.0;
        self.release_env = 0.0;
        self.release_age = 1.0;
        self.pitch_bend = 0.0;
        self.poly_tuning = 0.0;
        self.mod_wheel = 0.0;
        self.cc_breath = 1.0;
        self.cc_breath_active = false;
        self.cc_expression = 1.0;
        self.cc_expr_active = false;
        self.rpn_msb = 127;
        self.rpn_lsb = 127;
        self.rpn_bend_semi = 2.0;
        self.rpn_bend_active = false;
        self.active_glide_ms = 0.0;
        self.vib_phase = 0.0;
        self.rate_lp1 = 0.0;
        self.rate_lp2 = 0.0;
        self.depth_lp1 = 0.0;
        self.depth_lp2 = 0.0;
        self.micro_phase = 0.4;
        self.vib_delay_sec = 0.20;
        self.vib_rate_bias = 1.0;
    }

    fn midi_to_hz(note: u8) -> f64 {
        440.0 * 2.0_f64.powf((note as f64 - 69.0) / 12.0)
    }

    fn push_note(&mut self, note: u8) {
        self.remove_note(note);
        if self.held_len == self.held_notes.len() {
            for i in 1..self.held_notes.len() {
                self.held_notes[i - 1] = self.held_notes[i];
            }
            self.held_len -= 1;
        }
        self.held_notes[self.held_len] = note;
        self.held_len += 1;
    }

    fn remove_note(&mut self, note: u8) {
        if let Some(pos) = self.held_notes[..self.held_len].iter().position(|&n| n == note) {
            for i in pos + 1..self.held_len {
                self.held_notes[i - 1] = self.held_notes[i];
            }
            self.held_len -= 1;
        }
    }

    pub fn note_on(&mut self, note: u8, velocity: f32, glide_ms: f64) {
        let was_empty = self.held_len == 0;
        let is_legato_reentry = was_empty
            && note != self.current_note
            && self.release_age < 0.038
            && self.release_env > 0.80;
        self.push_note(note);
        self.current_note = note;
        self.fingering_hz = Self::midi_to_hz(note);
        self.velocity = (velocity as f64).clamp(0.05, 1.0);
        self.note_age = 0.0;
        self.release_env = 1.0;
        self.release_age = 0.0;
        self.poly_tuning = 0.0;
        if was_empty && !is_legato_reentry {
            self.is_tongued = true;
            self.phrase_age = 0.0;
            self.active_glide_ms = 0.0;
        } else {
            self.is_tongued = false;
            self.active_glide_ms = glide_ms;
        }
        self.note_seed = self
            .note_seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223)
            ^ (note as u32);
        let u1 = ((self.note_seed >> 8) & 0xFFFF) as f64 / 65535.0;
        let u2 = ((self.note_seed >> 16) & 0xFFFF) as f64 / 65535.0;
        let pitch_norm = ((note as f64 - 72.0) / 24.0).clamp(-0.5, 1.0);
        self.vib_delay_sec =
            (0.17 + 0.11 * u1 - 0.03 * self.velocity + 0.03 * pitch_norm).clamp(0.12, 0.33);
        self.vib_rate_bias = (0.92 + 0.16 * u2 + 0.04 * pitch_norm).clamp(0.89, 1.14);
    }

    pub fn note_off(&mut self, note: u8, glide_ms: f64) {
        self.remove_note(note);
        if self.held_len > 0 {
            let next_note = self.held_notes[self.held_len - 1];
            if next_note != self.current_note {
                self.current_note = next_note;
                self.fingering_hz = Self::midi_to_hz(next_note);
                self.is_tongued = false;
                self.note_age = 0.0;
                self.active_glide_ms = glide_ms;
            }
        }
    }

    pub fn set_pitch_bend(&mut self, normalized_bipolar: f64) {
        self.pitch_bend = normalized_bipolar.clamp(-1.0, 1.0);
    }

    pub fn set_poly_tuning(&mut self, note: u8, semitones: f64) {
        if self.held_len > 0 && note == self.current_note {
            self.poly_tuning = semitones.clamp(-12.0, 12.0);
        }
    }

    pub fn set_cc(&mut self, cc: u8, value: f32) {
        let v = (value as f64).clamp(0.0, 1.0);
        match cc {
            1 => self.mod_wheel = v,
            2 => {
                if self.cc_breath_active || v > 0.01 {
                    self.cc_breath = v;
                    self.cc_breath_active = true;
                }
            }
            6 => {
                if self.rpn_msb == 0 && self.rpn_lsb == 0 {
                    self.rpn_bend_semi = (v * 127.0).round();
                    self.rpn_bend_active = true;
                }
            }
            38 => {
                if self.rpn_msb == 0 && self.rpn_lsb == 0 && self.rpn_bend_active {
                    let cents = (v * 127.0).round() / 100.0;
                    self.rpn_bend_semi = self.rpn_bend_semi.floor() + cents;
                }
            }
            11 => {
                if self.cc_expr_active || v > 0.01 {
                    self.cc_expression = v;
                    self.cc_expr_active = true;
                }
            }
            100 => self.rpn_lsb = (v * 127.0).round() as u8,
            101 => self.rpn_msb = (v * 127.0).round() as u8,
            120 => self.reset(),
            121 => {
                self.mod_wheel = 0.0;
                self.pitch_bend = 0.0;
                self.cc_breath = 1.0;
                self.cc_breath_active = false;
                self.cc_expression = 1.0;
                self.cc_expr_active = false;
                self.rpn_msb = 127;
                self.rpn_lsb = 127;
                self.rpn_bend_semi = 2.0;
                self.rpn_bend_active = false;
            }
            123 => self.held_len = 0,
            _ => {}
        }
    }

    pub fn set_channel_pressure(&mut self, pressure: f32) {
        let p = (pressure as f64).clamp(0.0, 1.0);
        self.mod_wheel = p;
    }

    pub fn tick(&mut self, params: VoiceParams) -> (f32, f32) {
        let two_pi = 2.0 * PI;
        let r1 = self.next_rand();
        let r2 = self.next_rand();
        self.rate_lp1 = (1.0 - self.rate_a) * self.rate_lp1 + self.rate_g * r1;
        self.rate_lp2 = (1.0 - self.rate_a) * self.rate_lp2 + self.rate_a * self.rate_lp1;
        self.depth_lp1 = (1.0 - self.depth_a) * self.depth_lp1 + self.depth_g * r2;
        self.depth_lp2 = (1.0 - self.depth_a) * self.depth_lp2 + self.depth_a * self.depth_lp1;
        let rate_w = (0.72 * self.rate_lp2).tanh();
        let depth_w = (0.72 * self.depth_lp2).tanh();

        let rate_scale = ((0.82
            + 0.22 * ((self.note_age - 0.18) / 1.05).clamp(0.0, 1.0)
            + 0.095 * rate_w)
            * self.vib_rate_bias)
            .max(0.40);
        self.vib_phase =
            (self.vib_phase + two_pi * params.vib_rate_hz * rate_scale * self.dt) % two_pi;
        self.micro_phase = (self.micro_phase + two_pi * 2.83 * self.dt) % two_pi;
        let p = self.vib_phase + 0.16 * rate_w;
        // 上包络严格控制在 1.16 以下（低于 0.4 的 1.32），防止高音长音波峰顶入笛膜硬拍击
        let vib_amp_mod = (0.88 + 0.28 * depth_w).clamp(0.58, 1.16);
        let vib_wave = ((p.sin() + 0.14 * (2.0 * p).sin()) / 1.09) * vib_amp_mod;
        let vib_breath_mod = if vib_wave >= 0.0 { 1.12 * vib_wave } else { 1.32 * vib_wave };
        let p_pitch = p - 0.20;
        let vib_pitch_wave = ((p_pitch.sin() + 0.10 * (2.0 * p_pitch).sin()) / 1.06)
            * (0.88 + 0.22 * depth_w);
        let vib_emb_wave = 0.55 * vib_wave + 0.45 * vib_pitch_wave;
        let slow_breath_wander = 0.018 * depth_w + 0.010 * rate_w;
        let micro_breath = 0.015 * self.micro_phase.sin()
            + 0.008 * (2.0 * self.micro_phase + 0.6 * rate_w).cos();

        if self.held_len > 0 {
            self.note_age += self.dt;
            self.phrase_age += self.dt;
            self.release_env = 1.0;
            self.release_age = 0.0;
        } else {
            self.release_env = (self.release_env - self.dt / 0.24).max(0.0);
            self.release_age += self.dt;
        }

        let micro_pitch =
            (0.009 * self.micro_phase.cos() + 0.007 * depth_w) * self.release_env;
        let micro_emb = 0.011 * self.micro_phase.sin() * self.release_env;

        let auto_u = ((self.note_age - self.vib_delay_sec) / 0.38).clamp(0.0, 1.0);
        let auto_fade = if self.cc_breath_active {
            0.0
        } else {
            auto_u * auto_u * (3.0 - 2.0 * auto_u) * self.release_env * self.release_env
        };
        let eff_vib = (params.vib_depth * auto_fade).max(self.mod_wheel * 0.18);
        let vel_u = ((self.velocity - 0.25) / 0.75).clamp(0.0, 1.0);

        let breath = if self.release_env > 0.0 {
            let atk_rise = 0.010 - 0.005 * vel_u;
            let atk_peak = if self.cc_breath_active {
                1.04 + 0.04 * vel_u
            } else {
                1.12 + 0.12 * vel_u
            };
            let atk_settle = 0.018 + 0.006 * vel_u;
            let attack = if self.is_tongued {
                if self.note_age < atk_rise {
                    let u = self.note_age / atk_rise;
                    atk_peak * u * (2.0 - u)
                } else if self.note_age < atk_rise + atk_settle {
                    let u = (self.note_age - atk_rise) / atk_settle;
                    atk_peak - (atk_peak - 1.0) * u * u * (3.0 - 2.0 * u)
                } else {
                    1.0
                }
            } else {
                1.0
            };

            // 联合 CC2/CC11 控制：镜像曲线 1:1 透传，独立压低任一控制器同样生效
            let raw_ctrl = if self.cc_breath_active && self.cc_expr_active {
                self.cc_breath.min(self.cc_expression)
            } else if self.cc_breath_active {
                self.cc_breath
            } else if self.cc_expr_active {
                (0.32 + 0.72 * self.velocity.powf(0.85)) * self.cc_expression
            } else {
                0.32 + 0.72 * self.velocity.powf(0.85)
            };

            // 放宽低气压过渡区至 CC≈8，偏置降到 0.05，收尾自然滑入气声
            let base = if self.cc_breath_active || self.cc_expr_active {
                if raw_ctrl <= 0.002 {
                    0.0
                } else {
                    let g = (raw_ctrl / 0.065).clamp(0.0, 1.0);
                    let gate = g * g * (3.0 - 2.0 * g);
                    gate * (0.05 + 0.96 * raw_ctrl)
                }
            } else {
                raw_ctrl
            };

            // 非连音 Note-On 前 16–22 ms 叠加起吹气流瞬态冲量（防止吞掉句首弱倚音/历音）
            let atk_impulse = if self.is_tongued && base > 0.0 {
                let tau = 0.016 + 0.006 * (1.0 - vel_u);
                let rise = (self.note_age / 0.003).clamp(0.0, 1.0);
                let env = rise * (-self.note_age / tau).exp();
                let low_need = (1.0 - (base / 0.85).clamp(0.0, 1.0)) * 0.65 + 0.35;
                let cc_scale = if self.cc_breath_active { 0.30 } else { 1.0 };
                (0.18 + 0.14 * vel_u) * low_need * env * cc_scale
            } else {
                0.0
            };

            let swell = if self.cc_breath_active {
                1.0
            } else {
                0.93 + 0.07 * (1.0 - (-self.phrase_age / 0.22).exp())
            };

            let rel_curve = self.release_env.powf(1.55);
            (((base * attack * swell + atk_impulse)
                * (1.0 + slow_breath_wander + micro_breath + eff_vib * vib_breath_mod))
                * rel_curve)
                .clamp(0.0, 1.25)
        } else {
            0.0
        };

        let scoop_depth = 0.025 - 0.010 * vel_u;
        let scoop_tau = 0.012 - 0.004 * vel_u;
        let attack_scoop = if self.is_tongued && self.held_len > 0 {
            -scoop_depth * (-self.note_age / scoop_tau).exp()
        } else {
            0.0
        };
        let tail_drop = if self.held_len == 0 && self.release_env > 0.0 {
            -0.13 * (1.0 - self.release_env).powf(1.6)
        } else {
            0.0
        };
        let slow_pitch_wander = 0.012 * depth_w * auto_fade;
        let vib_pitch =
            0.056 * (eff_vib / 0.11) * vib_pitch_wave + slow_pitch_wander + micro_pitch;
        let bend_range = if self.rpn_bend_active {
            self.rpn_bend_semi
        } else {
            params.bend_range
        };
        let bend_semitones = self.pitch_bend * bend_range
            + self.poly_tuning
            + vib_pitch
            + attack_scoop
            + tail_drop;
        let emb_mod = (params.embouchure
            + micro_emb
            + 0.056 * (eff_vib / 0.11) * vib_emb_wave)
            .clamp(0.0, 1.0);

        let dry = self.model.tick(ControlParams {
            fingering_hz: self.fingering_hz,
            glide_ms: self.active_glide_ms,
            bend_semitones,
            breath,
            embouchure: emb_mod,
            noise_mix: params.noise_mix,
            membrane: params.membrane,
            membrane_freq_hz: params.membrane_freq_hz,
        });

        let (wet_l, wet_r) = self.room.process_stereo(dry, params.room_wet as f32);
        let g = params.output_gain as f32;
        ((wet_l * g).clamp(-1.0, 1.0), (wet_r * g).clamp(-1.0, 1.0))
    }
}
