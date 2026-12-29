#![allow(semicolon_in_expressions_from_non_local_macros)]
use nih_plug::prelude::*;
use std::num::NonZeroU32;
use std::sync::Arc;
use zhudipm_dsp::{VoiceParams, ZhudiVoice};

struct ZhudiPlugin {
    params: Arc<ZhudiParams>,
    voice: ZhudiVoice,
}

#[derive(Params)]
struct ZhudiParams {
    #[id = "embouchure"]
    pub embouchure: FloatParam,
    #[id = "noise"]
    pub noise_mix: FloatParam,
    #[id = "membrane"]
    pub membrane: FloatParam,
    #[id = "mem_freq"]
    pub membrane_freq_hz: FloatParam,
    #[id = "glide"]
    pub glide_ms: FloatParam,
    #[id = "vib_rate"]
    pub vib_rate_hz: FloatParam,
    #[id = "vib_depth"]
    pub vib_depth: FloatParam,
    #[id = "bend_rng"]
    pub bend_range: FloatParam,
    #[id = "room"]
    pub room_wet: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

impl Default for ZhudiParams {
    fn default() -> Self {
        Self {
            embouchure: FloatParam::new(
                "Embouchure",
                0.58,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            noise_mix: FloatParam::new(
                "Breath Noise",
                0.11,
                FloatRange::Linear { min: 0.0, max: 0.4 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            membrane: FloatParam::new(
                "Membrane",
                0.76,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            membrane_freq_hz: FloatParam::new(
                "Membrane Freq",
                2650.0,
                FloatRange::Skewed {
                    min: 2100.0,
                    max: 3900.0,
                    factor: FloatRange::skew_factor(-0.5),
                },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),

            glide_ms: FloatParam::new(
                "Legato Glide",
                0.0,
                FloatRange::Skewed {
                    min: 0.0,
                    max: 250.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Linear(10.0))
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            vib_rate_hz: FloatParam::new(
                "Vibrato Rate",
                5.5,
                FloatRange::Linear { min: 2.0, max: 9.0 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            vib_depth: FloatParam::new(
                "Auto Vibrato",
                0.11,
                FloatRange::Linear { min: 0.0, max: 0.25 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            bend_range: FloatParam::new(
                "Bend Range",
                2.0,
                FloatRange::Linear { min: 1.0, max: 12.0 },
            )
            .with_step_size(1.0)
            .with_unit(" st")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),

            room_wet: FloatParam::new(
                "Near Room",
                0.22,
                FloatRange::Linear { min: 0.0, max: 0.50 },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),

            gain: FloatParam::new(
                "Output Gain",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-30.0),
                    max: util::db_to_gain(12.0),
                    factor: FloatRange::gain_skew_factor(-30.0, 12.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(20.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

impl Default for ZhudiPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(ZhudiParams::default()),
            voice: ZhudiVoice::new(48_000.0),
        }
    }
}

impl Plugin for ZhudiPlugin {
    const NAME: &'static str = "ZhudiPM";
    const VENDOR: &'static str = "asogii";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.voice = ZhudiVoice::new(buffer_config.sample_rate as f64);
        true
    }

    fn reset(&mut self) {
        self.voice.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let mut next_event = context.next_event();

        for (sample_id, channel_samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_id as u32 {
                    break;
                }

                let glide = self.params.glide_ms.value() as f64;
                match event {
                    NoteEvent::NoteOn { note, velocity, .. } => {
                        self.voice.note_on(note, velocity, glide);
                    }
                    NoteEvent::NoteOff { note, .. } | NoteEvent::Choke { note, .. } => {
                        self.voice.note_off(note, glide);
                    }
                    NoteEvent::MidiPitchBend { value, .. } => {
                        self.voice.set_pitch_bend(value as f64 * 2.0 - 1.0);
                    }
                    NoteEvent::PolyTuning { note, tuning, .. } => {
                        self.voice.set_poly_tuning(note, tuning as f64);
                    }
                    NoteEvent::MidiCC { cc, value, .. } => {
                        self.voice.set_cc(cc, value);
                    }
                    NoteEvent::MidiChannelPressure { pressure, .. } => {
                        self.voice.set_channel_pressure(pressure);
                    }
                    _ => {}
                }

                next_event = context.next_event();
            }

            let voice_params = VoiceParams {
                embouchure: self.params.embouchure.smoothed.next() as f64,
                noise_mix: self.params.noise_mix.smoothed.next() as f64,
                membrane: self.params.membrane.smoothed.next() as f64,
                membrane_freq_hz: self.params.membrane_freq_hz.smoothed.next() as f64,
                glide_ms: self.params.glide_ms.smoothed.next() as f64,
                vib_rate_hz: self.params.vib_rate_hz.smoothed.next() as f64,
                vib_depth: self.params.vib_depth.smoothed.next() as f64,
                bend_range: self.params.bend_range.smoothed.next() as f64,
                room_wet: self.params.room_wet.smoothed.next() as f64,
                output_gain: self.params.gain.smoothed.next() as f64,
            };

            let (out_l, out_r) = self.voice.tick(voice_params);
            if channel_samples.len() == 1 {
                let mono = 0.5 * (out_l + out_r);
                for sample in channel_samples {
                    *sample = mono;
                }
            } else {
                let mut iter = channel_samples.into_iter();
                if let Some(l) = iter.next() {
                    *l = out_l;
                }
                if let Some(r) = iter.next() {
                    *r = out_r;
                }
                for extra in iter {
                    *extra = 0.0;
                }
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for ZhudiPlugin {
    const CLAP_ID: &'static str = "com.asogii.zhudipm";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Physical modeling bamboo dizi flute");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

nih_export_clap!(ZhudiPlugin);

impl Vst3Plugin for ZhudiPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"asogiiZhudiPM001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_vst3!(ZhudiPlugin);
