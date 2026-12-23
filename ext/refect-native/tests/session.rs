//! Commands against a session without audio.

use refect_audio::{AppStream, OutputDevice, Snapshot};
use refect_core::appearance::Surroundings;
use refect_core::state::State;
use refect_native::commands::answer;
use refect_native::session::Session;
use serde_json::{Value, json};
use std::path::PathBuf;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn session(tag: &str) -> (Folder, Session) {
    let dir = std::env::temp_dir().join(format!("refect-session-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let around = Surroundings { system_dark: true, reduced_motion: false };
    let mut session = Session::new(State::open(dir.clone()), dir.join("status.json"), around);
    let output = |name: &str| OutputDevice { name: name.into(), label: format!("{name} label"), detail: String::new(), running: false };
    session.snapshot = Snapshot {
        outputs: ["speaker", "hdmi", "usb"].map(output).into(),
        apps: vec![AppStream { id: 42, name: "Player".into(), detail: String::new(), volume: 1.0, mute: false, sink: "speaker".into() }],
        playback_sink: None,
        default_sink: "speaker".into(),
        route_error: None,
    };
    (Folder(dir), session)
}

fn ask(session: &mut Session, command: Value) -> Value {
    let reply = answer(session, &command);
    assert_eq!(reply["ok"], true, "{command} answered {reply}");
    reply["data"].clone()
}

fn refuse(session: &mut Session, command: Value) -> String {
    let reply = answer(session, &command);
    assert_eq!(reply["ok"], false, "{command} answered {reply}");
    reply["error"].as_str().unwrap().into()
}

fn keys(value: &Value) -> Vec<&str> {
    value.as_object().unwrap().keys().map(String::as_str).collect()
}

#[test]
fn status_keeps_every_field_the_panel_and_scripts_read() {
    let (_folder, mut s) = session("fields");
    ask(&mut s, json!({"cmd": "install", "name": "Sennheiser HD 600"}));
    let status = ask(&mut s, json!({"cmd": "select", "name": "hd 600"}));
    assert_eq!(
        keys(&status),
        [
            "appearance", "apps", "auto_output", "auto_preamp", "autoload", "bypass", "engine", "error", "library", "output",
            "output_label", "outputs", "preset", "preset_list", "underruns"
        ]
    );
    assert_eq!(keys(&status["preset"]), ["bands", "current", "group", "modified", "name", "preamp"]);
    assert_eq!(keys(&status["preset"]["bands"][0]), ["freq", "gain", "index", "kind", "kind_key", "on", "q"]);
    assert_eq!(keys(&status["outputs"][0]), ["detail", "index", "label", "name", "running", "selected"]);
    assert_eq!(keys(&status["apps"][0]), ["detail", "id", "mute", "name", "routed", "sink", "volume"]);
    assert_eq!(keys(&status["library"][0]), ["active", "group", "group_key", "index", "modified", "name"]);
    assert_eq!(status["preset_list"], json!({"filter": "all", "sort": "library", "compact": true}));
    assert_eq!(status["engine"], "disabled");
    assert_eq!(status["library"][0]["group_key"], "autoeq");
}

#[test]
fn presets_are_found_by_name_part_and_problems_are_told_apart() {
    let (_folder, mut s) = session("find");
    assert!(refuse(&mut s, json!({"cmd": "select", "name": "HD 600"})).contains("is not installed; run `refect-cli install"));
    assert_eq!(refuse(&mut s, json!({"cmd": "select", "name": "zzz"})), "no preset matching \"zzz\"");
    assert_eq!(refuse(&mut s, json!({"cmd": "select"})), "preset name is required");
    assert!(refuse(&mut s, json!({"cmd": "install", "name": "sennheiser"})).starts_with("ambiguous preset"));
    assert_eq!(refuse(&mut s, json!({"cmd": "dance"})), "unknown command \"dance\"");
    assert_eq!(refuse(&mut s, json!([])), "unknown command \"\"");
}

#[test]
fn edits_drafts_and_saving_go_through() {
    let (_folder, mut s) = session("edit");
    assert_eq!(refuse(&mut s, json!({"cmd": "reset"})), "no preset is selected to reset");
    assert_eq!(refuse(&mut s, json!({"cmd": "save"})), "a name is required to save a new preset");
    let status = ask(&mut s, json!({"cmd": "band", "index": 2, "freq": 105, "gain": 4, "q": 0.7, "kind": "lo-shelf"}));
    assert_eq!(status["preset"]["bands"][1]["kind_key"], "lo-shelf");
    for index in [0, 11] {
        assert_eq!(refuse(&mut s, json!({"cmd": "band", "index": index, "gain": 1})), "band index must be between 1 and 10");
    }
    let status = ask(&mut s, json!({"cmd": "save", "name": "Mine"}));
    assert_eq!((&status["preset"]["group"], &status["preset"]["modified"]), (&json!("My presets"), &json!(false)));
    assert_eq!(ask(&mut s, json!({"cmd": "preamp", "db": -6}))["preset"]["modified"], true);
    assert_eq!(ask(&mut s, json!({"cmd": "revert", "name": "mine"}))["preset"]["modified"], false);
    ask(&mut s, json!({"cmd": "band", "index": 1, "gain": 2}));
    assert_eq!(ask(&mut s, json!({"cmd": "save"}))["preset"]["bands"][0]["gain"], 2.0);
}

#[test]
fn switches_toggle_without_a_value_and_obey_one() {
    let (_folder, mut s) = session("toggle");
    for (cmd, key) in [("bypass", "bypass"), ("auto-preamp", "auto_preamp"), ("auto-output", "auto_output")] {
        let before = ask(&mut s, json!({"cmd": "status"}))[key].as_bool().unwrap();
        assert_eq!(ask(&mut s, json!({"cmd": cmd}))[key], !before);
        assert_eq!(ask(&mut s, json!({"cmd": cmd, "on": before}))[key], before);
        assert_eq!(ask(&mut s, json!({"cmd": cmd, "on": before}))[key], before);
    }
}

#[test]
fn outputs_switch_by_name_number_and_turn_and_open_their_link() {
    let (_folder, mut s) = session("outputs");
    assert_eq!(ask(&mut s, json!({"cmd": "output", "name": "HDMI label"}))["output"], "hdmi");
    ask(&mut s, json!({"cmd": "save", "name": "Mine"}));
    assert_eq!(ask(&mut s, json!({"cmd": "autoload", "preset": "mine"}))["autoload"], json!({"hdmi": "Mine"}));
    assert_eq!(ask(&mut s, json!({"cmd": "output", "name": "3"}))["output"], "usb");
    assert_eq!(ask(&mut s, json!({"cmd": "output", "next": true}))["output"], "speaker");
    ask(&mut s, json!({"cmd": "install", "name": "Sennheiser HD 600"}));
    ask(&mut s, json!({"cmd": "select", "name": "HD 600"}));
    let status = ask(&mut s, json!({"cmd": "output", "next": true}));
    assert_eq!((&status["output_label"], &status["preset"]["name"]), (&json!("hdmi label"), &json!("Mine")));
    assert_eq!(refuse(&mut s, json!({"cmd": "output", "name": "4"})), "no output numbered 4");
    assert_eq!(refuse(&mut s, json!({"cmd": "output", "name": "tv"})), "no output matching \"tv\"");
    assert_eq!(ask(&mut s, json!({"cmd": "autoload", "clear": true}))["autoload"], json!({}));
}

#[test]
fn apps_change_by_id() {
    let (_folder, mut s) = session("apps");
    assert_eq!(ask(&mut s, json!({"cmd": "app-mute", "id": 42}))["apps"][0]["mute"], true);
    assert_eq!(ask(&mut s, json!({"cmd": "app-volume", "id": 42, "volume": 7}))["apps"][0]["volume"], 1.0);
    assert_eq!(refuse(&mut s, json!({"cmd": "app-mute", "id": 4294967338u64})), "no app stream with id 4294967338");
    assert_eq!(refuse(&mut s, json!({"cmd": "app-volume", "id": 42})), "volume must be a finite number between 0 and 1");
}

#[test]
fn the_error_follows_the_presets_and_links_as_they_are() {
    let (folder, mut s) = session("errors");
    let gone = "Could not find preset Gone for speaker.";
    ask(&mut s, json!({"cmd": "output", "name": "speaker"}));
    s.state.set_autoload("speaker", Some("Gone")).unwrap();
    assert_eq!(ask(&mut s, json!({"cmd": "bypass"}))["error"], gone);
    assert_eq!(ask(&mut s, json!({"cmd": "autoload", "off": true}))["error"], Value::Null);
    let presets = folder.0.join("presets");
    std::fs::create_dir_all(&presets).unwrap();
    std::fs::write(presets.join("broken.json"), "{").unwrap();
    assert!(ask(&mut s, json!({"cmd": "rescan"}))["error"].as_str().unwrap().contains("broken.json"));
    std::fs::remove_dir_all(&presets).unwrap();
    std::fs::write(&presets, "").unwrap();
    let unreadable = refuse(&mut s, json!({"cmd": "rescan"}));
    assert_eq!(ask(&mut s, json!({"cmd": "bypass"}))["error"], unreadable);
}
