mod delay;
mod filter;
mod membrane;
mod model;

use hound::{SampleFormat, WavSpec, WavWriter};
use model::{ControlParams, ZhudiModel};
use std::f64::consts::PI;

struct NoteEvent {
    start: f64,
    end: f64,
    pitch_hz: f64,
    grace_hz: Option<f64>,
    grace_dur: f64,
    scoop_semitones: f64,
    scoop_dur: f64,
    tongued: bool,
    breath_peak: f64,
    vibrato_depth: f64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sample_rate = 48_000.0;
    let total_seconds = 6.3;
    let total_samples = (sample_rate * total_seconds) as usize;

    let spec = WavSpec {
        channels: 1,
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
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: true,
            breath_peak: 0.78,
            vibrato_depth: 0.07,
        },
        NoteEvent {
            start: 0.75,
            end: 1.15,
            pitch_hz: 698.46,
            grace_hz: None,
            grace_dur: 0.0,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: false,
            breath_peak: 0.80,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 1.15,
            end: 1.55,
            pitch_hz: 783.99,
            grace_hz: Some(880.0),
            grace_dur: 0.032,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: false,
            breath_peak: 0.82,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 1.55,
            end: 2.58,
            pitch_hz: 880.00,
            grace_hz: Some(783.99),
            grace_dur: 0.034,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: true,
            breath_peak: 0.88,
            vibrato_depth: 0.12,
        },
        NoteEvent {
            start: 2.66,
            end: 3.18,
            pitch_hz: 1046.50,
            grace_hz: Some(880.0),
            grace_dur: 0.035,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: true,
            breath_peak: 0.88,
            vibrato_depth: 0.05,
        },
        NoteEvent {
            start: 3.18,
            end: 4.42,
            pitch_hz: 1174.66,
            grace_hz: None,
            grace_dur: 0.0,
            scoop_semitones: -2.0,
            scoop_dur: 0.11,
            tongued: false,
            breath_peak: 0.94,
            vibrato_depth: 0.13,
        },
        NoteEvent {
            start: 4.42,
            end: 4.80,
            pitch_hz: 880.00,
            grace_hz: None,
            grace_dur: 0.0,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: false,
            breath_peak: 0.80,
            vibrato_depth: 0.0,
        },
        NoteEvent {
            start: 4.80,
            end: 5.95,
            pitch_hz: 587.33,
            grace_hz: Some(698.46),
            grace_dur: 0.036,
            scoop_semitones: 0.0,
            scoop_dur: 0.0,
            tongued: false,
            breath_peak: 0.78,
            vibrato_depth: 0.11,
        },
    ];

    let mut writer = WavWriter::create("test_zhudipm.wav", spec)?;
    let mut model = ZhudiModel::new(sample_rate);
    let mut last_pitch = 587.33;

    for i in 0..total_samples {
        let t = i as f64 / sample_rate;
        let mut fingering_hz = last_pitch;
        let mut bend_semitones = 0.0;
        let mut breath = 0.0;

        if let Some((idx, ev)) = notes.iter().enumerate().find(|(_, n)| t >= n.start && t < n.end) {
            let local_t = t - ev.start;

            fingering_hz = match ev.grace_hz {
                Some(g) if local_t < ev.grace_dur => g,
                _ => ev.pitch_hz,
            };
            last_pitch = ev.pitch_hz;

            let scoop = if ev.scoop_dur > 0.0 && local_t < ev.scoop_dur {
                let k = local_t / ev.scoop_dur;
                let ease = 1.0 - (1.0 - k) * (1.0 - k);
                ev.scoop_semitones * (1.0 - ease)
            } else {
                0.0
            };

            let attack = if ev.tongued {
                if local_t < 0.018 {
                    0.18 + (local_t / 0.018) * 0.96
                } else if local_t < 0.060 {
                    1.14 - 0.14 * ((local_t - 0.018) / 0.042)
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

            let release = if ev.end - t < 0.18 && idx == notes.len() - 1 {
                ((ev.end - t) / 0.18).max(0.0)
            } else if next_tongued && ev.end - t < 0.020 {
                0.18 + 0.82 * ((ev.end - t) / 0.020).max(0.0)
            } else {
                1.0
            };

            let vib_fade = ((local_t - 0.18) / 0.24).clamp(0.0, 1.0);
            let vib_sin = (2.0 * PI * (5.5 * t + 0.12 * (1.7 * t).sin())).sin();
            let swell = 0.92 + 0.10 * (local_t / 0.45).min(1.0);
            let vib_breath = swell + 0.72 * ev.vibrato_depth * vib_fade * vib_sin;
            let vib_pitch = 0.028 * (ev.vibrato_depth / 0.12) * vib_fade * vib_sin;

            bend_semitones = scoop + vib_pitch;
            breath = ev.breath_peak * attack * release * vib_breath;
        }

        let sample = model.tick(ControlParams {
            fingering_hz,
            bend_semitones,
            breath,
            embouchure: 0.58,
            noise_mix: 0.085,
            membrane: 0.76,
            membrane_freq_hz: 3150.0,
        });

        let amp = (sample * i16::MAX as f32) as i16;
        writer.write_sample(amp)?;
    }

    writer.finalize()?;
    println!("Wrote test_zhudipm.wav");
    Ok(())
}
