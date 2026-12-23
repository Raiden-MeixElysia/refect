//! WASAPI backend: mutes the default output, captures what it would play, and plays it into another output.

mod silenced;
mod stream;
pub mod system;

use crate::devices::{NO_OUTPUT, next_output, settle};
use crate::engine::{Processor, Running, Shared, failed};
use refect_dsp::SAMPLE_RATE;
use std::sync::atomic::Ordering::Release;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use stream::{Playback, Source};
use windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW};
use windows::core::{Result as WinResult, w};

/// How often the default output and its mute are checked.
const CHECK: Duration = Duration::from_millis(200);

/// An output to switch to, and where to send the result.
type Switch = (String, Sender<Result<(), String>>);

/// The app's handle on the audio engine. Dropping it restores the default output's mute.
pub struct Handle {
    shared: Arc<Shared>,
    device: Arc<Mutex<String>>,
    /// The audio thread stops when its sender is dropped.
    thread: Option<(Sender<Switch>, thread::JoinHandle<()>)>,
}

impl Handle {
    /// Starts the engine; whatever stops it is in `status`.
    pub fn spawn() -> Handle {
        let shared = Arc::new(Shared::new());
        let device = Arc::new(Mutex::default());
        let (engine, current) = (shared.clone(), device.clone());
        let (switch, switches) = channel();
        let spawned = thread::Builder::new().name("refect-audio".into()).spawn(move || {
            let _running = Running(engine.clone());
            if let Err(error) = run(&engine, &current, switches) {
                engine.fail(error);
            }
        });
        let thread = match spawned {
            Ok(thread) => Some((switch, thread)),
            Err(e) => {
                shared.fail(failed("thread", e));
                None
            }
        };
        Handle { shared, device, thread }
    }

    /// The meters, readable from any thread.
    pub fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    /// The output Refect currently plays into.
    pub fn device(&self) -> String {
        self.device.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Plays into another output without restarting the engine.
    pub fn set_device(&self, output: &str) -> Result<(), String> {
        let stopped = || failed("thread", "it has stopped");
        let (switch, _) = self.thread.as_ref().ok_or_else(stopped)?;
        let (reply, result) = channel();
        switch.send((output.to_string(), reply)).map_err(|_| stopped())?;
        result.recv().map_err(|_| stopped())?
    }
}

impl std::ops::Deref for Handle {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some((switch, thread)) = self.thread.take() {
            drop(switch);
            if thread.join().is_err() {
                eprintln!("refect: the audio thread panicked");
            }
        }
    }
}

/// The audio thread's raised priority, until dropped.
struct Priority(HANDLE);

impl Priority {
    fn raise() -> WinResult<Priority> {
        unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0) }.map(Priority)
    }
}

impl Drop for Priority {
    fn drop(&mut self) {
        if let Err(e) = unsafe { AvRevertMmThreadCharacteristics(self.0) } {
            eprintln!("refect: the thread priority was not restored: {e}");
        }
    }
}

struct Route {
    source: Source,
    playback: Playback,
}

/// Captures the default output and plays into `device`, or another output when that one cannot be used.
fn connect(device: &Mutex<String>) -> Result<Route, String> {
    silenced::recover().map_err(|e| failed("capture", e))?;
    let snapshot = system::snapshot()?;
    if snapshot.default_sink.is_empty() {
        return Err(NO_OUTPUT.into());
    }
    let current = device.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let output = next_output(&snapshot, &current, false).ok_or("Connect a second audio output device to use Refect.")?;
    let playback = open_playback(output)?;
    let source = Source::open(&snapshot.default_sink)?;
    eprintln!("refect: capturing {}, playing into {output}", snapshot.default_sink);
    *device.lock().unwrap_or_else(|e| e.into_inner()) = output.to_string();
    Ok(Route { source, playback })
}

fn open_chosen(output: &str, source: &Source) -> Result<Playback, String> {
    if output == source.id {
        let output = system::label(output).map_err(|e| failed("playback", e))?;
        return Err(format!("Cannot use system default {output} as the Refect output."));
    }
    open_playback(output)
}

/// Plays into an output, which Refect may have left muted.
fn open_playback(output: &str) -> Result<Playback, String> {
    // An open output is connected, so its mute can be seen and undone.
    let playback = Playback::open(output).map_err(|e| failed("playback", e))?;
    silenced::release(output).map_err(|e| failed("playback", e))?;
    Ok(playback)
}

fn run(shared: &Arc<Shared>, device: &Mutex<String>, switches: Receiver<Switch>) -> Result<(), String> {
    let _com = system::Com::enter().map_err(|e| failed("thread", e))?;
    let _priority = Priority::raise().map_err(|e| failed("priority", e))?;
    let mut processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
    let mut route = connect(device)?;
    let mut checked = Instant::now();
    shared.state.store(1, Release);
    loop {
        match switches.try_recv() {
            Ok((output, reply)) => {
                // The choice is checked against the default output of this moment.
                let synced = match system::default_output() {
                    Ok(id) if id == route.source.id => Ok(route),
                    Ok(_) => reconnect(route, device, &mut processor, shared),
                    Err(e) => Err(failed("stream", e)),
                };
                route = match synced {
                    Ok(route) => route,
                    Err(error) => {
                        let _ = reply.send(Err(error.clone()));
                        return Err(error);
                    }
                };
                let switched = open_chosen(&output, &route.source).map(|playback| {
                    route.playback = playback;
                    *device.lock().unwrap_or_else(|e| e.into_inner()) = output;
                });
                // The caller waits for the reply, so it is still there.
                let _ = reply.send(switched);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Ok(()),
        }
        let played = route.source.capture(shared, route.playback.flowing()).and_then(|lost| route.playback.play(&mut processor, shared, lost));
        let current = played.and_then(|()| {
            if checked.elapsed() < CHECK {
                return Ok(true);
            }
            checked = Instant::now();
            route.source.keep_muted()?;
            Ok(system::default_output()? == route.source.id)
        });
        match current {
            Ok(true) => {}
            Ok(false) => route = reconnect(route, device, &mut processor, shared)?,
            Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => route = reconnect(route, device, &mut processor, shared)?,
            Err(e) => return Err(failed("stream", e)),
        }
    }
}

/// Restores the old source before the new one reads its mute; a changed device may need a moment.
fn reconnect(old: Route, device: &Mutex<String>, processor: &mut Processor, shared: &Arc<Shared>) -> Result<Route, String> {
    drop(old);
    // Nothing of the old source may play from the new route.
    shared.trim(0);
    *processor = Processor::new(shared.clone(), SAMPLE_RATE as f32);
    settle(40, || connect(device))
}
