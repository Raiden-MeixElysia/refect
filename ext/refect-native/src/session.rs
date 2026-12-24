//! The session: one thread owns the presets, the engine and the last look at the system's audio.

use crate::commands;
use refect_audio::{Handle, Shared, Snapshot, Status, next_output, system};
use refect_core::appearance::{self, Surroundings};
use refect_core::control::{Listener, Server};
use refect_core::instance::Instance;
use refect_core::omarchy::{self, Omarchy};
use refect_core::paths::{run_dir, write_atomic};
use refect_core::settings::ThemeMode;
use refect_core::state::State;
use serde_json::{Value, json};
use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

/// How often the engine's state is checked.
const TICK: Duration = Duration::from_millis(100);
const THEME_CHECK: Duration = Duration::from_millis(750);
const PUBLISH_CHECK: Duration = Duration::from_secs(1);
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// Linux also reports changes as they happen.
const RESCAN: Duration = Duration::from_secs(if cfg!(target_os = "linux") { 5 } else { 1 });

enum Event {
    /// What to do, when it was asked, and where the answer goes.
    Command(Value, Instant, Sender<Value>),
    /// When the look began, and what it saw.
    Look(Instant, Result<Snapshot, String>),
    LookingStopped(String),
    ControlStopped(String),
    Surroundings(Surroundings),
    Stop,
}

/// The thread that looks at outputs and apps.
struct Watch {
    /// Asks for a new look; the thread ends when it is dropped.
    rescan: Option<Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.rescan = None;
        if self.thread.take().is_some_and(|thread| thread.join().is_err()) {
            eprintln!("refect: the audio sync thread panicked");
        }
    }
}

/// Where something can be wrong, the most important first.
const PARTS: [&str; 10] = ["engine", "control", "look", "output", "route", "presets", "autoload", "theme", "omarchy", "mirror"];

struct Audio {
    /// Ends before the engine: a late look would take the default output again.
    watch: Watch,
    engine: Handle,
}

/// What the window reads without waiting for the session.
#[derive(Default)]
pub struct View {
    /// How often the status changed, and the status.
    status: Mutex<(u64, String)>,
    meters: OnceLock<Arc<Shared>>,
}

impl View {
    /// How often the status changed, and the status; empty before the first.
    pub fn status(&self) -> MutexGuard<'_, (u64, String)> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The output spectrum, one level from 0 to 1 per bar; empty unless the engine runs.
    pub fn spectrum(&self) -> Vec<f32> {
        let running = self.meters.get().filter(|meters| meters.status().state == 1);
        running.map(|meters| meters.spectrum().to_vec()).unwrap_or_default()
    }

    /// The rate the engine filters at, in Hz; 0 before it runs.
    pub fn rate(&self) -> u32 {
        self.meters.get().map_or(0, |meters| meters.rate())
    }
}

/// What decides where the playback stream should go: the output to take, the system's default, whether the stream was moved, and the outputs.
type Choice = (String, String, bool, Vec<String>);

/// Has the playback stream sit on `output`; macOS taps every app into it.
fn relocate(snapshot: &mut Snapshot, output: Option<String>) {
    if cfg!(target_os = "macos") {
        snapshot.apps.iter_mut().for_each(|app| app.sink = output.clone().unwrap_or_default());
    }
    snapshot.playback_sink = output;
}

pub struct Session {
    pub state: State,
    pub snapshot: Snapshot,
    audio: Option<Audio>,
    status: Option<Status>,
    /// The system default last followed.
    followed: String,
    /// The choice that failed; it is tried again once any part of it changes.
    failed: Option<Choice>,
    /// When the user last chose an output; earlier looks do not decide it.
    output_at: Option<Instant>,
    /// When the user last changed an app; earlier looks may show it as it was.
    apps_at: Option<Instant>,
    /// The user opened or edited a preset, so the first output keeps it.
    kept: bool,
    around: Surroundings,
    omarchy: Option<Omarchy>,
    omarchy_stamp: Option<omarchy::Stamp>,
    mirror: PathBuf,
    published: String,
    view: Arc<View>,
    /// What is wrong now, by where it went wrong.
    problems: BTreeMap<&'static str, String>,
}

