//! Takes over the PipeWire server whose process id is in `REFECT_TEST_PIPEWIRE`; `test.yml` starts one.
#![cfg(target_os = "linux")]

use refect_audio::{Handle, SAMPLE_RATE, SINK_NAME, system};
use refect_dsp::{Band, BandKind, Preset};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn test_server() -> String {
    let id = std::env::var("REFECT_TEST_PIPEWIRE").expect("runs only in the isolated session of test.yml");
    assert!(id.parse::<u32>().is_ok_and(|id| id > 1), "{id} is not a process id");
    let name = std::fs::read_to_string(format!("/proc/{id}/comm")).expect("the server runs");
    assert_eq!(name.trim(), "pipewire");
    id
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn play_tone() -> Child {
    let mut player = Command::new("paplay")
        .args(["--raw", "--format=float32le", "--rate=48000", "--channels=2", "--client-name=tone", "--device=speaker"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("paplay starts");
    let mut stdin = player.stdin.take().expect("paplay reads stdin");
    std::thread::spawn(move || {
        for i in 0..SAMPLE_RATE * 30 {
            let v = 0.4 * (std::f32::consts::TAU * 1000.0 * i as f32 / SAMPLE_RATE as f32).sin();
            if stdin.write_all(&[v.to_le_bytes(), v.to_le_bytes()].concat()).is_err() {
                return;
            }
        }
    });
    player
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
    if input < 0.1 {
        let links = Command::new("pw-link").arg("-l").output().unwrap();
        let streams = system::pactl(&["list", "sink-inputs"]).unwrap();
        let state = (engine.status(), engine.levels());
        panic!("the tone did not reach the engine: {state:?}\n{}\n{streams}", String::from_utf8_lossy(&links.stdout));
    }
    20.0 * (output / input).log10()
}

#[test]
#[ignore = "changes the session's audio routing"]
fn system_audio_is_equalized_bypassed_and_controlled_per_app() {
    test_server();
    let before = system::default_sink().unwrap();
    let engine = Handle::spawn();
    wait_for("the engine", || engine.status().state != 0);
    assert_eq!(engine.status().state, 1, "{:?}", engine.status());
    assert_eq!(engine.device(), before);
    wait_for("the default sink", || system::default_sink().unwrap() == SINK_NAME);

    let mut player = play_tone();
    wait_for("the stray stream", || system::snapshot().unwrap().apps.iter().any(|a| a.name == "tone"));
    let snapshot = system::sync_snapshot().unwrap();
    assert_eq!(snapshot.route_error, None);
    assert!(snapshot.apps.iter().all(|a| a.sink == SINK_NAME));
    let boost = Preset { name: String::new(), preamp: 0.0, bands: vec![Band::new(1000.0, 6.0, 1.0, BandKind::Peaking)] };
    engine.set_preset(&boost);
    let equalized = gain(&engine);
    assert!((equalized - 6.0).abs() < 0.5, "expected 6 dB, got {equalized}");
    assert!(engine.spectrum().iter().any(|&bar| bar > 0.5));
    engine.set_bypass(true);
    let bypassed = gain(&engine);
    assert!(bypassed.abs() < 0.5, "expected 0 dB, got {bypassed}");

    engine.set_device("hdmi").unwrap();
    assert_eq!(engine.device(), "hdmi");
    assert_eq!(system::snapshot().unwrap().playback_sink.as_deref(), Some("hdmi"));
    assert!(gain(&engine).abs() < 0.5, "audio stopped after the switch");
    assert!(engine.set_device("missing").is_err());
    assert_eq!(engine.device(), "hdmi");

    let tone = || system::snapshot().unwrap().apps.into_iter().find(|a| a.name == "tone").expect("the player is listed");
    let id = tone().id;
    system::set_app_volume(id, 0.5).unwrap();
    system::set_app_mute(id, true).unwrap();
    wait_for("the app volume", || (tone().volume - 0.5).abs() < 0.02 && tone().mute);
    // The session remembers both for the next stream of the same name.
    system::set_app_volume(id, 1.0).unwrap();
    system::set_app_mute(id, false).unwrap();
    wait_for("the restored volume", || tone().volume > 0.98 && !tone().mute);

    drop(engine);
    let sinks = system::pactl(&["list", "short", "sinks"]).unwrap();
    assert!(!sinks.split_whitespace().any(|word| word == SINK_NAME), "{sinks}");
    player.kill().unwrap();
    player.wait().unwrap();
    wait_for("the previous default sink", || system::default_sink().unwrap() == before);
}

#[test]
#[ignore = "stops the session's PipeWire, so it runs last"]
fn a_lost_server_is_reported() {
    let server = test_server();
    let engine = Handle::spawn();
    wait_for("the engine", || engine.status().state == 1);
    assert!(Command::new("kill").arg(server).status().unwrap().success());
    wait_for("the error", || engine.status().state == 2);
    let error = engine.status().error.unwrap();
    assert!(error.starts_with("Audio engine failed: connection: "), "{error}");
    drop(engine);
    let error = Handle::spawn().status().error.unwrap();
    assert!(error.starts_with("Could not list outputs and apps: "), "{error}");
}

#[test]
#[ignore = "needs a PipeWire session"]
fn looking_is_not_a_change() {
    let changes = system::change_watcher();
    std::thread::sleep(Duration::from_secs(1));
    let before = changes.load(std::sync::atomic::Ordering::Relaxed);
    for _ in 0..10 {
        system::snapshot().unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let counted = changes.load(std::sync::atomic::Ordering::Relaxed) - before;
    assert!(counted < 5, "10 looks counted as {counted} changes");
}
