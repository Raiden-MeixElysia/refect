//! Mutes the default output and plays a quiet tone; needs two outputs.
#![cfg(windows)]

use refect_audio::{AppStream, Handle, SAMPLE_RATE, system};
use refect_dsp::{Band, BandKind, Preset};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::core::HSTRING;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the process of an engine of its own does.
const ROLE: &str = "REFECT_TEST_ROLE";

struct Com;

impl Com {
    fn enter() -> Com {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
        Com
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Fails the test, but only prints while it fails already, so that the engine still restores the mute.
fn check(result: Result<(), String>) {
    match result {
        Err(e) if std::thread::panicking() => eprintln!("cleanup failed: {e}"),
        result => result.unwrap(),
    }
}

fn default_volume() -> IAudioEndpointVolume {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap()
    }
}

fn volume_of(id: &str) -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDevice(&HSTRING::from(id))?.Activate(CLSCTX_ALL, None)
    }
}

fn muted(volume: &IAudioEndpointVolume) -> bool {
    unsafe { volume.GetMute().unwrap().as_bool() }
}

/// Tests that run the engine take turns, since they share the default output.
fn alone() -> MutexGuard<'static, ()> {
    static ENGINE: Mutex<()> = Mutex::new(());
    ENGINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts the output's own mute back, however the test ends.
struct KeptMute(IAudioEndpointVolume, bool);

impl KeptMute {
    fn of(volume: IAudioEndpointVolume) -> KeptMute {
        let was_muted = muted(&volume);
        KeptMute(volume, was_muted)
    }

    /// Also takes the mute off until then.
    fn off(volume: IAudioEndpointVolume) -> KeptMute {
        let kept = KeptMute::of(volume);
        unsafe { kept.0.SetMute(false, std::ptr::null()).unwrap() };
        kept
    }
}

impl Drop for KeptMute {
    fn drop(&mut self) {
        check(unsafe { self.0.SetMute(self.1, std::ptr::null()) }.map_err(|e| e.to_string()));
    }
}

/// Unmutes what a killed engine left muted, by its list in this folder, however the test ends.
struct LeftMuted(PathBuf);

impl Drop for LeftMuted {
    fn drop(&mut self) {
        let unmute = |id: &str| volume_of(id).and_then(|volume| unsafe { volume.SetMute(false, std::ptr::null()) });
        let ids = std::fs::read_to_string(self.0.join("refect/silenced.txt")).map_err(|e| e.to_string());
        // One that fails does not keep the others muted.
        let failed = ids.map(|ids| ids.lines().filter_map(|id| unmute(id).err().map(|e| format!("{id}: {e}"))).collect::<Vec<_>>());
        check(failed.and_then(|failed| if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }));
    }
}

struct Player(Child);

impl Drop for Player {
    fn drop(&mut self) {
        check(self.0.kill().and_then(|()| self.0.wait()).map(|_| ()).map_err(|e| e.to_string()));
    }
}

fn play_tone() -> Player {
    let samples: Vec<u8> = (0..SAMPLE_RATE)
        .map(|i| 0.05 * (std::f32::consts::TAU * 1000.0 * i as f32 / SAMPLE_RATE as f32).sin())
        .flat_map(|v| ((v * i16::MAX as f32) as i16).to_le_bytes())
        .collect();
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1u16, 1].map(u16::to_le_bytes).concat());
    wav.extend([SAMPLE_RATE, SAMPLE_RATE * 2].map(u32::to_le_bytes).concat());
    wav.extend([2u16, 16].map(u16::to_le_bytes).concat());
    wav.extend(b"data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    let path = concat!(env!("CARGO_TARGET_TMPDIR"), "/tone.wav");
    std::fs::write(path, wav).unwrap();
    let script = format!("(New-Object Media.SoundPlayer '{path}').PlayLooping(); Start-Sleep 120");
    Player(Command::new("powershell").args(["-NoProfile", "-Command", &script]).spawn().unwrap())
}

/// Puts an app's volume and mute back, because its session remembers them.
struct Restore(AppStream);

impl Drop for Restore {
    fn drop(&mut self) {
        let volume = system::set_app_volume(self.0.id, self.0.volume);
        let mute = system::set_app_mute(self.0.id, self.0.mute);
        check(volume.and(mute));
    }
}

/// How much louder the output is than the input, in dB.
fn gain(engine: &Handle) -> f32 {
    std::thread::sleep(Duration::from_millis(1500));
    let (mut input, mut output) = (0.0f32, 0.0f32);
    for _ in 0..50 {
        let levels = engine.levels();
        input = input.max(levels.in_peak);
        output = output.max(levels.out_peak);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(input > 1e-3, "the tone did not reach the engine: {:?} {:?}", engine.status(), engine.levels());
    20.0 * (output / input).log10()
}

/// Takes the mute off every output, the default one first, and gives their ids.
fn all_unmuted() -> (Vec<String>, Vec<KeptMute>) {
    let snapshot = system::snapshot().unwrap();
    let ids: Vec<_> = std::iter::once(snapshot.default_sink).chain(snapshot.outputs.into_iter().map(|o| o.name)).collect();
    let outputs = ids.iter().map(|id| KeptMute::off(volume_of(id).unwrap())).collect();
    (ids, outputs)
}

/// Runs `an_engine_of_its_own` as `role` in a new process that keeps its list of muted outputs in `dir`, not in the user's.
fn engine_process(role: &str, dir: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "an_engine_of_its_own", "--ignored", "--nocapture"]).env(ROLE, role).env("LOCALAPPDATA", dir);
    command
}

