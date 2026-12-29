use hound::{SampleFormat, WavSpec, WavWriter};
use std::f64::consts::PI;
use zhudipm_dsp::{ControlParams, NearFieldRoom, ZhudiModel};

struct NoteEvent {
    start: f64,
    end: f64,
    pitch_hz: f64,
    grace_hz: Option<f64>,
    grace_dur: f64,
    glide_ms: f64,
    tongued: bool,
    breath_peak: f64,
    vibrato_depth: f64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sample_rate = 48_000.0;
    let total_seconds = 11.5;
    let total_samples = (sample_rate * total_seconds) as usize;

    let spec = WavSpec {
        channels: 2,
        sample_rate: sample_rate as u32,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };

    let notes = [
        NoteEvent {
            start: 0.10,
            end: 1.35,
            pitch_hz: 587.33,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.78,
            vibrato_depth: 0.09,
        },
        NoteEvent {
            start: 1.55,
            end: 2.80,
            pitch_hz: 880.00,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.84,
            vibrato_depth: 0.10,
        },
        NoteEvent {
            start: 3.00,
            end: 4.30,
            pitch_hz: 1174.66,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.90,
            vibrato_depth: 0.11,
        },
        NoteEvent {
            start: 4.75,
            end: 5.40,
            pitch_hz: 587.33,
            grace_hz: Some(523.25),
            grace_dur: 0.036,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.74,
            vibrato_depth: 0.09,
        },
        NoteEvent {
            start: 5.40,
            end: 5.80,
            pitch_hz: 698.46,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.68,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 5.80,
            end: 6.20,
            pitch_hz: 783.99,
            grace_hz: Some(880.0),
            grace_dur: 0.032,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.78,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 6.20,
            end: 7.23,
            pitch_hz: 880.00,
            grace_hz: Some(783.99),
            grace_dur: 0.034,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.98,
            vibrato_depth: 0.14,
        },
        NoteEvent {
            start: 7.31,
            end: 7.83,
            pitch_hz: 1046.50,
            grace_hz: Some(880.0),
            grace_dur: 0.035,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.90,
            vibrato_depth: 0.07,
        },
        NoteEvent {
            start: 7.83,
            end: 9.07,
            pitch_hz: 1174.66,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 90.0,
            tongued: false,
            breath_peak: 1.04,
            vibrato_depth: 0.15,
        },
        NoteEvent {
            start: 9.07,
            end: 9.45,
            pitch_hz: 880.00,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.70,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 9.45,
            end: 10.67,
            pitch_hz: 587.33,
            grace_hz: Some(698.46),
            grace_dur: 0.042,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.76,
            vibrato_depth: 0.12,
        },
    ];

    let mut writer = WavWriter::create("test_zhudipm.wav", spec)?;
    let mut model = ZhudiModel::new(sample_rate);
    let mut room = NearFieldRoom::new(sample_rate);
    let mut last_pitch = 587.33;
    let mut vib_acc_phase = 0.0;
    let dt = 1.0 / sample_rate;

