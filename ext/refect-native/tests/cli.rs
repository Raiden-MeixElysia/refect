//! The real `refect-cli` (its path in `REFECT_CLI`) against a session without audio, over the real channel.

use refect_core::appearance::Surroundings;
use refect_core::state::State;
use refect_native::session::{Running, Session};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn cli(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(std::env::var_os("REFECT_CLI").expect("REFECT_CLI names the client"));
    for name in ["APPDATA", "XDG_CONFIG_HOME"] {
        command.env(name, home);
    }
    command.arg("--json").args(args).output().unwrap()
}

fn ask(home: &Path, args: &[&str]) -> Value {
    let output = cli(home, args);
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success() && reply["ok"] == true, "{args:?} answered {reply}");
    reply["data"].clone()
}

fn mirrored(path: &PathBuf, wanted: &Value) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let mirror = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if mirror.as_ref().is_some_and(|m| m["ok"] == true && m["data"] == *wanted) {
            return;
        }
        assert!(Instant::now() < deadline, "the mirror still holds {mirror:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs REFECT_CLI and no running Refect"]
fn the_client_drives_a_running_session() {
    let home = std::env::temp_dir().join(format!("refect-cli-{}", std::process::id()));
    let dir = home.join("refect");
    std::fs::create_dir_all(&dir).unwrap();
    let mirror = dir.join("status.json");
    let start = || {
        let around = Surroundings { system_dark: true, reduced_motion: false };
        Running::start(Session::new(State::open(dir.clone()), mirror.clone(), around), false)
    };
    let stopped = cli(&home, &["status"]);
    assert_eq!(stopped.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stopped.stdout).contains("Refect is not running."));

    let running = start().unwrap().unwrap();
    assert!(start().unwrap().is_none());
    let ping: Value = serde_json::from_str(&refect_core::control::request(r#"{"cmd":"ping"}"#, Duration::from_secs(4)).unwrap()).unwrap();
    assert_eq!(ping["data"], serde_json::json!({"pong": true, "pid": std::process::id()}));
    mirrored(&mirror, &ask(&home, &["status"]));
    ask(&home, &["install", "Sennheiser", "HD", "600"]);
    let status = ask(&home, &["preset", "hd 600"]);
    assert_eq!(status["preset"]["name"], "Sennheiser HD 600");
    mirrored(&mirror, &status);
    assert_eq!(ask(&home, &["bypass", "on"])["bypass"], true);
    assert_eq!(ask(&home, &["band", "2", "--gain", "4", "--type", "lo-shelf"])["preset"]["bands"][1]["kind_key"], "lo-shelf");
    assert_eq!(ask(&home, &["create", "Bass lift", "--band", "60,4,0.7,lo-shelf"])["app_notified"], true);
    assert_eq!(ask(&home, &["preset", "Bass"])["preset"]["group"], "My presets");
    assert_eq!(ask(&home, &["appearance"]), ask(&home, &["status"])["appearance"]);
    assert_eq!(ask(&home, &["catalog"])["presets"].as_array().unwrap().iter().filter(|p| p["installed"] == true).count(), 1);
    let wrong = cli(&home, &["preset", "zzz"]);
    assert_eq!(String::from_utf8_lossy(&wrong.stdout).trim(), r#"{"error":"no preset matching \"zzz\"","ok":false}"#);

    drop(running);
    assert_eq!(serde_json::from_slice::<Value>(&cli(&home, &["status"]).stdout).unwrap()["ok"], false);
    #[cfg(not(target_os = "macos"))]
    opening_tells_which_refect_answers(&home);
    std::fs::remove_dir_all(&home).unwrap();
}

/// How long this program stays when `open` starts it in place of Refect, in milliseconds.
#[cfg(not(target_os = "macos"))]
const STAND_IN: &str = "REFECT_TEST_STAND_IN";

/// Exits well without ever answering, as a second Refect does.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_stand_in_for_refect() {
    if let Ok(stay) = std::env::var(STAND_IN) {
        std::thread::sleep(Duration::from_millis(stay.parse().unwrap()));
    }
}

#[cfg(not(target_os = "macos"))]
fn open(home: &Path, stay: &str) -> Value {
    let mut command = Command::new(std::env::var_os("REFECT_CLI").unwrap());
    command.env("REFECT_BIN", std::env::current_exe().unwrap()).env(STAND_IN, stay).env("XDG_CONFIG_HOME", home);
    serde_json::from_slice(&command.args(["--json", "open"]).output().unwrap().stdout).unwrap()
}

#[cfg(not(target_os = "macos"))]
fn opening_tells_which_refect_answers(home: &Path) {
    use refect_core::control::{Listener, Server};
    use refect_core::instance::Instance;
    use std::sync::atomic::{AtomicBool, Ordering};
    let serve = |slow: bool| {
        let slow = AtomicBool::new(slow);
        let answer = move |_: &str| {
            if slow.swap(false, Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(5));
            }
            r#"{"ok":true,"data":{"pong":true,"pid":1}}"#.to_string()
        };
        Server::start(Listener::bind().unwrap(), answer, |e| panic!("listening ended: {e}")).unwrap()
    };
    let asked = serde_json::json!({"ok": true, "data": {"running": true, "launched": false}});
    let slow = serve(true);
    assert_eq!(open(home, "0"), asked, "a slow Refect is no new one");
    drop(slow);
    let quit = open(home, "0");
    assert_eq!(quit["error"], "Refect exited while opening and is no longer running.");
    let stuck = open(home, "12000");
    assert_eq!(stuck["error"], "Could not confirm that Refect is ready within 8 seconds.");
    std::thread::scope(|scope| {
        let opened = scope.spawn(|| open(home, "3000"));
        std::thread::sleep(Duration::from_secs(1));
        let _first = serve(false);
        assert_eq!(opened.join().unwrap(), asked, "another Refect was first");
    });
    let _held = Instance::take(&refect_core::paths::run_dir().unwrap()).unwrap().unwrap();
    let began = Instant::now();
    assert!(open(home, "0")["error"].as_str().unwrap().starts_with("Could not confirm whether Refect is running"));
    assert!((7..10).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
    let mute = |_: &str| -> String {
        std::thread::sleep(Duration::from_secs(5));
        String::new()
    };
    let _mute = Server::start(Listener::bind().unwrap(), mute, |e| panic!("listening ended: {e}")).unwrap();
    let began = Instant::now();
    assert!(open(home, "0")["error"].as_str().unwrap().starts_with("Could not confirm whether Refect is running"));
    assert!((7..10).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
}

#[cfg(target_os = "linux")]
fn pactl(args: &[&str]) -> String {
    let output = Command::new("pactl").args(args).output().unwrap();
    assert!(output.status.success(), "pactl {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim().into()
}

/// The id of Refect's playback stream and the id of the output it plays into.
#[cfg(target_os = "linux")]
fn playback() -> Option<(String, String)> {
    let inputs: Value = serde_json::from_str(&pactl(&["-f", "json", "list", "sink-inputs"])).unwrap();
    let stream = inputs.as_array()?.iter().find(|i| i["properties"]["node.name"] == "refect-playback")?;
    Some((stream["index"].to_string(), stream["sink"].to_string()))
}

#[cfg(target_os = "linux")]
fn sink_id(name: &str) -> String {
    let sinks = pactl(&["list", "short", "sinks"]);
    let line = sinks.lines().find(|line| line.split('\t').nth(1) == Some(name)).unwrap();
    line.split('\t').next().unwrap().into()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "takes over the session's audio"]
fn a_chosen_output_is_kept_and_the_default_comes_back() {
    std::env::var("REFECT_TEST_PIPEWIRE").expect("runs only in the isolated session of test.yml");
    let home = std::env::temp_dir().join(format!("refect-live-{}", std::process::id()));
    let dir = home.join("refect");
    std::fs::create_dir_all(&dir).unwrap();
    let around = Surroundings { system_dark: true, reduced_motion: false };
    let session = Session::new(State::open(dir.clone()), dir.join("status.json"), around);
    let default = pactl(&["get-default-sink"]);
    let running = Running::start(session, true).unwrap().unwrap();
    let wait = |what: &str, ready: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(12);
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}: {}", ask(&home, &["status"]));
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait("the engine", &|| ask(&home, &["status"])["engine"] == "running" && playback().is_some());
    ask(&home, &["output", "auto", "off"]);
    assert_eq!(ask(&home, &["output", "hdmi"])["output"], "hdmi");
    wait("the switch", &|| playback().is_some_and(|(_, sink)| sink == sink_id("hdmi")));
    pactl(&["move-sink-input", &playback().unwrap().0, "speaker"]);
    assert_eq!(playback().unwrap().1, sink_id("speaker"));
    wait("the return", &|| playback().is_some_and(|(_, sink)| sink == sink_id("hdmi")));
    drop(running);
    assert_eq!(pactl(&["get-default-sink"]), default);
    std::fs::remove_dir_all(&home).unwrap();
}
