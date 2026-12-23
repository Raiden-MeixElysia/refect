//! The equalizer behind every backend: shared parameters, the capture ring and block processing.

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use refect_dsp::{Band, BandKind, Biquad, MAX_BANDS, Preset};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

pub const CHANNELS: usize = 2;
/// Bars in the output spectrum.
pub const SPECTRUM_BARS: usize = 24;
/// The most frames processed at once.
pub(crate) const BLOCK: usize = 4_096;
/// One second of headroom; the oldest audio is dropped when full.
const RING_FRAMES: usize = 48_000;
const SPECTRUM_WINDOW: usize = 2_048;
/// New frames between two updates of the bars.
const SPECTRUM_HOP: usize = 1_024;

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// 0 starting, 1 running, 2 error.
    pub state: u32,
    pub error: Option<String>,
    pub underruns: u64,
}

pub(crate) fn failed(what: &str, cause: impl std::fmt::Display) -> String {
    format!("Audio engine failed: {what}: {cause}.")
}

pub(crate) struct BandShared {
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

pub(crate) struct Ring {
    buf: Vec<f32>,
    r: usize,
    len: usize,
    cap: usize,
}

impl Ring {
    fn new(cap_frames: usize) -> Self {
        Ring { buf: vec![0.0; cap_frames * 2], r: 0, len: 0, cap: cap_frames }
    }