impl Session {
    /// A session without audio that mirrors its status to `mirror`.
    pub fn new(state: State, mirror: PathBuf, around: Surroundings) -> Session {
        let mut session = Session {
            state,
            snapshot: Snapshot { outputs: Vec::new(), apps: Vec::new(), playback_sink: None, default_sink: String::new(), route_error: None },
            audio: None,
            status: None,
            followed: String::new(),
            failed: None,
            output_at: None,
            apps_at: None,
            kept: false,
            around,
            omarchy: None,
            omarchy_stamp: None,
            mirror,
            published: String::new(),
            view: Arc::default(),
            problems: BTreeMap::new(),
        };
        session.check_state();
        session
    }

    /// Keeps the current problem of one part and logs it when it changes.
    fn report(&mut self, part: &'static str, problem: Option<String>) {
        if self.problems.get(part) == problem.as_ref() {
            return;
        }
        match problem {
            Some(problem) => {
                eprintln!("refect: {problem}");
                self.problems.insert(part, problem);
            }
            None => {
                self.problems.remove(part);
            }
        }
    }

    pub(crate) fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The most important thing that is wrong now.
    pub(crate) fn problem(&self) -> Option<&str> {
        PARTS.iter().find_map(|part| self.problems.get(part)).map(String::as_str)
    }

    /// Finds what is wrong with the settings, presets and links as they are now.
    pub(crate) fn check_state(&mut self) {
        let unread = self.state.errors().collect::<Vec<_>>().join(" ");
        self.report("presets", (!unread.is_empty()).then_some(unread));
        self.report("autoload", self.state.link_error(&self.output()));
        self.report("theme", appearance::theme_error(self.state.settings()));
    }

    /// Keeps the open preset when the first output is found.
    pub(crate) fn keep_preset(&mut self) {
        self.kept = true;
    }

    pub(crate) fn output(&self) -> String {
        match &self.audio {
            Some(audio) if self.state.output().is_empty() => audio.engine.device(),
            _ => self.state.output().into(),
        }
    }

    pub(crate) fn appearance(&self) -> Value {
        appearance::data(self.state.settings(), self.omarchy.as_ref(), self.around)
    }

    fn apply(&self) {
        if let Some(audio) = &self.audio {
            audio.engine.set_preset(self.state.preset());
            audio.engine.set_bypass(self.state.bypass());
        }
    }

    fn rescan(&self) {
        if let Some(rescan) = self.audio.as_ref().and_then(|audio| audio.watch.rescan.as_ref()) {
            // Looking has stopped when this fails, which is reported already.
            let _ = rescan.send(());
        }
    }

    /// Whether the playback stream was last seen on another output.
    fn strayed(&self, output: &str) -> bool {
        self.snapshot.playback_sink.as_deref().is_some_and(|sink| sink != output)
    }

    fn send_to(&mut self, output: &str) -> Result<(), String> {
        if let Some(audio) = &self.audio {
            if audio.engine.device() != output || self.strayed(output) {
                audio.engine.set_device(output).map_err(|e| format!("Could not switch output: {e}"))?;
            }
        }
        relocate(&mut self.snapshot, Some(output.into()));
        Ok(())
    }

    fn play_into(&mut self, output: &str) -> Result<(), String> {
        self.send_to(output)?;
        if self.kept && self.state.output().is_empty() {
            self.state.note_output(output);
        } else {
            // `check_state` reports a link that cannot open.
            let _ = self.state.set_output(output);
        }
        self.apply();
        Ok(())
    }

    pub(crate) fn switch_output(&mut self, i: usize) -> Result<(), String> {
        let output = self.snapshot.outputs.get(i).ok_or("no such output device")?.name.clone();
        self.play_into(&output)?;
        self.report("output", None);
        self.followed = self.snapshot.default_sink.clone();
        self.failed = None;
        self.output_at = Some(Instant::now());
        self.rescan();
        Ok(())
    }

    /// Follows the system's default output again from the next look on.
    pub(crate) fn follow_again(&mut self) {
        self.followed.clear();
        self.failed = None;
    }