    for i in 0..total_samples {
        let t = i as f64 / sample_rate;
        let mut fingering_hz = last_pitch;
        let mut glide_ms = 0.0;
        let mut bend_semitones = 0.0;
        let mut breath = 0.0;
        let mut embouchure = 0.58;

        if let Some((idx, ev)) = notes.iter().enumerate().find(|(_, n)| t >= n.start && t < n.end) {
            let local_t = t - ev.start;

            fingering_hz = match ev.grace_hz {
                Some(g) if local_t < ev.grace_dur => g,
                _ => ev.pitch_hz,
            };
            glide_ms = ev.glide_ms;
            last_pitch = ev.pitch_hz;

            let dyn_u = ((ev.breath_peak - 0.55) / 0.45).clamp(0.0, 1.0);
            let atk_rise = 0.030 - 0.020 * dyn_u;
            let atk_peak = 1.03 + 0.14 * dyn_u;
            let atk_settle = 0.026 + 0.010 * dyn_u;
            let attack = if ev.tongued {
                if local_t < atk_rise {
                    let u = local_t / atk_rise;
                    0.02 + (atk_peak - 0.02) * u * (2.0 - u)
                } else if local_t < atk_rise + atk_settle {
                    let u = (local_t - atk_rise) / atk_settle;
                    atk_peak - (atk_peak - 1.0) * u * u * (3.0 - 2.0 * u)
                } else {
                    1.0
                }
            } else {
                1.0
            };

            let next_tongued = notes
                .get(idx + 1)
                .map(|n| n.tongued && (n.start - ev.end).abs() < 0.005)
                .unwrap_or(false);
            let has_gap = notes
                .get(idx + 1)
                .map(|n| n.start - ev.end > 0.01)
                .unwrap_or(false);

            let release = if ev.end - t < 0.52 && idx == notes.len() - 1 {
                ((ev.end - t) / 0.52).max(0.0).powf(1.55)
            } else if has_gap && ev.end - t < 0.18 {
                ((ev.end - t) / 0.18).max(0.0).powf(1.55)
            } else if next_tongued && ev.end - t < 0.016 {
                0.06 + 0.94 * ((ev.end - t) / 0.016).max(0.0)
            } else {
                1.0
            };

            let vib_delay = 0.18 + 0.025 * ((idx * 5) % 4) as f64 - 0.02 * dyn_u;
            let vib_rate_bias = 0.95 + 0.035 * ((idx * 3) % 4) as f64;
            let vib_in_u = ((local_t - vib_delay) / 0.38).clamp(0.0, 1.0);
            let vib_in = vib_in_u * vib_in_u * (3.0 - 2.0 * vib_in_u);
            let vib_out = if idx == notes.len() - 1 {
                ((ev.end - t) / 0.45).clamp(0.0, 1.0)
            } else {
                ((ev.end - t) / 0.09).clamp(0.0, 1.0)
            };
            let vib_fade = vib_in * vib_out;
            let drift1 = 2.0 * PI * 1.13 * t;
            let drift2 = 2.0 * PI * 0.43 * t;
            let drift3 = 2.0 * PI * 2.83 * t;
            let rate_scale = (0.84
                + 0.20 * ((local_t - 0.18) / 1.00).clamp(0.0, 1.0)
                + 0.055 * drift2.sin())
                * vib_rate_bias;
            vib_acc_phase = (vib_acc_phase + 2.0 * PI * 5.5 * rate_scale * dt) % (2.0 * PI);
            let vib_phase = vib_acc_phase + 0.22 * drift1.sin() + 0.14 * drift2.cos();
            let vib_amp_mod = 1.0 + 0.18 * drift1.cos() + 0.14 * drift2.sin();
            let vib_wave =
                ((vib_phase.sin() + 0.14 * (2.0 * vib_phase).sin()) / 1.09) * vib_amp_mod;
            let p_pitch = vib_phase - 0.15;
            let vib_pitch_wave = ((p_pitch.sin() + 0.10 * (2.0 * p_pitch).sin()) / 1.06)
                * (0.92 + 0.16 * drift2.cos());
            let vib_emb_wave = 0.55 * vib_wave + 0.45 * vib_pitch_wave;
            let slow_breath_wander = 0.022 * drift2.sin() + 0.014 * drift1.cos();
            let micro_breath = 0.016 * drift3.sin() + 0.010 * (1.41 * drift3 + drift1).cos();
            let micro_pitch = 0.010 * drift3.cos() + 0.008 * drift2.sin();
            let micro_emb = 0.012 * drift3.sin();
            let swell = if ev.tongued {
                0.82 + 0.18 * (1.0 - (-local_t / 0.30).exp())
            } else {
                0.95 + 0.05 * (1.0 - (-local_t / 0.24).exp())
            };
            let vib_breath =
                swell * (1.0 + slow_breath_wander + micro_breath)
                    + 1.18 * ev.vibrato_depth * vib_fade * vib_wave;
            let vib_pitch = 0.026 * (ev.vibrato_depth / 0.11) * vib_fade * vib_pitch_wave
                + 0.015 * drift2.sin() * vib_fade
                + micro_pitch;
            let scoop_depth = 0.075 - 0.030 * dyn_u;
            let scoop_tau = 0.020 - 0.010 * dyn_u;
            let attack_scoop = if ev.tongued {
                -scoop_depth * (-local_t / scoop_tau).exp()
            } else {
                0.0
            };
            let tail_drop = if idx == notes.len() - 1 && ev.end - t < 0.52 {
                -0.12 * (1.0 - ((ev.end - t) / 0.52).max(0.0)).powf(1.5)
            } else if has_gap && ev.end - t < 0.18 {
                -0.07 * (1.0 - ((ev.end - t) / 0.18).max(0.0)).powf(1.6)
            } else {
                0.0
            };

            bend_semitones = vib_pitch + attack_scoop + tail_drop;
            breath = (ev.breath_peak * attack * release * vib_breath).clamp(0.0, 1.25);
            embouchure = (0.58 + micro_emb
                + 0.032 * (ev.vibrato_depth / 0.11) * vib_fade * vib_emb_wave)
                .clamp(0.0, 1.0);
        }

        let dry = model.tick(ControlParams {
            fingering_hz,
            glide_ms,
            bend_semitones,
            breath,
            embouchure,
            noise_mix: 0.11,
            membrane: 0.76,
            membrane_freq_hz: 2650.0,
        });

        let (wet_l, wet_r) = room.process_stereo(dry, 0.22);
        writer.write_sample((wet_l * i16::MAX as f32) as i16)?;
        writer.write_sample((wet_r * i16::MAX as f32) as i16)?;
    }

    writer.finalize()?;
    println!("Wrote test_zhudipm.wav");
    Ok(())
}
