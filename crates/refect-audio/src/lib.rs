//! Real-time audio engine: a PipeWire virtual sink named "Refect", capture of its monitor,
//! the biquad EQ, and playback to the output device that was default before Refect started.
//!
//! The engine runs on its own PipeWire thread; the UI talks to it through atomics only.

pub mod system;

use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use spa::pod::Pod;
use refect_dsp::{Band, BandKind, Biquad, Preset, MAX_BANDS};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex};
use std::thread;

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
pub const SINK_NAME: &str = "refect";
/// Number of bars in the output spectrum visualizer.
pub const SPECTRUM_BARS: usize = 24;

const RING_FRAMES: usize = 48_000; // one second of headroom; drops oldest when full
const BLOCK: usize = 4_096;
const SPECTRUM_WINDOW: usize = 2_048;

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// 0 starting, 1 running, 2 error.
    pub state: u32,
    pub error: Option<String>,
    pub underruns: u64,
}

struct BandShared {
    kind: AtomicU8,
    freq: AtomicU32,
    gain: AtomicU32,
    q: AtomicU32,
}

impl BandShared {
    fn new() -> Self {
        BandShared {
            kind: AtomicU8::new(0),
            freq: AtomicU32::new(1000.0f32.to_bits()),
            gain: AtomicU32::new(0),
            q: AtomicU32::new(refect_dsp::DEFAULT_Q.to_bits()),
        }
    }

    fn store(&self, b: &Band) {
        self.kind.store(b.kind.as_u8(), Relaxed);
        self.freq.store(b.freq.to_bits(), Relaxed);
        self.gain.store(b.gain.to_bits(), Relaxed);
        self.q.store(b.q.to_bits(), Relaxed);
    }

    fn load(&self) -> (BandKind, f32, f32, f32) {
        (
            BandKind::from_u8(self.kind.load(Relaxed)),
            f32::from_bits(self.freq.load(Relaxed)),
            f32::from_bits(self.gain.load(Relaxed)),
            f32::from_bits(self.q.load(Relaxed)),
        )
    }
}

struct Ring {
    buf: Vec<f32>,
    r: usize,
    len: usize,
    cap: usize,
}

impl Ring {
    fn new(cap_frames: usize) -> Self {
        Ring { buf: vec![0.0; cap_frames * 2], r: 0, len: 0, cap: cap_frames }
    }

    fn push(&mut self, l: &[f32], r: &[f32]) {
        let n = l.len().min(r.len());
        for i in 0..n {
            if self.len == self.cap {
                self.r = (self.r + 1) % self.cap;
                self.len -= 1;
            }
            let w = (self.r + self.len) % self.cap;
            self.buf[w * 2] = l[i];
            self.buf[w * 2 + 1] = r[i];
            self.len += 1;
        }
    }

