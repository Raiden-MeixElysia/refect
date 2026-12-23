//! Mutes the default output and plays a quiet tone; needs two outputs.
#![cfg(windows)]

use refect_audio::{AppStream, Handle, SAMPLE_RATE, system};
use refect_dsp::{Band, BandKind, Preset};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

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

fn muted(volume: &IAudioEndpointVolume) -> bool {
    unsafe { volume.GetMute().unwrap().as_bool() }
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

#[test]
#[ignore = "mutes the default output and plays a tone"]
fn system_audio_is_equalized_bypassed_and_controlled_per_app() {
    let _com = Com::enter();
    let before = system::snapshot().unwrap();
    println!("{before:#?}");
    let volume = default_volume();
    let was_muted = muted(&volume);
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
    assert_eq!(muted(&volume), was_muted);
}
