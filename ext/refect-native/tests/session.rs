//! Commands against a session without audio.

use refect_audio::{AppStream, OutputDevice, Snapshot};
use refect_core::appearance::Surroundings;
use refect_core::state::State;
use refect_core::settings::Settings;
use refect_native::commands::{answer, look};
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
            "appearance", "apps", "auto_output", "auto_preamp", "autoload", "bypass", "creating", "engine", "error", "library", "linked",
            "look", "output", "output_label", "outputs", "preset", "preset_list", "underruns"
        ]
    );
    assert_eq!(keys(&status["preset"]), ["bands", "current", "group", "modified", "name", "opened", "preamp"]);
    assert_eq!(keys(&status["preset"]["bands"][0]), ["freq", "gain", "index", "kind", "kind_key", "on", "q"]);
    assert_eq!(keys(&status["outputs"][0]), ["detail", "index", "label", "name", "running", "selected"]);
    assert_eq!(keys(&status["apps"][0]), ["detail", "id", "mute", "name", "routed", "sink", "volume"]);
    assert_eq!(keys(&status["library"][0]), ["active", "catalog_id", "file", "group", "group_key", "index", "modified", "name", "preamp", "revision"]);
    assert_eq!(status["preset_list"], json!({"filter": "all", "sort": "library", "compact": true, "shown": [0], "counts": [1, 1, 0, 1]}));
    assert_eq!(status["engine"], "disabled");
    assert_eq!(status["library"][0]["group_key"], "autoeq");
}

#[test]
fn look_settings_change_together_or_not_at_all() {
    let (folder, mut s) = session("look");
    let status = ask(&mut s, json!({"cmd": "settings", "set": {"theme": "light", "theme_pack": "", "accent": "rose", "viz": "line"}}));
    assert_eq!(status["look"]["accent"], "rose");
    assert_eq!((&status["appearance"]["dark"], &status["appearance"]["theme_pack"]), (&json!(false), &json!("")));
    assert_eq!(refuse(&mut s, json!({"cmd": "settings", "set": {"theme_pack": "gone"}})), "Could not find theme gone.");
    refuse(&mut s, json!({"cmd": "settings", "set": {"viz": "bars", "accent": "plaid"}}));
    refuse(&mut s, json!({"cmd": "settings", "set": {"viz": "bars", "autoload": {}}}));
    refuse(&mut s, json!({"cmd": "settings"}));
    assert_eq!(State::open(folder.0.clone()).settings(), s.state.settings());
    assert_eq!(ask(&mut s, json!({"cmd": "status"}))["look"]["viz"], "line");
    refuse(&mut s, json!({"cmd": "settings", "set": {"user_scale": 9}}));
    let reset = ask(&mut s, json!({"cmd": "settings", "set": look(&Settings::default())}));
    let mut expected = s.state.settings().clone();
    expected.reset_look();
    assert_eq!(s.state.settings(), &expected);
    assert_eq!((&reset["look"]["viz"], &reset["look"]["theme_pack"]), (&json!("bars"), &json!("vercel")));
}

#[test]
fn the_open_preset_is_linked_to_the_output_the_window_shows() {
    let (_folder, mut s) = session("open-link");
    let link = |output: &str| json!({"cmd": "autoload", "open": true, "output": output});
    ask(&mut s, json!({"cmd": "new", "from": "flat"}));
    assert_eq!(refuse(&mut s, link("hdmi")), "Save this preset before linking it to an output.");
    ask(&mut s, json!({"cmd": "save", "name": "Desk"}));
    ask(&mut s, link("hdmi"));
    assert_eq!(ask(&mut s, link("usb"))["autoload"], json!({"hdmi": "Desk", "usb": "Desk"}));
    let left = ask(&mut s, json!({"cmd": "autoload", "off": true, "output": "hdmi"}));
    assert_eq!(left["autoload"], json!({"usb": "Desk"}));
    refuse(&mut s, json!({"cmd": "autoload", "off": true, "output": 123}));
    refuse(&mut s, json!({"cmd": "autoload", "off": true, "output": ""}));
    assert_eq!(s.state.settings().autoload.len(), 1);
}