    pub(crate) fn set_app_mute(&mut self, i: usize, mute: bool) -> Result<(), String> {
        if self.audio.is_some() {
            system::set_app_mute(self.snapshot.apps[i].id, mute)?;
            self.snapshot.apps = system::snapshot()?.apps;
        } else {
            self.snapshot.apps[i].mute = mute;
        }
        self.apps_at = Some(Instant::now());
        self.rescan();
        Ok(())
    }

    pub(crate) fn set_app_volume(&mut self, i: usize, volume: f32) -> Result<(), String> {
        if self.audio.is_some() {
            system::set_app_volume(self.snapshot.apps[i].id, volume)?;
            self.snapshot.apps = system::snapshot()?.apps;
        } else {
            self.snapshot.apps[i].volume = volume;
        }
        self.apps_at = Some(Instant::now());
        self.rescan();
        Ok(())
    }

    /// Takes a new look at the system's audio; says whether anything changed.
    fn look(&mut self, began: Instant, look: Result<Snapshot, String>) -> bool {
        let mut snapshot = match look {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.report("look", Some(error));
                return false;
            }
        };
        self.report("look", None);
        self.report("route", snapshot.route_error.clone());
        let before = |at: Option<Instant>| at.is_some_and(|at| began < at);
        if before(self.apps_at) {
            snapshot.apps.clone_from(&self.snapshot.apps);
        }
        let outdated = before(self.output_at);
        if outdated {
            relocate(&mut snapshot, self.snapshot.playback_sink.clone());
            self.followed.clone_from(&snapshot.default_sink);
        }
        let changed = snapshot != self.snapshot;
        self.snapshot = snapshot;
        if !outdated && (changed || self.followed != self.snapshot.default_sink) {
            self.follow();
        }
        self.check_state();
        changed
    }

    /// Moves to the output the system now prefers, or away from one that disappeared.
    fn follow(&mut self) {
        let current = self.state.output();
        let strayed = self.strayed(current);
        let follow = self.state.settings().auto_output && (strayed || self.followed != self.snapshot.default_sink);
        let Some(next) = next_output(&self.snapshot, current, follow).map(str::to_owned) else {
            // Nothing can be tried until an output is back; a failure stays reported.
            self.failed = None;
            return;
        };
        let outputs = self.snapshot.outputs.iter().map(|o| o.name.clone()).collect();
        let choice = (next, self.snapshot.default_sink.clone(), strayed, outputs);
        if self.failed.as_ref() == Some(&choice) {
            return;
        }
        let switched = if choice.0 == current { self.send_to(&choice.0) } else { self.play_into(&choice.0) };
        self.followed(choice, switched);
    }

    /// Records how following a choice went; a failed one stays reported until another succeeds.
    fn followed(&mut self, choice: Choice, switched: Result<(), String>) {
        match switched {
            Ok(()) => {
                self.followed.clone_from(&choice.1);
                self.failed = None;
                self.report("output", None);
            }
            Err(error) => {
                self.failed = Some(choice);
                self.report("output", Some(error));
            }
        }
    }

    fn check_engine(&mut self) -> bool {
        self.note_engine(self.audio.as_ref().map(|audio| audio.engine.status()))
    }

    fn note_engine(&mut self, status: Option<Status>) -> bool {
        if status == self.status {
            return false;
        }
        self.report("engine", status.as_ref().and_then(|s| s.error.clone()));
        let health = |status: &Option<Status>| status.as_ref().map(|s| (s.state, s.error.clone()));
        if health(&status) != health(&self.status) {
            // An output that refused before may work with the engine as it is now.
            self.failed = None;
        }
        self.status = status;
        true
    }

    pub(crate) fn check_theme(&mut self) -> bool {
        if self.state.settings().theme != ThemeMode::Omarchy {
            self.report("omarchy", None);
            return self.omarchy_stamp.take().is_some();
        }
        let stamp = Some(omarchy::stamp());
        if stamp == self.omarchy_stamp {
            return false;
        }
        self.omarchy_stamp = stamp;
        let loaded = omarchy::load();
        self.report("omarchy", loaded.as_ref().err().cloned());
        self.omarchy = loaded.ok();
        true
    }

    /// Writes the status the Omarchy panel watches, when it changed.
    fn publish(&mut self) {
        let status = json!({"ok": true, "data": commands::status(self)}).to_string();
        {
            let mut shown = self.view.status();
            if shown.1 != status {
                *shown = (shown.0 + 1, status.clone());
            }
        }
        if status == self.published {
            return;
        }
        let written = write_atomic(&self.mirror, &status);
        self.report("mirror", written.as_ref().err().map(|e| format!("Could not write status file to {}: {e}.", self.mirror.display())));
        if written.is_ok() {
            self.published = status;
        }
    }

    fn looking_stopped(&mut self, cause: &str) {
        self.report("look", Some(format!("Output and app sync stopped: {cause}.")));
    }

    /// Carries out a command, unless the client has been told that it failed.
    fn carry_out(&mut self, command: &Value, asked: Instant, stopping: &AtomicBool) -> Value {
        if stopping.load(Ordering::Acquire) {
            return error("Refect is shutting down");
        }
        if asked.elapsed() >= REPLY_TIMEOUT {
            return error("Refect did not answer in time");
        }
        let answer = commands::answer(self, command);
        self.apply();
        self.publish();
        answer
    }

    fn run(mut self, events: &Receiver<Event>, stopping: &AtomicBool) {
        self.check_theme();
        self.apply();
        self.check_engine();
        self.publish();
        let (mut themed, mut published) = (Instant::now(), Instant::now());
        loop {
            let mut changed = match events.recv_timeout(TICK) {
                Ok(Event::Command(command, asked, reply)) => {
                    // The client may have gone away.
                    let _ = reply.send(self.carry_out(&command, asked, stopping));
                    true
                }
                Ok(Event::Look(began, look)) => self.look(began, look),
                Ok(Event::LookingStopped(cause)) => {
                    self.looking_stopped(&cause);
                    true
                }
                Ok(Event::ControlStopped(error)) => {
                    self.report("control", Some(error));
                    true
                }
                Ok(Event::Surroundings(around)) => {
                    self.around = around;
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            };
            changed |= self.check_engine();
            if themed.elapsed() >= THEME_CHECK {
                themed = Instant::now();
                changed |= self.check_theme();
            }
            if changed || published.elapsed() >= PUBLISH_CHECK {
                published = Instant::now();
                self.publish();
            }
        }
    }
}