    pub(crate) fn push(&mut self, l: &[f32], r: &[f32]) {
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

    /// Fills both channels, padding with silence, and returns how many frames were real.
    pub(crate) fn pop(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> usize {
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

/// Parameters and meters shared with the audio threads.
pub struct Shared {
    pub(crate) version: AtomicU32,
    pub(crate) bypass: AtomicBool,
    pub(crate) preamp: AtomicU32,
    pub(crate) nbands: AtomicUsize,
    pub(crate) bands: [BandShared; MAX_BANDS],
    pub(crate) ring: Mutex<Ring>,
    pub(crate) state: AtomicU32,
    pub(crate) error: Mutex<Option<String>>,
    pub(crate) underruns: AtomicU64,
    /// End-to-end diagnostics for the UI and the smoke test.
    pub(crate) in_frames: AtomicU64,
    pub(crate) in_peak: AtomicU32,
    pub(crate) out_peak: AtomicU32,
    /// The rate the bands are filtered at, in Hz; 0 before the first block.
    pub(crate) rate: AtomicU32,
    /// Smoothed output spectrum, one 0..1 level per bar.
    pub(crate) spectrum: [AtomicU32; SPECTRUM_BARS],
}

impl Shared {
    pub(crate) fn new() -> Self {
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
            rate: AtomicU32::new(0),
            spectrum: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
    /// Stops reporting the engine as running and keeps the reason.
    pub(crate) fn fail(&self, error: String) {
        eprintln!("refect: {error}");
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(error);
        self.state.store(2, Release);
    }

    /// Captured frames that wait for playback.
    #[cfg(windows)]
    pub(crate) fn queued(&self) -> usize {
        self.ring().len
    }

    /// Drops the oldest captured frames until `frames` are left.
    #[cfg(windows)]
    pub(crate) fn trim(&self, frames: usize) {
        let mut ring = self.ring();
        let extra = ring.len.saturating_sub(frames);
        ring.r = (ring.r + extra) % ring.cap;
        ring.len -= extra;
    }

    /// Queues a captured block for playback.
    pub(crate) fn capture(&self, l: &[f32], r: &[f32]) {
        self.in_frames.fetch_add(l.len() as u64, Relaxed);
        self.in_peak.store(peak(l, r).to_bits(), Relaxed);
        self.ring().push(l, r);
    }

    fn ring(&self) -> MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(|poisoned| {
            eprintln!("refect: a thread panicked while it used the captured audio");
            self.ring.clear_poison();
            poisoned.into_inner()
        })
    }

    /// Counts one audible gap.
    pub(crate) fn underrun(&self) {
        self.underruns.fetch_add(1, Relaxed);
    }
}

/// Reports a panic of the audio thread.
pub(crate) struct Running(pub(crate) Arc<Shared>);

impl Drop for Running {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.fail(failed("thread", "it panicked"));
        }
    }
}

fn peak(l: &[f32], r: &[f32]) -> f32 {
    l.iter().chain(r).fold(0.0, |acc, x| acc.max(x.abs()))
}

impl Shared {
    pub fn set_preset(&self, p: &Preset) {
        let sh = self;
        let n = p.bands.len().min(MAX_BANDS);
        for (i, b) in p.bands.iter().take(n).enumerate() {
            sh.bands[i].store(b);
        }
        sh.nbands.store(n, Relaxed);
        sh.preamp.store(p.preamp.to_bits(), Relaxed);
        sh.version.fetch_add(1, Release);
    }

    pub fn set_band(&self, i: usize, b: &Band) {
        if let Some(slot) = self.bands.get(i) {
            slot.store(b);
            self.version.fetch_add(1, Release);
        }
    }

    pub fn set_preamp(&self, db: f32) {
        self.preamp.store(db.to_bits(), Relaxed);
        self.version.fetch_add(1, Release);
    }

    pub fn set_bypass(&self, bypass: bool) {
        self.bypass.store(bypass, Relaxed);
        self.version.fetch_add(1, Release);
    }

    pub fn status(&self) -> Status {
        let sh = self;
        Status {
            state: sh.state.load(Acquire),
            error: sh.error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            underruns: sh.underruns.load(Relaxed),
        }
    }

    /// Frames captured so far, and the peak level of the last captured / played block.
    pub fn levels(&self) -> Levels {
        let sh = self;
        Levels {
            frames: sh.in_frames.load(Relaxed),
            in_peak: f32::from_bits(sh.in_peak.load(Relaxed)),
            out_peak: f32::from_bits(sh.out_peak.load(Relaxed)),
        }
    }

    /// The rate the bands are filtered at, in Hz; 0 before the engine runs.
    pub fn rate(&self) -> u32 {
        self.rate.load(Relaxed)
    }

    /// Current output spectrum levels (0..1, log frequency from low to high).
    pub fn spectrum(&self) -> [f32; SPECTRUM_BARS] {
        std::array::from_fn(|i| f32::from_bits(self.spectrum[i].load(Relaxed)))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Levels {
    pub frames: u64,
    pub in_peak: f32,
    pub out_peak: f32,
}

/// Equalizes captured audio for the playback stream.
pub(crate) struct Processor {
    pub(crate) shared: Arc<Shared>,
    rate: f32,
    seen: u32,
    bypass: bool,
    preamp: f32,
    nbands: usize,
    coeffs: [Biquad; MAX_BANDS],
    z: [[f32; 2]; MAX_BANDS * CHANNELS],
    pub(crate) l: Vec<f32>,
    pub(crate) r: Vec<f32>,
    analyzer: Analyzer,
}

impl Processor {
    /// `rate` is the sample rate of the audio, in Hz.
    pub(crate) fn new(shared: Arc<Shared>, rate: f32) -> Processor {
        shared.rate.store(rate as u32, Relaxed);
        Processor {
            shared,
            rate,
            seen: 0,
            bypass: false,
            preamp: 1.0,
            nbands: 0,
            coeffs: [Biquad::identity(); MAX_BANDS],
            z: [[0.0; 2]; MAX_BANDS * CHANNELS],
            l: vec![0.0; BLOCK],
            r: vec![0.0; BLOCK],
            analyzer: Analyzer::new(rate),
        }
    }

    /// Fills `l` and `r` with the next equalized block; false when captured audio ran out.
    pub(crate) fn play(&mut self, frames: usize) -> bool {
        self.l.resize(frames, 0.0);
        self.r.resize(frames, 0.0);
        let filled = self.shared.ring().pop(&mut self.l, &mut self.r);
        self.finish();
        filled == frames
    }

    /// Fills `l` and `r` with what the filters still hold, and leaves the queue alone.
    #[cfg(windows)]
    pub(crate) fn rest(&mut self, frames: usize) {
        self.l.clear();
        self.l.resize(frames, 0.0);
        self.r.clear();
        self.r.resize(frames, 0.0);
        self.finish();
    }

    fn finish(&mut self) {
        if self.shared.version.load(Acquire) != self.seen {
            self.reload();
        }
        self.process_block();
        self.analyzer.listen(&self.l, &self.r, &self.shared.spectrum);
        self.shared.out_peak.store(peak(&self.l, &self.r).to_bits(), Relaxed);
    }

    fn reload(&mut self) {
        let sh = &self.shared;
        self.seen = sh.version.load(Acquire);
        self.bypass = sh.bypass.load(Relaxed);
        self.preamp = 10f32.powf(f32::from_bits(sh.preamp.load(Relaxed)).clamp(-36.0, 36.0) / 20.0);
        let n = sh.nbands.load(Relaxed).min(MAX_BANDS);
        self.nbands = n;
        for (i, c) in self.coeffs.iter_mut().enumerate().take(n) {
            let (kind, freq, gain, q) = sh.bands[i].load();
            *c = Biquad::new(kind, freq, gain, q, self.rate);
        }
        // A filter that stops running must not play its old tail when it runs again.
        for (i, z) in self.z.iter_mut().enumerate() {
            let band = i % MAX_BANDS;
            if self.bypass || band >= n || self.coeffs[band].is_identity() {
                *z = [0.0; 2];
            }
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
}

/// Turns the newest output into one level per bar.
struct Analyzer {
    rate: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    /// The last `SPECTRUM_WINDOW` mono frames, written in a circle from `next`.
    history: Vec<f32>,
    next: usize,
    unread: usize,
    hann: Vec<f32>,
    input: Vec<f32>,
    bins: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Analyzer {
    fn new(rate: f32) -> Analyzer {
        let fft = RealFftPlanner::new().plan_fft_forward(SPECTRUM_WINDOW);
        Analyzer {
            rate,
            history: vec![0.0; SPECTRUM_WINDOW],
            next: 0,
            unread: 0,
            hann: (0..SPECTRUM_WINDOW)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SPECTRUM_WINDOW as f32).cos())
                .collect(),
            input: fft.make_input_vec(),
            bins: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
        }
    }

    /// Adds output of any length, so that no part of it goes unseen.
    fn listen(&mut self, l: &[f32], r: &[f32], bars: &[AtomicU32; SPECTRUM_BARS]) {
        for (l, r) in l.chunks(SPECTRUM_HOP).zip(r.chunks(SPECTRUM_HOP)) {
            self.update(l, r, bars);
        }
    }

    /// Adds up to one hop and, once enough is new, updates the bars; allocates nothing.
    fn update(&mut self, l: &[f32], r: &[f32], bars: &[AtomicU32; SPECTRUM_BARS]) {
        for (l, r) in l.iter().zip(r) {
            self.history[self.next] = 0.5 * (l + r);
            self.next = (self.next + 1) % SPECTRUM_WINDOW;
        }
        self.unread += l.len();
        if self.unread < SPECTRUM_HOP {
            return;
        }
        let fall = 0.82f32.powf(self.unread as f32 / SPECTRUM_HOP as f32);
        self.unread = 0;
        for (i, x) in self.input.iter_mut().enumerate() {
            *x = self.history[(self.next + i) % SPECTRUM_WINDOW] * self.hann[i];
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.bins, &mut self.scratch)
            .expect("the buffers were made by this FFT");
        for (bar, slot) in bars.iter().enumerate() {
            let bin = |edge: f32| (bar_hz(edge) * SPECTRUM_WINDOW as f32 / self.rate).round() as usize;
            let last = bin(bar as f32 + 0.5).min(SPECTRUM_WINDOW / 2);
            // A bar above half the sample rate has no bins and stays dark.
            let loudest = self.bins.get(bin(bar as f32 - 0.5)..=last).unwrap_or_default().iter().map(|c| c.norm()).fold(0.0, f32::max);
            let db = 20.0 * (loudest * 4.0 / SPECTRUM_WINDOW as f32).max(1e-5).log10();
            let level = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
            let before = f32::from_bits(slot.load(Relaxed));
            slot.store(level.max(before * fall + level * (1.0 - fall)).to_bits(), Relaxed);
        }
    }
}

/// The frequency at a position along the bars, from 40 Hz at the first to 14 kHz at the last.
fn bar_hz(position: f32) -> f32 {
    40.0 * 350f32.powf(position / (SPECTRUM_BARS - 1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use refect_dsp::SAMPLE_RATE;

    #[test]
    fn a_panic_of_the_audio_thread_is_reported_and_leaves_the_audio_usable() {
        let shared = Arc::new(Shared::new());
        shared.state.store(1, Release);
        let engine = shared.clone();
        let ended = thread::spawn(move || {
            let _running = Running(engine.clone());
            let _ring = engine.ring();
            panic!("a test panic");
        });
        assert!(ended.join().is_err());
        let status = shared.status();
        assert!(status.state == 2 && status.error.unwrap().contains("panicked"));
        assert!(shared.ring.is_poisoned());
        shared.capture(&[1.0], &[1.0]);
        assert!(!shared.ring.is_poisoned(), "one panic is reported once");
    }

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

    #[test]
    fn bypass_takes_effect_on_the_next_block() {
        let shared = Arc::new(Shared::new());
        shared.set_preset(&Preset { name: String::new(), preamp: -6.0, bands: Vec::new() });
        let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
        let block = [0.5f32; 64];
        shared.capture(&block, &block);
        processor.play(64);
        assert!((processor.l[0] - 0.5 * 10f32.powf(-0.3)).abs() < 1e-4);
        shared.set_bypass(true);
        shared.capture(&block, &block);
        processor.play(64);
        assert_eq!(processor.l, block);
    }

    #[test]
    fn every_tone_lights_its_own_bar_at_any_block_size() {
        for frames in [256, 1024, 2048] {
            for step in 0..60 {
                let hz = 50.0 * 200f32.powf(step as f32 / 59.0);
                let shared = Arc::new(Shared::new());
                let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
                let tone: Vec<f32> = (0..2048 * 4)
                    .map(|i| 0.4 * (std::f32::consts::TAU * hz * i as f32 / SAMPLE_RATE as f32).sin())
                    .collect();
                for block in tone.chunks(frames) {
                    shared.capture(block, block);
                    processor.play(frames);
                }
                let bars = shared.spectrum();
                let brightest = (0..SPECTRUM_BARS).max_by(|&a, &b| bars[a].total_cmp(&bars[b])).unwrap();
                assert!(bars[brightest] > 0.7, "{hz} Hz in blocks of {frames}: {bars:?}");
                let position = (hz / 40.0).ln() / 350f32.ln() * (SPECTRUM_BARS - 1) as f32;
                assert!((brightest as f32 - position).abs() < 2.0, "{hz} Hz lit bar {brightest}, not {position}");
            }
        }
    }

    #[test]
    fn a_headset_rate_below_the_highest_bar_is_safe() {
        let shared = Arc::new(Shared::new());
        let mut processor = Processor::new(shared.clone(), 16_000.0);
        let tone: Vec<f32> = (0..2048).map(|i| 0.4 * (std::f32::consts::TAU * 7_900.0 * i as f32 / 16_000.0).sin()).collect();
        shared.capture(&tone, &tone);
        assert!(processor.play(2048));
        let above = |bar: usize| bar_hz(bar as f32 - 0.5) > 8_010.0;
        assert!((0..SPECTRUM_BARS).filter(|&bar| above(bar)).count() > 1);
        assert!((0..SPECTRUM_BARS).all(|bar| !above(bar) || shared.spectrum()[bar] == 0.0));
    }

    #[test]
    fn a_sound_early_in_a_long_block_still_shows() {
        let shared = Arc::new(Shared::new());
        let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
        let block: Vec<f32> = (0..BLOCK)
            .map(|i| if i < BLOCK / 2 { 0.4 * (std::f32::consts::TAU * 1000.0 * i as f32 / SAMPLE_RATE as f32).sin() } else { 0.0 })
            .collect();
        shared.capture(&block, &block);
        processor.play(BLOCK);
        assert!(shared.spectrum().into_iter().fold(0.0, f32::max) > 0.4);
    }

    #[test]
    fn a_filter_that_was_off_starts_without_its_old_tail() {
        let band = |kind| Preset { name: String::new(), preamp: 0.0, bands: vec![Band::new(100.0, 12.0, 5.0, kind)] };
        let turn_off: [fn(&Shared, &Preset); 2] = [|s, _| s.set_bypass(true), |s, silent| s.set_preset(silent)];
        for off in turn_off {
            let shared = Arc::new(Shared::new());
            shared.set_preset(&band(BandKind::Peaking));
            let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
            shared.capture(&[0.5; 256], &[0.5; 256]);
            processor.play(256);
            off(&shared, &band(BandKind::Off));
            processor.play(256);
            shared.set_bypass(false);
            shared.set_preset(&band(BandKind::Peaking));
            processor.play(256);
            assert!(processor.l.iter().all(|&x| x == 0.0));
        }
    }

    #[test]
    fn the_bars_fall_at_the_same_speed_at_any_block_size() {
        let after_silence = |frames: usize| {
            let shared = Arc::new(Shared::new());
            let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
            shared.spectrum[10].store(1f32.to_bits(), Relaxed);
            (0..8192 / frames).for_each(|_| _ = processor.play(frames));
            shared.spectrum()[10]
        };
        assert!((after_silence(256) - after_silence(2048)).abs() < 1e-3);
    }
}