#[test]
fn only_the_preset_a_link_opens_counts_as_linked() {
    let (folder, mut s) = session("linked");
    ask(&mut s, json!({"cmd": "output", "name": "usb"}));
    let link = json!({"cmd": "autoload", "open": true, "output": "usb"});
    assert_eq!(ask(&mut s, link.clone())["autoload"], json!({"usb": "Flat"}));
    ask(&mut s, json!({"cmd": "save", "name": "Écho"}));
    assert_eq!(ask(&mut s, link.clone())["linked"], true);
    assert_eq!(ask(&mut s, json!({"cmd": "save", "name": "écho"}))["linked"], false);
    let file = |s: &Session| s.state.entries()[s.state.current().unwrap()].file().unwrap().to_string();
    std::fs::remove_file(folder.0.join("presets").join(file(&s))).unwrap();
    assert_eq!(refuse(&mut s, link), "Preset écho is no longer available.");
    assert_eq!(ask(&mut s, json!({"cmd": "status"}))["linked"], false);
}

#[test]
fn only_the_untouched_built_in_flat_response_is_linked_as_flat() {
    let (folder, mut s) = session("flat");
    let link = json!({"cmd": "autoload", "open": true, "output": "usb"});
    ask(&mut s, json!({"cmd": "band", "index": 1, "gain": 5}));
    assert_eq!(refuse(&mut s, link.clone()), "Save this preset before linking it to an output.");
    ask(&mut s, json!({"cmd": "save", "name": "Flat"}));
    ask(&mut s, json!({"cmd": "new", "from": "copy"}));
    std::fs::remove_file(folder.0.join("presets/flat.json")).unwrap();
    ask(&mut s, json!({"cmd": "rescan"}));
    ask(&mut s, json!({"cmd": "cancel-new"}));
    assert_eq!(refuse(&mut s, link), "Preset Flat is no longer available.");
    assert!(s.state.settings().autoload.is_empty());
}

