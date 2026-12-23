//! The two WASAPI streams: a muted output's loopback, and playback that follows its clock.

use super::{silenced, system};
use crate::devices::settle;
use crate::engine::{BLOCK, CHANNELS, Processor, Shared, failed};
use refect_dsp::SAMPLE_RATE;
use windows::Win32::Foundation::{HANDLE, WAIT_FAILED};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_RATEADJUST, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, ENDPOINT_HARDWARE_SUPPORT_MUTE,
    IAudioCaptureClient, IAudioClient, IAudioClockAdjustment, IAudioRenderClient, WAVEFORMATEX,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Error, Owned, Result as WinResult};

/// Captured frames to keep queued: 30 ms, so that one late packet of 10 ms leaves no gap.
const QUEUE: usize = 1_440;
/// The queue length at which the backlog is dropped, so that a stall adds no lasting delay.
const BACKLOG: usize = 3 * QUEUE;
/// The fewest frames to keep in the output's buffer: 20 ms.
const DEPTH: usize = 960;
/// Output periods, 10 ms each, that audio may wait for the queue to fill.
const START_WAITS: u32 = 5;
/// The furthest playback may run from its nominal rate, in Hz.
const MAX_PULL: f32 = 240.0;

fn open(id: &str, flags: u32) -> WinResult<IAudioClient> {
    let block = (CHANNELS * size_of::<f32>()) as u16;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: CHANNELS as u16,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * block as u32,
        nBlockAlign: block,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    let flags = flags | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    unsafe {
        let client: IAudioClient = system::device(id)?.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None)?;
        Ok(client)
    }
}

/// Whether a break in the capture falls within a sound; Windows also reports one where a sound begins.
fn interrupts(flowing: bool, waiting: usize) -> bool {
    flowing || waiting > 0
}

/// The default output, silenced while its audio is captured.
pub(super) struct Source {
    pub(super) id: String,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    volume: IAudioEndpointVolume,
    was_muted: bool,
    l: Vec<f32>,
    r: Vec<f32>,
}

impl Source {
    pub(super) fn open(id: &str) -> Result<Source, String> {
        // Its mute may be one that Refect left while the output was not connected.
        let left_muted = silenced::lists(id).map_err(|e| failed("capture", e))?;
        let source = || -> WinResult<Option<Source>> {
            unsafe {
                let volume: IAudioEndpointVolume = system::device(id)?.Activate(CLSCTX_ALL, None)?;
                // Only a mute in hardware leaves the captured audio intact.
                if volume.QueryHardwareSupport()? & ENDPOINT_HARDWARE_SUPPORT_MUTE == 0 {
                    return Ok(None);
                }
                let client = open(id, AUDCLNT_STREAMFLAGS_LOOPBACK)?;
                let capture = client.GetService()?;
                client.Start()?;
                let was_muted = volume.GetMute()?.as_bool() && !left_muted;
                let buffer = || Vec::with_capacity(BLOCK);
                Ok(Some(Source { id: id.to_string(), client, capture, volume, was_muted, l: buffer(), r: buffer() }))
            }
        };
        let Some(source) = source().map_err(|e| failed("capture", e))? else {
            let output = system::label(id).map_err(|e| failed("capture", e))?;
            return Err(format!("Refect cannot use {output} because it does not support muting."));
        };
        if !source.was_muted {
            silenced::add(id).map_err(|e| failed("capture", e))?;
        }
        settle(10, || match source.keep_muted().and_then(|()| unsafe { source.volume.GetMute() }) {
            Ok(muted) if muted.as_bool() => Ok(()),
            Ok(_) => Err(failed("capture", "the output stays unmuted")),
            Err(e) => Err(failed("capture", e)),
        })?;
        Ok(source)
    }

    /// Mutes the output again after a volume key or another app has unmuted it.
    pub(super) fn keep_muted(&self) -> WinResult<()> {
        unsafe {
            if self.volume.GetMute()?.as_bool() { Ok(()) } else { self.volume.SetMute(true, std::ptr::null()) }
        }
    }

