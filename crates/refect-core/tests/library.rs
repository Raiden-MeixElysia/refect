use refect_core::presets::{BANDS, Group, library_in, save_preset_in};
use refect_dsp::{Band, BandKind, Preset};
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn saving_the_same_name_overwrites_one_file_that_loads_back() {
    let dir = folder("library-save");
    let preset = Preset { name: "Desk Comfy".into(), preamp: -3.0, bands: vec![Band::new(90.0, 4.5, 0.8, BandKind::LowShelf)] };
    let path = save_preset_in(&dir, &preset).unwrap();
    assert_eq!(path.file_name().unwrap(), "desk-comfy.json");
    assert_eq!(save_preset_in(&dir, &preset).unwrap(), path);
    let library = library_in(&dir).unwrap();
    let saved: Vec<_> = library.entries.iter().filter(|e| e.group == Group::Saved).collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].preset.bands.len(), BANDS);
    assert_eq!(saved[0].preset.bands[0].gain, 4.5);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left");
}

#[test]
fn space_before_a_preset_does_not_hide_its_catalog_id() {
    let dir = folder("library-space");
    let preset = Preset { name: "Desk".into(), preamp: 0.0, bands: vec![Band::new(90.0, 4.5, 0.8, BandKind::Peaking)] };
    let path = save_preset_in(&dir, &preset).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    value["catalog_id"] = "a".into();
    std::fs::write(&path, format!("\u{a0}{value}")).unwrap();
    let library = library_in(&dir).unwrap();
    let saved = library.entries.iter().find(|e| e.group == Group::Saved).unwrap();
    assert_eq!(saved.catalog_id.as_deref(), Some("a"));
}

#[test]
fn a_broken_preset_is_reported_and_the_rest_load() {
    let dir = folder("library-mixed");
    std::fs::write(dir.join("01-own.json"), r#"{"name":"Desk","preamp":-2.0,"bands":[{"freq":80.0,"gain":3.0,"q":0.7,"kind":"LowShelf"}]}"#).unwrap();
    std::fs::write(dir.join("02-ee.json"), r#"{"output":{"equalizer#0":{"input-gain":-1.5,"output-gain":0.0,"left":{"band0":{"type":"Bell","gain":4.0,"frequency":1000.0,"q":1.2,"mute":false}},"right":{}}}}"#).unwrap();
    std::fs::write(dir.join("03-broken.json"), "{ not json").unwrap();
    std::fs::write(dir.join("04-id.json"), r#"{"name":"Odd","preamp":0.0,"bands":[{"freq":80.0,"gain":3.0,"q":0.7,"kind":"LowShelf"}],"catalog_id":7}"#).unwrap();
    std::fs::write(dir.join("ignored.txt"), "{}").unwrap();
    let library = library_in(&dir).unwrap();
    let names: Vec<_> = library.entries.iter().filter(|e| e.group == Group::Saved).map(|e| e.preset.name.as_str()).collect();
    assert_eq!(names, ["Desk", "02-ee"]);
    assert_eq!(library.errors.len(), 2);
    assert_eq!(library.errors[1], "Skipped invalid preset 04-id.json: catalog_id must be a string.");
    assert!(library.errors[0].starts_with("Skipped invalid preset 03-broken.json: "), "{}", library.errors[0]);
}

#[test]
fn a_folder_that_cannot_be_read_stops_saving() {
    let dir = folder("library-unreadable").join("presets");
    std::fs::write(&dir, "").unwrap();
    let preset = Preset { name: "Desk".into(), preamp: 0.0, bands: Vec::new() };
    assert!(save_preset_in(&dir, &preset).unwrap_err().starts_with("Could not read presets folder "));
}