#[test]
fn a_preset_behind_another_of_its_name_is_not_linked() {
    let (folder, mut s) = session("shadowed");
    ask(&mut s, json!({"cmd": "save", "name": "Desk"}));
    let presets = folder.0.join("presets");
    std::fs::copy(presets.join("desk.json"), presets.join("z.json")).unwrap();
    ask(&mut s, json!({"cmd": "rescan"}));
    ask(&mut s, json!({"cmd": "select", "name": "Desk", "file": "z.json"}));
    let refusal = refuse(&mut s, json!({"cmd": "autoload", "open": true, "output": "usb"}));
    assert!(refusal.starts_with("Could not link Desk: another preset with this name comes first."), "{refusal}");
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
fn the_preset_list_is_filtered_and_sorted_by_command() {
    let (_folder, mut s) = session("list");
    for (name, db) in [("Bravo", -1), ("Alpha", -9)] {
        ask(&mut s, json!({"cmd": "new", "from": "flat"}));
        ask(&mut s, json!({"cmd": "preamp", "db": db}));
        ask(&mut s, json!({"cmd": "save", "name": name}));
    }
    let shown = |status: &Value| -> Vec<String> {
        let named = |i: &Value| status["library"].as_array().unwrap().iter().find(|p| p["index"] == *i).unwrap()["name"].as_str().unwrap().to_owned();
        status["preset_list"]["shown"].as_array().unwrap().iter().map(named).collect()
    };
    let mine = ask(&mut s, json!({"cmd": "preset-list", "filter": "mine", "sort": "name"}));
    assert_eq!(shown(&mine), ["Alpha", "Bravo"]);
    assert_eq!(mine["preset_list"]["counts"][2], 2);
    let used = ask(&mut s, json!({"cmd": "preset-list", "filter": "in-use", "compact": false}));
    assert_eq!((shown(&used), &used["preset_list"]["compact"]), (vec!["Alpha".to_string()], &json!(false)));
    refuse(&mut s, json!({"cmd": "preset-list", "sort": "size"}));
    refuse(&mut s, json!({"cmd": "preset-list"}));
    assert_eq!(ask(&mut s, json!({"cmd": "status"}))["preset_list"], used["preset_list"]);
}

#[test]
fn a_preview_gives_the_unsaved_edits_and_changes_nothing() {
    let (_folder, mut s) = session("preview");
    for (name, gain) in [("First", 3), ("Second", -3)] {
        ask(&mut s, json!({"cmd": "new", "from": "flat"}));
        ask(&mut s, json!({"cmd": "band", "index": 1, "gain": gain}));
        ask(&mut s, json!({"cmd": "save", "name": name}));
    }
    ask(&mut s, json!({"cmd": "band", "index": 1, "gain": -9}));
    let before = ask(&mut s, json!({"cmd": "select", "name": "First"}));
    assert_eq!(ask(&mut s, json!({"cmd": "preview", "name": "Second"}))["bands"][0]["gain"], -9.0);
    refuse(&mut s, json!({"cmd": "preview", "name": "Second", "file": "gone.json"}));
    assert_eq!(ask(&mut s, json!({"cmd": "status"}))["preset"], before["preset"]);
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

#[test]
fn a_new_preset_is_started_saved_exported_and_deleted_by_command() {
    let (folder, mut s) = session("new");
    ask(&mut s, json!({"cmd": "preamp", "db": -3.0}));
    let copied = ask(&mut s, json!({"cmd": "new", "from": "copy"}));
    assert_eq!((&copied["creating"], &copied["preset"]["preamp"]), (&json!(true), &json!(-3.0)));
    ask(&mut s, json!({"cmd": "new", "from": "flat"}));
    let back = ask(&mut s, json!({"cmd": "cancel-new"}));
    assert_eq!((&back["creating"], &back["preset"]["preamp"]), (&json!(false), &json!(-3.0)));
    assert!(refuse(&mut s, json!({"cmd": "new"})).contains("cannot start"));

    let text = r#"{"name": "Warm", "preamp": -1.5, "bands": [{"freq": 90, "gain": 2, "q": 1, "kind": "LowShelf"}]}"#;
    let imported = ask(&mut s, json!({"cmd": "import", "file": "warm.json", "text": text}));
    assert_eq!((&imported["creating"], &imported["preset"]["name"]), (&json!(true), &json!("Warm")));
    let saved = ask(&mut s, json!({"cmd": "save", "name": "Warm"}));
    assert_eq!((&saved["creating"], &saved["library"][0]["name"]), (&json!(false), &json!("Warm")));
    assert!(refuse(&mut s, json!({"cmd": "import", "file": "bad.json", "text": "{"})).starts_with("Could not import bad.json: "));

    let file = folder.0.join("out.json");
    ask(&mut s, json!({"cmd": "export", "path": file}));
    assert_eq!(refect_core::presets::read_import(&file).unwrap().preamp, -1.5);
    assert!(refuse(&mut s, json!({"cmd": "export", "path": folder.0})).starts_with("Could not export preset to "));

    assert!(refuse(&mut s, json!({"cmd": "delete", "name": "War"})).contains("no saved preset"));
    let deleted = ask(&mut s, json!({"cmd": "delete", "name": "Warm"}));
    assert_eq!(deleted["library"], json!([]));
}

fn community(id: &str, preamp: f64) -> Value {
    json!({"cmd": "add", "id": id, "preset": {"name": "Acme", "preamp": preamp, "bands": []}})
}

#[test]
fn community_presets_that_share_a_name_are_told_apart_and_replace_nothing() {
    let (_folder, mut s) = session("add");
    ask(&mut s, json!({"cmd": "preamp", "db": -9.0}));
    ask(&mut s, json!({"cmd": "save", "name": "Acme"}));
    ask(&mut s, community("five", -2.0));
    ask(&mut s, community("five", -4.0));
    let status = ask(&mut s, community("ten", -3.0));
    let listed = |key: &str| status["library"].as_array().unwrap().iter().map(|e| e[key].clone()).collect::<Vec<_>>();
    assert_eq!(listed("name"), ["Acme (2)", "Acme (3)", "Acme"]);
    assert_eq!(listed("catalog_id"), [json!("five"), json!("ten"), Value::Null]);
    assert_eq!((&status["preset"]["name"], &status["preset"]["preamp"]), (&json!("Acme"), &json!(-9.0)));
    let left = ask(&mut s, json!({"cmd": "delete", "name": "Acme (2)", "file": status["library"][0]["file"]}));
    assert_eq!(left["library"].as_array().unwrap().len(), 2);
    let again = ask(&mut s, community("five", -2.0));
    assert_eq!(again["library"].as_array().unwrap().len(), 3);
    assert!(refuse(&mut s, json!({"cmd": "add", "id": "x", "preset": {"name": "Broken"}})).contains("invalid preset"));
}

#[test]
fn a_community_preset_never_overwrites_a_file_the_app_has_not_read() {
    let (folder, mut s) = session("unread");
    let preset = refect_core::presets::flat("Acme");
    let path = refect_core::presets::save_preset_in(&folder.0.join("presets"), &preset).unwrap();
    let status = ask(&mut s, community("five", -2.0));
    assert_eq!(status["library"].as_array().unwrap().len(), 2);
    assert_eq!(refect_core::presets::read_import(&path).unwrap().preamp, 0.0);
}

#[test]
fn a_community_preset_is_known_by_its_file_alone() {
    let (folder, mut s) = session("reused");
    let presets = folder.0.join("presets");
    let status = ask(&mut s, community("five", -2.0));
    let file = presets.join(status["library"][0]["file"].as_str().unwrap());
    ask(&mut s, json!({"cmd": "select", "name": "Acme"}));
    ask(&mut s, json!({"cmd": "preamp", "db": -5.0}));
    let saved = ask(&mut s, json!({"cmd": "save"}));
    assert_eq!(saved["library"][0]["catalog_id"], "five");
    ask(&mut s, json!({"cmd": "new", "from": "copy"}));
    let copied = ask(&mut s, json!({"cmd": "save", "name": "Copy"}));
    assert_eq!(copied["library"][1]["catalog_id"], Value::Null);

    std::fs::write(&file, "broken").unwrap();
    let again = ask(&mut s, community("five", -2.0));
    assert_eq!(again["library"].as_array().unwrap().iter().filter(|e| e["catalog_id"] == "five").count(), 1);

    std::fs::remove_file(&file).unwrap();
    refect_core::presets::save_preset_in(&presets, &refect_core::presets::flat("Own")).unwrap();
    std::fs::rename(presets.join("own.json"), &file).unwrap();
    let own = ask(&mut s, json!({"cmd": "rescan"}));
    let own = own["library"].as_array().unwrap().iter().find(|e| e["name"] == "Own").unwrap().clone();
    assert_eq!(own["catalog_id"], Value::Null);
    for id in [Value::Null, json!(""), json!("a\nb"), json!("x".repeat(513))] {
        let add = json!({"cmd": "add", "id": id, "preset": {"name": "Acme", "preamp": 0.0, "bands": []}});
        assert!(refuse(&mut s, add).contains("catalog id"));
    }
}

#[test]
fn a_change_meant_for_another_open_preset_is_refused() {
    let (_folder, mut s) = session("opened");
    ask(&mut s, json!({"cmd": "save", "name": "A"}));
    ask(&mut s, json!({"cmd": "preamp", "db": -3.0}));
    let a = ask(&mut s, json!({"cmd": "status"}))["preset"]["opened"].clone();
    ask(&mut s, json!({"cmd": "save"}));
    ask(&mut s, json!({"cmd": "preamp", "db": -4.0, "opened": a}));
    ask(&mut s, json!({"cmd": "revert", "opened": a}));
    ask(&mut s, json!({"cmd": "new", "from": "flat"}));
    for command in [
        json!({"cmd": "band", "index": 1, "gain": 3, "opened": a}),
        json!({"cmd": "preamp", "db": -1, "opened": a}),
        json!({"cmd": "revert", "opened": a}),
        json!({"cmd": "save", "name": "B", "opened": a}),
    ] {
        assert_eq!(refuse(&mut s, command), "Active preset changed, so this action was not applied.");
    }
    let b = ask(&mut s, json!({"cmd": "status"}))["preset"]["opened"].clone();
    ask(&mut s, json!({"cmd": "cancel-new"}));
    refuse(&mut s, json!({"cmd": "save", "name": "B", "opened": b}));
}

#[test]
fn the_window_acts_on_the_file_it_shows_or_not_at_all() {
    let (folder, mut s) = session("files");
    let presets = folder.0.join("presets");
    std::fs::create_dir_all(&presets).unwrap();
    for (file, preamp) in [("a.json", -1.0), ("b.json", -2.0)] {
        let text = json!({"name": "Twin", "preamp": preamp, "bands": [{"freq": 90, "gain": 2, "q": 1, "kind": "Peaking"}]}).to_string();
        std::fs::write(presets.join(file), text).unwrap();
    }
    ask(&mut s, json!({"cmd": "rescan"}));
    let second = json!({"name": "Twin", "file": "b.json"});
    let with = |cmd: &str| json!({"cmd": cmd, "name": second["name"], "file": second["file"]});
    assert_eq!(ask(&mut s, with("select"))["preset"]["preamp"], -2.0);
    std::fs::copy(presets.join("a.json"), presets.join("c.json")).unwrap();
    std::fs::write(presets.join("b.json"), std::fs::read_to_string(presets.join("b.json")).unwrap().replace("Twin", "Other")).unwrap();
    assert_eq!(refuse(&mut s, with("delete")), "Preset Twin is no longer available.");
    assert!(presets.join("b.json").exists());
    for cmd in ["select", "revert", "delete"] {
        assert_eq!(refuse(&mut s, with(cmd)), "Preset Twin is no longer available.");
    }
    assert!(presets.join("a.json").exists());
    let hidden = json!({"cmd": "select", "name": "Sennheiser HD 600", "file": null});
    assert_eq!(refuse(&mut s, hidden), "Preset Sennheiser HD 600 is no longer available.");
}

#[test]
fn a_file_replaced_by_the_users_own_preset_is_not_deleted_for_the_catalogs() {
    let (folder, mut s) = session("replaced");
    let preset = json!({"name": "Acme", "preamp": 0.0, "bands": []});
    assert!(refuse(&mut s, json!({"cmd": "add", "id": "a\n", "preset": preset})).starts_with("a catalog id of 1 to 512 bytes"));
    let listed = ask(&mut s, json!({"cmd": "add", "id": "a", "preset": preset}))["library"][0].clone();
    let file = folder.0.join("presets").join(listed["file"].as_str().unwrap());
    let own = std::fs::read_to_string(&file).unwrap().replace("\"catalog_id\": \"a\"", "\"catalog_id\": null");
    std::fs::write(&file, own).unwrap();
    let delete = |id: Value| json!({"cmd": "delete", "name": "Acme", "file": listed["file"], "catalog_id": id});
    assert_eq!(refuse(&mut s, delete(json!("a"))), "Preset Acme is no longer available.");
    assert!(file.exists());
    assert_eq!(refuse(&mut s, delete(json!(7))), "catalog_id must be a string");
    assert_eq!(refuse(&mut s, json!({"cmd": "delete", "name": "Acme", "catalog_id": 7})), "catalog_id must be a string");
    assert_eq!(refuse(&mut s, json!({"cmd": "delete", "name": "Acme", "catalog_id": "a"})), "Preset Acme is no longer available.");
    std::fs::copy(&file, file.with_file_name("twin.json")).unwrap();
    assert_eq!(refuse(&mut s, json!({"cmd": "delete", "name": "Acme", "catalog_id": null})), "ambiguous preset \"Acme\": acme.json, twin.json");
    ask(&mut s, delete(Value::Null));
    assert!(!file.exists());
}

#[test]
fn the_revision_follows_what_is_saved_and_not_unsaved_edits() {
    let (_folder, mut s) = session("revision");
    let revision = |status: &Value| status["library"][0]["revision"].clone();
    let saved = revision(&ask(&mut s, json!({"cmd": "save", "name": "Desk"})));
    assert_eq!(revision(&ask(&mut s, json!({"cmd": "band", "index": 1, "gain": 4.0}))), saved);
    assert_ne!(revision(&ask(&mut s, json!({"cmd": "save"}))), saved);
}

#[test]
fn lost_edits_stay_reported_until_the_user_rescans() {
    let (folder, mut s) = session("lost");
    ask(&mut s, json!({"cmd": "save", "name": "A"}));
    ask(&mut s, json!({"cmd": "band", "index": 1, "gain": 4.0}));
    // `A` keeps its edits as a draft while `B` is open.
    ask(&mut s, json!({"cmd": "save", "name": "B"}));
    assert_eq!(ask(&mut s, json!({"cmd": "rescan", "notify": true}))["error"], Value::Null);
    std::fs::remove_file(folder.0.join("presets").join("a.json")).unwrap();
    for _ in 0..2 {
        let error = ask(&mut s, json!({"cmd": "rescan", "notify": true}))["error"].clone();
        assert!(error.as_str().unwrap().starts_with("Discarded unsaved edits for A because "), "{error}");
    }
    assert_eq!(ask(&mut s, json!({"cmd": "rescan"}))["error"], Value::Null);
}

#[test]
fn a_failed_rescan_shows_in_the_status_at_once() {
    let (folder, mut s) = session("rescan");
    std::fs::write(folder.0.join("presets"), "").unwrap();
    let error = refuse(&mut s, json!({"cmd": "rescan"}));
    assert_eq!(ask(&mut s, json!({"cmd": "status"}))["error"], json!(error));
}

#[test]
fn a_link_to_flat_prefers_the_users_preset_with_the_same_letter_case() {
    let (folder, mut s) = session("flat-case");
    let link = |name: &str| json!({"cmd": "autoload", "preset": name});
    ask(&mut s, json!({"cmd": "output", "name": "usb"}));
    assert_eq!(ask(&mut s, link("flat"))["autoload"]["usb"], "Flat");
    ask(&mut s, json!({"cmd": "save", "name": "Flat"}));
    let presets = folder.0.join("presets");
    let text = std::fs::read_to_string(presets.join("flat.json")).unwrap();
    std::fs::write(presets.join("lower.json"), text.replace("Flat", "flat")).unwrap();
    ask(&mut s, json!({"cmd": "rescan"}));
    assert_eq!(ask(&mut s, link("flat"))["autoload"]["usb"], "flat");
    assert_eq!(ask(&mut s, link("Flat"))["autoload"]["usb"], "Flat");
}