    /// Fill `out_l`/`out_r` with as many frames as are buffered; the rest is silence.
    /// Returns how many frames were real.
    fn pop(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> usize {
        let n = out_l.len().min(out_r.len());
        let avail = n.min(self.len);
        for i in 0..avail {
            let idx = self.r;
            self.r = (self.r + 1) % self.cap;
            out_l[i] = self.buf[idx * 2];
            out_r[i] = self.buf[idx * 2 + 1];
        }
        for i in avail..n {
            out_l[i] = 0.0;
            out_r[i] = 0.0;
        }
        self.len -= avail;
        avail
    }
}

struct Shared {
    version: AtomicU32,
    bypass: AtomicBool,
    preamp: AtomicU32,
    nbands: AtomicUsize,
    bands: [BandShared; MAX_BANDS],
    ring: Mutex<Ring>,
    state: AtomicU32,
    error: Mutex<Option<String>>,
    underruns: AtomicU64,
    /// End-to-end diagnostics for the UI and the smoke test.
    in_frames: AtomicU64,
    in_peak: AtomicU32,
    out_peak: AtomicU32,
    /// Smoothed output spectrum, one 0..1 level per bar.
    spectrum: [AtomicU32; SPECTRUM_BARS],
}

impl Shared {
    fn new() -> Self {
        Shared {
            version: AtomicU32::new(1),
            bypass: AtomicBool::new(false),
            preamp: AtomicU32::new(0),
            nbands: AtomicUsize::new(0),
            bands: std::array::from_fn(|_| BandShared::new()),
            ring: Mutex::new(Ring::new(RING_FRAMES)),
            state: AtomicU32::new(0),
            error: Mutex::new(None),
            underruns: AtomicU64::new(0),
            in_frames: AtomicU64::new(0),
            in_peak: AtomicU32::new(0),
            out_peak: AtomicU32::new(0),
            spectrum: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

/// The app's handle on the audio engine. Dropping it restores the previous default sink.
pub struct Handle {
    shared: Arc<Shared>,
    orig_default: String,
    device: Mutex<String>,
}

impl Handle {
    pub fn spawn() -> Handle {
        let orig_default = system::default_sink();
        let device = detect_device(&orig_default);
        let shared = Arc::new(Shared::new());
        let s2 = shared.clone();
        let dev = device.clone();
        let _ = thread::Builder::new().name("refect-audio".into()).spawn(move || run(s2, dev));
        Handle { shared, orig_default, device: Mutex::new(device) }
    }

    pub fn set_preset(&self, p: &Preset) {
        let sh = &self.shared;
        let n = p.bands.len().min(MAX_BANDS);
        for (i, b) in p.bands.iter().take(n).enumerate() {
            sh.bands[i].store(b);
        }
        sh.nbands.store(n, Relaxed);
        sh.preamp.store(p.preamp.to_bits(), Relaxed);
        sh.version.fetch_add(1, Release);
    }

    pub fn set_band(&self, i: usize, b: &Band) {
        if let Some(slot) = self.shared.bands.get(i) {
            slot.store(b);
            self.shared.version.fetch_add(1, Release);
        }
    }

    pub fn set_preamp(&self, db: f32) {
        self.shared.preamp.store(db.to_bits(), Relaxed);
        self.shared.version.fetch_add(1, Release);
    }

    pub fn set_bypass(&self, bypass: bool) {
        self.shared.bypass.store(bypass, Relaxed);
    }

    pub fn status(&self) -> Status {
        let sh = &self.shared;
        Status {
            state: sh.state.load(Acquire),
            error: sh.error.lock().map(|e| e.clone()).unwrap_or(None),
            underruns: sh.underruns.load(Relaxed),
        }
    }

    /// The hardware sink Refect currently plays into.
    pub fn device(&self) -> String {
        self.device.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// Switch the equalized playback stream to another output device (speakers, HDMI, USB,
    /// Bluetooth) without restarting the engine or dropping audio.
    pub fn set_device(&self, sink: &str) -> Result<(), String> {
        if sink == SINK_NAME || sink.is_empty() {
            return Err("not an output device".into());
        }
        let mut last = String::new();
        for attempt in 0..8 {
            match system::move_playback_to(sink) {
                Ok(()) => {
                    if let Ok(mut d) = self.device.lock() {
                        *d = sink.to_string();
                    }
                    return Ok(());
                }
                Err(e) => last = e,
            }
            if attempt < 7 {
                thread::sleep(std::time::Duration::from_millis(40));
            }
        }
        Err(last)
    }

    /// Frames captured so far, and the peak level of the last captured / played block.
    pub fn levels(&self) -> Levels {
        let sh = &self.shared;
        Levels {
            frames: sh.in_frames.load(Relaxed),
            in_peak: f32::from_bits(sh.in_peak.load(Relaxed)),
            out_peak: f32::from_bits(sh.out_peak.load(Relaxed)),
        }
    }

    /// Current output spectrum levels (0..1, log frequency from low to high).
    pub fn spectrum(&self) -> [f32; SPECTRUM_BARS] {
        std::array::from_fn(|i| f32::from_bits(self.shared.spectrum[i].load(Relaxed)))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Levels {
    pub frames: u64,
    pub in_peak: f32,
    pub out_peak: f32,
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.orig_default.is_empty() && system::default_sink() == SINK_NAME {
            let _ = system::set_default_sink(&self.orig_default);
        }
    }
}

/// Pick the hardware sink to play into: the original default if it is a real output,
/// otherwise the running hardware output, otherwise the first hardware output.
fn detect_device(orig_default: &str) -> String {
    let outputs = system::list_outputs();
    if outputs.iter().any(|o| o.name == orig_default) {
        return orig_default.to_string();
    }
    outputs
        .iter()
        .find(|o| o.running)
        .or_else(|| outputs.first())
        .map(|o| o.name.clone())
        .or_else(|| (!orig_default.is_empty()).then(|| orig_default.to_string()))
        .unwrap_or_default()
}

fn run(shared: Arc<Shared>, device: String) {
    if let Err(e) = run_inner(&shared, device) {
        if let Ok(mut slot) = shared.error.lock() {
            *slot = Some(e);
        }
        shared.state.store(2, Release);
    }
}

fn run_inner(shared: &Arc<Shared>, device: String) -> Result<(), String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| format!("main loop: {e}"))?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| format!("context: {e}"))?;
    let core = context.connect_rc(None).map_err(|e| format!("connect: {e}"))?;

    // The virtual sink every app should play into.
    let _sink = core
        .create_object::<pw::node::Node>(
            "adapter",
            &properties! {
                "factory.name" => "support.null-audio-sink",
                "node.name" => SINK_NAME,
                "node.description" => "Refect EQ",
                "media.class" => "Audio/Sink",
                "audio.position" => "[ FL FR ]",
                "monitor.channel-volumes" => "false",
            },
        )
        .map_err(|e| format!("create sink: {e}"))?;
    roundtrip(&mainloop, &core);

    // Route all new audio through Refect; retry until WirePlumber has registered the node.
    for _ in 0..60 {
        if system::set_default_sink(SINK_NAME).is_ok() && system::default_sink() == SINK_NAME {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(50));
    }

    if device.is_empty() {
        return Err("no output device to play into".into());
    }
    let pod = format_pod();

    // --- capture: the monitor of our own virtual sink --------------------------------
    let cap = pw::stream::StreamBox::new(
        &core,
        "refect-capture",
        properties! {
            "media.type" => "Audio",
            "media.category" => "Capture",
            "media.role" => "Music",
            "node.name" => "refect-capture",
            "stream.capture.sink" => "true",
            "target.object" => SINK_NAME,
        },
    )
    .map_err(|e| format!("capture stream: {e}"))?;

    let cap_data = CapData { shared: shared.clone(), l: Vec::with_capacity(BLOCK), r: Vec::with_capacity(BLOCK) };
    let _cap_listener = cap
        .add_local_listener_with_user_data(cap_data)
        .process(|stream, data| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let datas = buffer.datas_mut();
            if datas.len() < 2 {
                return;
            }
            let (left, right) = datas.split_at_mut(1);
            let n = read_plane(&mut left[0], &mut data.l);
            let m = read_plane(&mut right[0], &mut data.r);
            let n = n.min(m);
            if n > 0 {
                let peak = data.l[..n]
                    .iter()
                    .chain(data.r[..n].iter())
                    .fold(0.0f32, |acc, x| acc.max(x.abs()));
                data.shared.in_frames.fetch_add(n as u64, Relaxed);
                data.shared.in_peak.store(peak.to_bits(), Relaxed);
                if let Ok(mut ring) = data.shared.ring.lock() {
                    ring.push(&data.l[..n], &data.r[..n]);
                }
            }
        })
        .register()
        .map_err(|e| format!("capture listener: {e}"))?;

    let mut params = [Pod::from_bytes(&pod).ok_or("format pod")?];
    cap.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )
    .map_err(|e| format!("capture connect: {e}"))?;

