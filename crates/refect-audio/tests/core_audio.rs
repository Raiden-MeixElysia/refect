//! Captures every app and plays a tone; needs permission to record system audio.
#![cfg(target_os = "macos")]

use refect_audio::{Handle, SAMPLE_RATE, system};
use refect_dsp::{Band, BandKind, Preset};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Player(Child);

impl Drop for Player {
    fn drop(&mut self) {
        match self.0.kill().and_then(|()| self.0.wait()) {
            Err(e) if std::thread::panicking() => eprintln!("cleanup failed: {e}"),
            ended => drop(ended.unwrap()),
        }
    }
}

fn play_tone() -> Player {
    let samples: Vec<u8> = (0..SAMPLE_RATE * 90)
        .map(|i| 0.2 * (std::f32::consts::TAU * 1000.0 * i as f32 / SAMPLE_RATE as f32).sin())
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
    Player(Command::new("afplay").arg(path).spawn().unwrap())
}

/// The median input and output peaks over one second, since a gap ends in a single spike.
fn peaks(engine: &Handle) -> (f32, f32) {
    std::thread::sleep(Duration::from_millis(1500));
    let (mut input, mut output) = (Vec::new(), Vec::new());
    for _ in 0..51 {
        let levels = engine.levels();
        input.push(levels.in_peak);
        output.push(levels.out_peak);
        std::thread::sleep(Duration::from_millis(20));
    }
    input.sort_by(f32::total_cmp);
    output.sort_by(f32::total_cmp);
    (input[25], output[25])
}

/// How much louder the output is than the input, in dB.
fn gain(engine: &Handle) -> f32 {
    let (input, output) = peaks(engine);
    assert!(input > 0.05, "the tone did not reach the engine: {:?} {:?}", engine.status(), engine.levels());
    20.0 * (output / input).log10()
}

#[test]
#[ignore = "captures the sound of every app"]
fn system_audio_is_equalized_bypassed_and_controlled_per_app() {
    let before = system::snapshot().unwrap();
    println!("{before:#?}");
    let engine = Handle::spawn();
    // Refused whether or not the engine has started by now.
    assert!(engine.set_device("missing").is_err());
    wait_for("the engine", || engine.status().state != 0);
    assert_eq!(engine.status().state, 1, "{:?}", engine.status());
    assert_eq!(engine.device(), before.default_sink);

    let player = play_tone();
    let id = player.0.id();
    let tone = || system::sync_snapshot().unwrap().apps.into_iter().find(|a| a.id == id);
    wait_for("the player", || tone().is_some());
    assert_eq!(tone().unwrap().name, "afplay");
    engine.set_preset(&Preset { name: String::new(), preamp: 0.0, bands: vec![Band::new(1000.0, 6.0, 1.0, BandKind::Peaking)] });
    let equalized = gain(&engine);
    assert!((equalized - 6.0).abs() < 0.5, "expected 6 dB, got {equalized}");
    engine.set_bypass(true);
    let bypassed = gain(&engine);
    assert!(bypassed.abs() < 0.5, "expected 0 dB, got {bypassed}");

    let full = peaks(&engine).0;
    system::set_app_volume(id, 0.5).unwrap();
    let half = peaks(&engine).0;
    assert!((half / full - 0.5).abs() < 0.05, "{half} is not half of {full}");
    system::set_app_mute(id, true).unwrap();
    assert!(peaks(&engine).0 < 1e-3);
    assert!(tone().is_some_and(|a| a.volume == 0.5 && a.mute));
    system::set_app_mute(id, false).unwrap();
    system::set_app_volume(id, 1.0).unwrap();
    assert!((peaks(&engine).0 / full - 1.0).abs() < 0.05);
    assert!(system::set_app_volume(999_999, 0.5).is_err());
    assert!(system::set_app_volume(std::process::id(), 0.5).is_err());

    assert!(engine.set_device("missing").is_err());
    engine.set_device(&before.default_sink).unwrap();
    assert!(gain(&engine).abs() < 0.5, "audio stopped after the route was rebuilt");
    assert_eq!(system::sync_snapshot().unwrap().route_error, None);
    assert!(!system::snapshot().unwrap().outputs.iter().any(|o| o.name.starts_with("refect-")));
    println!("{} underruns", engine.status().underruns);

    drop(engine);
    assert!(system::set_app_volume(id, 0.5).unwrap_err().contains("not running"));
    assert_eq!(system::snapshot().unwrap().playback_sink, None);

    let started = Instant::now();
    drop(Handle::spawn());
    assert!(started.elapsed() < Duration::from_secs(5), "stopping waited for the start");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(system::snapshot().unwrap().playback_sink, None);
    drop(player);
}

#[test]
#[ignore = "expects permission to be denied"]
fn missing_permission_is_reported() {
    let engine = Handle::spawn();
    wait_for("the engine", || engine.status().state == 1);
    let _player = play_tone();
    wait_for("the report", || system::sync_snapshot().unwrap().route_error.is_some());
    let error = system::sync_snapshot().unwrap().route_error.unwrap();
    assert!(error.starts_with("No system audio received."), "{error}");
}