/// Counts audio changes the system reported.
#[cfg(target_os = "linux")]
fn changes() -> u64 {
    system::change_watcher().load(std::sync::atomic::Ordering::Relaxed)
}

/// These systems are only asked every `RESCAN`.
#[cfg(not(target_os = "linux"))]
fn changes() -> u64 {
    0
}

/// Looks at outputs and apps until the session ends.
fn watch(events: &Sender<Event>, rescan: &Receiver<()>) {
    while !matches!(rescan.try_recv(), Err(TryRecvError::Disconnected)) {
        let began = Instant::now();
        if events.send(Event::Look(began, system::sync_snapshot())).is_err() {
            return;
        }
        let seen = changes();
        while changes() == seen && began.elapsed() < RESCAN {
            match rescan.recv_timeout(Duration::from_millis(80)) {
                Ok(()) => break,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn panic_text(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|s| s.to_string());
    text.or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into())
}

fn start_audio(events: Sender<Event>) -> Audio {
    let (rescan, asked) = channel();
    let engine = Handle::spawn();
    let stopped = events.clone();
    let watching = thread::Builder::new().name("refect-audio-sync".into()).spawn(move || {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| watch(&events, &asked))) {
            // The session has ended when this fails.
            let _ = events.send(Event::LookingStopped(panic_text(&*panic)));
        }
    });
    let thread = watching.map_err(|e| stopped.send(Event::LookingStopped(e.to_string()))).ok();
    Audio { watch: Watch { rescan: Some(rescan), thread }, engine }
}

fn error(message: impl Into<String>) -> Value {
    json!({"ok": false, "error": message.into()})
}

