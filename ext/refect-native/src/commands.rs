//! What `refect-cli` and the Omarchy panel can ask, and the JSON they get back.

use crate::session::Session;
use refect_audio::{AppStream, Snapshot};
use refect_core::presets::{BANDS, Entry, Group};
use refect_core::settings::{PresetFilter, SCALE_RANGE, Settings};
use refect_core::themes;
use refect_dsp::{Band, BandKind, Preset};
use serde::Deserialize;
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

/// The settings that only change how the window looks.
const LOOK: [&str; 14] = [
    "theme", "theme_pack", "accent", "font", "text_size", "user_scale", "corner", "show_grid", "show_preamp", "fill_curve", "show_spectrum",
    "viz", "sidebar_animation", "sidebar_pinned",
];

pub fn look(settings: &Settings) -> Value {
    let all = json!(settings);
    LOOK.iter().map(|&key| (key.to_string(), all[key].clone())).collect()
}

/// The settings with these fields replaced.
fn revised<'a>(s: &Session, fields: impl Iterator<Item = (&'a str, &'a Value)>) -> Result<Settings, String> {
    let mut next = json!(s.state.settings());
    for (key, value) in fields {
        next[key] = value.clone();
    }
    serde_json::from_value(next).map_err(|e| format!("invalid setting: {e}"))
}

/// Changes which presets the list shows, their order and their rows.
fn change_list(s: &mut Session, command: &Value) -> Result<(), String> {
    let fields = [("filter", "preset_filter"), ("sort", "preset_sort"), ("compact", "preset_compact")];
    let given: Vec<_> = fields.iter().filter_map(|&(field, key)| Some((key, command.get(field)?))).collect();
    if given.is_empty() {
        return Err("give at least one of filter, sort or compact".into());
    }
    let next = revised(s, given.into_iter())?;
    s.state.change_settings(|settings| *settings = next)
}

/// Changes the given look settings together, or none of them.
fn change_look(s: &mut Session, set: &Value) -> Result<(), String> {
    let set = set.as_object().ok_or("settings to change are required")?;
    if let Some(key) = set.keys().find(|key| !LOOK.contains(&key.as_str())) {
        return Err(format!("unknown setting \"{key}\""));
    }
    if let Some(id) = set.get("theme_pack").and_then(Value::as_str).filter(|id| !id.is_empty() && themes::find(id).is_none()) {
        return Err(format!("Could not find theme {id}."));
    }
    let next = revised(s, set.iter().map(|(key, value)| (key.as_str(), value)))?;
    if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&next.user_scale) {
        return Err(format!("user_scale must be between {} and {}", SCALE_RANGE.0, SCALE_RANGE.1));
    }
    s.state.change_settings(|settings| *settings = next)?;
    s.check_theme();
    Ok(())
}

fn kind_key(kind: BandKind) -> &'static str {
    match kind {
        BandKind::Off => "off",
        BandKind::Peaking => "bell",
        BandKind::LowShelf => "lo-shelf",
        BandKind::HighShelf => "hi-shelf",
        BandKind::LowPass => "lo-pass",
        BandKind::HighPass => "hi-pass",
        BandKind::BandPass => "bandpass",
        BandKind::Notch => "notch",
        BandKind::AllPass => "allpass",
    }
}

/// Whether Refect equalizes this app: Linux moves it into its own sink.
#[cfg(target_os = "linux")]
fn is_routed(app: &AppStream, _: &Snapshot) -> bool {
    app.sink == refect_audio::SINK_NAME
}

/// Whether Refect equalizes this app: Windows captures the default output.
#[cfg(windows)]
fn is_routed(app: &AppStream, snapshot: &Snapshot) -> bool {
    app.sink == snapshot.default_sink
}

/// Whether Refect equalizes this app: macOS taps every app while it plays.
#[cfg(target_os = "macos")]
fn is_routed(app: &AppStream, snapshot: &Snapshot) -> bool {
    snapshot.playback_sink.as_ref() == Some(&app.sink)
}