    // --- playback: filtered audio to the real hardware sink ---------------------------
    let play = pw::stream::StreamBox::new(
        &core,
        "refect-playback",
        properties! {
            "media.type" => "Audio",
            "media.category" => "Playback",
            "media.role" => "Music",
            "node.name" => "refect-playback",
            "target.object" => device.as_str(),
        },
    )
    .map_err(|e| format!("playback stream: {e}"))?;

    let play_data = PbData {
        shared: shared.clone(),
        seen: 0,
        bypass: false,
        preamp: 1.0,
        nbands: 0,
        coeffs: [Biquad::identity(); MAX_BANDS],
        z: [[0.0; 2]; MAX_BANDS * CHANNELS],
        l: vec![0.0; BLOCK],
        r: vec![0.0; BLOCK],
        spectrum_mono: vec![0.0; SPECTRUM_WINDOW],
        hann: (0..SPECTRUM_WINDOW)
            .map(|i| {
                let x = i as f32 / (SPECTRUM_WINDOW - 1) as f32;
                0.5 - 0.5 * (std::f32::consts::TAU * x).cos()
            })
            .collect(),
    };
    let _play_listener = play
        .add_local_listener_with_user_data(play_data)
        .process(|stream, data| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let datas = buffer.datas_mut();
            if datas.len() < 2 {
                return;
            }
            let frames = datas[0].data().map(|b| (b.len() / 4).min(BLOCK)).unwrap_or(0);
            if frames == 0 {
                return;
            }
            data.l.resize(frames, 0.0);
            data.r.resize(frames, 0.0);
            let filled = match data.shared.ring.lock() {
                Ok(mut ring) => ring.pop(&mut data.l, &mut data.r),
                Err(_) => 0,
            };
            if filled < frames {
                data.shared.underruns.fetch_add(1, Relaxed);
            }
            if data.shared.version.load(Acquire) != data.seen {
                data.reload();
            }
            data.process_block();
            data.update_spectrum(frames);
            let peak = data.l[..frames]
                .iter()
                .chain(data.r[..frames].iter())
                .fold(0.0f32, |acc, x| acc.max(x.abs()));
            data.shared.out_peak.store(peak.to_bits(), Relaxed);
            let (left, right) = datas.split_at_mut(1);
            write_plane(&mut left[0], &data.l);
            write_plane(&mut right[0], &data.r);
        })
        .register()
        .map_err(|e| format!("playback listener: {e}"))?;