fn answer(events: &Sender<Event>, line: &str) -> String {
    let command = match serde_json::from_str(line) {
        Ok(command) => command,
        Err(e) => return error(format!("invalid request: {e}")).to_string(),
    };
    let (reply, answered) = channel();
    // Only the session decides whether a command came too late; a lost one closes `answered`.
    let _ = events.send(Event::Command(command, Instant::now(), reply));
    answered.recv().unwrap_or_else(|_| error("Refect is shutting down")).to_string()
}

/// A session on its own thread. Dropping it stops the engine and gives the system its sound back.
pub struct Running {
    server: Option<Server>,
    view: Arc<View>,
    stopping: Arc<AtomicBool>,
    events: Sender<Event>,
    thread: Option<thread::JoinHandle<()>>,
    /// Held until everything above has stopped.
    _instance: Instance,
}

impl Running {
    /// Starts answering `refect-cli`, and equalizing when `audio` is set; nothing while another Refect runs.
    pub fn start(mut session: Session, audio: bool) -> Result<Option<Running>, String> {
        let taken = run_dir().and_then(|dir| Instance::take(&dir).map_err(|e| e.to_string()));
        let unlocked = |e| format!("Could not lock the instance file, so the equalizer did not start: {e}.");
        let Some(instance) = taken.map_err(unlocked)? else { return Ok(None) };
        let unopened = |e: std::io::Error| format!("Could not open local control channel: {e}.");
        let (events, received) = channel();
        let (clients, failures) = (events.clone(), events.clone());
        let failed = move |e| {
            // The session has ended when this fails.
            let _ = failures.send(Event::ControlStopped(format!("Local control channel stopped: {e}.")));
        };
        let server = match Listener::bind().and_then(|l| Server::start(l, move |line| answer(&clients, line), failed)) {
            Ok(server) => Some(server),
            Err(e) => {
                session.report("control", Some(unopened(e)));
                None
            }
        };
        let looks = events.clone();
        let view = session.view.clone();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let run = move || {
            session.audio = audio.then(|| start_audio(looks));
            if let Some(audio) = &session.audio {
                let _ = session.view.meters.set(audio.engine.shared());
            }
            session.run(&received, &stop);
        };
        let thread = thread::Builder::new().name("refect-session".into()).spawn(run).map_err(|e| e.to_string())?;
        Ok(Some(Running { server, view, stopping, events, thread: Some(thread), _instance: instance }))
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    /// Asks as `refect-cli` does; the returned call waits for the answer.
    pub fn ask(&self, command: String) -> impl FnOnce() -> String + Send + 'static {
        let events = self.events.clone();
        move || answer(&events, &command)
    }

