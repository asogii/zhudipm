use hound::{SampleFormat, WavSpec, WavWriter};
use std::env;
use std::error::Error;
use std::fs;
use zhudipm_dsp::{VoiceParams, ZhudiVoice};

#[derive(Clone, Copy, Debug)]
enum MidiKind {
    Tempo(u32),
    NoteOff { ch: u8, note: u8 },
    NoteOn { ch: u8, note: u8, vel: u8 },
    Cc { ch: u8, cc: u8, val: u8 },
    ChannelPressure { ch: u8, pressure: u8 },
    PitchBend { ch: u8, raw14: u16 },
}

impl MidiKind {
    fn priority(self) -> u8 {
        match self {
            MidiKind::Tempo(_) => 0,
            MidiKind::NoteOff { .. } => 1,
            MidiKind::Cc { .. } | MidiKind::PitchBend { .. } | MidiKind::ChannelPressure { .. } => {
                2
            }
            MidiKind::NoteOn { .. } => 3,
        }
    }
}

struct RawEvent {
    tick: u64,
    seq: usize,
    kind: MidiKind,
}

struct TimedEvent {
    sample: usize,
    kind: MidiKind,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        if self.pos >= self.data.len() {
            return Err("unexpected EOF in MIDI".into());
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn read_u16_be(&mut self) -> Result<u16, String> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u32_be(&mut self) -> Result<u32, String> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("unexpected EOF while reading slice".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn read_vlq(&mut self) -> Result<u64, String> {
        let mut val = 0u64;
        for _ in 0..4 {
            let b = self.read_u8()?;
            val = (val << 7) | (b & 0x7F) as u64;
            if (b & 0x80) == 0 {
                return Ok(val);
            }
        }
        Err("VLQ exceeded 4 bytes".into())
    }
}

fn parse_smf(bytes: &[u8]) -> Result<(f64, Vec<RawEvent>), String> {
    let mut cur = Cursor::new(bytes);
    if cur.read_bytes(4)? != b"MThd" {
        return Err("invalid MIDI header (missing MThd)".into());
    }
    let header_len = cur.read_u32_be()? as usize;
    if header_len < 6 {
        return Err("invalid MThd length".into());
    }
    let _format = cur.read_u16_be()?;
    let ntracks = cur.read_u16_be()? as usize;
    let division = cur.read_u16_be()?;
    if (division & 0x8000) != 0 {
        return Err("SMPTE time division is not supported".into());
    }
    let tpqn = (division & 0x7FFF) as f64;
    if header_len > 6 {
        cur.read_bytes(header_len - 6)?;
    }

    let mut events = Vec::new();
    let mut seq = 0usize;
    let mut tracks_parsed = 0usize;

    while cur.remaining() >= 8 && tracks_parsed < ntracks {
        let tag = cur.read_bytes(4)?;
        let len = cur.read_u32_be()? as usize;
        let chunk = cur.read_bytes(len)?;
        if tag != b"MTrk" {
            continue;
        }
        tracks_parsed += 1;

        let mut tc = Cursor::new(chunk);
        let mut tick = 0u64;
        let mut running_status = 0u8;

        while tc.remaining() > 0 {
            tick = tick.saturating_add(tc.read_vlq()?);
            let peek = tc.data[tc.pos];
            let status = if peek < 0x80 {
                if running_status == 0 {
                    return Err("running status used before any status byte".into());
                }
                running_status
            } else {
                tc.pos += 1;
                if peek < 0xF0 {
                    running_status = peek;
                } else {
                    running_status = 0;
                }
                peek
            };

            match status {
                0xFF => {
                    let meta_type = tc.read_u8()?;
                    let meta_len = tc.read_vlq()? as usize;
                    let payload = tc.read_bytes(meta_len)?;
                    if meta_type == 0x51 && payload.len() == 3 {
                        let us = ((payload[0] as u32) << 16)
                            | ((payload[1] as u32) << 8)
                            | (payload[2] as u32);
                        events.push(RawEvent {
                            tick,
                            seq,
                            kind: MidiKind::Tempo(us.max(1)),
                        });
                        seq += 1;
                    } else if meta_type == 0x2F {
                        break;
                    }
                }
                0xF0 | 0xF7 => {
                    let sysex_len = tc.read_vlq()? as usize;
                    tc.read_bytes(sysex_len)?;
                }
                _ => {
                    let msg = status & 0xF0;
                    let ch = status & 0x0F;
                    match msg {
                        0x80 => {
                            let note = tc.read_u8()? & 0x7F;
                            let _vel = tc.read_u8()?;
                            events.push(RawEvent {
                                tick,
                                seq,
                                kind: MidiKind::NoteOff { ch, note },
                            });
                            seq += 1;
                        }
                        0x90 => {
                            let note = tc.read_u8()? & 0x7F;
                            let vel = tc.read_u8()? & 0x7F;
                            let kind = if vel == 0 {
                                MidiKind::NoteOff { ch, note }
                            } else {
                                MidiKind::NoteOn { ch, note, vel }
                            };
                            events.push(RawEvent { tick, seq, kind });
                            seq += 1;
                        }
                        0xA0 => {
                            let _ = tc.read_bytes(2)?;
                        }
                        0xB0 => {
                            let cc = tc.read_u8()? & 0x7F;
                            let val = tc.read_u8()? & 0x7F;
                            events.push(RawEvent {
                                tick,
                                seq,
                                kind: MidiKind::Cc { ch, cc, val },
                            });
                            seq += 1;
                        }
                        0xC0 => {
                            let _ = tc.read_u8()?;
                        }
                        0xD0 => {
                            let pressure = tc.read_u8()? & 0x7F;
                            events.push(RawEvent {
                                tick,
                                seq,
                                kind: MidiKind::ChannelPressure { ch, pressure },
                            });
                            seq += 1;
                        }
                        0xE0 => {
                            let lsb = (tc.read_u8()? & 0x7F) as u16;
                            let msb = (tc.read_u8()? & 0x7F) as u16;
                            events.push(RawEvent {
                                tick,
                                seq,
                                kind: MidiKind::PitchBend {
                                    ch,
                                    raw14: (msb << 7) | lsb,
                                },
                            });
                            seq += 1;
                        }
                        _ => return Err(format!("unsupported status byte: 0x{status:02X}")),
                    }
                }
            }
        }
    }

    events.sort_by_key(|e| (e.tick, e.kind.priority(), e.seq));
    Ok((tpqn, events))
}

fn print_usage() {
    eprintln!(
        "Usage: render_midi <input.mid> <output.wav> [options]\n\
         Options:\n\
           --sr <Hz>          Sample rate (default: 48000; try 44100 for direct A/B)\n\
           --tail <sec>       Extra tail seconds after last event (default: 1.5)\n\
           --channel <1-16>   Filter single MIDI channel (default: all)\n\
           --mono             Write mono WAV instead of stereo\n\
           --pcm16            Write 16-bit PCM WAV instead of 32-bit float\n\
           --emb <0..1>       Embouchure (default: 0.58)\n\
           --noise <0..0.4>   Breath noise mix (default: 0.11)\n\
           --membrane <0..1>  Membrane amount (default: 0.76)\n\
           --mem-freq <Hz>    Membrane freq (default: 2650)\n\
           --glide <ms>       Legato glide ms (default: 0)\n\
           --vib-rate <Hz>    Auto vibrato rate (default: 5.5)\n\
           --vib-depth <0..>  Auto vibrato depth (default: 0.11)\n\
           --bend-range <st>  Pitch bend range in semitones (default: 2)\n\
           --room <0..0.5>    Near room wet (default: 0.22)\n\
           --gain-db <dB>     Output gain in dB (default: 0)"
    );
}

fn next_f64(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, String> {
    *idx += 1;
    let s = args
        .get(*idx)
        .ok_or_else(|| format!("missing value for {flag}"))?;
    s.parse::<f64>()
        .map_err(|_| format!("invalid float for {flag}: {s}"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args.iter().any(|a| a == "-h" || a == "--help") {
        print_usage();
        std::process::exit(if args.len() < 3 { 1 } else { 0 });
    }

    let midi_path = &args[1];
    let wav_path = &args[2];

    let mut sample_rate = 48_000.0_f64;
    let mut tail_sec = 1.5_f64;
    let mut channel_filter: Option<u8> = None;
    let mut mono = false;
    let mut pcm16 = false;
    let mut params = VoiceParams::default();

    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--sr" => sample_rate = next_f64(&args, &mut i, "--sr")?,
            "--tail" => tail_sec = next_f64(&args, &mut i, "--tail")?.max(0.0),
            "--channel" => {
                let ch = next_f64(&args, &mut i, "--channel")?.round() as i32;
                if !(1..=16).contains(&ch) {
                    return Err("--channel must be 1..=16".into());
                }
                channel_filter = Some((ch - 1) as u8);
            }
            "--mono" => mono = true,
            "--pcm16" => pcm16 = true,
            "--emb" => params.embouchure = next_f64(&args, &mut i, "--emb")?,
            "--noise" => params.noise_mix = next_f64(&args, &mut i, "--noise")?,
            "--membrane" => params.membrane = next_f64(&args, &mut i, "--membrane")?,
            "--mem-freq" => params.membrane_freq_hz = next_f64(&args, &mut i, "--mem-freq")?,
            "--glide" => params.glide_ms = next_f64(&args, &mut i, "--glide")?,
            "--vib-rate" => params.vib_rate_hz = next_f64(&args, &mut i, "--vib-rate")?,
            "--vib-depth" => params.vib_depth = next_f64(&args, &mut i, "--vib-depth")?,
            "--bend-range" => params.bend_range = next_f64(&args, &mut i, "--bend-range")?,
            "--room" => params.room_wet = next_f64(&args, &mut i, "--room")?,
            "--gain-db" => {
                let db = next_f64(&args, &mut i, "--gain-db")?;
                params.output_gain = 10.0_f64.powf(db / 20.0);
            }
            other => return Err(format!("unknown option: {other}").into()),
        }
        i += 1;
    }

    let midi_bytes = fs::read(midi_path)?;
    let (tpqn, raw_events) = parse_smf(&midi_bytes)?;

    let mut cur_tick = 0u64;
    let mut cur_sec = 0.0_f64;
    let mut us_per_qn = 500_000.0_f64;
    let mut timed = Vec::with_capacity(raw_events.len());

    for ev in raw_events {
        let dt_ticks = ev.tick - cur_tick;
        cur_sec += (dt_ticks as f64) * (us_per_qn * 1e-6) / tpqn;
        cur_tick = ev.tick;

        match ev.kind {
            MidiKind::Tempo(us) => us_per_qn = us as f64,
            kind => {
                let ch = match kind {
                    MidiKind::NoteOff { ch, .. }
                    | MidiKind::NoteOn { ch, .. }
                    | MidiKind::Cc { ch, .. }
                    | MidiKind::ChannelPressure { ch, .. }
                    | MidiKind::PitchBend { ch, .. } => ch,
                    MidiKind::Tempo(_) => unreachable!(),
                };
                if channel_filter.map_or(true, |f| f == ch) {
                    timed.push(TimedEvent {
                        sample: (cur_sec * sample_rate).round() as usize,
                        kind,
                    });
                }
            }
        }
    }

    let last_sample = timed.last().map_or(0, |e| e.sample);
    let total_samples = last_sample + (tail_sec * sample_rate).round() as usize;

    let spec = WavSpec {
        channels: if mono { 1 } else { 2 },
        sample_rate: sample_rate.round() as u32,
        bits_per_sample: if pcm16 { 16 } else { 32 },
        sample_format: if pcm16 {
            SampleFormat::Int
        } else {
            SampleFormat::Float
        },
    };

    let mut writer = WavWriter::create(wav_path, spec)?;
    let mut voice = ZhudiVoice::new(sample_rate);
    let mut ev_idx = 0usize;
    let mut peak = 0.0_f64;
    let mut sum_sq = 0.0_f64;

    for sample_idx in 0..total_samples {
        while ev_idx < timed.len() && timed[ev_idx].sample <= sample_idx {
            match timed[ev_idx].kind {
                MidiKind::NoteOn { note, vel, .. } => {
                    voice.note_on(note, vel as f32 / 127.0, params.glide_ms);
                }
                MidiKind::NoteOff { note, .. } => {
                    voice.note_off(note, params.glide_ms);
                }
                MidiKind::Cc { cc, val, .. } => {
                    voice.set_cc(cc, val as f32 / 127.0);
                }
                MidiKind::ChannelPressure { pressure, .. } => {
                    voice.set_channel_pressure(pressure as f32 / 127.0);
                }
                MidiKind::PitchBend { raw14, .. } => {
                    let norm = ((raw14 as i32 - 8192) as f64 / 8192.0).clamp(-1.0, 1.0);
                    voice.set_pitch_bend(norm);
                }
                MidiKind::Tempo(_) => {}
            }
            ev_idx += 1;
        }

        let (l, r) = voice.tick(params);
        let m = 0.5 * (l as f64 + r as f64);
        peak = peak.max((l as f64).abs()).max((r as f64).abs());
        sum_sq += m * m;

        if mono {
            let mf = m as f32;
            if pcm16 {
                writer.write_sample((mf.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
            } else {
                writer.write_sample(mf)?;
            }
        } else if pcm16 {
            writer.write_sample((l.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
            writer.write_sample((r.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
        } else {
            writer.write_sample(l)?;
            writer.write_sample(r)?;
        }
    }

    writer.finalize()?;
    let rms = (sum_sq / total_samples.max(1) as f64).sqrt();
    let peak_db = 20.0 * peak.max(1e-12).log10();
    let rms_db = 20.0 * rms.max(1e-12).log10();
    println!(
        "Rendered {} ({:.2}s, {} events, {} Hz) -> Peak: {:.2} dBFS, RMS: {:.2} dBFS",
        wav_path,
        total_samples as f64 / sample_rate,
        timed.len(),
        spec.sample_rate,
        peak_db,
        rms_db
    );
    Ok(())
}