    let mut params = [Pod::from_bytes(&pod).ok_or("format pod")?];
    play.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )
    .map_err(|e| format!("playback connect: {e}"))?;

    shared.state.store(1, Release);
    mainloop.run();
    Ok(())
}

fn roundtrip(mainloop: &pw::main_loop::MainLoopRc, core: &pw::core::CoreRc) {
    use std::cell::Cell;
    use std::rc::Rc;
    let done = Rc::new(Cell::new(false));
    let done2 = done.clone();
    let loop2 = mainloop.clone();
    let Ok(pending) = core.sync(0) else { return };
    let _listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                done2.set(true);
                loop2.quit();
            }
        })
        .register();
    while !done.get() {
        mainloop.run();
    }
}

fn format_pod() -> Vec<u8> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32P);
    info.set_rate(SAMPLE_RATE);
    info.set_channels(CHANNELS as u32);
    let mut position = [0u32; spa::param::audio::MAX_CHANNELS];
    position[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(position);
    let value = spa::pod::Value::Object(spa::pod::Object {
        type_: spa::sys::SPA_TYPE_OBJECT_Format,
        id: spa::sys::SPA_PARAM_EnumFormat,
        properties: info.into(),
    });
    spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &value)
        .map(|r| r.0.into_inner())
        .unwrap_or_default()
}

struct CapData {
    shared: Arc<Shared>,
    l: Vec<f32>,
    r: Vec<f32>,
}

fn read_plane(d: &mut spa::buffer::Data, out: &mut Vec<f32>) -> usize {
    out.clear();
    let (off, size) = {
        let c = d.chunk();
        (c.offset() as usize, c.size() as usize)
    };
    let Some(bytes) = d.data() else { return 0 };
    let end = (off + size).min(bytes.len());
    if off >= end {
        return 0;
    }
    out.extend(bytes[off..end].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    out.len()
}

fn write_plane(d: &mut spa::buffer::Data, samples: &[f32]) {
    let n = {
        let Some(bytes) = d.data() else { return };
        let n = samples.len().min(bytes.len() / 4);
        for (i, s) in samples.iter().take(n).enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&s.to_le_bytes());
        }
        n
    };
    let chunk = d.chunk_mut();
    *chunk.offset_mut() = 0;
    *chunk.stride_mut() = 4;
    *chunk.size_mut() = (n * 4) as u32;
}

struct PbData {
    shared: Arc<Shared>,
    seen: u32,
    bypass: bool,
    preamp: f32,
    nbands: usize,
    coeffs: [Biquad; MAX_BANDS],
    z: [[f32; 2]; MAX_BANDS * CHANNELS],
    l: Vec<f32>,
    r: Vec<f32>,
    spectrum_mono: Vec<f32>,
    hann: Vec<f32>,
}