    pub fn surroundings(&self, around: Surroundings) {
        if self.events.send(Event::Surroundings(around)).is_err() {
            eprintln!("refect: the session has stopped");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.server = None;
        // A session that already ended has nothing left to stop.
        let _ = self.events.send(Event::Stop);
        if self.thread.take().is_some_and(|thread| thread.join().is_err()) {
            eprintln!("refect: the session thread panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use refect_audio::{AppStream, OutputDevice};

    fn session(tag: &str) -> Session {
        let dir = std::env::temp_dir().join(format!("refect-follow-{}-{tag}", std::process::id()));
        let around = Surroundings { system_dark: true, reduced_motion: false };
        Session::new(State::open(dir.clone()), dir.join("status.json"), around)
    }

    fn seen(default: &str, playback: Option<&str>) -> Result<Snapshot, String> {
        let output = |name: &str| OutputDevice { name: name.into(), label: name.into(), detail: String::new(), running: false };
        Ok(Snapshot {
            outputs: ["speaker", "hdmi", "usb"].map(output).into(),
            apps: Vec::new(),
            playback_sink: playback.map(Into::into),
            default_sink: default.into(),
            route_error: None,
        })
    }

    /// Names the folder that the test below made for the one it starts.
    const OMARCHY_DIR: &str = "REFECT_TEST_OMARCHY_DIR";

    #[test]
    fn the_look_follows_omarchy_while_its_theme_changes_leaves_and_returns() {
        let dir = std::env::temp_dir().join(format!("refect-omarchy-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "session::tests::omarchy_changes_reach_the_look", "--ignored"]);
        let output = child.env(OMARCHY_DIR, &dir).env("XDG_STATE_HOME", &dir).env("HOME", &dir).output().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    #[ignore = "needs the environment the test above gives it"]
    fn omarchy_changes_reach_the_look() {
        let Some(dir) = std::env::var_os(OMARCHY_DIR).map(PathBuf::from) else { return };
        let colors = dir.join("omarchy/current/theme/colors.toml");
        std::fs::create_dir_all(colors.parent().unwrap()).unwrap();
        let write = |color: &str| std::fs::write(&colors, format!("background = \"{color}\"")).unwrap();
        std::fs::File::create_new(&colors).expect("the folder holds a theme already");
        write("#101418");
        let mut s = session("omarchy");
        s.state.change_settings(|settings| settings.theme = ThemeMode::Omarchy).unwrap();
        let (view, stop) = (s.view.clone(), AtomicBool::new(false));
        let (events, received) = channel();
        let shows = |text: &str| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !view.status().1.contains(text) {
                assert!(Instant::now() < deadline, "never showed {text}: {}", view.status().1);
                thread::sleep(Duration::from_millis(20));
            }
        };
        thread::scope(|scope| {
            // Ends the session even when an assertion fails.
            let (events, stop) = (events, &stop);
            scope.spawn(move || s.run(&received, stop));
            shows("#ff101418");
            write("#fafafa");
            shows("#fffafafa");
            std::fs::remove_file(&colors).unwrap();
            shows("Could not read Omarchy theme");
            write("#203040");
            shows("#ff203040");
            assert!(view.status().1.contains("\"error\":null"));
            events.send(Event::Stop).unwrap();
        });
    }

    #[test]
    fn a_chosen_output_stays_until_the_default_changes() {
        let mut s = session("chosen");
        s.look(Instant::now(), seen("speaker", None));
        assert_eq!(s.output(), "speaker");
        s.switch_output(2).unwrap();
        s.look(Instant::now(), seen("speaker", Some("usb")));
        assert_eq!(s.output(), "usb");
        s.look(Instant::now(), seen("hdmi", Some("usb")));
        assert_eq!(s.output(), "hdmi");
    }

    #[test]
    fn a_look_from_before_a_choice_does_not_undo_it() {
        let mut s = session("stale");
        s.look(Instant::now(), seen("speaker", Some("speaker")));
        let began = Instant::now();
        std::thread::sleep(Duration::from_millis(5));
        s.switch_output(1).unwrap();
        s.look(began, seen("usb", Some("speaker")));
        assert_eq!(s.output(), "hdmi");
        s.look(Instant::now(), seen("usb", Some("hdmi")));
        assert_eq!(s.output(), "hdmi");
        s.look(Instant::now(), seen("speaker", Some("hdmi")));
        assert_eq!(s.output(), "speaker");
    }

    #[test]
    fn a_refused_output_is_tried_again_after_the_engine_restarts_but_not_after_a_dropout() {
        let mut s = session("dropout");
        let running = |underruns| Some(Status { state: 1, error: None, underruns });
        s.note_engine(running(0));
        s.look(Instant::now(), seen("speaker", Some("speaker")));
        s.snapshot = seen("hdmi", Some("speaker")).unwrap();
        let outputs = ["speaker", "hdmi", "usb"].map(String::from).to_vec();
        s.followed(("hdmi".into(), "hdmi".into(), false, outputs), Err("Could not switch output: busy".into()));
        let mut snapshot = seen("hdmi", Some("speaker")).unwrap();
        for (status, output) in [(running(1), "speaker"), (Some(Status { state: 0, error: None, underruns: 0 }), "hdmi")] {
            s.note_engine(status);
            snapshot.outputs[2].running = !snapshot.outputs[2].running;
            s.look(Instant::now(), Ok(snapshot.clone()));
            assert_eq!(s.output(), output);
        }
    }

    #[test]
    fn a_new_default_that_refused_is_tried_again_only_when_the_choice_changes() {
        let mut s = session("refused");
        s.look(Instant::now(), seen("speaker", Some("speaker")));
        s.snapshot = seen("hdmi", Some("speaker")).unwrap();
        let outputs = ["speaker", "hdmi", "usb"].map(String::from).to_vec();
        s.followed(("hdmi".into(), "hdmi".into(), false, outputs), Err("Could not switch output: busy".into()));
        let mut unrelated = seen("hdmi", Some("speaker")).unwrap();
        unrelated.outputs[2].running = true;
        s.look(Instant::now(), Ok(unrelated.clone()));
        assert_eq!((s.output().as_str(), s.problem()), ("speaker", Some("Could not switch output: busy")));
        s.look(Instant::now(), Ok(Snapshot { outputs: Vec::new(), ..unrelated.clone() }));
        assert_eq!(s.problem(), Some("Could not switch output: busy"));
        s.look(Instant::now(), Ok(unrelated));
        assert_eq!((s.output().as_str(), s.problem()), ("hdmi", None));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn apps_stay_routed_when_the_output_changes() {
        let mut s = session("routed");
        let app = AppStream { id: 1, name: "Player".into(), detail: String::new(), volume: 1.0, mute: false, sink: "speaker".into() };
        s.look(Instant::now(), seen("speaker", Some("speaker")).map(|look| Snapshot { apps: vec![app], ..look }));
        s.switch_output(1).unwrap();
        assert_eq!(commands::status(&s)["apps"][0]["routed"], true);
    }

    #[test]
    fn a_changed_app_does_not_hide_a_new_default_output() {
        let mut s = session("app");
        let with_app = |default: &str| {
            let app = AppStream { id: 1, name: "Player".into(), detail: String::new(), volume: 1.0, mute: false, sink: "speaker".into() };
            seen(default, Some("speaker")).map(|look| Snapshot { apps: vec![app], ..look })
        };
        s.look(Instant::now(), with_app("speaker"));
        let began = Instant::now();
        std::thread::sleep(Duration::from_millis(5));
        s.set_app_mute(0, true).unwrap();
        s.look(began, with_app("hdmi"));
        assert_eq!(s.output(), "hdmi");
        assert!(s.snapshot.apps[0].mute);
        s.look(Instant::now(), with_app("hdmi"));
        assert!(!s.snapshot.apps[0].mute);
    }

    #[test]
    fn the_first_output_opens_its_preset_unless_the_user_chose_one() {
        for (tag, asked, chosen) in [("linked", None, false), ("missing", Some("Nowhere"), false), ("kept", Some("Mine"), true)] {
            let mut s = session(tag);
            s.state.save_as("Linked").unwrap();
            s.state.save_as("Mine").unwrap();
            s.state.set_autoload("speaker", Some("Linked")).unwrap();
            if let Some(name) = asked {
                assert_eq!(commands::answer(&mut s, &json!({"cmd": "select", "name": name}))["ok"], chosen);
            }
            s.look(Instant::now(), Err("not yet".into()));
            s.look(Instant::now(), seen("speaker", None));
            assert_eq!(s.output(), "speaker");
            assert_eq!(s.state.preset().name, if chosen { "Mine" } else { "Linked" });
            std::fs::remove_dir_all(s.mirror.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_command_that_came_too_late_or_while_stopping_changes_nothing() {
        let mut s = session("late");
        let bypass = json!({"cmd": "bypass"});
        let late = Instant::now().checked_sub(REPLY_TIMEOUT).unwrap();
        assert_eq!(s.carry_out(&bypass, late, &AtomicBool::new(false))["error"], "Refect did not answer in time");
        assert_eq!(s.carry_out(&bypass, Instant::now(), &AtomicBool::new(true))["error"], "Refect is shutting down");
        assert!(!s.state.bypass());
        assert_eq!(s.carry_out(&bypass, Instant::now(), &AtomicBool::new(false))["ok"], true);
        assert!(s.state.bypass());
    }

    #[test]
    fn a_problem_shows_in_the_status_until_it_is_gone() {
        let mut s = session("problem");
        let error = |s: &Session| commands::status(s)["error"].clone();
        s.look(Instant::now(), Err("Could not list outputs and apps: broken.".into()));
        assert_eq!(error(&s), "Could not list outputs and apps: broken.");
        s.look(Instant::now(), seen("speaker", None));
        assert_eq!(error(&s), Value::Null);
    }
}