fn bands(preset: &Preset) -> Vec<Value> {
    let band = |(i, b): (usize, &Band)| {
        json!({
            "index": i + 1,
            "freq": b.freq,
            "gain": b.gain,
            "q": b.q,
            "kind": b.kind.label(),
            "kind_key": kind_key(b.kind),
            "on": b.kind != BandKind::Off,
        })
    };
    preset.bands.iter().enumerate().map(band).collect()
}

/// The bands a listed preset would open with; nothing changes.
fn preview(s: &Session, command: &Value) -> Result<Value, String> {
    let name = command["name"].as_str().unwrap_or("");
    let i = chosen(s, command, |e| s.state.is_installed(e)).unwrap_or_else(|| find_installed(s, name))?;
    Ok(json!({"bands": bands(s.state.as_opened(i))}))
}

/// Tells one saved content of a preset from another.
fn revision(preset: &Preset) -> String {
    let mut hasher = DefaultHasher::new();
    json!(preset).to_string().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

pub fn status(s: &Session) -> Value {
    let (state, snapshot) = (&s.state, &s.snapshot);
    let (settings, preset, current) = (state.settings(), state.preset(), state.current());
    let selected = s.output();
    let label = snapshot.outputs.iter().find(|o| o.name == selected).map_or(&selected, |o| &o.label);
    let engine = match s.status().map(|status| status.state) {
        Some(0) => "starting",
        Some(1) => "running",
        Some(_) => "error",
        None => "disabled",
    };
    let outputs = snapshot.outputs.iter().enumerate().map(|(i, o)| {
        json!({
            "index": i + 1,
            "name": o.name,
            "label": o.label,
            "detail": o.detail,
            "running": o.running,
            "selected": o.name == selected,
        })
    });
    let apps = snapshot.apps.iter().map(|a| {
        json!({
            "id": a.id,
            "name": a.name,
            "detail": a.detail,
            "volume": a.volume,
            "mute": a.mute,
            "sink": a.sink,
            "routed": is_routed(a, snapshot),
        })
    });
    let library = state.entries().iter().enumerate().filter(|(_, e)| state.is_installed(e)).map(|(i, e)| {
        json!({
            "index": i,
            "name": e.preset.name,
            "group": e.group.title(),
            "group_key": e.group.key(),
            "file": e.file(),
            "catalog_id": e.catalog_id,
            "preamp": e.preset.preamp,
            "revision": revision(&e.preset),
            "active": current == Some(i),
            "modified": state.is_modified(i),
        })
    });
    let shown: Vec<usize> = [Group::Saved, Group::AutoEq].iter().flat_map(|&group| state.listed(group, "")).collect();
    let filters = [PresetFilter::All, PresetFilter::InUse, PresetFilter::Mine, PresetFilter::AutoEq];
    let counts: Vec<usize> = filters.iter().map(|&filter| state.filter_count(filter)).collect();
    json!({
        "engine": engine,
        "error": s.problem(),
        "underruns": s.status().map_or(0, |status| status.underruns),
        "bypass": state.bypass(),
        "auto_preamp": settings.auto_preamp,
        "creating": state.is_creating(),
        "autoload": settings.autoload,
        "linked": state.is_linked(&selected),
        "auto_output": settings.auto_output,
        "look": look(settings),
        "preset_list": {
            "filter": settings.preset_filter,
            "sort": settings.preset_sort,
            "compact": settings.preset_compact,
            "shown": shown,
            "counts": counts,
        },
        "output": selected,
        "output_label": label,
        "preset": {
            "name": preset.name,
            "group": current.map_or("Custom", |i| state.entries()[i].group.title()),
            "current": current,
            "opened": state.opened(),
            "modified": current.is_some_and(|i| state.is_modified(i)),
            "preamp": preset.preamp,
            "bands": bands(preset),
        },
        "outputs": outputs.collect::<Vec<_>>(),
        "apps": apps.collect::<Vec<_>>(),
        "library": library.collect::<Vec<_>>(),
        "appearance": s.appearance(),
    })
}

fn catalog(s: &Session) -> Value {
    let state = &s.state;
    let bundled = state.entries().iter().enumerate().filter(|(_, e)| e.group == Group::AutoEq);
    let presets = bundled.map(|(i, e)| {
        json!({"index": i, "name": e.preset.name, "installed": state.is_installed(e), "modified": state.is_modified(i)})
    });
    json!({"presets": presets.collect::<Vec<_>>()})
}

/// The one listed preset with this name, or whose name contains it.
fn find(entries: &[Entry], query: &str, listed: impl Fn(&Entry) -> bool) -> Result<Option<usize>, String> {
    if query.is_empty() {
        return Err("preset name is required".into());
    }
    let listed = || entries.iter().enumerate().filter(|(_, e)| listed(e));
    let exact = listed().find(|(_, e)| e.preset.name == query);
    if let Some((i, _)) = exact.or_else(|| listed().find(|(_, e)| e.preset.name.eq_ignore_ascii_case(query))) {
        return Ok(Some(i));
    }
    let needle = query.to_lowercase();
    let hits: Vec<_> = listed().filter(|(_, e)| e.preset.name.to_lowercase().contains(&needle)).collect();
    if hits.len() > 1 {
        let names: Vec<&str> = hits.iter().take(6).map(|(_, e)| e.preset.name.as_str()).collect();
        return Err(format!("ambiguous preset \"{query}\": {}", names.join(", ")));
    }
    Ok(hits.first().map(|(i, _)| *i))
}

fn find_installed(s: &Session, query: &str) -> Result<usize, String> {
    let entries = s.state.entries();
    if let Some(i) = find(entries, query, |e| s.state.is_installed(e))? {
        return Ok(i);
    }
    let needle = query.to_lowercase();
    Err(if entries.iter().any(|e| e.preset.name.to_lowercase().contains(&needle)) {
        format!("preset \"{query}\" is not installed; run `refect-cli install \"{query}\"` first")
    } else {
        format!("no preset matching \"{query}\"")
    })
}

/// The preset a command names by its file, its catalog id or both, `null` when it has none, as names may repeat.
fn chosen(s: &Session, command: &Value, listed: impl Fn(&Entry) -> bool) -> Option<Result<usize, String>> {
    let given = |key: &str| match command.get(key)? {
        Value::Null => Some(Ok(None)),
        Value::String(text) => Some(Ok(Some(text.as_str()))),
        _ => Some(Err(format!("{key} must be a string"))),
    };
    let (file, id) = (given("file").transpose(), given("catalog_id").transpose());
    if matches!((&file, &id), (Ok(None), Ok(None))) {
        return None;
    }
    let name = command["name"].as_str().unwrap_or("");
    let find = |file: Option<Option<&str>>, id: Option<Option<&str>>| {
        let same = |e: &Entry| e.preset.name == name && file.is_none_or(|file| e.file() == file) && id.is_none_or(|id| e.catalog_id.as_deref() == id);
        let found: Vec<usize> = s.state.entries().iter().enumerate().filter(|(_, e)| listed(e) && same(e)).map(|(i, _)| i).collect();
        match found[..] {
            [i] => Ok(i),
            [] => Err(format!("Preset {name} is no longer available.")),
            _ => {
                let files: Vec<&str> = found.iter().take(6).filter_map(|&i| s.state.entries()[i].file()).collect();
                Err(format!("ambiguous preset \"{name}\": {}", files.join(", ")))
            }
        }
    };
    Some(file.and_then(|file| find(file, id?)))
}

fn find_output(s: &Session, query: &str) -> Result<usize, String> {
    if query.is_empty() {
        return Err("output name is required".into());
    }
    let outputs = &s.snapshot.outputs;
    let named = |o: &refect_audio::OutputDevice| [&o.name, &o.label, &o.detail].iter().any(|text| text.eq_ignore_ascii_case(query));
    if let Some(i) = outputs.iter().position(named) {
        return Ok(i);
    }
    match query.parse::<usize>() {
        Ok(n) if (1..=outputs.len()).contains(&n) => Ok(n - 1),
        Ok(n) => Err(format!("no output numbered {n}")),
        Err(_) => Err(format!("no output matching \"{query}\"")),
    }
}

fn find_app(s: &Session, command: &Value) -> Result<usize, String> {
    let id = command["id"].as_u64().ok_or("app stream id is required")?;
    s.snapshot.apps.iter().position(|a| u64::from(a.id) == id).ok_or_else(|| format!("no app stream with id {id}"))
}

fn edit_band(s: &mut Session, command: &Value) -> Result<(), String> {
    let index = command["index"].as_u64().ok_or("band index (1-10) is required")?;
    if !(1..=BANDS as u64).contains(&index) {
        return Err(format!("band index must be between 1 and {BANDS}"));
    }
    let number = |key: &str| command[key].as_f64().map(|v| v as f32);
    let (freq, gain, q) = (number("freq"), number("gain"), number("q"));
    let kind = command["kind"].as_str().map(|k| BandKind::from_label(k).ok_or_else(|| format!("unknown filter type \"{k}\""))).transpose()?;
    if freq.is_none() && gain.is_none() && q.is_none() && kind.is_none() {
        return Err("give at least one of freq, gain, q or kind".into());
    }
    if [freq, gain, q].iter().flatten().any(|v| !v.is_finite()) {
        return Err("band values must be finite numbers".into());
    }
    s.state.edit_band(index as usize - 1, |b| {
        b.freq = freq.unwrap_or(b.freq);
        b.gain = gain.unwrap_or(b.gain);
        b.q = q.unwrap_or(b.q);
        b.kind = kind.unwrap_or(b.kind);
    });
    Ok(())
}

fn change(s: &mut Session, name: &str, command: &Value) -> Result<(), String> {
    // The window says which opened preset it changes; another may have been opened on the way.
    if command["opened"].as_u64().is_some_and(|opened| opened != s.state.opened()) {
        return Err("Active preset changed, so this action was not applied.".into());
    }
    let text = |key: &str| command[key].as_str().unwrap_or("").trim();
    let on = command["on"].as_bool();
    match name {
        "install" | "uninstall" | "remove" => {
            let query = text("name");
            let i = find(s.state.entries(), query, |e| e.group == Group::AutoEq)?
                .ok_or_else(|| format!("no bundled preset matching \"{query}\""))?;
            let target = s.state.entries()[i].preset.name.clone();
            s.state.set_installed(&target, name == "install")
        }
        // `refect-cli` sends this after it changed a file itself.
        "rescan" if command["notify"] == true => s.state.reread(),
        "rescan" => s.state.rescan(),
        "new" => {
            match text("from") {
                "flat" => s.state.start_new(),
                "copy" => s.state.start_copy(),
                other => return Err(format!("cannot start a preset from \"{other}\"")),
            }
            Ok(())
        }
        "import" => s.state.start_import(text("file"), text("text")),
        "cancel-new" => {
            s.state.cancel_new();
            Ok(())
        }
        "export" => s.state.export(Path::new(text("path"))),
        "add" => {
            let preset = Preset::deserialize(&command["preset"]).map_err(|e| format!("invalid preset: {e}"))?;
            s.state.add_community(command["id"].as_str().unwrap_or(""), &preset)
        }
        "delete" => {
            // The files may have changed since they were read.
            s.state.reread()?;
            let query = text("name");
            let saved = |e: &Entry| e.group == Group::Saved && e.preset.name.eq_ignore_ascii_case(query);
            let i = match chosen(s, command, |e| e.group == Group::Saved) {
                Some(i) => i?,
                None => find(s.state.entries(), query, saved)?.ok_or_else(|| format!("no saved preset named \"{query}\""))?,
            };
            s.state.delete(i)
        }
        "select" => {
            let i = chosen(s, command, |e| s.state.is_installed(e)).unwrap_or_else(|| find_installed(s, text("name")))?;
            s.state.select(i);
            Ok(())
        }
        "bypass" => {
            s.state.set_bypass(on.unwrap_or(!s.state.bypass()));
            Ok(())
        }
        "settings" => change_look(s, &command["set"]),
        "preset-list" => change_list(s, command),
        "auto-preamp" => s.state.set_auto_preamp(on.unwrap_or(!s.state.settings().auto_preamp)),
        "autoload" if command["clear"] == true => s.state.clear_autoload(),
        "autoload" => {
            let query = text("preset");
            let output = match command.get("output") {
                None => s.output(),
                Some(name) => name.as_str().filter(|name| !name.is_empty()).ok_or("output must be the name of an output")?.to_owned(),
            };
            if command["open"] == true {
                return s.state.link_open(&output);
            }
            let linked = if command["off"] == true {
                None
            } else if query.eq_ignore_ascii_case("flat") && !s.state.entries().iter().any(|e| s.state.is_installed(e) && e.preset.name.eq_ignore_ascii_case(query)) {
                Some("Flat".to_string())
            } else {
                let i = find_installed(s, query)?;
                Some(s.state.entries()[i].preset.name.clone())
            };
            s.state.set_autoload(&output, linked.as_deref())
        }
        "reset" | "revert" => {
            let i = match (chosen(s, command, |e| s.state.is_installed(e)), text("name")) {
                (Some(i), _) => i?,
                (None, "") => s.state.current().ok_or("no preset is selected to reset")?,
                (None, query) => find_installed(s, query)?,
            };
            s.state.revert(i);
            Ok(())
        }
        "preamp" => {
            let db = command["db"].as_f64().filter(|v| v.is_finite()).ok_or("preamp db must be a finite number")?;
            s.state.set_preamp(db as f32)
        }
        "band" => edit_band(s, command),
        "save" => match text("name") {
            "" if s.state.current().is_some_and(|i| s.state.entries()[i].group == Group::Saved) => s.state.save_changes(),
            "" => Err("a name is required to save a new preset".into()),
            given => s.state.save_as(given),
        },
        "auto-output" => {
            let on = on.unwrap_or(!s.state.settings().auto_output);
            s.state.change_settings(|settings| settings.auto_output = on)?;
            s.follow_again();
            Ok(())
        }
        "output" if command["next"] == true => {
            let count = s.snapshot.outputs.len();
            if count < 2 {
                return Ok(());
            }
            let output = s.output();
            let current = s.snapshot.outputs.iter().position(|o| o.name == output).unwrap_or(count - 1);
            s.switch_output((current + 1) % count)
        }
        "output" => {
            let i = find_output(s, text("name"))?;
            s.switch_output(i)
        }
        "app-mute" => {
            let i = find_app(s, command)?;
            let mute = command["mute"].as_bool().unwrap_or(!s.snapshot.apps[i].mute);
            s.set_app_mute(i, mute)
        }
        "app-volume" => {
            let volume = command["volume"].as_f64().filter(|v| v.is_finite()).ok_or("volume must be a finite number between 0 and 1")?;
            let i = find_app(s, command)?;
            s.set_app_volume(i, volume.clamp(0.0, 1.0) as f32)
        }
        other => Err(format!("unknown command \"{other}\"")),
    }
}

pub fn answer(s: &mut Session, command: &Value) -> Value {
    let data = match command["cmd"].as_str().unwrap_or("") {
        "ping" => Ok(json!({"pong": true, "pid": std::process::id()})),
        "appearance" => Ok(s.appearance()),
        "status" => Ok(status(s)),
        "catalog" => Ok(catalog(s)),
        "preview" => preview(s, command),
        name => {
            let done = change(s, name, command);
            if done.is_ok() && matches!(name, "select" | "reset" | "revert" | "preamp" | "band" | "save" | "new" | "import") {
                s.keep_preset();
            }
            s.check_state();
            done.map(|()| status(s))
        }
    };
    match data {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}
