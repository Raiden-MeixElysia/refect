//! Core Audio backend: taps what every app plays, silences the original, and plays the equalized sum.

mod hal;
mod route;
pub mod system;

use crate::devices::{NO_OUTPUT, next_output, settle};
use crate::engine::{Running, Shared, failed};
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};
use route::{Route, Taps};
use std::sync::atomic::{AtomicBool, Ordering::{Acquire, Relaxed, Release}};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use system::mix;

/// How often the route is compared with the outputs and the adjusted apps.
const CHECK: Duration = Duration::from_millis(50);
/// How long apps may play before silence means that permission is missing.
const SILENCE: Duration = Duration::from_secs(5);

/// An output to switch to, and where to send the result.
type Switch = (String, Sender<Result<(), String>>);

/// The app's handle on the audio engine. Dropping it lets every app play directly again.
pub struct Handle {
    shared: Arc<Shared>,
    device: Arc<Mutex<String>>,
    /// The engine stops when its sender is dropped.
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

    /// The output Refect plays into, or will once it has started.
    pub fn device(&self) -> String {
        lock(&self.device).clone()
    }

    /// Whether the engine still opens its first route, which waits while macOS asks the user for permission.
    fn starting(&self) -> bool {
        self.shared.state.load(Acquire) == 0
    }

    /// Plays into another output without restarting the engine; one that still starts opens it instead.
    pub fn set_device(&self, output: &str) -> Result<(), String> {
        {
            let mut device = lock(&self.device);
            if self.starting() {
                find(output)?;
                *device = output.to_string();
                return Ok(());
            }
        }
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
            let starting = {
                let _device = lock(&self.device);
                drop(switch);
                self.starting()
            };
            // The wait for permission has no end; a thread stopped before it plays never captures anything.
            if starting {
                eprintln!("refect: stopped before the engine had started");
                return;
            }
            if thread.join().is_err() {
                eprintln!("refect: the audio thread panicked");
            }
        }
    }
}

fn lock(device: &Mutex<String>) -> MutexGuard<'_, String> {
    device.lock().unwrap_or_else(|e| e.into_inner())
}

/// Fails unless `output` is one Refect can play into.
fn find(output: &str) -> Result<(), String> {
    let known = system::outputs()?.outputs.iter().any(|o| o.name == output);
    known.then_some(()).ok_or("not an output device".into())
}

/// Clears what only a playing engine can do, however its thread ends.
struct Playing;

impl Drop for Playing {
    fn drop(&mut self) {
        mix().stop();
    }
}

struct Engine<'a> {
    taps: Taps,
    shared: &'a Arc<Shared>,
    device: &'a Mutex<String>,
    /// Whether any captured sample was not silent; later silence says nothing about permission.
    heard: Arc<AtomicBool>,
}

impl Engine<'_> {
    /// Plays into the output asked for, which may change while macOS asks for permission; `None` once stopped.
    fn start(&self, switches: &Receiver<Switch>) -> Result<Option<Route>, String> {
        loop {
            let asked = lock(self.device).clone();
            let snapshot = system::outputs()?;
            let output = next_output(&snapshot, &asked, false).ok_or(NO_OUTPUT)?;
            let prepared = autoreleasepool(|_| Route::prepare(self.taps, output, self.shared, &self.heard));
            // Held until the engine runs, so that nobody stops it or chooses another output in between.
            let mut device = lock(self.device);
            if matches!(switches.try_recv(), Err(TryRecvError::Disconnected)) {
                return Ok(None);
            }
            if *device != asked {
                continue;
            }
            let route = prepared?;
            route.play()?;
            mix().playback = Some(route.uid.clone());
            device.clone_from(&route.uid);
            self.shared.state.store(1, Release);
            return Ok(Some(route));
        }
    }

    /// Plays into `output`; only a route that passes its check is kept and shown.
    fn open(&self, output: &str) -> Result<Route, String> {
        let route = autoreleasepool(|_| Route::prepare(self.taps, output, self.shared, &self.heard))?;
        route.play()?;
        if !route.holds().map_err(|e| failed("route", e))? {
            return Err(failed("route", "the output changed while it opened"));
        }
        mix().playback = Some(output.to_string());
        *lock(self.device) = output.to_string();
        Ok(route)
    }

    /// Plays into the current output, or into another one when it is gone.
    fn reopen(&self, current: &str) -> Result<Route, String> {
        let snapshot = system::outputs()?;
        self.open(next_output(&snapshot, current, false).ok_or(NO_OUTPUT)?)
    }

    /// Two routes would play everything twice, so the old one ends first and returns if the new one fails.
    fn switch(&self, old: Route, output: &str) -> (Result<Route, String>, Result<(), String>) {
        if let Err(e) = find(output) {
            return (Ok(old), Err(e));
        }
        let before = old.uid.clone();
        drop(old);
        match self.open(output) {
            Ok(route) => (Ok(route), Ok(())),
            Err(e) => (settle(40, || self.reopen(&before)), Err(e)),
        }
    }
}

fn run(shared: &Arc<Shared>, device: &Mutex<String>, switches: Receiver<Switch>) -> Result<(), String> {
    let needed = NSOperatingSystemVersion { majorVersion: 14, minorVersion: 4, patchVersion: 0 };
    let recent = autoreleasepool(|_| NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(needed));
    let taps = Taps::find().filter(|_| recent);
    let taps = taps.ok_or("Refect requires macOS 14.4 or later to capture system audio.")?;
    let engine = Engine { taps, shared, device, heard: Arc::default() };
    let started = engine.start(&switches).inspect_err(|_| lock(device).clear())?;
    let Some(route) = started else { return Ok(()) };
    let _playing = Playing;
    let mut route = route;
    let (mut checked, mut silent_since) = (Instant::now(), None);
    loop {
        match switches.recv_timeout(CHECK) {
            Ok((output, reply)) => {
                let (next, switched) = engine.switch(route, &output);
                // The caller waits for the reply, so it is still there.
                let _ = reply.send(switched);
                route = next?;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        // A route that cannot be checked is rebuilt, which reports an error that lasts.
        let holds = route.holds().unwrap_or_else(|e| {
            eprintln!("refect: the route could not be checked: {e}");
            false
        });
        if !holds || !route.captures_apart() {
            let output = route.uid.clone();
            drop(route);
            route = settle(40, || engine.reopen(&output))?;
        }
        if checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            // This only serves the permission hint, so a failure must not end the sound.
            let playing = system::playing().map(|apps| !apps.is_empty()).unwrap_or_else(|e| {
                eprintln!("refect: the playing apps could not be listed: {e}");
                false
            });
            silent_since = if playing && !engine.heard.load(Relaxed) { silent_since.or(Some(checked)) } else { None };
            mix().silenced = silent_since.is_some_and(|since| checked.duration_since(since) > SILENCE);
        }
    }
}