fn run_engine(role: &str, dir: &Path) {
    let output = engine_process(role, dir).output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    println!("{said}{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success() && said.contains("1 passed"));
}

fn empty_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(dir.join("refect")).unwrap();
    dir
}

#[test]
#[ignore = "runs in the processes that the tests below start"]
fn an_engine_of_its_own() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let _com = Com::enter();
    if role == "listen" {
        return listen();
    }
    let engine = Handle::spawn();
    wait_for("the engine", || engine.status().state != 0);
    assert_eq!(engine.status().state, 1, "{:?}", engine.status());
    match role.as_str() {
        "crash" => std::thread::sleep(Duration::from_secs(60)),
        "choose" => {
            let output = engine.device();
            let list = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("refect/silenced.txt");
            let captured = std::fs::read_to_string(&list).unwrap();
            std::fs::write(&list, format!("{captured}\n{output}")).unwrap();
            let volume = volume_of(&output).unwrap();
            let _kept = KeptMute::of(volume.clone());
            unsafe { volume.SetMute(true, std::ptr::null()).unwrap() };
            engine.set_device(&output).unwrap();
            assert!(!muted(&volume), "Refect plays into an output it left muted");
            assert_eq!(std::fs::read_to_string(&list).unwrap(), captured);
        }
        _ => assert!(!muted(&volume_of(&engine.device()).unwrap())),
    }
}

#[test]
#[ignore = "mutes the default output and kills the engine"]
fn an_output_left_muted_by_a_crash_is_unmuted_by_the_next_run() {
    let _alone = alone();
    let _com = Com::enter();
    let (_, outputs) = all_unmuted();
    let output = &outputs[0];
    let dir = empty_dir("crash");
    let _left = LeftMuted(dir.clone());
    let crashing = Player(engine_process("crash", &dir).spawn().unwrap());
    wait_for("the engine to mute", || muted(&output.0));
    drop(crashing);
    assert!(muted(&output.0), "the crash left nothing to repair");
    run_engine("run", &dir);
    assert!(!muted(&output.0));
}

#[test]
#[ignore = "mutes both outputs"]
fn refect_never_plays_into_an_output_it_left_muted() {
    let _alone = alone();
    let _com = Com::enter();
    let (ids, guards) = all_unmuted();
    let dir = empty_dir("target");
    std::fs::write(dir.join("refect/silenced.txt"), ids.join("\n")).unwrap();
    for output in &guards {
        unsafe { output.0.SetMute(true, std::ptr::null()).unwrap() };
    }
    run_engine("run", &dir);
    assert!(guards.iter().all(|output| !muted(&output.0)));
    run_engine("choose", &dir);
}

#[test]
#[ignore = "mutes the default output and plays a tone"]
fn system_audio_is_equalized_bypassed_and_controlled_per_app() {
    let _alone = alone();
    run_engine("listen", &empty_dir("listen"));
}

fn listen() {
    let before = system::snapshot().unwrap();
    println!("{before:#?}");
    let volume = default_volume();
    let kept = KeptMute::of(volume.clone());
    let engine = Handle::spawn();
    wait_for("the engine", || engine.status().state != 0);
    assert_eq!(engine.status().state, 1, "{:?}", engine.status());
    assert!(muted(&volume));
    assert!(before.outputs.iter().any(|o| o.name == engine.device()));

    let player = play_tone();
    let id = player.0.id();
    let tone = || system::sync_snapshot().unwrap().apps.into_iter().find(|a| a.id == id);
    wait_for("the player", || tone().is_some());
    let restore = Restore(tone().unwrap());
    system::set_app_volume(id, 1.0).unwrap();
    system::set_app_mute(id, false).unwrap();
    assert_eq!(system::snapshot().unwrap().playback_sink, Some(engine.device()));
    wait_for("the tone", || engine.levels().in_peak > 1e-3);
    engine.set_preset(&Preset { name: String::new(), preamp: 0.0, bands: vec![Band::new(1000.0, 6.0, 1.0, BandKind::Peaking)] });
    let equalized = gain(&engine);
    assert!((equalized - 6.0).abs() < 0.5, "expected 6 dB, got {equalized}");
    engine.set_bypass(true);
    let bypassed = gain(&engine);
    assert!(bypassed.abs() < 0.5, "expected 0 dB, got {bypassed}");

    unsafe { volume.SetMute(false, std::ptr::null()).unwrap() };
    wait_for("the mute to return", || muted(&volume));

    let output = engine.device();
    let error = engine.set_device(&before.default_sink).unwrap_err();
    assert!(error.starts_with("Cannot use system default "), "{error}");
    assert!(engine.set_device("missing").is_err());
    engine.set_device(&output).unwrap();
    assert!(gain(&engine).abs() < 0.5, "audio stopped after the switch");

    let (underruns, start) = (engine.status().underruns, Instant::now());
    std::thread::sleep(Duration::from_secs(30));
    println!("{} underruns in {:?}", engine.status().underruns - underruns, start.elapsed());
    assert_eq!(engine.status().underruns, underruns);

    system::set_app_volume(id, 0.5).unwrap();
    system::set_app_mute(id, true).unwrap();
    wait_for("the app volume", || tone().is_some_and(|a| (a.volume - 0.5).abs() < 0.02 && a.mute));
    wait_for("the muted app", || engine.levels().in_peak < 1e-3);

    drop(restore);
    drop(player);
    drop(engine);
    assert_eq!(muted(&volume), kept.1);
}
