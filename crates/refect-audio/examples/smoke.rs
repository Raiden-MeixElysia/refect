//! End-to-end check against the running PipeWire server.
//!
//! `cargo run -p refect-audio --example smoke` creates the Refect sink, plays a 1 kHz sine into it
//! with `paplay`, and checks that the engine captures it and that a +6 dB bell at 1 kHz makes the
//! monitored output peak about 6 dB hotter than the flat preset. Run it in a quiet session.

use refect_audio::{Handle, SINK_NAME};
use refect_dsp::{Band, BandKind, Preset};
use std::time::{Duration, Instant};

fn flat(name: &str, bell_gain: f32) -> Preset {
    Preset {
        name: name.into(),
        preamp: 0.0,
        bands: vec![Band::new(1000.0, bell_gain, 1.0, BandKind::Peaking)],
    }
}

fn wav_sine(path: &str, hz: f32, seconds: f32) -> std::io::Result<()> {
    let rate = 48_000u32;
    let n = (rate as f32 * seconds) as u32;
    let mut samples = Vec::with_capacity(n as usize * 2);
    for i in 0..n {
        let v = (0.4 * (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin() * 32767.0) as i16;
        samples.extend_from_slice(&v.to_le_bytes());
        samples.extend_from_slice(&v.to_le_bytes());
    }
    let data_len = samples.len() as u32;
    let mut w = Vec::with_capacity(44 + samples.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 4).to_le_bytes());
    w.extend_from_slice(&4u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    w.extend_from_slice(&samples);
    std::fs::write(path, w)
}

fn main() {
    let dir = std::env::temp_dir().join("refect-smoke");
    let _ = std::fs::create_dir_all(&dir);
    let tone = dir.join("sine1k.wav");
    wav_sine(tone.to_str().unwrap(), 1000.0, 6.0).expect("write tone");

    let h = Handle::spawn();
    println!("device: {}", h.device());
    for _ in 0..100 {
        let st = h.status();
        if st.state != 0 {
            println!("status: {st:?}");
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(h.status().state, 1, "engine failed to start: {:?}", h.status());

    let out = std::process::Command::new("pactl").args(["list", "short", "sink-inputs"]).output().expect("pactl");
    println!("--- sink-inputs ---\n{}", String::from_utf8_lossy(&out.stdout));
    let out = std::process::Command::new("pactl").args(["list", "short", "source-outputs"]).output().expect("pactl");
    println!("--- source-outputs ---\n{}", String::from_utf8_lossy(&out.stdout));

    let mut measure = |preset: Preset| -> f32 {
        h.set_preset(&preset);
        std::thread::sleep(Duration::from_millis(200));
        let mut child = std::process::Command::new("paplay")
            .args(["--device", SINK_NAME, "--raw", "--format=float32le", "--rate=48000", "--channels=2"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("paplay");
        let mut stdin = child.stdin.take().unwrap();
        use std::io::Write;
        let n = 48_000 * 3;
        for i in 0..n {
            let v = 0.4 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin();
            let b = v.to_le_bytes();
            for _ in 0..2 {
                let _ = stdin.write_all(&b);
            }
        }
        drop(stdin);
        let mut peak = 0.0f32;
        let mut out_peak = 0.0f32;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(2000) {
            let l = h.levels();
            peak = peak.max(l.in_peak);
            out_peak = out_peak.max(l.out_peak);
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        println!("preset {:>10}: in_peak {peak:.4} out_peak {out_peak:.4} ratio {:.2} dB", preset.name, 20.0 * (out_peak / peak.max(1e-9)).log10());
        out_peak / peak.max(1e-9)
    };

    let flat_ratio = measure(flat("flat", 0.0));
    let boost_ratio = measure(flat("+6 dB @ 1 kHz", 6.0));
    let l = h.levels();
    println!("frames captured: {} underruns: {}", l.frames, h.status().underruns);
    assert!(l.frames > 0, "no audio reached the engine");
    let diff_db = 20.0 * (boost_ratio / flat_ratio).log10();
    println!("EQ difference: {diff_db:.2} dB (expected ~6)");
    assert!((diff_db - 6.0).abs() < 1.0, "EQ did not apply ~6 dB: {diff_db}");
    println!("SMOKE OK");
}