impl PbData {
    fn reload(&mut self) {
        let sh = &self.shared;
        self.seen = sh.version.load(Acquire);
        self.bypass = sh.bypass.load(Relaxed);
        self.preamp = 10f32.powf(f32::from_bits(sh.preamp.load(Relaxed)).clamp(-36.0, 36.0) / 20.0);
        let n = sh.nbands.load(Relaxed).min(MAX_BANDS);
        self.nbands = n;
        for (i, c) in self.coeffs.iter_mut().enumerate().take(n) {
            let (kind, freq, gain, q) = sh.bands[i].load();
            *c = Biquad::new(kind, freq, gain, q, SAMPLE_RATE as f32);
        }
    }

    fn process_block(&mut self) {
        let n = self.l.len();
        if self.bypass || n == 0 {
            return;
        }
        for ch in 0..CHANNELS {
            let buf: &mut [f32] = if ch == 0 { &mut self.l[..] } else { &mut self.r[..] };
            for b in 0..self.nbands {
                let c = self.coeffs[b];
                if c.is_identity() {
                    continue;
                }
                let z = &mut self.z[ch * MAX_BANDS + b];
                for x in buf.iter_mut() {
                    *x = c.process(*x, z);
                }
            }
            if (self.preamp - 1.0).abs() > 1e-6 {
                for x in buf.iter_mut() {
                    *x *= self.preamp;
                }
            }
        }
    }

    /// Measure the last block with a windowed Goertzel bank on log-spaced bands and store a
    /// smoothed level per visualizer bar. Runs on the audio thread, no allocations.
    fn update_spectrum(&mut self, frames: usize) {
        let frames = frames.min(self.l.len()).min(self.r.len());
        if frames < 32 {
            return;
        }
        let n = frames.min(SPECTRUM_WINDOW);
        let offset = frames - n;
        let mut window_sum = 0.0f32;
        for i in 0..n {
            let wi = if n <= 1 { 0 } else { i * (SPECTRUM_WINDOW - 1) / (n - 1) };
            let w = self.hann[wi];
            window_sum += w;
            self.spectrum_mono[i] = 0.5 * (self.l[offset + i] + self.r[offset + i]) * w;
        }
        let scale = 2.0 / window_sum.max(1e-4);
        for (b, slot) in self.shared.spectrum.iter().enumerate() {
            let frac = b as f32 / (SPECTRUM_BARS - 1) as f32;
            let freq = 40.0 * (14_000.0f32 / 40.0).powf(frac);
            let omega = std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
            let coeff = 2.0 * omega.cos();
            let (mut s1, mut s2) = (0.0f32, 0.0f32);
            for &x in &self.spectrum_mono[..n] {
                let s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
            let amp = power.sqrt() * scale;
            let db = 20.0 * amp.max(1e-5).log10();
            let level = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
            let prev = f32::from_bits(slot.load(Relaxed));
            let next = if level > prev { level } else { prev * 0.82 + level * 0.18 };
            slot.store(next.to_bits(), Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_the_newest_audio_and_pads_with_silence() {
        let mut ring = Ring::new(4);
        ring.push(&[1.0, 2.0, 3.0], &[10.0, 20.0, 30.0]);
        let (mut l, mut r) = (vec![0.0; 5], vec![0.0; 5]);
        let got = ring.pop(&mut l, &mut r);
        assert_eq!(got, 3);
        assert_eq!(&l[..3], &[1.0, 2.0, 3.0]);
        assert_eq!(&l[3..], &[0.0, 0.0]);
        assert_eq!(ring.len, 0);
        // overflow drops the oldest frame
        ring.push(&[1.0, 2.0, 3.0, 4.0, 5.0], &[1.0, 2.0, 3.0, 4.0, 5.0]);
        let (mut l, mut r) = (vec![0.0; 8], vec![0.0; 8]);
        assert_eq!(ring.pop(&mut l, &mut r), 4);
        assert_eq!(l, vec![2.0, 3.0, 4.0, 5.0, 0.0, 0.0, 0.0, 0.0]);
    }
}