    /// Queues everything captured since the last call; true when Windows lost some of a sound, which may be `flowing` already. Each loss is counted at once.
    pub(super) fn capture(&mut self, shared: &Shared, flowing: bool) -> WinResult<bool> {
        let mut lost = false;
        self.l.clear();
        self.r.clear();
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let broken = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
                if broken && interrupts(flowing, shared.queued() + self.l.len()) {
                    shared.underrun();
                    lost = true;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    self.l.resize(self.l.len() + frames as usize, 0.0);
                    self.r.resize(self.r.len() + frames as usize, 0.0);
                } else {
                    let samples = std::slice::from_raw_parts(data.cast::<[f32; CHANNELS]>(), frames as usize);
                    self.l.extend(samples.iter().map(|s| s[0]));
                    self.r.extend(samples.iter().map(|s| s[1]));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        // An output that plays nothing sends no packets, so an empty block clears the meter.
        if !self.l.is_empty() || shared.queued() == 0 {
            shared.capture(&self.l, &self.r);
        }
        Ok(lost)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        match unsafe { self.volume.SetMute(self.was_muted, std::ptr::null()) } {
            Err(e) => eprintln!("refect: the mute of {} was not restored: {e}", self.id),
            Ok(()) => {
                if let Err(e) = silenced::remove(&self.id) {
                    eprintln!("refect: {} is still listed as muted: {e}", self.id);
                }
            }
        }
        if let Err(e) = unsafe { self.client.Stop() } {
            eprintln!("refect: capture did not stop: {e}");
        }
    }
}

pub(super) struct Playback {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClockAdjustment,
    ready: Owned<HANDLE>,
    /// Frames to keep in the output's buffer.
    depth: usize,
    queue: Queue,
}

impl Playback {
    pub(super) fn open(id: &str) -> WinResult<Playback> {
        unsafe {
            let client = open(id, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_RATEADJUST)?;
            let ready = Owned::new(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(*ready)?;
            let mut period = 0;
            client.GetDevicePeriod(Some(&mut period), None)?;
            // Periods count 100 ns units; one period plays while the next is written.
            let two_periods = 2 * (period as usize * SAMPLE_RATE as usize).div_ceil(10_000_000);
            let depth = DEPTH.max(two_periods).min(client.GetBufferSize()? as usize);
            let (render, clock) = (client.GetService()?, client.GetService()?);
            let playback = Playback { client, render, clock, ready, depth, queue: Queue::default() };
            playback.client.Start()?;
            Ok(playback)
        }
    }

    /// Whether captured audio plays now, rather than waiting for the queue to fill.
    pub(super) fn flowing(&self) -> bool {
        self.queue.flowing()
    }

    /// Waits for room in the output's buffer and fills it; `lost` says that a gap in the captured audio has been counted.
    pub(super) fn play(&mut self, processor: &mut Processor, shared: &Shared, lost: bool) -> WinResult<()> {
        unsafe {
            // A lost output stops signalling, and the next call then reports why.
            if WaitForSingleObject(*self.ready, 200) == WAIT_FAILED {
                return Err(Error::from_thread());
            }
            let padding = self.client.GetCurrentPadding()? as usize;
            let mut gap = self.flowing() && padding == 0;
            let frames = self.depth.saturating_sub(padding);
            if frames > 0 {
                if shared.queued() > BACKLOG {
                    shared.trim(QUEUE);
                    gap = true;
                }
                gap |= self.queue.follow(shared.queued());
            }
            // A gap here may be what the loss left.
            if gap && !lost {
                shared.underrun();
            }
            if frames == 0 {
                return Ok(());
            }
            self.clock.SetSampleRate(SAMPLE_RATE as f32 + self.queue.pull())?;
            if !self.queue.flowing() {
                processor.rest(frames);
            } else if !processor.play(frames) {
                self.queue.ran_out();
            }
            let data = self.render.GetBuffer(frames as u32)?.cast::<[f32; CHANNELS]>();
            for (i, (l, r)) in processor.l.iter().zip(&processor.r).enumerate() {
                data.add(i).write([*l, *r]);
            }
            self.render.ReleaseBuffer(frames as u32, 0)
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if let Err(e) = unsafe { self.client.Stop() } {
            eprintln!("refect: playback did not stop: {e}");
        }
    }
}

/// Decides when captured audio starts to play, and how fast.
#[derive(Default)]
struct Queue {
    /// The smoothed length while audio flows.
    smooth: Option<f32>,
    /// Calls that found audio waiting to start.
    waits: u32,
    /// Calls since audio ran out: it was late if more follows soon, and had ended otherwise.
    out: Option<u32>,
}

impl Queue {
    fn flowing(&self) -> bool {
        self.smooth.is_some()
    }

    fn ran_out(&mut self) {
        self.out = Some(0);
    }

    /// Takes in the queue's length before a block; true when the audio just now came late.
    fn follow(&mut self, queued: usize) -> bool {
        if queued == 0 && self.flowing() && self.out.is_none() {
            self.ran_out();
        }
        let late = queued > 0 && self.out.is_some();
        self.out = self.out.filter(|&calls| queued == 0 && calls < START_WAITS).map(|calls| calls + 1);
        self.waits = if queued == 0 || self.flowing() { 0 } else { self.waits + 1 };
        self.smooth = match self.smooth {
            _ if queued == 0 => None,
            Some(smooth) => Some(smooth + 0.05 * (queued as f32 - smooth)),
            // A sound shorter than the queue never fills it.
            None if queued >= QUEUE || self.waits > START_WAITS => Some(queued as f32),
            None => None,
        };
        late
    }

    /// How far to pull the playback rate, in Hz, since the two outputs' clocks differ.
    fn pull(&self) -> f32 {
        self.smooth.map_or(0.0, |smooth| ((smooth - QUEUE as f32) / 2.0).clamp(-MAX_PULL, MAX_PULL))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_shorter_than_the_queue_still_plays() {
        let mut queue = Queue::default();
        for _ in 0..START_WAITS {
            queue.follow(300);
            assert!(!queue.flowing());
        }
        queue.follow(300);
        assert!(queue.flowing());
        queue.follow(0);
        assert!(!queue.flowing());
        queue.follow(300);
        assert!(!queue.flowing(), "the next sound waits again");
    }

    #[test]
    fn playback_settles_on_a_faster_or_slower_source() {
        for source in [47_976.0, 48_024.0] {
            let (mut queue, mut queued) = (Queue::default(), QUEUE as f32);
            for _ in 0..6_000 {
                queue.follow(queued as usize);
                queued += (source - SAMPLE_RATE as f32 - queue.pull()) / 100.0;
                assert!(queue.flowing() && (queued - QUEUE as f32).abs() < 100.0, "{source} Hz left {queued} queued");
            }
        }
    }

    #[test]
    fn only_audio_that_continues_soon_was_late() {
        let resumed_after = |empty_calls: u32, short_block: bool| {
            let mut queue = Queue::default();
            assert!(!queue.follow(QUEUE), "the first sound is not late");
            if short_block {
                queue.ran_out();
            }
            assert!((0..empty_calls).all(|_| !queue.follow(0)));
            let late = queue.follow(480);
            assert!(!queue.follow(480), "one gap counts once");
            late
        };
        assert!(resumed_after(0, true));
        assert!(!resumed_after(0, false));
        for short_block in [true, false] {
            assert!(resumed_after(1, short_block));
            assert!(resumed_after(START_WAITS, short_block));
            assert!(!resumed_after(START_WAITS + 1, short_block));
        }
    }

    #[test]
    fn a_loss_counts_while_a_sound_waits_to_start() {
        assert!(interrupts(false, 480));
        assert!(interrupts(true, 0));
        assert!(!interrupts(false, 0), "a sound begins");
    }

    #[test]
    fn trimming_keeps_the_newest_audio() {
        let shared = Shared::new();
        shared.capture(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]);
        shared.trim(1);
        let (mut l, mut r) = ([0.0; 2], [0.0; 2]);
        assert_eq!(shared.ring.lock().unwrap().pop(&mut l, &mut r), 1);
        assert_eq!(l, [3.0, 0.0]);
    }
}
