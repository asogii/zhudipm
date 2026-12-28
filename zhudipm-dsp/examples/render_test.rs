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
    let total_seconds = 6.8;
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
            end: 0.75,
            pitch_hz: 587.33,
            grace_hz: Some(523.25),
            grace_dur: 0.036,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.74,
            vibrato_depth: 0.09,
        },
        NoteEvent {
            start: 0.75,
            end: 1.15,
            pitch_hz: 698.46,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.62,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 1.15,
            end: 1.55,
            pitch_hz: 783.99,
            grace_hz: Some(880.0),
            grace_dur: 0.032,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.78,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 1.55,
            end: 2.58,
            pitch_hz: 880.00,
            grace_hz: Some(783.99),
            grace_dur: 0.034,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.98,
            vibrato_depth: 0.14,
        },
        NoteEvent {
            start: 2.66,
            end: 3.18,
            pitch_hz: 1046.50,
            grace_hz: Some(880.0),
            grace_dur: 0.035,
            glide_ms: 0.0,
            tongued: true,
            breath_peak: 0.90,
            vibrato_depth: 0.07,
        },
        NoteEvent {
            start: 3.18,
            end: 4.42,
            pitch_hz: 1174.66,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 90.0,
            tongued: false,
            breath_peak: 1.04,
            vibrato_depth: 0.15,
        },
        NoteEvent {
            start: 4.42,
            end: 4.80,
            pitch_hz: 880.00,
            grace_hz: None,
            grace_dur: 0.0,
            glide_ms: 0.0,
            tongued: false,
            breath_peak: 0.66,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 4.80,
            end: 6.02,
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

    for i in 0..total_samples {
        let t = i as f64 / sample_rate;
        let mut fingering_hz = last_pitch;
        let mut glide_ms = 0.0;
        let mut bend_semitones = 0.0;
        let mut breath = 0.0;

        if let Some((idx, ev)) = notes.iter().enumerate().find(|(_, n)| t >= n.start && t < n.end) {
            let local_t = t - ev.start;

            fingering_hz = match ev.grace_hz {
                Some(g) if local_t < ev.grace_dur => g,
                _ => ev.pitch_hz,
            };
            glide_ms = ev.glide_ms;
            last_pitch = ev.pitch_hz;

            let attack = if ev.tongued {
                if local_t < 0.013 {
                    let u = local_t / 0.013;
                    0.08 + 1.06 * u * (2.0 - u)
                } else if local_t < 0.052 {
                    let u = (local_t - 0.013) / 0.039;
                    1.14 - 0.14 * u * u * (3.0 - 2.0 * u)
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

            let release = if ev.end - t < 0.52 && idx == notes.len() - 1 {
                ((ev.end - t) / 0.52).max(0.0).powf(1.45)
            } else if next_tongued && ev.end - t < 0.018 {
                0.06 + 0.94 * ((ev.end - t) / 0.018).max(0.0)
            } else {
                1.0
            };

            let vib_in = ((local_t - 0.18) / 0.28).clamp(0.0, 1.0);
            let vib_out = if idx == notes.len() - 1 {
                ((ev.end - t) / 0.45).clamp(0.0, 1.0)
            } else {
                ((ev.end - t) / 0.09).clamp(0.0, 1.0)
            };
            let vib_fade = vib_in * vib_out;
            let drift1 = 2.0 * PI * 1.13 * t;
            let drift2 = 2.0 * PI * 0.43 * t;
            let vib_phase = 2.0 * PI * 5.4 * t + 0.22 * drift1.sin() + 0.14 * drift2.cos();
            let vib_amp_mod = 1.0 + 0.18 * drift1.cos() + 0.14 * drift2.sin();
            let vib_wave =
                ((vib_phase.sin() + 0.14 * (2.0 * vib_phase).sin()) / 1.09) * vib_amp_mod;
            let swell = 0.82 + 0.22 * (1.0 - (-local_t / 0.24).exp());
            let vib_breath = swell + 1.18 * ev.vibrato_depth * vib_fade * vib_wave;
            let vib_pitch = 0.095 * (ev.vibrato_depth / 0.11) * vib_fade * vib_wave;
            let attack_scoop = if ev.tongued {
                -0.09 * (-local_t / 0.014).exp()
            } else {
                0.0
            };
            let tail_drop = if idx == notes.len() - 1 && ev.end - t < 0.52 {
                -0.16 * (1.0 - ((ev.end - t) / 0.52).max(0.0)).powf(1.4)
            } else {
                0.0
            };

            bend_semitones = vib_pitch + attack_scoop + tail_drop;
            breath = (ev.breath_peak * attack * release * vib_breath).clamp(0.0, 1.25);
        }

        let dry = model.tick(ControlParams {
            fingering_hz,
            glide_ms,
            bend_semitones,
            breath,
            embouchure: 0.58,
            noise_mix: 0.11,
            membrane: 0.76,
            membrane_freq_hz: 2650.0,
        });

        let (wet_l, wet_r) = room.process_stereo(dry, 0.20);
        writer.write_sample((wet_l * i16::MAX as f32) as i16)?;
        writer.write_sample((wet_r * i16::MAX as f32) as i16)?;
    }

    writer.finalize()?;
    println!("Wrote test_zhudipm.wav");
    Ok(())
}
