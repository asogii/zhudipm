use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;
use zhudipm_dsp::filter::OnePole;
use zhudipm_dsp::{VoiceParams, ZhudiVoice};

const PLUGIN_URI: &[u8] = b"https://asogii.github.io/lv2/zhudipm\0";
const URID_MAP_URI: &[u8] = b"http://lv2plug.in/ns/ext/urid#map\0";
const MIDI_EVENT_URI: &[u8] = b"http://lv2plug.in/ns/ext/midi#MidiEvent\0";

type Lv2Handle = *mut c_void;
type Lv2Urid = u32;

#[repr(C)]
struct Lv2Feature {
    uri: *const c_char,
    data: *mut c_void,
}

#[repr(C)]
struct Lv2UridMap {
    handle: *mut c_void,
    map: unsafe extern "C" fn(handle: *mut c_void, uri: *const c_char) -> Lv2Urid,
}

#[repr(C)]
#[allow(dead_code)]
struct Lv2Atom {
    size: u32,
    atom_type: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct Lv2AtomSequenceBody {
    unit: u32,
    pad: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct Lv2AtomSequence {
    atom: Lv2Atom,
    body: Lv2AtomSequenceBody,
}

#[repr(C)]
struct Lv2AtomEvent {
    time_frames: i64,
    body: Lv2Atom,
}

#[repr(C)]
#[allow(dead_code)]
pub struct Lv2Descriptor {
    uri: *const c_char,
    instantiate: unsafe extern "C" fn(
        descriptor: *const Lv2Descriptor,
        sample_rate: f64,
        bundle_path: *const c_char,
        features: *const *const Lv2Feature,
    ) -> Lv2Handle,
    connect_port: unsafe extern "C" fn(instance: Lv2Handle, port: u32, data_location: *mut c_void),
    activate: unsafe extern "C" fn(instance: Lv2Handle),
    run: unsafe extern "C" fn(instance: Lv2Handle, sample_count: u32),
    deactivate: unsafe extern "C" fn(instance: Lv2Handle),
    cleanup: unsafe extern "C" fn(instance: Lv2Handle),
    extension_data: unsafe extern "C" fn(uri: *const c_char) -> *const c_void,
}

unsafe impl Sync for Lv2Descriptor {}

struct ZhudiLv2 {
    voice: ZhudiVoice,
    midi_event_urid: Lv2Urid,
    midi_in: *const Lv2AtomSequence,
    out_l: *mut f32,
    out_r: *mut f32,
    controls: [*const f32; 10],
    smoothers: [OnePole; 9],
    smoothers_init: bool,
}

impl ZhudiLv2 {
    fn new(sample_rate: f64, midi_event_urid: Lv2Urid) -> Self {
        let sr = sample_rate.max(8000.0);
        let mut smoothers = [OnePole::default(); 9];
        for s in &mut smoothers {
            s.set_cutoff(sr, 25.0);
        }
        Self {
            voice: ZhudiVoice::new(sr),
            midi_event_urid,
            midi_in: ptr::null(),
            out_l: ptr::null_mut(),
            out_r: ptr::null_mut(),
            controls: [ptr::null(); 10],
            smoothers,
            smoothers_init: false,
        }
    }

    unsafe fn read_control(&self, idx: usize, default: f64, min: f64, max: f64) -> f64 {
        let p = self.controls[idx];
        if p.is_null() {
            default
        } else {
            let v = (*p) as f64;
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                default
            }
        }
    }

    fn handle_midi(&mut self, data: &[u8], glide_ms: f64) {
        if data.is_empty() {
            return;
        }
        let status = data[0] & 0xF0;
        match status {
            0x90 if data.len() >= 3 => {
                let note = data[1] & 0x7F;
                let vel = data[2] & 0x7F;
                if vel > 0 {
                    self.voice.note_on(note, vel as f32 / 127.0, glide_ms);
                } else {
                    self.voice.note_off(note, glide_ms);
                }
            }
            0x80 if data.len() >= 3 => {
                let note = data[1] & 0x7F;
                self.voice.note_off(note, glide_ms);
            }
            0xB0 if data.len() >= 3 => {
                let cc = data[1] & 0x7F;
                let val = (data[2] & 0x7F) as f32 / 127.0;
                self.voice.set_cc(cc, val);
            }
            0xD0 if data.len() >= 2 => {
                let pressure = (data[1] & 0x7F) as f32 / 127.0;
                self.voice.set_channel_pressure(pressure);
            }
            0xE0 if data.len() >= 3 => {
                let lsb = (data[1] & 0x7F) as u16;
                let msb = (data[2] & 0x7F) as u16;
                let raw = ((msb << 7) | lsb) as i32;
                let norm = ((raw - 8192) as f64 / 8192.0).clamp(-1.0, 1.0);
                self.voice.set_pitch_bend(norm);
            }
            _ => {}
        }
    }
}

unsafe extern "C" fn instantiate(
    _descriptor: *const Lv2Descriptor,
    sample_rate: f64,
    _bundle_path: *const c_char,
    features: *const *const Lv2Feature,
) -> Lv2Handle {
    let mut urid_map: Option<&Lv2UridMap> = None;

    if !features.is_null() {
        let mut cursor = features;
        while !(*cursor).is_null() {
            let feat = &*(*cursor);
            if !feat.uri.is_null() && !feat.data.is_null() {
                if CStr::from_ptr(feat.uri).to_bytes_with_nul() == URID_MAP_URI {
                    urid_map = Some(&*(feat.data as *const Lv2UridMap));
                    break;
                }
            }
            cursor = cursor.add(1);
        }
    }

    let map = match urid_map {
        Some(m) => m,
        None => return ptr::null_mut(),
    };

    let midi_event_urid = (map.map)(map.handle, MIDI_EVENT_URI.as_ptr() as *const c_char);
    if midi_event_urid == 0 {
        return ptr::null_mut();
    }

    let plugin = Box::new(ZhudiLv2::new(sample_rate, midi_event_urid));
    Box::into_raw(plugin) as Lv2Handle
}

unsafe extern "C" fn connect_port(instance: Lv2Handle, port: u32, data_location: *mut c_void) {
    if instance.is_null() {
        return;
    }
    let plugin = &mut *(instance as *mut ZhudiLv2);
    match port {
        0 => plugin.midi_in = data_location as *const Lv2AtomSequence,
        1 => plugin.out_l = data_location as *mut f32,
        2 => plugin.out_r = data_location as *mut f32,
        3..=12 => plugin.controls[(port - 3) as usize] = data_location as *const f32,
        _ => {}
    }
}

unsafe extern "C" fn activate(instance: Lv2Handle) {
    if instance.is_null() {
        return;
    }
    let plugin = &mut *(instance as *mut ZhudiLv2);
    plugin.voice.reset();
    plugin.smoothers_init = false;
}

unsafe extern "C" fn run(instance: Lv2Handle, sample_count: u32) {
    if instance.is_null() {
        return;
    }
    let plugin = &mut *(instance as *mut ZhudiLv2);

    let targets = [
        plugin.read_control(0, 0.58, 0.0, 1.0),
        plugin.read_control(1, 0.11, 0.0, 0.4),
        plugin.read_control(2, 0.76, 0.0, 1.0),
        plugin.read_control(3, 2650.0, 2100.0, 3900.0),
        plugin.read_control(4, 0.0, 0.0, 250.0),
        plugin.read_control(5, 5.5, 2.0, 9.0),
        plugin.read_control(6, 0.11, 0.0, 0.25),
        plugin.read_control(8, 0.22, 0.0, 0.50),
        10.0_f64.powf(plugin.read_control(9, 0.0, -30.0, 12.0) / 20.0),
    ];
    let bend_range = plugin.read_control(7, 2.0, 1.0, 12.0).round();

    if !plugin.smoothers_init {
        for i in 0..9 {
            plugin.smoothers[i].reset(targets[i]);
        }
        plugin.smoothers_init = true;
    }

    let (ev_base, ev_total) = if !plugin.midi_in.is_null() {
        let seq = ptr::read_unaligned(plugin.midi_in);
        let total = (seq.atom.size as usize).saturating_sub(8);
        let base = (plugin.midi_in as *const u8).add(16);
        (base, total)
    } else {
        (ptr::null(), 0)
    };
    let mut ev_offset: usize = 0;

    for sample_idx in 0..(sample_count as usize) {
        while !ev_base.is_null() && ev_offset + 16 <= ev_total {
            let ev = ptr::read_unaligned(ev_base.add(ev_offset) as *const Lv2AtomEvent);
            let ev_frame = ev.time_frames.max(0) as usize;
            if ev_frame > sample_idx {
                break;
            }
            let payload_size = ev.body.size as usize;
            let remaining = ev_total - ev_offset - 16;
            if payload_size <= remaining && ev.body.atom_type == plugin.midi_event_urid {
                let data = slice::from_raw_parts(ev_base.add(ev_offset + 16), payload_size);
                plugin.handle_midi(data, targets[4]);
            }
            let step = 16usize.saturating_add(payload_size.saturating_add(7) & !7);
            ev_offset = ev_offset.saturating_add(step);
        }

        let voice_params = VoiceParams {
            embouchure: plugin.smoothers[0].process(targets[0]),
            noise_mix: plugin.smoothers[1].process(targets[1]),
            membrane: plugin.smoothers[2].process(targets[2]),
            membrane_freq_hz: plugin.smoothers[3].process(targets[3]),
            glide_ms: plugin.smoothers[4].process(targets[4]),
            vib_rate_hz: plugin.smoothers[5].process(targets[5]),
            vib_depth: plugin.smoothers[6].process(targets[6]),
            bend_range,
            room_wet: plugin.smoothers[7].process(targets[7]),
            output_gain: plugin.smoothers[8].process(targets[8]),
        };

        let (out_l, out_r) = plugin.voice.tick(voice_params);
        if !plugin.out_l.is_null() {
            *plugin.out_l.add(sample_idx) = out_l;
        }
        if !plugin.out_r.is_null() {
            *plugin.out_r.add(sample_idx) = out_r;
        }
    }
}

unsafe extern "C" fn deactivate(_instance: Lv2Handle) {}

unsafe extern "C" fn cleanup(instance: Lv2Handle) {
    if !instance.is_null() {
        drop(Box::from_raw(instance as *mut ZhudiLv2));
    }
}

unsafe extern "C" fn extension_data(_uri: *const c_char) -> *const c_void {
    ptr::null()
}

static DESCRIPTOR: Lv2Descriptor = Lv2Descriptor {
    uri: PLUGIN_URI.as_ptr() as *const c_char,
    instantiate,
    connect_port,
    activate,
    run,
    deactivate,
    cleanup,
    extension_data,
};

#[no_mangle]
pub extern "C" fn lv2_descriptor(index: u32) -> *const Lv2Descriptor {
    if index == 0 {
        &DESCRIPTOR
    } else {
        ptr::null()
    }
}
