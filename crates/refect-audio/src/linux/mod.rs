//! PipeWire backend: a virtual sink named "Refect", its monitor, and playback to the chosen output.

pub mod system;

use crate::devices::{NO_OUTPUT, next_output, unrouted};
use crate::engine::{BLOCK, CHANNELS, Processor, Running, Shared, failed};
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use refect_dsp::SAMPLE_RATE;
use spa::pod::Pod;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering::Release;
use std::sync::{Arc, Mutex};
use std::thread;

pub const SINK_NAME: &str = "refect";

/// The app's handle on the audio engine. Dropping it restores the previous default sink.
pub struct Handle {
    shared: Arc<Shared>,
    orig_default: String,
    device: Mutex<String>,
    /// Stops the audio thread, and the thread itself.
    thread: Option<(pw::channel::Sender<()>, thread::JoinHandle<()>)>,
}

impl Handle {
    /// Starts the engine; whatever stops it is in `status`.
    pub fn spawn() -> Handle {
        let shared = Arc::new(Shared::new());
        let (orig_default, device) = match system::snapshot() {
            Ok(snap) => {
                let device = next_output(&snap, "", true).unwrap_or_default().to_string();
                (snap.default_sink, device)
            }
            Err(error) => {
                shared.fail(error);
                return Handle { shared, orig_default: String::new(), device: Mutex::default(), thread: None };
            }
        };
        let (engine, target) = (shared.clone(), device.clone());
        let (stop, stopped) = pw::channel::channel();
        let spawned = thread::Builder::new().name("refect-audio".into()).spawn(move || {
            let _running = Running(engine.clone());
            if let Err(error) = run(&engine, target, stopped) {
                engine.fail(error);
            }
        });
        let thread = match spawned {
            Ok(thread) => Some((stop, thread)),
            Err(e) => {
                shared.fail(failed("thread", e));
                None
            }
        };
        Handle { shared, orig_default, device: Mutex::new(device), thread }
    }

    /// The meters, readable from any thread.
    pub fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    /// The hardware sink Refect currently plays into.
    pub fn device(&self) -> String {
        self.device.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Plays into another output without restarting the engine.
    pub fn set_device(&self, sink: &str) -> Result<(), String> {
        if sink == SINK_NAME || sink.is_empty() {
            return Err("not an output device".into());
        }
        system::move_playback_to(sink)?;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = sink.to_string();
        Ok(())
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
        let restored = match system::default_sink() {
            Ok(sink) if sink == SINK_NAME && !self.orig_default.is_empty() => system::set_default_sink(&self.orig_default),
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = restored {
            eprintln!("refect: the previous default output was not restored: {e}");
        }
        if let Some((stop, thread)) = self.thread.take() {
            // The send fails only when the thread has already ended.
            let _ = stop.send(());
            if thread.join().is_err() {
                eprintln!("refect: the audio thread panicked");
            }
        }
    }
}

/// Ends the main loop once, with the reason; `Ok` is a requested stop.
#[derive(Clone)]
struct End {
    mainloop: pw::main_loop::MainLoopRc,
    result: Rc<RefCell<Option<Result<(), String>>>>,
}

impl End {
    fn with(&self, result: Result<(), String>) {
        self.result.borrow_mut().get_or_insert(result);
        self.mainloop.quit();
    }
}

fn run(shared: &Arc<Shared>, device: String, stopped: pw::channel::Receiver<()>) -> Result<(), String> {
    if device.is_empty() {
        return Err(NO_OUTPUT.into());
    }
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| failed("main loop", e))?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| failed("context", e))?;
    let core = context.connect_rc(None).map_err(|e| failed("connect", e))?;
    let end = End { mainloop: mainloop.clone(), result: Rc::default() };
    let stop = end.clone();
    let _stop = stopped.attach(mainloop.loop_(), move |()| stop.with(Ok(())));
    let lost = end.clone();
    let _errors = core
        .add_listener_local()
        .error(move |id, _, code, message| lost.with(Err(failed("connection", format!("object {id}, code {code}, {message}")))))
        .register();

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
        .map_err(|e| failed("create sink", e))?;
    if let Some(ended) = roundtrip(&end, &core)? {
        return ended;
    }

    system::set_default_sink(SINK_NAME).map_err(unrouted)?;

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
    .map_err(|e| failed("capture stream", e))?;

    let cap_data = CapData { shared: shared.clone(), l: Vec::with_capacity(BLOCK), r: Vec::with_capacity(BLOCK) };
    let cap_end = end.clone();
    let _cap_listener = cap
        .add_local_listener_with_user_data(cap_data)
        .state_changed(move |_, _, _, state| end_on_error(&cap_end, "capture", state))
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
                data.shared.capture(&data.l[..n], &data.r[..n]);
            }
        })
        .register()
        .map_err(|e| failed("capture listener", e))?;

    let mut params = [Pod::from_bytes(&pod).ok_or_else(|| failed("format", "invalid pod"))?];
    cap.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )
    .map_err(|e| failed("capture connect", e))?;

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
    .map_err(|e| failed("playback stream", e))?;

    let play_data = Processor::new(shared.clone(), SAMPLE_RATE as f32);
    let play_end = end.clone();
    let _play_listener = play
        .add_local_listener_with_user_data(play_data)
        .state_changed(move |_, _, _, state| end_on_error(&play_end, "playback", state))
        .process(|stream, data| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let requested = buffer.requested() as usize;
            let datas = buffer.datas_mut();
            if datas.len() < 2 {
                return;
            }
            let room = datas[0].data().map_or(0, |b| b.len() / 4).min(BLOCK);
            // Zero means the server has no preference.
            let frames = if requested == 0 { room } else { requested.min(room) };
            if frames == 0 {
                return;
            }
            if !data.play(frames) {
                data.shared.underrun();
            }
            let (left, right) = datas.split_at_mut(1);
            write_plane(&mut left[0], &data.l);
            write_plane(&mut right[0], &data.r);
        })
        .register()
        .map_err(|e| failed("playback listener", e))?;

    let mut params = [Pod::from_bytes(&pod).ok_or_else(|| failed("format", "invalid pod"))?];
    play.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )
    .map_err(|e| failed("playback connect", e))?;

    shared.state.store(1, Release);
    mainloop.run();
    end.result.take().unwrap_or_else(|| Err(failed("main loop", "it ended by itself")))
}

fn end_on_error(end: &End, stream: &str, state: pw::stream::StreamState) {
    if let pw::stream::StreamState::Error(cause) = state {
        end.with(Err(failed(stream, cause)));
    }
}

/// Waits until the server has handled everything sent so far; gives the result if the loop ended first.
fn roundtrip(end: &End, core: &pw::core::CoreRc) -> Result<Option<Result<(), String>>, String> {
    let done = Rc::new(Cell::new(false));
    let pending = core.sync(0).map_err(|e| failed("sync", e))?;
    let (reached, mainloop) = (done.clone(), end.mainloop.clone());
    let _listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                reached.set(true);
                mainloop.quit();
            }
        })
        .register();
    loop {
        if let Some(ended) = end.result.take() {
            return Ok(Some(ended));
        }
        if done.get() {
            return Ok(None);
        }
        end.mainloop.run();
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
